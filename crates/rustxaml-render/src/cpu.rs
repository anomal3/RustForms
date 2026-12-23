//! Отрисовка процессором. Формулы те же, что в `shader.wgsl`: менять вместе.

use crate::{
    Bitmap, Rect, Transform,
    encode::{Encoder, Instance, KIND_BORDER, KIND_RECT, KIND_SHADOW, KIND_TEXTURE, RAMP, Texture},
};

struct Pixels<'a> {
    data: &'a [u8],
    width: usize,
    height: usize,
    /// Прозрачных точек нет.
    opaque: bool,
}

type Vec4 = [f32; 4];

fn coverage(x: f32, y: f32, rect: &Vec4, radii: &Vec4, unit: f32) -> f32 {
    let (fx, fy) = (x - rect[0], y - rect[1]);
    let (tx, ty) = (rect[2] - fx, rect[3] - fy);
    let radius = match (fy > ty, fx > tx) {
        (false, false) => radii[0],
        (false, true) => radii[1],
        (true, true) => radii[2],
        (true, false) => radii[3],
    };
    let (dx, dy) = (radius - fx.min(tx), radius - fy.min(ty));
    if radius > 0.0 && dx > 0.0 && dy > 0.0 {
        return (0.5 - ((dx * dx + dy * dy).sqrt() - radius) * unit).clamp(0.0, 1.0);
    }
    let part = |f: f32, t: f32| ((f * unit).min(0.5) + (t * unit).min(0.5)).clamp(0.0, 1.0);
    part(fx, tx) * part(fy, ty)
}

fn erf(x: f32) -> f32 {
    let (s, a) = (if x == 0.0 { 0.0 } else { x.signum() }, x.abs());
    let y = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    let y = y * y;
    s - s / (y * y)
}

fn shadow(x: f32, y: f32, rect: &Vec4, radius: f32, sigma: f32) -> f32 {
    let (hx, hy) = (rect[2] * 0.5, rect[3] * 0.5);
    let (px, py) = (x - rect[0] - hx, y - rect[1] - hy);
    let start = (-3.0 * sigma).clamp(py - hy, py + hy);
    let end = (3.0 * sigma).clamp(py - hy, py + hy);
    let step = (end - start) / 4.0;
    if step <= 0.0 {
        return 0.0;
    }
    let mut at = start + step * 0.5;
    let mut value = 0.0;
    for _ in 0..4 {
        let delta = (hy - radius - (py - at).abs()).min(0.0);
        let curved = hx - radius + (radius * radius - delta * delta).max(0.0).sqrt();
        let k = std::f32::consts::FRAC_1_SQRT_2 / sigma;
        let part = erf((px + curved) * k) - erf((px - curved) * k);
        let weight = (-(at * at) / (2.0 * sigma * sigma)).exp() / (2.506_628_3 * sigma);
        value += part * 0.5 * weight * step;
        at += step;
    }
    value.clamp(0.0, 1.0)
}

impl Pixels<'_> {
    fn texel(&self, x: i32, y: i32) -> Vec4 {
        let x = x.clamp(0, self.width as i32 - 1) as usize;
        let y = y.clamp(0, self.height as i32 - 1) as usize;
        let i = (y * self.width + x) * 4;
        std::array::from_fn(|c| self.data[i + c] as f32 / 255.0)
    }

    fn sample(&self, u: f32, v: f32) -> Vec4 {
        let (x, y) = (u * self.width as f32 - 0.5, v * self.height as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        // Точное попадание в точку — обычный случай для букв.
        if fx < 1e-3 && fy < 1e-3 {
            return self.texel(x, y);
        }
        let corners =
            [self.texel(x, y), self.texel(x + 1, y), self.texel(x, y + 1), self.texel(x + 1, y + 1)];
        let weights = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
        std::array::from_fn(|c| (0..4).map(|i| corners[i][c] * weights[i]).sum())
    }
}

fn blend(target: &mut [u8; 4], color: &Vec4, alpha: f32) {
    let keep = 1.0 - color[3] * alpha;
    for (t, c) in target.iter_mut().zip(color) {
        *t = (c * alpha * 255.0 + *t as f32 * keep + 0.5) as u8;
    }
}

struct Frame<'a> {
    instances: &'a [Instance],
    /// Место каждой фигуры на экране.
    bounds: &'a [[f32; 4]],
    /// Фигуры группы и её текстура.
    groups: Vec<(std::ops::Range<usize>, Pixels<'a>)>,
    ramps: &'a [[u8; 4]],
    width: usize,
    area: Area,
}

/// Перерисовываемая часть кадра.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Area {
    fn size(&self) -> usize {
        (self.right - self.left) * (self.bottom - self.top)
    }

    fn union(&self, other: &Area) -> Area {
        Area {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    /// Пересекаются или почти касаются (`gap` точек между ними).
    fn near(&self, other: &Area, gap: usize) -> bool {
        self.left <= other.right + gap
            && other.left <= self.right + gap
            && self.top <= other.bottom + gap
            && other.top <= self.bottom + gap
    }
}

/// Сколько отдельных прямоугольников перерисовки держит кадр: больше - соседние
/// сливаются.
const MAX_AREAS: usize = 12;

/// Что изменилось с прошлого кадра - несколько прямоугольников, а не один общий:
/// число в строке таблицы и график в другом углу окна не тянут за собой всё
/// между ними. Пусто - ничего.
pub(crate) fn damage_areas(old: &[Instance], new: &[Instance], width: u32, height: u32) -> Vec<Area> {
    let same = |(a, b): &(&Instance, &Instance)| a == b;
    let head = old.iter().zip(new).take_while(same).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(same).count();
    let (old, new) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let changed: Vec<&Instance> = if old.len() == new.len() {
        old.iter().zip(new).filter(|p| !same(p)).flat_map(|(a, b)| [a, b]).collect()
    } else {
        // Фигур стало больше или меньше (в строке другая длина текста): всё после
        // неё сдвинулось, но не изменилось. Перерисовать надо только фигуры,
        // которых нет в другом кадре; сдвинутые прежние лягут на место сами -
        // перерисовка области рисует все фигуры, что её задевают, по порядку.
        let mut count: std::collections::HashMap<&[u8], (i32, &Instance)> = std::collections::HashMap::new();
        for it in old {
            count.entry(bytemuck::bytes_of(it)).or_insert((0, it)).0 += 1;
        }
        for it in new {
            count.entry(bytemuck::bytes_of(it)).or_insert((0, it)).0 -= 1;
        }
        count.into_values().filter(|(n, _)| *n != 0).map(|(_, it)| it).collect()
    };
    let mut areas: Vec<Area> = Vec::new();
    for b in changed.into_iter().map(Instance::bounds).filter(|b| b[0] < b[2] && b[1] < b[3]) {
        let mut area = Area {
            left: b[0].clamp(0.0, width as f32).floor() as usize,
            top: b[1].clamp(0.0, height as f32).floor() as usize,
            right: b[2].clamp(0.0, width as f32).ceil() as usize,
            bottom: b[3].clamp(0.0, height as f32).ceil() as usize,
        };
        if area.left >= area.right || area.top >= area.bottom {
            continue;
        }
        // Слить со всеми, кого задевает (и тех, кого задело слитое).
        while let Some(at) = areas.iter().position(|a| a.near(&area, 2)) {
            area = area.union(&areas.swap_remove(at));
        }
        areas.push(area);
    }
    // Слишком много - сливаются пары с наименьшей лишней площадью.
    while areas.len() > MAX_AREAS {
        let mut best = (0, 1, usize::MAX);
        for i in 0..areas.len() {
            for j in i + 1..areas.len() {
                let u = areas[i].union(&areas[j]);
                let extra = u.size().saturating_sub(areas[i].size() + areas[j].size());
                if extra < best.2 {
                    best = (i, j, extra);
                }
            }
        }
        let merged = areas[best.0].union(&areas[best.1]);
        areas.swap_remove(best.1);
        areas[best.0] = merged;
    }
    areas
}

/// Что изменилось с прошлого кадра - одним прямоугольником. `None` — ничего.
pub(crate) fn damage(old: &[Instance], new: &[Instance], width: u32, height: u32) -> Option<Area> {
    damage_areas(old, new, width, height).into_iter().reduce(|a, b| a.union(&b))
}

impl Frame<'_> {
    /// Рисует все фигуры в полосу, которая начинается со строки `top`.
    fn band(&self, top: usize, rows: &mut [[u8; 4]]) {
        let height = rows.len() / self.width;
        let (first, last) = (top.max(self.area.top) as f32, (top + height).min(self.area.bottom) as f32);
        let (left, right) = (self.area.left as f32, self.area.right as f32);
        for (range, pixels) in &self.groups {
            for n in range.clone() {
                // Почти все фигуры окна лежат мимо перерисовываемой части.
                let b = &self.bounds[n];
                if b[0] < right && b[2] > left && b[1] < last && b[3] > first {
                    self.draw(&self.instances[n], b, pixels, top, height, rows);
                }
            }
        }
    }

    fn draw(&self, it: &Instance, bounds: &[f32; 4], pixels: &Pixels, top: usize, height: usize, rows: &mut [[u8; 4]]) {
        let kind = it.place[2];
        let unit = it.place[3];
        let to = Transform {
            a: it.matrix[0],
            b: it.matrix[1],
            c: it.matrix[2],
            d: it.matrix[3],
            e: it.place[0],
            f: it.place[1],
        };
        let Some(back) = to.invert() else { return };
        let r = &it.rect;
        let left = (bounds[0].max(0.0).floor() as usize).max(self.area.left);
        let right = (bounds[2].ceil().max(0.0) as usize).min(self.area.right);
        let first = (bounds[1].max(0.0).floor() as usize).max(top).max(self.area.top);
        let last =
            (bounds[3].ceil().max(0.0) as usize).min(top + height).min(self.area.bottom);
        if left >= right || first >= last {
            return;
        }
        // Край фигуры лежит ровно между точками (почти всё окно): запас в точку вокруг
        // неё для сглаживания не нужен - там фигуры нет.
        let device = to.bounds(Rect::new(r[0], r[1], r[2], r[3]));
        let edges = [device.x, device.y, device.x + device.width, device.y + device.height];
        let sharp = kind != KIND_SHADOW && to.is_axis_aligned() && edges.iter().all(|e| (e - e.round()).abs() < 1e-3);
        let [left, first, right, last] = if sharp {
            let [x0, y0, x1, y1] = edges.map(|e| e.round().max(0.0) as usize);
            [left.max(x0), first.max(y0), right.min(x1), last.min(y1)]
        } else {
            [left, first, right, last]
        };
        if left >= right || first >= last {
            return;
        }

        // Непрозрачная картинка точка в точку (график) - строки копируются как есть.
        if pixels.opaque
            && let Some(at) = exact_copy(it, pixels.width, pixels.height)
        {
            let [left, first, right, last] = overlap(at, (pixels.width, pixels.height), [left, first, right, last]);
            if left >= right {
                return;
            }
            for y in first..last {
                let from = ((y as isize - at.1) * pixels.width as isize + left as isize - at.0) as usize * 4;
                let from = pixels.data[from..from + (right - left) * 4].as_chunks::<4>().0;
                let row = (y - top) * self.width;
                rows[row + left..row + right].copy_from_slice(from);
            }
            return;
        }

        // Где скруглённая обрезка ничего не срезает (внутри карточки - почти всё):
        // там точка не считает обрезку, а сплошной прямоугольник льётся целиком.
        let inner = clip_inner(it);
        let free = |px: f32, py: f32| inner.is_some_and(|b| px >= b[0] && px <= b[2] && py >= b[1] && py <= b[3]);
        // Середина обычного прямоугольника закрашивается целиком, без расчёта каждой точки.
        let plain = kind == KIND_RECT
            && it.gradient[0] == 0.0
            && inner.is_some()
            && to.is_axis_aligned();
        let round = it.radii.iter().copied().fold(0.0, f32::max);
        let open = inner.unwrap_or([0.0; 4]);
        let solid = {
            let x0 = (device.x - 0.01).ceil().max((open[0] - 0.5).ceil()).max(left as f32) as usize;
            let x1 = (device.x + device.width + 0.01).floor().min((open[2] - 0.5).floor() + 1.0).clamp(0.0, right as f32) as usize;
            (x0, x1.max(x0))
        };
        let (solid_top, solid_bottom) =
            ((device.y - 0.01).max(open[1] - 0.5), (device.y + device.height + 0.01).min(open[3] + 0.5));
        let corner = round * unit;
        // Буква без поворота и масштаба (почти весь текст окна): точка середины -
        // прямо из атласа целыми числами; края, обрезка и поворот - как раньше.
        let glyph = if kind == KIND_TEXTURE && it.gradient[0] == 0.0 && it.matrix == [1.0, 0.0, 0.0, 1.0] {
            inner.and_then(|open| Glyph::of(it, pixels, open))
        } else {
            None
        };

        let hollow = if kind == KIND_BORDER && to.is_axis_aligned() { hollow(it, &to) } else { None };

        for y in first..last {
            let row = (y - top) * self.width;
            let row = &mut rows[row..row + self.width];
            let py = y as f32 + 0.5;
            let empty = hollow.as_ref().map_or((0, 0), |h| h.row(py));
            let mut x = left;
            while x < right {
                if x >= empty.0 && x < empty.1 {
                    x = empty.1;
                    continue;
                }
                if plain
                    && x == solid.0
                    && y as f32 >= solid_top + corner
                    && y as f32 + 1.0 <= solid_bottom - corner
                    && solid.1 > x
                {
                    fill(&mut row[x..solid.1], &it.color);
                    x = solid.1;
                    continue;
                }
                if let Some(g) = &glyph
                    && y >= g.y0
                    && y < g.y1
                    && x >= g.x0
                    && x < g.x1
                {
                    let end = g.x1.min(right);
                    g.draw(pixels, y, x, end, &mut row[x..end]);
                    x = end;
                    continue;
                }
                let px = x as f32 + 0.5;
                if let Some((color, alpha)) = self.shade(it, pixels, &back, px, py, free(px, py)) {
                    blend(&mut row[x], &color, alpha);
                }
                x += 1;
            }
        }
    }

    fn shade(
        &self,
        it: &Instance,
        pixels: &Pixels,
        back: &Transform,
        px: f32,
        py: f32,
        clip_free: bool,
    ) -> Option<(Vec4, f32)> {
        let x = back.a * px + back.c * py + back.e;
        let y = back.b * px + back.d * py + back.f;
        let (kind, unit) = (it.place[2], it.place[3]);
        let mut alpha = if kind == KIND_SHADOW {
            shadow(x, y, &it.rect, it.radii[0], it.extra[0])
        } else {
            coverage(x, y, &it.rect, &it.radii, unit)
        };
        if kind == KIND_BORDER {
            let [l, t, r, b] = it.extra;
            let inner = [it.rect[0] + l, it.rect[1] + t, it.rect[2] - l - r, it.rect[3] - t - b];
            if inner[2] > 0.0 && inner[3] > 0.0 {
                let sides = [l.max(t), r.max(t), r.max(b), l.max(b)];
                let radii = std::array::from_fn(|i| (it.radii[i] - sides[i]).max(0.0));
                alpha = (alpha - coverage(x, y, &inner, &radii, unit)).max(0.0);
            }
        }
        if alpha <= 0.0 {
            return None;
        }
        let mut color = it.color;
        if it.gradient[0] > 0.0 {
            let s = &it.source;
            let t = if it.gradient[0] == 1.0 {
                let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
                ((x - s[0]) * dx + (y - s[1]) * dy) / (dx * dx + dy * dy).max(1e-6)
            } else {
                (((x - s[0]) / s[2]).powi(2) + ((y - s[1]) / s[3]).powi(2)).sqrt()
            };
            let at = it.gradient[1] as usize * RAMP + (t.clamp(0.0, 1.0) * 255.0).round() as usize;
            color = self.ramps[at].map(|c| c as f32 / 255.0 * it.gradient[2]);
        }
        if kind == KIND_TEXTURE {
            let u = it.source[0] + ((x - it.rect[0]) / it.rect[2]).clamp(0.0, 1.0) * it.source[2];
            let v = it.source[1] + ((y - it.rect[1]) / it.rect[3]).clamp(0.0, 1.0) * it.source[3];
            let texel = pixels.sample(u, v);
            for (c, t) in color.iter_mut().zip(texel) {
                *c *= t;
            }
        }
        if it.clip_place[2] > 0.0 && !clip_free {
            let m = &it.clip_matrix;
            let x = m[0] * px + m[2] * py + it.clip_place[0];
            let y = m[1] * px + m[3] * py + it.clip_place[1];
            alpha *= coverage(x, y, &it.clip_rect, &it.clip_radii, it.clip_place[3]);
        }
        Some((color, alpha))
    }
}

/// Пустая середина рамки: там её точек нет, и считать их не нужно. У таблицы и карточки
/// это почти всё окно.
struct Hollow {
    /// Внутренний край рамки: слева, сверху, справа, снизу.
    inner: [f32; 4],
    /// Наибольшее скругление его углов.
    corner: f32,
}

fn hollow(it: &Instance, to: &Transform) -> Option<Hollow> {
    let [l, t, r, b] = it.extra;
    let inner = Rect::new(it.rect[0] + l, it.rect[1] + t, it.rect[2] - l - r, it.rect[3] - t - b);
    if inner.width <= 0.0 || inner.height <= 0.0 {
        return None;
    }
    let place = to.bounds(inner);
    let corner = it.radii.iter().copied().fold(0.0, f32::max) * to.a.max(to.d);
    Some(Hollow { inner: [place.x, place.y, place.x + place.width, place.y + place.height], corner })
}

impl Hollow {
    /// Пустые точки строки с серединой `y`.
    fn row(&self, y: f32) -> (usize, usize) {
        let [x0, y0, x1, y1] = self.inner;
        if y < y0 + 0.5 || y > y1 - 0.5 {
            return (0, 0);
        }
        // Рядом с углом - только между скруглениями.
        let near = y < y0 + self.corner || y > y1 - self.corner;
        let gap = if near { self.corner.max(0.5) } else { 0.5 };
        // Середины точек от `x0 + gap` до `x1 - gap`.
        let from = (x0 + gap - 0.5).ceil().max(0.0) as usize;
        let to = ((x1 - gap - 0.5).floor() + 1.0).max(0.0) as usize;
        (from, to.max(from))
    }
}

/// Середина буквы, которая ложится на точки экрана один к одному.
struct Glyph {
    /// Точки экрана середины (без краёв и обрезки): `x0..x1`, `y0..y1`.
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
    /// Сдвиг атласа: точка `(x, y)` - точка атласа `(x + dx, y + dy)`.
    dx: i64,
    dy: i64,
    /// Цвет, умноженный на прозрачность, 0..=255.
    color: [u32; 4],
}

impl Glyph {
    fn of(it: &Instance, pixels: &Pixels, open: [f32; 4]) -> Option<Glyph> {
        let (pw, ph) = (pixels.width as f32, pixels.height as f32);
        let r = &it.rect;
        let (rx, ry) = (it.place[0] + r[0], it.place[1] + r[1]);
        let (sw, sh) = (it.source[2] * pw, it.source[3] * ph);
        if (sw - r[2]).abs() > 1e-3 || (sh - r[3]).abs() > 1e-3 {
            return None;
        }
        let (ox, oy) = (it.source[0] * pw - rx, it.source[1] * ph - ry);
        if (ox - ox.round()).abs() > 1e-3 || (oy - oy.round()).abs() > 1e-3 {
            return None;
        }
        let x0 = rx.ceil().max((open[0] - 0.5).ceil()).max(0.0);
        let x1 = (rx + r[2]).floor().min((open[2] - 0.5).floor() + 1.0);
        let y0 = ry.ceil().max((open[1] - 0.5).ceil()).max(0.0);
        let y1 = (ry + r[3]).floor().min((open[3] - 0.5).floor() + 1.0);
        if !(x1 > x0 && y1 > y0) {
            return None;
        }
        Some(Glyph {
            x0: x0 as usize,
            x1: x1 as usize,
            y0: y0 as usize,
            y1: y1 as usize,
            dx: ox.round() as i64,
            dy: oy.round() as i64,
            color: it.color.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u32),
        })
    }

    /// Точки `from..to` строки `y` (`out` - они же).
    fn draw(&self, pixels: &Pixels, y: usize, from: usize, to: usize, out: &mut [[u8; 4]]) {
        let ty = (y as i64 + self.dy).clamp(0, pixels.height as i64 - 1) as usize;
        let line = ty * pixels.width;
        for (x, target) in (from..to).zip(out.iter_mut()) {
            let tx = (x as i64 + self.dx).clamp(0, pixels.width as i64 - 1) as usize;
            let i = (line + tx) * 4;
            let texel = &pixels.data[i..i + 4];
            let a = (self.color[3] * u32::from(texel[3]) + 127) / 255;
            if a == 0 {
                continue;
            }
            let keep = 255 - a;
            for c in 0..3 {
                let src = (self.color[c] * u32::from(texel[c]) + 127) / 255;
                target[c] = (src + (u32::from(target[c]) * keep + 127) / 255).min(255) as u8;
            }
            target[3] = (a + (u32::from(target[3]) * keep + 127) / 255).min(255) as u8;
        }
    }
}

/// Точки экрана, где обрезка фигуры не срезает ничего: (x0, y0, x1, y1) для
/// середин точек. Без обрезки - вся плоскость; повёрнутая обрезка - `None`.
fn clip_inner(it: &Instance) -> Option<[f32; 4]> {
    if it.clip_place[2] == 0.0 {
        return Some([f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY]);
    }
    let m = &it.clip_matrix;
    if m[1] != 0.0 || m[2] != 0.0 || m[0] <= 0.0 || m[3] <= 0.0 {
        return None;
    }
    let r = &it.clip_rect;
    let margin = it.clip_radii.iter().copied().fold(0.0, f32::max).max(1.0 / it.clip_place[3].max(1e-6));
    let x0 = (r[0] + margin - it.clip_place[0]) / m[0];
    let x1 = (r[0] + r[2] - margin - it.clip_place[0]) / m[0];
    let y0 = (r[1] + margin - it.clip_place[1]) / m[3];
    let y1 = (r[1] + r[3] - margin - it.clip_place[1]) / m[3];
    (x0 < x1 && y0 < y1).then_some([x0, y0, x1, y1])
}

/// Общая часть картинки с углом `at` и места на экране: слева, сверху, справа, снизу.
pub(crate) fn overlap(at: (isize, isize), size: (usize, usize), seen: [usize; 4]) -> [usize; 4] {
    let far = |at: isize, size: usize| (at + size as isize).max(0) as usize;
    [
        seen[0].max(at.0.max(0) as usize),
        seen[1].max(at.1.max(0) as usize),
        seen[2].min(far(at.0, size.0)),
        seen[3].min(far(at.1, size.1)),
    ]
}

/// Угол картинки на экране (бывает и за его краем), если она ложится на него точка в точку, целиком и без
/// скруглений и прозрачности.
pub(crate) fn exact_copy(it: &Instance, width: usize, height: usize) -> Option<(isize, isize)> {
    let [a, b, c, d] = it.matrix;
    if it.place[2] != KIND_TEXTURE
        || it.gradient[0] != 0.0
        || it.color != [1.0; 4]
        || it.source != [0.0, 0.0, 1.0, 1.0]
        || it.radii != [0.0; 4]
        || b != 0.0
        || c != 0.0
    {
        return None;
    }
    let (x, y) = (it.place[0] + it.rect[0] * a, it.place[1] + it.rect[1] * d);
    let near = |v: f32, whole: f32| (v - whole).abs() < 0.02;
    let whole = near(x, x.round())
        && near(y, y.round())
        && near(it.rect[2] * a, width as f32)
        && near(it.rect[3] * d, height as f32);
    if !whole {
        return None;
    }
    let open = clip_inner(it)?;
    let (x, y) = (x.round(), y.round());
    // Видимая часть не задевает скруглённых углов обрезки.
    let seen = it.bounds();
    let free = seen[0].max(x) + 0.5 >= open[0]
        && seen[1].max(y) + 0.5 >= open[1]
        && seen[2].min(x + width as f32) - 0.5 <= open[2]
        && seen[3].min(y + height as f32) - 0.5 <= open[3];
    free.then_some((x as isize, y as isize))
}

fn fill(row: &mut [[u8; 4]], color: &Vec4) {
    if color[3] >= 1.0 {
        row.fill(color.map(|c| (c * 255.0 + 0.5) as u8));
    } else {
        // Целыми числами: так цикл идёт по несколько точек сразу.
        let source = color.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u16);
        let keep = 255 - source[3];
        for target in row {
            for (t, s) in target.iter_mut().zip(source) {
                let v = u16::from(*t) * keep + 128;
                *t = (s + ((v + (v >> 8)) >> 8)).min(255) as u8;
            }
        }
    }
}

/// Рисует кадр в `out` целиком или только в `area`; остальное там должно быть от прошлого.
#[cfg(any(test, not(target_os = "freeos")))]
pub(crate) fn render(encoder: &Encoder, clear: [f32; 4], out: &mut Bitmap, area: Option<Area>) {
    render_with(encoder, &places(encoder), clear, out, area);
}

/// Место каждой фигуры на экране: одно на все части кадра.
pub(crate) fn places(encoder: &Encoder) -> Vec<[f32; 4]> {
    encoder.instances.iter().map(Instance::bounds).collect()
}

/// Как [`render`], места фигур уже посчитаны.
pub(crate) fn render_with(encoder: &Encoder, bounds: &[[f32; 4]], clear: [f32; 4], out: &mut Bitmap, area: Option<Area>) {
    let (width, height) = (out.width as usize, out.height as usize);
    out.data.resize(width * height * 4, 0);
    if width == 0 || height == 0 {
        return;
    }
    let pixels = out.data.as_chunks_mut::<4>().0;
    let area = area.unwrap_or(Area { left: 0, top: 0, right: width, bottom: height });
    let clear = clear.map(|c| (c * 255.0).round() as u8);
    for row in pixels.chunks_mut(width).take(area.bottom).skip(area.top) {
        row[area.left..area.right].fill(clear);
    }
    let atlas = &encoder.atlas;
    let groups = encoder
        .batches
        .iter()
        .map(|b| {
            let pixels = match &b.texture {
                Texture::Atlas => Pixels {
                    data: &atlas.data,
                    width: atlas.size as usize,
                    height: atlas.size as usize,
                    opaque: false,
                },
                Texture::Image(image, n) => {
                    let level = image.level(*n);
                    Pixels {
                        data: &level.data,
                        width: level.width as usize,
                        height: level.height as usize,
                        opaque: image.opaque,
                    }
                }
            };
            (b.range.start as usize..b.range.end as usize, pixels)
        })
        .collect();
    let frame =
        Frame { instances: &encoder.instances, bounds, groups, ramps: &encoder.ramps, width, area };

    // Большой кадр делится на полосы между ядрами.
    let pixels = &mut pixels[area.top * width..area.bottom * width];
    let threads = if (area.right - area.left) * (area.bottom - area.top) < 200_000 {
        1
    } else {
        std::thread::available_parallelism().map_or(1, |n| n.get().min(16))
    };
    if threads == 1 {
        frame.band(area.top, pixels);
        return;
    }
    let rows = (area.bottom - area.top).div_ceil(threads * 2).max(1);
    let bands = std::sync::Mutex::new(pixels.chunks_mut(rows * width).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let next = bands.lock().expect("полосы кадра").next();
                    let Some((n, band)) = next else { break };
                    frame.band(area.top + n * rows, band);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Rect, Scene, TextEngine};

    /// Перерисованная часть должна дать ровно тот же кадр, что и полная отрисовка.
    #[test]
    fn partial_redraw_equals_full_one() {
        let mut engine = TextEngine::new();
        let mut scene = |x: f32| {
            let mut s = Scene::new();
            s.rect(Rect::new(0.0, 0.0, 300.0, 200.0), [12.0; 4], Color::rgba(200, 220, 255, 200));
            s.shadow(Rect::new(x, 40.0, 60.0, 60.0), 8.0, 16.0, Color::rgba(0, 0, 0, 120));
            s.rect(Rect::new(x, 40.0, 60.0, 60.0), [8.0; 4], Color::rgb(200, 30, 90));
            s.rect(Rect::new(10.0, 150.0, 280.0, 30.0), [4.0; 4], Color::rgba(0, 90, 0, 90));
            let mut e = Encoder::new();
            e.encode(&s, 1.0, &mut engine);
            e
        };
        let (first, second) = (scene(30.0), scene(90.0));
        let white = [1.0; 4];
        let mut partial = Bitmap { width: 300, height: 200, data: Vec::new() };
        let mut full = partial.clone();
        render(&first, white, &mut partial, None);
        let area = damage(&first.instances, &second.instances, 300, 200).unwrap();
        assert!(area.right - area.left < 200 && area.bottom < 150, "{area:?}");
        render(&second, white, &mut partial, Some(area));
        render(&second, white, &mut full, None);
        assert!(partial == full);
        assert_eq!(damage(&first.instances, &first.instances, 300, 200), None);
    }

    /// Другая картинка на том же месте (строка списка показала другой пункт).
    #[test]
    fn another_image_in_the_same_place_is_damage() {
        let mut engine = TextEngine::new();
        let picture = |value: u8| std::rc::Rc::new(crate::Image::from_rgba(2, 2, vec![value; 16]));
        let mut scene = |image: &std::rc::Rc<crate::Image>| {
            let mut s = Scene::new();
            s.image(image.clone(), Rect::new(10.0, 10.0, 32.0, 32.0), [0.0; 4]);
            let mut e = Encoder::new();
            e.encode(&s, 1.0, &mut engine);
            e
        };
        let (a, b) = (picture(10), picture(200));
        let (first, second, again) = (scene(&a), scene(&b), scene(&a));
        assert_eq!(damage_areas(&first.instances, &second.instances, 100, 100).len(), 1);
        assert!(damage_areas(&first.instances, &again.instances, 100, 100).is_empty());
    }

    /// Фигура вставлена в начало: остальные сдвинулись, но перерисовывается только она.
    #[test]
    fn a_shifted_list_damages_only_what_is_new() {
        let mut engine = TextEngine::new();
        let mut scene = |extra: bool| {
            let mut s = Scene::new();
            s.rect(Rect::new(0.0, 0.0, 400.0, 300.0), [0.0; 4], Color::rgb(240, 240, 240));
            if extra {
                s.rect(Rect::new(10.0, 10.0, 20.0, 20.0), [0.0; 4], Color::rgb(200, 0, 0));
            }
            for i in 0..10 {
                s.rect(Rect::new(50.0, 40.0 + i as f32 * 25.0, 300.0, 20.0), [3.0; 4], Color::rgb(0, 90, i * 20));
            }
            let mut e = Encoder::new();
            e.encode(&s, 1.0, &mut engine);
            e
        };
        let (first, second) = (scene(false), scene(true));
        let areas = damage_areas(&first.instances, &second.instances, 400, 300);
        assert_eq!(areas.len(), 1, "{areas:?}");
        assert!(areas[0].size() < 1_000, "{areas:?}");
        let white = [1.0; 4];
        let mut partial = Bitmap { width: 400, height: 300, data: Vec::new() };
        let mut full = partial.clone();
        render(&first, white, &mut partial, None);
        render(&second, white, &mut partial, Some(areas[0]));
        render(&second, white, &mut full, None);
        assert!(partial == full);
    }

    /// Две далёкие правки - два прямоугольника, и кадр по ним тот же, что полный.
    #[test]
    fn distant_changes_are_separate_areas() {
        let mut engine = TextEngine::new();
        let mut scene = |a: u8| {
            let mut s = Scene::new();
            s.rect(Rect::new(0.0, 0.0, 400.0, 300.0), [0.0; 4], Color::rgb(240, 240, 240));
            s.rect(Rect::new(10.0, 10.0, 20.0, 20.0), [2.0; 4], Color::rgb(a, 0, 0));
            s.rect(Rect::new(100.0, 100.0, 50.0, 50.0), [0.0; 4], Color::rgb(0, 90, 0));
            s.rect(Rect::new(360.0, 260.0, 30.0, 30.0), [0.0; 4], Color::rgb(0, 0, a));
            let mut e = Encoder::new();
            e.encode(&s, 1.0, &mut engine);
            e
        };
        let (first, second) = (scene(10), scene(200));
        let areas = damage_areas(&first.instances, &second.instances, 400, 300);
        assert_eq!(areas.len(), 2, "{areas:?}");
        assert!(areas.iter().all(|a| a.size() < 2_000), "{areas:?}");
        let white = [1.0; 4];
        let mut partial = Bitmap { width: 400, height: 300, data: Vec::new() };
        let mut full = partial.clone();
        render(&first, white, &mut partial, None);
        for area in areas {
            render(&second, white, &mut partial, Some(area));
        }
        render(&second, white, &mut full, None);
        assert!(partial == full);
    }
}
