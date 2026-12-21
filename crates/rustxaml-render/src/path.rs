use std::fmt;

use tiny_skia::PathBuilder;

use crate::Rect;

/// Контур из строки в том же языке, что `Path.Data` в WPF и `d` в SVG.
#[derive(Clone, Debug)]
pub struct Path {
    pub(crate) path: tiny_skia::Path,
    /// Различает контуры в кэше.
    pub(crate) hash: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathError {
    /// Номер байта в строке.
    pub at: usize,
    pub message: &'static str,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (символ {})", self.message, self.at + 1)
    }
}

impl std::error::Error for PathError {}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip();
        self.text.get(self.at).copied()
    }

    fn starts_number(&mut self) -> bool {
        self.peek().is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    }

    fn number(&mut self) -> Result<f32, PathError> {
        self.skip();
        let start = self.at;
        let digits = |r: &mut Self| {
            while r.text.get(r.at).is_some_and(u8::is_ascii_digit) {
                r.at += 1;
            }
        };
        if matches!(self.text.get(self.at), Some(b'-' | b'+')) {
            self.at += 1;
        }
        digits(self);
        if self.text.get(self.at) == Some(&b'.') {
            self.at += 1;
            digits(self);
        }
        if matches!(self.text.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.text.get(self.at), Some(b'-' | b'+')) {
                self.at += 1;
            }
            digits(self);
        }
        std::str::from_utf8(&self.text[start..self.at])
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|v: &f32| v.is_finite())
            .ok_or(PathError { at: start, message: "ожидалось число" })
    }

    /// Флаги дуги пишут и слитно: `a1 1 0 01.5.5`.
    fn flag(&mut self) -> Result<bool, PathError> {
        let flag = self.peek();
        self.at += 1;
        match flag {
            Some(b'0') => Ok(false),
            Some(b'1') => Ok(true),
            _ => Err(PathError { at: self.at - 1, message: "ожидался флаг 0 или 1" }),
        }
    }
}

impl Path {
    pub fn parse(text: &str) -> Result<Self, PathError> {
        let mut r = Reader { text: text.as_bytes(), at: 0 };
        let mut b = PathBuilder::new();
        let (mut x, mut y) = (0.0f32, 0.0f32);
        let (mut start_x, mut start_y) = (0.0f32, 0.0f32);
        // Прошлая управляющая точка — для сглаженных `S` и `T`.
        let mut control = (0.0f32, 0.0f32);
        let mut last = b' ';
        let mut open = false;
        while let Some(command) = r.peek() {
            let at = r.at;
            if !command.is_ascii_alphabetic() {
                return Err(PathError { at, message: "ожидалась команда контура" });
            }
            r.at += 1;
            let relative = command.is_ascii_lowercase();
            let mut upper = command.to_ascii_uppercase();
            // Правило заливки в начале, как в WPF: `F0` и `F1`. Заливка всегда ненулевая.
            if upper == b'F' {
                r.number()?;
                continue;
            }
            if upper == b'Z' {
                if open {
                    b.close();
                }
                (x, y) = (start_x, start_y);
                last = b'Z';
                continue;
            }
            if upper != b'M' && last == b' ' {
                return Err(PathError { at, message: "контур начинается с команды M" });
            }
            loop {
                let (ox, oy) = if relative { (x, y) } else { (0.0, 0.0) };
                if last == b'Z' && upper != b'M' {
                    b.move_to(x, y);
                }
                match upper {
                    b'M' => {
                        (x, y) = (ox + r.number()?, oy + r.number()?);
                        (start_x, start_y) = (x, y);
                        b.move_to(x, y);
                        open = true;
                    }
                    b'L' => {
                        (x, y) = (ox + r.number()?, oy + r.number()?);
                        b.line_to(x, y);
                    }
                    b'H' => {
                        x = ox + r.number()?;
                        b.line_to(x, y);
                    }
                    b'V' => {
                        y = oy + r.number()?;
                        b.line_to(x, y);
                    }
                    b'C' | b'S' => {
                        let (x1, y1) = if upper == b'C' {
                            (ox + r.number()?, oy + r.number()?)
                        } else if matches!(last, b'C' | b'S') {
                            (2.0 * x - control.0, 2.0 * y - control.1)
                        } else {
                            (x, y)
                        };
                        control = (ox + r.number()?, oy + r.number()?);
                        (x, y) = (ox + r.number()?, oy + r.number()?);
                        b.cubic_to(x1, y1, control.0, control.1, x, y);
                    }
                    b'Q' | b'T' => {
                        control = if upper == b'Q' {
                            (ox + r.number()?, oy + r.number()?)
                        } else if matches!(last, b'Q' | b'T') {
                            (2.0 * x - control.0, 2.0 * y - control.1)
                        } else {
                            (x, y)
                        };
                        (x, y) = (ox + r.number()?, oy + r.number()?);
                        b.quad_to(control.0, control.1, x, y);
                    }
                    b'A' => {
                        let (rx, ry, turn) = (r.number()?, r.number()?, r.number()?);
                        let (large, sweep) = (r.flag()?, r.flag()?);
                        let to = (ox + r.number()?, oy + r.number()?);
                        arc(&mut b, (x, y), to, rx, ry, turn, large, sweep);
                        (x, y) = to;
                    }
                    _ => return Err(PathError { at, message: "неизвестная команда контура" }),
                }
                last = upper;
                if !r.starts_number() {
                    break;
                }
                // Числа после первой точки `M` — это уже линии.
                if upper == b'M' {
                    upper = b'L';
                }
            }
        }
        Self::build(b).ok_or(PathError { at: 0, message: "пустой контур" })
    }

    fn build(builder: PathBuilder) -> Option<Self> {
        let path = builder.finish()?;
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        let mut mix = |v: u32| {
            hash = (hash ^ v as u64).wrapping_mul(0x0100_0000_01b3);
            hash ^= hash >> 29;
        };
        for verb in path.verbs() {
            mix(*verb as u32 + 1);
        }
        for p in path.points() {
            mix(p.x.to_bits());
            mix(p.y.to_bits());
        }
        Some(Self { path, hash })
    }

    pub fn ellipse(rect: Rect) -> Option<Self> {
        let mut b = PathBuilder::new();
        b.push_oval(tiny_skia::Rect::from_xywh(rect.x, rect.y, rect.width, rect.height)?);
        Self::build(b)
    }

    /// Дуга окружности от угла `from` на `sweep` градусов; 0° — вверх, по часовой стрелке.
    pub fn arc(center: (f32, f32), radius: f32, from: f32, sweep: f32) -> Option<Self> {
        let mut b = PathBuilder::new();
        let steps = (sweep.abs() / 6.0).ceil().max(1.0) as u32;
        for i in 0..=steps {
            let angle = (from + sweep * i as f32 / steps as f32 - 90.0).to_radians();
            let (x, y) = (center.0 + radius * angle.cos(), center.1 + radius * angle.sin());
            if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
        }
        Self::build(b)
    }

    /// Границы в координатах контура.
    pub fn bounds(&self) -> Rect {
        let b = self.path.bounds();
        Rect::new(b.x(), b.y(), b.width(), b.height())
    }
}

/// Дуга эллипса по правилам SVG, разложенная на кривые Безье.
#[allow(clippy::too_many_arguments)]
fn arc(
    b: &mut PathBuilder,
    (x1, y1): (f32, f32),
    (x2, y2): (f32, f32),
    rx: f32,
    ry: f32,
    turn: f32,
    large: bool,
    sweep: bool,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-6 || ry < 1e-6 || (x1 == x2 && y1 == y2) {
        b.line_to(x2, y2);
        return;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (hx, hy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
    let (px, py) = (cos * hx + sin * hy, -sin * hx + cos * hy);
    let lambda = (px / rx).powi(2) + (py / ry).powi(2);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let under = (rx * ry).powi(2) - (rx * py).powi(2) - (ry * px).powi(2);
    let below = (rx * py).powi(2) + (ry * px).powi(2);
    let mut k = (under / below).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cx, cy) = (k * rx * py / ry, -k * ry * px / rx);
    let center = (cos * cx - sin * cy + (x1 + x2) / 2.0, sin * cx + cos * cy + (y1 + y2) / 2.0);
    let from = ((py - cy) / ry).atan2((px - cx) / rx);
    let to = ((-py - cy) / ry).atan2((-px - cx) / rx);
    let mut delta = to - from;
    let full = std::f32::consts::TAU;
    if sweep && delta < 0.0 {
        delta += full;
    } else if !sweep && delta > 0.0 {
        delta -= full;
    }
    let parts = (delta.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as u32;
    let step = delta / parts as f32;
    let handle = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |x: f32, y: f32| {
        (cos * rx * x - sin * ry * y + center.0, sin * rx * x + cos * ry * y + center.1)
    };
    for i in 0..parts {
        let a = from + step * i as f32;
        let (s0, c0) = a.sin_cos();
        let (s1, c1) = (a + step).sin_cos();
        let p1 = point(c0 - handle * s0, s0 + handle * c0);
        let p2 = point(c1 + handle * s1, s1 - handle * c1);
        let p3 = if i + 1 == parts { (x2, y2) } else { point(c1, s1) };
        b.cubic_to(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini_language_matches_wpf_and_svg() {
        let square = Path::parse("F1 M0,0 L10,0 10,10 H0 Z").unwrap();
        assert_eq!(square.bounds(), Rect::new(0.0, 0.0, 10.0, 10.0));
        let relative = Path::parse("m5 5l10 0 0 10z m1 1h2").unwrap();
        assert_eq!(relative.bounds(), Rect::new(5.0, 5.0, 10.0, 10.0));
        // Круг из двух дуг со слитными флагами.
        let circle = Path::parse("M0 5a5 5 0 1110 0a5 5 0 11-10 0z").unwrap().bounds();
        assert!((circle.width - 10.0).abs() < 0.01 && (circle.height - 10.0).abs() < 0.01);
        assert_eq!(Path::parse("L1 1").unwrap_err().at, 0);
        assert_eq!(Path::parse("M1 1 L2 x").unwrap_err().at, 8);
    }
}
