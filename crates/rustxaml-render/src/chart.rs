//! Живой график: готовая картинка сдвигается влево, дорисовываются только новые столбцы.
//!
//! Столбец картинки - отрезок времени с постоянным номером, поэтому сдвиг ничего не
//! пересчитывает: ни контура, ни растеризации всего графика, как у `Path`.

use std::rc::Rc;

use crate::{Color, Image};

/// Чем рисовать график. Фон непрозрачный: кадр копирует картинку построчно.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartStyle {
    pub back: Color,
    /// Заливка под линией.
    pub fill: Color,
    pub line: Color,
    /// Толщина линии в точках экрана.
    pub thickness: f32,
    pub grid: Color,
    /// На сколько частей делят высоту горизонтальные линии сетки.
    pub rows: u32,
    /// Через сколько значений стоят вертикальные линии; 0 - их нет.
    pub every: u32,
}

impl Default for ChartStyle {
    fn default() -> Self {
        let none = Color::rgba(0, 0, 0, 0);
        Self { back: Color::WHITE, fill: none, line: none, thickness: 1.5, grid: none, rows: 0, every: 0 }
    }
}

pub struct Chart {
    size: (u32, u32),
    style: ChartStyle,
    /// Последние значения и номер самого последнего с начала наблюдения.
    values: Vec<f32>,
    last: u64,
    top: f32,
    /// Сколько значений помещается по ширине.
    points: u32,
    /// Номер самого правого столбца картинки.
    column: i64,
    shown: Rc<Image>,
    /// Прошлая картинка: её память идёт под следующую.
    spare: Rc<Image>,
    stale: bool,
}

fn over(under: [f32; 3], color: Color, coverage: f32) -> [f32; 3] {
    let a = f32::from(color.a) / 255.0 * coverage;
    let c = [color.r, color.g, color.b].map(f32::from);
    std::array::from_fn(|i| under[i] + (c[i] - under[i]) * a)
}

impl Chart {
    pub fn new(size: (u32, u32), style: ChartStyle, points: u32) -> Self {
        let size = (size.0.max(1), size.1.max(1));
        Self {
            size,
            style,
            values: Vec::new(),
            last: 0,
            top: 1.0,
            points: points.max(2),
            column: 0,
            shown: Rc::new(Image::opaque(size.0, size.1)),
            spare: Rc::new(Image::opaque(size.0, size.1)),
            stale: true,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn look(&self) -> (ChartStyle, u32) {
        (self.style, self.points)
    }

    pub fn image(&self) -> &Rc<Image> {
        &self.shown
    }

    /// Новые значения; `last` - номер последнего из них, `top` - значение у верхнего края.
    pub fn feed(&mut self, values: Vec<f32>, last: u64, top: f32) {
        let top = if top > 0.0 { top } else { 1.0 };
        self.stale |= top != self.top || last < self.last;
        (self.values, self.last, self.top) = (values, last, top);
    }

    /// Значений в одном столбце.
    fn per_column(&self) -> f64 {
        f64::from(self.points - 1) / f64::from(self.size.0)
    }

    /// Через сколько значений картинка сдвинется на точку.
    pub fn step(&self) -> f64 {
        self.per_column()
    }

    /// Сдвигает график так, чтобы у правого края было время `now` (в номерах значений).
    /// `true` - картинка сменилась.
    pub fn advance(&mut self, now: f64) -> bool {
        let target = (now / self.per_column()).floor() as i64 - 1;
        let by = target - self.column;
        if !self.stale && by <= 0 {
            return false;
        }
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        let fresh = if self.stale || by >= width as i64 { width } else { by as usize };
        if Rc::get_mut(&mut self.spare).is_none() {
            // Прошлую картинку ещё держит кадр.
            self.spare = Rc::new(Image::opaque(self.size.0, self.size.1));
        }
        let to = Rc::get_mut(&mut self.spare).expect("картинка только наша").renew();
        let keep = (width - fresh) * 4;
        if keep > 0 {
            let from = self.shown.points();
            for (to, from) in to.chunks_exact_mut(width * 4).zip(from.chunks_exact(width * 4)) {
                to[..keep].copy_from_slice(&from[fresh * 4..]);
            }
        }
        std::mem::swap(&mut self.shown, &mut self.spare);
        self.column = target;
        self.stale = false;
        let mut column = vec![[0u8; 4]; height];
        for x in width - fresh..width {
            self.paint_column(target - (width - 1 - x) as i64, &mut column);
            let to = Rc::get_mut(&mut self.shown).expect("картинка только наша").renew();
            for (y, p) in column.iter().enumerate() {
                let at = (y * width + x) * 4;
                to[at..at + 4].copy_from_slice(p);
            }
        }
        true
    }

    /// Значение в момент `t`; `None` - раньше первого известного.
    fn value(&self, t: f64) -> Option<f32> {
        let first = self.last as f64 - (self.values.len() as f64 - 1.0);
        let at = t - first;
        if self.values.is_empty() || at < 0.0 {
            return None;
        }
        let i = (at as usize).min(self.values.len() - 1);
        let (a, b) = (self.values[i], self.values[(i + 1).min(self.values.len() - 1)]);
        Some(a + (b - a) * (at - i as f64).min(1.0) as f32)
    }

    fn paint_column(&self, column: i64, out: &mut [[u8; 4]]) {
        const PARTS: usize = 4;
        let height = out.len() as f32;
        let per = self.per_column();
        let (start, end) = (column as f64 * per, (column + 1) as f64 * per);
        let y = |t: f64| self.value(t).map(|v| (1.0 - (v / self.top).clamp(0.0, 1.0)) * (height - 1.0) + 0.5);
        let half = (self.style.thickness / 2.0).max(0.25);
        // Высота линии в нескольких местах столбца и её полутолщина с учётом наклона.
        let line: [Option<(f32, f32)>; PARTS] = std::array::from_fn(|i| {
            let at = |k: f64| start + (end - start) * (i as f64 + k) / PARTS as f64;
            let (a, m, b) = (y(at(0.0))?, y(at(0.5))?, y(at(1.0))?);
            let slope = (b - a) * PARTS as f32;
            Some((m, half * (1.0 + slope * slope).sqrt()))
        });
        let every = f64::from(self.style.every);
        let upright = every > 0.0 && (start / every).floor() != (end / every).floor();
        let rows = self.style.rows.max(1);
        let back = [self.style.back.r, self.style.back.g, self.style.back.b].map(f32::from);
        let grid = over(back, self.style.grid, 1.0);
        let level = |y: usize| (1..rows).any(|k| (height * k as f32 / rows as f32) as usize == y);
        for (y, p) in out.iter_mut().enumerate() {
            let top = y as f32;
            let base = if upright || level(y) { grid } else { back };
            let (mut under, mut on) = (0.0, 0.0);
            for (m, half) in line.iter().flatten() {
                under += (top + 1.0 - m).clamp(0.0, 1.0);
                on += ((top + 1.0).min(m + half) - top.max(m - half)).clamp(0.0, 1.0);
            }
            let color = if under == 0.0 && on == 0.0 {
                base
            } else {
                let c = over(base, self.style.fill, under / PARTS as f32);
                over(c, self.style.line, on / PARTS as f32)
            };
            let c = color.map(|v| (v + 0.5) as u8);
            *p = [c[0], c[1], c[2], 255];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> ChartStyle {
        ChartStyle {
            fill: Color::rgba(0, 0, 255, 90),
            line: Color::rgb(0, 0, 200),
            grid: Color::rgba(0, 0, 0, 30),
            rows: 4,
            every: 10,
            ..Default::default()
        }
    }

    /// Сдвинутый и дорисованный график - тот же, что нарисованный целиком.
    #[test]
    fn a_shifted_chart_equals_a_drawn_one() {
        let value = |n: u64| ((n * 37) % 101) as f32;
        let mut moving = Chart::new((200, 60), style(), 40);
        for step in 1..=300u64 {
            let last = 1 + step / 3;
            let values: Vec<f32> = (last.saturating_sub(60)..=last).map(value).collect();
            moving.feed(values.clone(), last, 100.0);
            let now = last as f64 - 1.0 + (step % 3) as f64 / 3.0;
            moving.advance(now);
            let mut whole = Chart::new((200, 60), style(), 40);
            whole.feed(values, last, 100.0);
            whole.advance(now);
            assert!(moving.image().points() == whole.image().points(), "шаг {step}");
        }
    }

    #[test]
    fn nothing_new_changes_nothing() {
        let mut chart = Chart::new((50, 20), style(), 40);
        chart.feed(vec![1.0, 2.0], 5, 10.0);
        assert!(chart.advance(4.0));
        let id = chart.image().id;
        assert!(!chart.advance(4.0));
        assert_eq!(chart.image().id, id);
        chart.feed(vec![1.0, 2.0], 5, 20.0);
        assert!(chart.advance(4.0), "сменилась шкала");
    }
}
