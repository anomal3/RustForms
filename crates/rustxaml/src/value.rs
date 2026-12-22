use std::rc::Rc;

use rustxaml_markup::{
    document::{Dictionary, Style, Template, Transition},
    schema::{Kind, Prop},
    value::{Binding, BrushLiteral, GridLength, Literal, TransformStep},
};
use rustxaml_render::{Brush, Color, Image, Point, Rect, Transform};

use crate::{data::Data, data::Seg, tree::NodeId};

/// Место данных: чья модель и путь в ней.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub(crate) component: usize,
    pub(crate) path: Vec<Seg>,
}

/// Значение свойства.
#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    /// `Auto` — это NaN.
    Number(f32),
    Text(Rc<str>),
    Enum(u8),
    Brush(Rc<BrushLiteral>),
    Thickness([f32; 4]),
    CornerRadius([f32; 4]),
    GridLengths(Rc<[GridLength]>),
    Point([f32; 2]),
    Shadow { x: f32, y: f32, blur: f32, color: u32 },
    Transform(Rc<[TransformStep]>),
    Style(Rc<Style>),
    Template(Rc<Template>),
    Transitions(Rc<[Transition]>),
    Resources(Rc<Dictionary>),
    Image(Rc<Image>),
    Node(NodeId),
    /// Данные модели: место и то, что там лежит сейчас.
    Data(Rc<(Place, Data)>),
    /// Сама привязка: какое поле показывает столбец таблицы.
    Binding(Rc<Binding>),
    /// Значение свойства контрола, которому принадлежит шаблон.
    Link(Prop),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        use Value as V;
        match (self, other) {
            (V::Null, V::Null) => true,
            (V::Bool(a), V::Bool(b)) => a == b,
            (V::Number(a), V::Number(b)) => a == b || (a.is_nan() && b.is_nan()),
            (V::Text(a), V::Text(b)) => a == b,
            (V::Enum(a), V::Enum(b)) => a == b,
            (V::Brush(a), V::Brush(b)) => Rc::ptr_eq(a, b) || a == b,
            (V::Thickness(a), V::Thickness(b)) | (V::CornerRadius(a), V::CornerRadius(b)) => a == b,
            (V::GridLengths(a), V::GridLengths(b)) => a == b,
            (V::Point(a), V::Point(b)) => a == b,
            (
                V::Shadow { x, y, blur, color },
                V::Shadow { x: x2, y: y2, blur: blur2, color: color2 },
            ) => (x, y, blur, color) == (x2, y2, blur2, color2),
            (V::Transform(a), V::Transform(b)) => a == b,
            (V::Style(a), V::Style(b)) => Rc::ptr_eq(a, b),
            (V::Template(a), V::Template(b)) => Rc::ptr_eq(a, b),
            (V::Transitions(a), V::Transitions(b)) => Rc::ptr_eq(a, b),
            (V::Resources(a), V::Resources(b)) => Rc::ptr_eq(a, b),
            (V::Image(a), V::Image(b)) => Rc::ptr_eq(a, b),
            (V::Node(a), V::Node(b)) => a == b,
            (V::Data(a), V::Data(b)) => a == b,
            (V::Binding(a), V::Binding(b)) => Rc::ptr_eq(a, b),
            (V::Link(a), V::Link(b)) => a == b,
            _ => false,
        }
    }
}

impl From<&Literal> for Value {
    fn from(literal: &Literal) -> Self {
        match literal {
            Literal::Bool(v) => Value::Bool(*v),
            Literal::Number(v) => Value::Number(*v),
            Literal::Text(v) => Value::Text(v.clone()),
            Literal::Enum(v) => Value::Enum(*v),
            Literal::Brush(v) => Value::Brush(v.clone()),
            Literal::Thickness(v) => Value::Thickness(*v),
            Literal::CornerRadius(v) => Value::CornerRadius(*v),
            Literal::GridLengths(v) => Value::GridLengths(v.clone()),
            Literal::Point(v) => Value::Point(*v),
            Literal::Shadow { x, y, blur, color } => {
                Value::Shadow { x: *x, y: *y, blur: *blur, color: *color }
            }
            Literal::Transform(v) => Value::Transform(v.clone()),
        }
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Number(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Number(v as f32)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(v.into())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Text(v.into())
    }
}
impl From<Color> for Value {
    fn from(c: Color) -> Self {
        Value::Brush(Rc::new(BrushLiteral::Solid(argb(c))))
    }
}
impl From<Rc<Image>> for Value {
    fn from(v: Rc<Image>) -> Self {
        Value::Image(v)
    }
}

pub(crate) fn argb(c: Color) -> u32 {
    u32::from_be_bytes([c.a, c.r, c.g, c.b])
}

pub(crate) fn color(argb: u32) -> Color {
    let [a, r, g, b] = argb.to_be_bytes();
    Color::rgba(r, g, b, a)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix_color(a: u32, b: u32, t: f32) -> u32 {
    let (x, y) = (a.to_be_bytes().map(f32::from), b.to_be_bytes().map(f32::from));
    // У прозрачного цвета своего оттенка нет: берём оттенок второго.
    let hue = |i: usize| match (a >> 24, b >> 24) {
        (0, _) => y[i],
        (_, 0) => x[i],
        _ => mix(x[i], y[i], t),
    };
    u32::from_be_bytes([mix(x[0], y[0], t), hue(1), hue(2), hue(3)].map(|v| v.round() as u8))
}

impl Value {
    /// Значение как текст: для `Text`, `Content`, чисел.
    pub fn shown(&self) -> String {
        self.text().to_string()
    }

    /// Истинно ли логическое значение.
    pub fn is_on(&self) -> bool {
        self.is_true()
    }

    pub(crate) fn number(&self) -> f32 {
        match self {
            Value::Number(v) => *v,
            _ => f32::NAN,
        }
    }

    pub(crate) fn is_true(&self) -> bool {
        matches!(self, Value::Bool(true))
    }

    pub(crate) fn enumeration(&self) -> u8 {
        match self {
            Value::Enum(v) => *v,
            _ => 0,
        }
    }

    pub(crate) fn sides(&self) -> [f32; 4] {
        match self {
            Value::Thickness(v) | Value::CornerRadius(v) => *v,
            _ => [0.0; 4],
        }
    }

    /// Текст, если значение можно показать текстом.
    pub(crate) fn text(&self) -> Rc<str> {
        match self {
            Value::Text(v) => v.clone(),
            Value::Bool(v) => v.to_string().into(),
            Value::Number(v) => v.to_string().into(),
            Value::Data(v) => v.1.to_text().into(),
            _ => "".into(),
        }
    }

    pub(crate) fn is_null(&self) -> bool {
        match self {
            Value::Null => true,
            Value::Text(v) => v.is_empty(),
            Value::Data(v) => v.1 == Data::Null,
            _ => false,
        }
    }

    /// Кисть в координатах прямоугольника.
    pub(crate) fn brush(&self, rect: Rect) -> Option<Brush> {
        let Value::Brush(brush) = self else { return None };
        let at = |p: &[f32; 2]| Point::new(rect.x + p[0] * rect.width, rect.y + p[1] * rect.height);
        let list =
            |s: &[(f32, u32)]| s.iter().map(|&(t, c)| (t, color(c))).collect::<Vec<_>>().into();
        Some(match &**brush {
            BrushLiteral::Solid(c) => Brush::Solid(color(*c)),
            BrushLiteral::Linear { start, end, stops } => {
                Brush::Linear { start: at(start), end: at(end), stops: list(stops) }
            }
            BrushLiteral::Radial { center, radius, stops } => Brush::Radial {
                center: at(center),
                radius: (radius[0] * rect.width, radius[1] * rect.height),
                stops: list(stops),
            },
        })
    }

    /// Промежуточное значение; `None` — между такими плавно перейти нельзя.
    pub(crate) fn blend(&self, to: &Value, t: f32) -> Option<Value> {
        let four = |a: &[f32; 4], b: &[f32; 4]| std::array::from_fn(|i| mix(a[i], b[i], t));
        match (self, to) {
            (Value::Number(a), Value::Number(b)) if a.is_finite() && b.is_finite() => {
                Some(Value::Number(mix(*a, *b, t)))
            }
            (Value::Thickness(a), Value::Thickness(b)) => Some(Value::Thickness(four(a, b))),
            (Value::CornerRadius(a), Value::CornerRadius(b)) => {
                Some(Value::CornerRadius(four(a, b)))
            }
            (Value::Null, Value::Brush(_)) => {
                Value::Brush(Rc::new(BrushLiteral::Solid(0))).blend(to, t)
            }
            (Value::Brush(_), Value::Null) => {
                self.blend(&Value::Brush(Rc::new(BrushLiteral::Solid(0))), t)
            }
            (Value::Brush(a), Value::Brush(b)) => match (&**a, &**b) {
                (BrushLiteral::Solid(a), BrushLiteral::Solid(b)) => {
                    Some(Value::Brush(Rc::new(BrushLiteral::Solid(mix_color(*a, *b, t)))))
                }
                _ => None,
            },
            (Value::Null, Value::Transform(_)) => Value::Transform(Rc::new([])).blend(to, t),
            (Value::Transform(_), Value::Null) => self.blend(&Value::Transform(Rc::new([])), t),
            (Value::Transform(a), Value::Transform(b)) => {
                let neutral = |s: &TransformStep| match s {
                    TransformStep::Translate(..) => TransformStep::Translate(0.0, 0.0),
                    TransformStep::Scale(..) => TransformStep::Scale(1.0, 1.0),
                    TransformStep::Rotate(_) => TransformStep::Rotate(0.0),
                };
                let mut out = Vec::new();
                for i in 0..a.len().max(b.len()) {
                    let (x, y) = match (a.get(i), b.get(i)) {
                        (Some(x), Some(y)) => (*x, *y),
                        (Some(x), None) => (*x, neutral(x)),
                        (None, Some(y)) => (neutral(y), *y),
                        (None, None) => continue,
                    };
                    out.push(match (x, y) {
                        (TransformStep::Translate(a, b), TransformStep::Translate(c, d)) => {
                            TransformStep::Translate(mix(a, c, t), mix(b, d, t))
                        }
                        (TransformStep::Scale(a, b), TransformStep::Scale(c, d)) => {
                            TransformStep::Scale(mix(a, c, t), mix(b, d, t))
                        }
                        (TransformStep::Rotate(a), TransformStep::Rotate(b)) => {
                            TransformStep::Rotate(mix(a, b, t))
                        }
                        _ => return None,
                    });
                }
                Some(Value::Transform(out.into()))
            }
            _ => None,
        }
    }

    /// Преобразование вокруг точки `origin` (в долях размера).
    pub(crate) fn transform(&self, origin: [f32; 2], size: (f32, f32)) -> Option<Transform> {
        let Value::Transform(steps) = self else { return None };
        if steps.is_empty() {
            return None;
        }
        let (x, y) = (origin[0] * size.0, origin[1] * size.1);
        let mut all = Transform::translate(-x, -y);
        for step in steps.iter() {
            all = all.then(&match *step {
                TransformStep::Translate(x, y) => Transform::translate(x, y),
                TransformStep::Scale(x, y) => Transform::scale(x, y),
                TransformStep::Rotate(a) => Transform::rotate(a),
            });
        }
        Some(all.then(&Transform::translate(x, y)))
    }

    /// Для передачи в модель.
    pub(crate) fn to_data(&self) -> Data {
        match self {
            Value::Bool(v) => Data::Bool(*v),
            Value::Number(v) if v.is_finite() => Data::from(*v),
            Value::Text(v) => Data::Text(v.clone()),
            Value::Enum(v) => Data::Number(f64::from(*v)),
            Value::Data(v) => v.1.clone(),
            Value::Brush(b) => match &**b {
                BrushLiteral::Solid(c) => Data::Text(format!("#{c:08X}").into()),
                _ => Data::Null,
            },
            _ => Data::Null,
        }
    }

    /// Значение модели для свойства такого вида; `None` — не подходит.
    pub(crate) fn from_data(kind: Kind, place: &Place, data: &Data) -> Option<Value> {
        Some(match (kind, data) {
            (Kind::Object | Kind::Items, _) => Value::Data(Rc::new((place.clone(), data.clone()))),
            (Kind::Text | Kind::Geometry | Kind::Image, _) => Value::Text(data.to_text().into()),
            (_, Data::Null) => return None,
            (Kind::Bool, _) => Value::Bool(data.is_true()),
            (Kind::Enum(names), Data::Bool(v)) if names.contains(&"Collapsed") => {
                Value::Enum(if *v { 0 } else { 1 })
            }
            (Kind::Enum(names), Data::Number(v)) => {
                Value::Enum((*v as usize).min(names.len() - 1) as u8)
            }
            (Kind::Number | Kind::Length | Kind::FontWeight, Data::Number(v)) => {
                Value::Number(*v as f32)
            }
            (Kind::Number | Kind::Length, Data::Bool(v)) => Value::Number(f32::from(u8::from(*v))),
            (Kind::Number | Kind::Length, Data::List(len)) => Value::Number(*len as f32),
            (_, Data::Text(_) | Data::Number(_)) => {
                Value::from(&rustxaml_markup::value::parse_literal(kind, &data.to_text()).ok()?)
            }
            _ => return None,
        })
    }
}
