//! Превращает сцену в список экземпляров, понятный обоим исполнителям.

use std::{collections::HashMap, ops::Range, rc::Rc};

use bytemuck::{Pod, Zeroable};
use cosmic_text::{CacheKey, SwashContent};
use tiny_skia::{FillRule, Paint, Pixmap, Stroke};

use crate::{
    Brush, Color, Image, Path, Rect, Scene, TextEngine, Transform,
    scene::{Item, Shape},
};

pub(crate) const KIND_RECT: f32 = 0.0;
pub(crate) const KIND_BORDER: f32 = 1.0;
pub(crate) const KIND_SHADOW: f32 = 2.0;
/// Точки берутся из текстуры и умножаются на цвет.
pub(crate) const KIND_TEXTURE: f32 = 3.0;

/// Ширина строки с цветами градиента.
pub(crate) const RAMP: usize = 256;
/// Градиентов в одном кадре; остальные рисуются первым цветом.
pub(crate) const RAMPS: usize = 256;

/// Одна фигура. Тот же порядок полей в `shader.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct Instance {
    /// Место фигуры в её координатах: x, y, ширина, высота.
    pub rect: [f32; 4],
    pub radii: [f32; 4],
    /// Из координат фигуры в точки экрана: a, b, c, d.
    pub matrix: [f32; 4],
    /// e, f, вид фигуры, точек экрана в единице фигуры.
    pub place: [f32; 4],
    /// Умноженный на прозрачность цвет.
    pub color: [f32; 4],
    /// Толщина рамки или размытие тени; у картинки - её номер (рисованию не
    /// нужен): иначе новая картинка на месте прежней выглядела бы той же
    /// фигурой, и место не перерисовывалось.
    pub extra: [f32; 4],
    /// Место в текстуре либо точки градиента.
    pub source: [f32; 4],
    /// Вид градиента (0 нет, 1 линейный, 2 круговой), строка цветов, прозрачность.
    pub gradient: [f32; 4],
    /// Видимая часть в точках экрана: слева, сверху, справа, снизу.
    pub scissor: [f32; 4],
    /// Скруглённая обрезка: место, углы, обратное преобразование.
    pub clip_rect: [f32; 4],
    pub clip_radii: [f32; 4],
    pub clip_matrix: [f32; 4],
    /// e, f, включена ли, точек экрана в единице обрезки.
    pub clip_place: [f32; 4],
}

impl Instance {
    /// Точки экрана, которые фигура может закрасить: слева, сверху, справа, снизу.
    pub fn bounds(&self) -> [f32; 4] {
        let to = Transform {
            a: self.matrix[0],
            b: self.matrix[1],
            c: self.matrix[2],
            d: self.matrix[3],
            e: self.place[0],
            f: self.place[1],
        };
        let blur = if self.place[2] == KIND_SHADOW { self.extra[0] * 3.0 } else { 0.0 };
        let pad = 1.0 / self.place[3] + blur;
        let r = &self.rect;
        let b = to.bounds(Rect::new(r[0] - pad, r[1] - pad, r[2] + pad * 2.0, r[3] + pad * 2.0));
        [
            b.x.max(self.scissor[0]),
            b.y.max(self.scissor[1]),
            (b.x + b.width).min(self.scissor[2]),
            (b.y + b.height).min(self.scissor[3]),
        ]
    }
}

/// Номер картинки в фигуре: другая картинка на том же месте - другая фигура.
pub(crate) fn image_mark(image: &Image, level: usize) -> [f32; 4] {
    [(image.id & 0xFFFF) as f32, ((image.id >> 16) & 0xFF_FFFF) as f32, level as f32, 0.0]
}

/// Откуда берут точки фигуры подряд идущей группы.
#[derive(Clone, Debug)]
pub(crate) enum Texture {
    Atlas,
    Image(Rc<Image>, usize),
}

pub(crate) struct Batch {
    pub texture: Texture,
    pub range: Range<u32>,
}

#[derive(Clone, Copy)]
struct Tile {
    /// Место в атласе.
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    /// Сдвиг от точки привязки.
    left: i32,
    top: i32,
    color: bool,
}

#[derive(PartialEq, Eq, Hash)]
enum TileKey {
    Glyph(CacheKey),
    Path { hash: u64, stroke: u32, matrix: [u32; 4], shift: (u8, u8) },
}

/// Общая текстура с буквами и контурами.
pub(crate) struct Atlas {
    pub size: u32,
    pub data: Vec<u8>,
    /// Изменённые строки, которые видеокарта ещё не получила.
    pub dirty: Option<Range<u32>>,
    /// Растёт, когда меняется размер.
    pub version: u32,
    tiles: HashMap<TileKey, Option<Tile>>,
    shelf: (u32, u32, u32),
}

const FIRST_ATLAS: u32 = 1024;
const MAX_ATLAS: u32 = 8192;

struct Full;

impl Atlas {
    fn new() -> Self {
        let size = FIRST_ATLAS;
        Self {
            size,
            data: vec![0; (size * size * 4) as usize],
            dirty: None,
            version: 0,
            tiles: HashMap::new(),
            shelf: (0, 0, 0),
        }
    }

    fn reset(&mut self, size: u32) {
        self.size = size;
        self.data = vec![0; (size * size * 4) as usize];
        self.tiles.clear();
        self.shelf = (0, 0, 0);
        self.dirty = Some(0..size);
        self.version += 1;
    }

    /// Кладёт точки в атлас, оставляя вокруг пустую рамку: иначе при сглаживании видны соседи.
    fn insert(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<(u32, u32), Full> {
        let (w, h) = (width + 2, height + 2);
        if self.shelf.0 + w > self.size {
            self.shelf = (0, self.shelf.1 + self.shelf.2, 0);
        }
        if w > self.size || self.shelf.1 + h > self.size {
            return Err(Full);
        }
        let (x, y) = (self.shelf.0 + 1, self.shelf.1 + 1);
        self.shelf.0 += w;
        self.shelf.2 = self.shelf.2.max(h);
        for row in 0..height {
            let to = (((y + row) * self.size + x) * 4) as usize;
            let from = (row * width * 4) as usize;
            let len = (width * 4) as usize;
            self.data[to..to + len].copy_from_slice(&rgba[from..from + len]);
        }
        let range = y..y + height;
        self.dirty = Some(match self.dirty.take() {
            Some(d) => d.start.min(range.start)..d.end.max(range.end),
            None => range,
        });
        Ok((x, y))
    }
}

pub(crate) struct Encoder {
    pub instances: Vec<Instance>,
    pub batches: Vec<Batch>,
    /// Строки по [`RAMP`] цветов.
    pub ramps: Vec<[u8; 4]>,
    pub atlas: Atlas,
}

fn premultiplied(color: Color, opacity: f32) -> [f32; 4] {
    let a = color.a as f32 / 255.0 * opacity;
    [color.r as f32 / 255.0 * a, color.g as f32 / 255.0 * a, color.b as f32 / 255.0 * a, a]
}

fn ramp(stops: &[(f32, Color)]) -> [[u8; 4]; RAMP] {
    let mut sorted: Vec<(f32, Color)> = stops.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    std::array::from_fn(|i| {
        let t = i as f32 / (RAMP - 1) as f32;
        let next = sorted.iter().position(|s| s.0 >= t);
        let color = match next {
            None => sorted.last().map_or(Color::rgba(0, 0, 0, 0), |s| s.1),
            Some(0) => sorted[0].1,
            Some(n) => {
                let ((t0, c0), (t1, c1)) = (sorted[n - 1], sorted[n]);
                let k = if t1 > t0 { (t - t0) / (t1 - t0) } else { 1.0 };
                let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
                Color::rgba(mix(c0.r, c1.r), mix(c0.g, c1.g), mix(c0.b, c1.b), mix(c0.a, c1.a))
            }
        };
        premultiplied(color, 1.0).map(|v| (v * 255.0).round() as u8)
    })
}

impl Encoder {
    pub fn new() -> Self {
        Self { instances: Vec::new(), batches: Vec::new(), ramps: Vec::new(), atlas: Atlas::new() }
    }

    pub fn encode(&mut self, scene: &Scene, scale: f32, engine: &mut TextEngine) {
        loop {
            self.instances.clear();
            self.batches.clear();
            self.ramps.clear();
            if scene.items.iter().all(|item| self.item(item, scale, engine).is_ok()) {
                return;
            }
            // Атлас заполнен: собираем заново только нужное этому кадру, при необходимости больше.
            let size = (self.atlas.size * 2).min(MAX_ATLAS);
            if self.atlas.size == MAX_ATLAS && self.atlas.tiles.is_empty() {
                return;
            }
            let full = self.atlas.size == MAX_ATLAS;
            self.atlas.reset(size);
            if full {
                // Больше некуда: рисуем то, что поместится.
                self.instances.clear();
                self.batches.clear();
                self.ramps.clear();
                for item in &scene.items {
                    let _ = self.item(item, scale, engine);
                }
                return;
            }
        }
    }

    fn push(&mut self, texture: Texture, instance: Instance) {
        let at = self.instances.len() as u32;
        self.instances.push(instance);
        if let Some(last) = self.batches.last_mut() {
            let same = match (&last.texture, &texture) {
                (Texture::Atlas, Texture::Atlas) => true,
                (Texture::Image(a, m), Texture::Image(b, n)) => a.id == b.id && m == n,
                // Фигурам без текстуры всё равно, какая подключена.
                _ => instance.place[2] != KIND_TEXTURE,
            };
            if same {
                last.range.end = at + 1;
                return;
            }
        }
        self.batches.push(Batch { texture, range: at..at + 1 });
    }

    /// Цвет или градиент фигуры.
    fn paint(&mut self, instance: &mut Instance, brush: &Brush, opacity: f32) {
        let (kind, source, stops) = match brush {
            Brush::Solid(color) => {
                instance.color = premultiplied(*color, opacity);
                return;
            }
            Brush::Linear { start, end, stops } => (1.0, [start.x, start.y, end.x, end.y], stops),
            Brush::Radial { center, radius, stops } => {
                (2.0, [center.x, center.y, radius.0.max(1e-3), radius.1.max(1e-3)], stops)
            }
        };
        let row = self.ramps.len() / RAMP;
        if row >= RAMPS || stops.is_empty() {
            instance.color =
                premultiplied(stops.first().map_or(Color::rgba(0, 0, 0, 0), |s| s.1), opacity);
            return;
        }
        self.ramps.extend(ramp(stops));
        instance.color = [1.0; 4];
        instance.source = source;
        instance.gradient = [kind, row as f32, opacity, 0.0];
    }

    fn item(&mut self, item: &Item, scale: f32, engine: &mut TextEngine) -> Result<(), Full> {
        let transform = item.transform.then(&Transform::scale(scale, scale));
        let unit = transform.determinant().abs().sqrt();
        if unit < 1e-4 || !unit.is_finite() {
            return Ok(());
        }
        let s = item.scissor;
        let mut base = Instance {
            matrix: [transform.a, transform.b, transform.c, transform.d],
            place: [transform.e, transform.f, KIND_RECT, unit],
            scissor: [
                (s.x * scale).round(),
                (s.y * scale).round(),
                ((s.x + s.width) * scale).round(),
                ((s.y + s.height) * scale).round(),
            ],
            ..Instance::default()
        };
        if let Some(clip) = &item.clip {
            let to = clip.transform.then(&Transform::scale(scale, scale));
            let Some(back) = to.invert() else { return Ok(()) };
            base.clip_rect = [clip.rect.x, clip.rect.y, clip.rect.width, clip.rect.height];
            base.clip_radii = limited(clip.radii, clip.rect);
            base.clip_matrix = [back.a, back.b, back.c, back.d];
            base.clip_place = [back.e, back.f, 1.0, to.determinant().abs().sqrt()];
        }
        let array = |r: Rect| [r.x, r.y, r.width, r.height];
        match &item.shape {
            Shape::Rect { rect, radii } => {
                base.rect = array(*rect);
                base.radii = limited(*radii, *rect);
                self.paint(&mut base, &item.brush, item.opacity);
                self.push(Texture::Atlas, base);
            }
            Shape::Border { rect, radii, sides } => {
                base.rect = array(*rect);
                base.radii = limited(*radii, *rect);
                base.place[2] = KIND_BORDER;
                base.extra = *sides;
                self.paint(&mut base, &item.brush, item.opacity);
                self.push(Texture::Atlas, base);
            }
            Shape::Shadow { rect, radius, sigma } => {
                base.rect = array(*rect);
                base.radii = limited([*radius; 4], *rect);
                base.place[2] = KIND_SHADOW;
                base.extra[0] = *sigma;
                self.paint(&mut base, &item.brush, item.opacity);
                self.push(Texture::Atlas, base);
            }
            Shape::Image { image, rect, radii } => {
                let size = image.size();
                if size.0 == 0 || size.1 == 0 {
                    return Ok(());
                }
                let level = image.level_for(rect.width * unit);
                base.rect = array(*rect);
                base.radii = limited(*radii, *rect);
                base.place[2] = KIND_TEXTURE;
                base.source = [0.0, 0.0, 1.0, 1.0];
                base.color = [item.opacity; 4];
                base.extra = image_mark(image, level);
                self.push(Texture::Image(image.clone(), level), base);
            }
            Shape::Path { path, stroke } => {
                let Some((tile, x, y)) = self.path_tile(path, *stroke, &transform)? else {
                    return Ok(());
                };
                self.tile(base, tile, x, y, &Transform::IDENTITY, item, &item.brush, &transform);
            }
            Shape::Text { layout, origin, width, brushes } => {
                // Без поворота буквы строятся сразу в точках экрана — так они чётче.
                let straight = transform.is_axis_aligned() && (transform.a - transform.d).abs() < 1e-4;
                let (size, at, back) = if straight {
                    let p = transform.apply(*origin);
                    (transform.a, (p.x, p.y), Transform::IDENTITY)
                } else {
                    let back = Transform::scale(1.0 / unit, 1.0 / unit).then(&transform);
                    (unit, (origin.x * unit, origin.y * unit), back)
                };
                for line in &layout.lines {
                    let shift = layout.offset(line, *width);
                    let left = at.0 + shift * size;
                    let baseline = (at.1 + line.baseline * size).round();
                    for glyph in &line.glyphs {
                        let physical = glyph.physical((left, baseline), size);
                        let Some(tile) = self.glyph_tile(physical.cache_key, engine)? else {
                            continue;
                        };
                        let brush = brushes.get(glyph.metadata).unwrap_or(&item.brush);
                        self.tile(base, tile, physical.x, physical.y, &back, item, brush, &transform);
                    }
                }
            }
        }
        Ok(())
    }

    /// Кусок атласа на экране; `back` переводит его точки в точки экрана.
    #[allow(clippy::too_many_arguments)]
    fn tile(
        &mut self,
        mut base: Instance,
        tile: Tile,
        x: i32,
        y: i32,
        back: &Transform,
        item: &Item,
        brush: &Brush,
        shape: &Transform,
    ) {
        let (left, top) = ((x + tile.left) as f32, (y + tile.top) as f32);
        base.rect = [left, top, tile.width as f32, tile.height as f32];
        base.matrix = [back.a, back.b, back.c, back.d];
        base.place = [back.e, back.f, KIND_TEXTURE, back.determinant().abs().sqrt()];
        base.color = match brush {
            _ if tile.color => [item.opacity; 4],
            Brush::Solid(color) => premultiplied(*color, item.opacity),
            // Градиент на буквах: один цвет на знак, из его середины.
            gradient => {
                let center = back.apply(crate::Point::new(
                    left + tile.width as f32 / 2.0,
                    top + tile.height as f32 / 2.0,
                ));
                let local = shape.invert().map_or(center, |i| i.apply(center));
                premultiplied(sample(gradient, local.x, local.y), item.opacity)
            }
        };
        let size = self.atlas.size as f32;
        base.source = [
            tile.x as f32 / size,
            tile.y as f32 / size,
            tile.width as f32 / size,
            tile.height as f32 / size,
        ];
        self.push(Texture::Atlas, base);
    }

    fn glyph_tile(&mut self, key: CacheKey, engine: &mut TextEngine) -> Result<Option<Tile>, Full> {
        if let Some(tile) = self.atlas.tiles.get(&TileKey::Glyph(key)) {
            return Ok(*tile);
        }
        // Готовое начертание хранит атлас, второй кэш не нужен.
        let image = engine.cache.get_image_uncached(&mut engine.fonts, key);
        let tile = match image {
            Some(image) if image.placement.width > 0 && image.placement.height > 0 => {
                let p = image.placement;
                let rgba: Vec<u8> = match image.content {
                    SwashContent::Mask => image.data.iter().flat_map(|&a| [a; 4]).collect(),
                    SwashContent::Color | SwashContent::SubpixelMask => image
                        .data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|&[r, g, b, a]| {
                            let m = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
                            [m(r), m(g), m(b), a]
                        })
                        .collect(),
                };
                let (x, y) = self.atlas.insert(p.width, p.height, &rgba)?;
                Some(Tile {
                    x,
                    y,
                    width: p.width,
                    height: p.height,
                    left: p.left,
                    top: -p.top,
                    color: image.content != SwashContent::Mask,
                })
            }
            _ => None,
        };
        self.atlas.tiles.insert(TileKey::Glyph(key), tile);
        Ok(tile)
    }

    /// Контур, нарисованный в точках экрана, и место, куда его положить.
    fn path_tile(
        &mut self,
        path: &Path,
        stroke: Option<f32>,
        t: &Transform,
    ) -> Result<Option<(Tile, i32, i32)>, Full> {
        const PARTS: f32 = 8.0;
        let (x, y) = (t.e.floor(), t.f.floor());
        // Сдвиг внутри точки округляется, чтобы двигающийся контур не заполнял атлас.
        let shift = (((t.e - x) * PARTS) as u8, ((t.f - y) * PARTS) as u8);
        let key = TileKey::Path {
            hash: path.hash,
            stroke: stroke.unwrap_or(-1.0).to_bits(),
            matrix: [t.a, t.b, t.c, t.d].map(|v| ((v * 1024.0).round() as i32) as u32),
            shift,
        };
        let (x, y) = (x as i32, y as i32);
        if let Some(tile) = self.atlas.tiles.get(&key) {
            return Ok(tile.map(|tile| (tile, x, y)));
        }
        let to = tiny_skia::Transform::from_row(
            t.a,
            t.b,
            t.c,
            t.d,
            shift.0 as f32 / PARTS,
            shift.1 as f32 / PARTS,
        );
        let tile = match rasterize(path, stroke, to) {
            Some((pixmap, left, top)) => {
                let (width, height) = (pixmap.width(), pixmap.height());
                let (x, y) = self.atlas.insert(width, height, pixmap.data())?;
                Some(Tile { x, y, width, height, left, top, color: false })
            }
            None => None,
        };
        self.atlas.tiles.insert(key, tile);
        Ok(tile.map(|tile| (tile, x, y)))
    }
}

fn rasterize(
    path: &Path,
    stroke: Option<f32>,
    to: tiny_skia::Transform,
) -> Option<(Pixmap, i32, i32)> {
    let mut outline = path.path.clone();
    if let Some(width) = stroke {
        let stroke = Stroke {
            width,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Stroke::default()
        };
        let scale = tiny_skia::PathStroker::compute_resolution_scale(&to);
        outline = outline.stroke(&stroke, scale)?;
    }
    let outline = outline.transform(to)?;
    let b = outline.bounds();
    let (left, top) = (b.left().floor() - 1.0, b.top().floor() - 1.0);
    let (width, height) = (b.right().ceil() + 1.0 - left, b.bottom().ceil() + 1.0 - top);
    if width > 4096.0 || height > 4096.0 {
        return None;
    }
    let mut pixmap = Pixmap::new(width as u32, height as u32)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    let shift = tiny_skia::Transform::from_translate(-left, -top);
    pixmap.fill_path(&outline, &paint, FillRule::Winding, shift, None);
    Some((pixmap, left as i32, top as i32))
}

/// Радиусы, при которых соседние углы не налезают друг на друга.
fn limited(radii: [f32; 4], rect: Rect) -> [f32; 4] {
    let [tl, tr, br, bl] = radii.map(|r| r.max(0.0));
    let fit = |side: f32, sum: f32| if sum > side { side / sum } else { 1.0 };
    let k = fit(rect.width, tl + tr)
        .min(fit(rect.width, bl + br))
        .min(fit(rect.height, tl + bl))
        .min(fit(rect.height, tr + br));
    [tl * k, tr * k, br * k, bl * k]
}

fn sample(brush: &Brush, x: f32, y: f32) -> Color {
    let (t, stops) = match brush {
        Brush::Solid(color) => return *color,
        Brush::Linear { start, end, stops } => {
            let (dx, dy) = (end.x - start.x, end.y - start.y);
            let len = (dx * dx + dy * dy).max(1e-6);
            (((x - start.x) * dx + (y - start.y) * dy) / len, stops)
        }
        Brush::Radial { center, radius, stops } => {
            let (dx, dy) = ((x - center.x) / radius.0.max(1e-3), (y - center.y) / radius.1.max(1e-3));
            ((dx * dx + dy * dy).sqrt(), stops)
        }
    };
    let [r, g, b, a] = ramp(stops)[(t.clamp(0.0, 1.0) * (RAMP - 1) as f32).round() as usize];
    let back = |c: u8| if a == 0 { 0 } else { (c as u32 * 255 / a as u32).min(255) as u8 };
    Color::rgba(back(r), back(g), back(b), a)
}
