use std::rc::Rc;

use crate::{Color, Image, Path, Point, Rect, TextLayout};

/// Аффинное преобразование: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub const fn translate(x: f32, y: f32) -> Self {
        Self { e: x, f: y, ..Self::IDENTITY }
    }

    pub const fn scale(x: f32, y: f32) -> Self {
        Self { a: x, d: y, ..Self::IDENTITY }
    }

    pub fn rotate(degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        Self { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }

    /// Сначала `self`, затем `next`.
    pub fn then(&self, next: &Self) -> Self {
        Self {
            a: next.a * self.a + next.c * self.b,
            b: next.b * self.a + next.d * self.b,
            c: next.a * self.c + next.c * self.d,
            d: next.b * self.c + next.d * self.d,
            e: next.a * self.e + next.c * self.f + next.e,
            f: next.b * self.e + next.d * self.f + next.f,
        }
    }

    pub fn apply(&self, p: Point) -> Point {
        Point::new(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }

    pub fn determinant(&self) -> f32 {
        self.a * self.d - self.b * self.c
    }

    /// `None`, если преобразование схлопывает плоскость (масштаб 0).
    pub fn invert(&self) -> Option<Self> {
        let det = self.determinant();
        if det.abs() < 1e-9 || !det.is_finite() {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Self {
            a,
            b,
            c,
            d,
            e: -(a * self.e + c * self.f),
            f: -(b * self.e + d * self.f),
        })
    }

    pub fn is_axis_aligned(&self) -> bool {
        self.b.abs() < 1e-5 && self.c.abs() < 1e-5 && self.a > 0.0 && self.d > 0.0
    }

    /// Прямоугольник, в который попадает `rect` после преобразования.
    pub fn bounds(&self, rect: Rect) -> Rect {
        let corners = [
            Point::new(rect.x, rect.y),
            Point::new(rect.x + rect.width, rect.y),
            Point::new(rect.x, rect.y + rect.height),
            Point::new(rect.x + rect.width, rect.y + rect.height),
        ]
        .map(|p| self.apply(p));
        let min = |f: fn(&Point) -> f32| corners.iter().map(f).fold(f32::INFINITY, f32::min);
        let max = |f: fn(&Point) -> f32| corners.iter().map(f).fold(f32::NEG_INFINITY, f32::max);
        let (x, y) = (min(|p| p.x), min(|p| p.y));
        Rect::new(x, y, max(|p| p.x) - x, max(|p| p.y) - y)
    }
}

/// Радиусы углов: левый верхний, правый верхний, правый нижний, левый нижний.
pub type Radii = [f32; 4];
/// Толщина рамки: слева, сверху, справа, снизу.
pub type Sides = [f32; 4];
/// Опорные цвета градиента: место от 0 до 1 и цвет.
pub type Stops = Rc<[(f32, Color)]>;

/// Чем закрашивать. Координаты градиентов — в системе самой фигуры.
#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(Color),
    Linear { start: Point, end: Point, stops: Stops },
    Radial { center: Point, radius: (f32, f32), stops: Stops },
}

impl From<Color> for Brush {
    fn from(color: Color) -> Self {
        Brush::Solid(color)
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Shape {
    Rect { rect: Rect, radii: Radii },
    Border { rect: Rect, radii: Radii, sides: Sides },
    Shadow { rect: Rect, radius: f32, sigma: f32 },
    Path { path: Rc<Path>, stroke: Option<f32> },
    /// `brushes` — цвета кусков по их номеру; пусто — весь текст одной кистью.
    Text { layout: Rc<TextLayout>, origin: Point, width: f32, brushes: Rc<[Brush]> },
    Image { image: Rc<Image>, rect: Rect, radii: Radii },
}

#[derive(Clone, Debug)]
pub(crate) struct ClipShape {
    pub rect: Rect,
    pub radii: Radii,
    pub transform: Transform,
}

#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub shape: Shape,
    pub brush: Brush,
    pub transform: Transform,
    pub opacity: f32,
    /// Видимая часть окна.
    pub scissor: Rect,
    pub clip: Option<Rc<ClipShape>>,
}

#[derive(Clone)]
struct State {
    transform: Transform,
    opacity: f32,
    scissor: Rect,
    clip: Option<Rc<ClipShape>>,
}

/// Запись кадра в логических пикселях.
///
/// Прозрачность группы умножается на прозрачность каждой фигуры, поэтому под полупрозрачной
/// фигурой видна соседняя из той же группы. Из скруглённых обрезок действует последняя,
/// прямоугольные пересекаются.
pub struct Scene {
    pub(crate) items: Vec<Item>,
    state: State,
    stack: Vec<State>,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    pub fn new() -> Self {
        const FAR: f32 = 1e6;
        Self {
            items: Vec::new(),
            state: State {
                transform: Transform::IDENTITY,
                opacity: 1.0,
                scissor: Rect::new(-FAR, -FAR, FAR * 2.0, FAR * 2.0),
                clip: None,
            },
            stack: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Запоминает преобразование, прозрачность и обрезку до парного [`pop`](Self::pop).
    pub fn push(&mut self) {
        self.stack.push(self.state.clone());
    }

    pub fn pop(&mut self) {
        self.state = self.stack.pop().expect("pop без push");
    }

    /// Добавляет преобразование, которое применяется раньше уже действующих.
    pub fn transform(&mut self, transform: Transform) {
        self.state.transform = transform.then(&self.state.transform);
    }

    pub fn opacity(&mut self, opacity: f32) {
        self.state.opacity *= opacity.clamp(0.0, 1.0);
    }

    pub fn clip(&mut self, rect: Rect, radii: Radii) {
        let bounds = self.state.transform.bounds(rect);
        self.state.scissor = self.state.scissor.intersect(&bounds);
        if radii != [0.0; 4] || !self.state.transform.is_axis_aligned() {
            self.state.clip =
                Some(Rc::new(ClipShape { rect, radii, transform: self.state.transform }));
        }
    }

    /// Не попадёт ли прямоугольник целиком за видимую часть.
    pub fn is_clipped_out(&self, rect: Rect) -> bool {
        self.state.opacity <= 0.0
            || self.state.transform.bounds(rect).intersect(&self.state.scissor).is_empty()
    }

    fn add(&mut self, shape: Shape, brush: Brush) {
        if self.state.opacity <= 0.0 || self.state.scissor.is_empty() {
            return;
        }
        if matches!(brush, Brush::Solid(c) if c.a == 0) {
            return;
        }
        let State { transform, opacity, scissor, clip } = self.state.clone();
        self.items.push(Item { shape, brush, transform, opacity, scissor, clip });
    }

    pub fn rect(&mut self, rect: Rect, radii: Radii, brush: impl Into<Brush>) {
        if !rect.is_empty() {
            self.add(Shape::Rect { rect, radii }, brush.into());
        }
    }

    /// Рамка внутри прямоугольника.
    pub fn border(&mut self, rect: Rect, radii: Radii, sides: Sides, brush: impl Into<Brush>) {
        if !rect.is_empty() && sides != [0.0; 4] {
            self.add(Shape::Border { rect, radii, sides }, brush.into());
        }
    }

    /// Размытая тень прямоугольника. `blur` — ширина размытия, как в CSS и WinUI.
    pub fn shadow(&mut self, rect: Rect, radius: f32, blur: f32, color: Color) {
        if !rect.is_empty() {
            self.add(Shape::Shadow { rect, radius, sigma: (blur / 2.0).max(0.1) }, color.into());
        }
    }

    pub fn fill_path(&mut self, path: Rc<Path>, brush: impl Into<Brush>) {
        self.add(Shape::Path { path, stroke: None }, brush.into());
    }

    pub fn stroke_path(&mut self, path: Rc<Path>, width: f32, brush: impl Into<Brush>) {
        if width > 0.0 {
            self.add(Shape::Path { path, stroke: Some(width) }, brush.into());
        }
    }

    /// Текст; `width` — ширина места, относительно которой он выравнивается.
    pub fn text(
        &mut self,
        layout: Rc<TextLayout>,
        origin: Point,
        width: f32,
        brush: impl Into<Brush>,
    ) {
        self.add(Shape::Text { layout, origin, width, brushes: Rc::new([]) }, brush.into());
    }

    /// Текст из кусков разного цвета, разложенный через `layout_spans`.
    pub fn rich_text(&mut self, layout: Rc<TextLayout>, origin: Point, width: f32, brushes: Vec<Brush>) {
        // Кисть самой фигуры не используется, но прозрачная выбросила бы весь текст.
        self.add(Shape::Text { layout, origin, width, brushes: brushes.into() }, Color::BLACK.into());
    }

    pub fn image(&mut self, image: Rc<Image>, rect: Rect, radii: Radii) {
        if !rect.is_empty() {
            self.add(Shape::Image { image, rect, radii }, Color::WHITE.into());
        }
    }
}
