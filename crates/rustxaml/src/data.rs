//! Модель данных: как привязки читают и меняют обычные структуры Rust.

use std::rc::Rc;

pub use rustxaml_markup::value::Seg;

/// Значение на границе между моделью и разметкой.
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Null,
    Bool(bool),
    Number(f64),
    Text(Rc<str>),
    /// Список такой длины; элементы доступны по пути `[0]`, `[1]`…
    List(usize),
    /// Структура с полями.
    Object,
}

impl Data {
    /// Как значение выглядит на экране.
    pub fn to_text(&self) -> String {
        match self {
            Data::Null | Data::Object => String::new(),
            Data::Bool(v) => v.to_string(),
            Data::Number(v) => v.to_string(),
            Data::Text(v) => v.to_string(),
            Data::List(len) => format!("{len}"),
        }
    }

    pub fn is_true(&self) -> bool {
        match self {
            Data::Null => false,
            Data::Bool(v) => *v,
            Data::Number(v) => *v != 0.0,
            Data::Text(v) => !v.is_empty(),
            Data::List(len) => *len > 0,
            Data::Object => true,
        }
    }
}

macro_rules! from_number {
    ($($t:ty)*) => {$(
        impl From<$t> for Data {
            fn from(v: $t) -> Self {
                Data::Number(v as f64)
            }
        }
    )*};
}
from_number!(i8 u8 i16 u16 i32 u32 i64 u64 isize usize f64);

impl From<f32> for Data {
    fn from(v: f32) -> Self {
        // Через текст, чтобы 0.1 осталось 0.1, а не 0.10000000149.
        Data::Number(v.to_string().parse().unwrap_or(v as f64))
    }
}

impl From<bool> for Data {
    fn from(v: bool) -> Self {
        Data::Bool(v)
    }
}

impl From<&str> for Data {
    fn from(v: &str) -> Self {
        Data::Text(v.into())
    }
}

impl From<String> for Data {
    fn from(v: String) -> Self {
        Data::Text(v.into())
    }
}

/// То, к чему можно привязаться. Для структур выводится через `#[derive(ViewModel)]`.
pub trait Bindable {
    /// Значение по пути; `None` — такого поля или элемента нет.
    fn get(&self, path: &[Seg]) -> Option<Data>;

    /// Меняет значение. `false` — путь неверный или значение не подходит по типу.
    fn set(&mut self, path: &[Seg], value: Data) -> bool;

    /// Вызывает команду; `false` — такой команды нет.
    fn call(&mut self, path: &[Seg], argument: &Data) -> bool {
        let _ = (path, argument);
        false
    }

    /// Доступна ли команда; `None` — такой команды нет.
    fn can(&self, path: &[Seg]) -> Option<bool> {
        let _ = path;
        None
    }
}

/// Имена полей и команд для проверки разметки при сборке. Пишет `#[derive(ViewModel)]`.
pub trait Described {
    const FIELDS: &'static [&'static str];
}

/// Есть ли имя в списке. Работает при сборке.
pub const fn contains(names: &[&str], name: &str) -> bool {
    let mut i = 0;
    while i < names.len() {
        let (a, b) = (names[i].as_bytes(), name.as_bytes());
        if a.len() == b.len() {
            let mut k = 0;
            while k < a.len() && a[k] == b[k] {
                k += 1;
            }
            if k == a.len() {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Значения, которые команда принимает параметром.
pub trait FromData: Sized {
    fn from_data(data: &Data) -> Option<Self>;
}

macro_rules! integers {
    ($($t:ty)*) => {$(
        impl FromData for $t {
            fn from_data(data: &Data) -> Option<Self> {
                let v = f64::from_data(data)?;
                (v.fract() == 0.0 && v >= <$t>::MIN as f64 && v <= <$t>::MAX as f64).then_some(v as $t)
            }
        }
    )*};
}
integers!(i8 u8 i16 u16 i32 u32 i64 u64 isize usize);

impl FromData for f64 {
    fn from_data(data: &Data) -> Option<Self> {
        match data {
            Data::Number(v) => Some(*v),
            Data::Bool(v) => Some(f64::from(u8::from(*v))),
            Data::Text(v) => {
                // Запятая — обычный разделитель в русском вводе.
                v.trim().replace(',', ".").parse().ok().filter(|v: &f64| v.is_finite())
            }
            _ => None,
        }
    }
}

impl FromData for f32 {
    fn from_data(data: &Data) -> Option<Self> {
        f64::from_data(data).map(|v| v as f32)
    }
}

impl FromData for bool {
    fn from_data(data: &Data) -> Option<Self> {
        match data {
            Data::Bool(v) => Some(*v),
            Data::Text(v) => v.trim().to_ascii_lowercase().parse().ok(),
            Data::Number(v) => Some(*v != 0.0),
            _ => None,
        }
    }
}

impl FromData for String {
    fn from_data(data: &Data) -> Option<Self> {
        match data {
            Data::List(_) | Data::Object => None,
            _ => Some(data.to_text()),
        }
    }
}

impl FromData for Data {
    fn from_data(data: &Data) -> Option<Self> {
        Some(data.clone())
    }
}

macro_rules! scalar {
    ($($t:ty)*) => {$(
        impl Bindable for $t {
            fn get(&self, path: &[Seg]) -> Option<Data> {
                path.is_empty().then(|| self.clone().into())
            }

            fn set(&mut self, path: &[Seg], value: Data) -> bool {
                match <$t>::from_data(&value) {
                    Some(value) if path.is_empty() => {
                        *self = value;
                        true
                    }
                    _ => false,
                }
            }
        }
    )*};
}
scalar!(i8 u8 i16 u16 i32 u32 i64 u64 isize usize f32 f64 bool String);

impl<X: Bindable> Bindable for Vec<X> {
    fn get(&self, path: &[Seg]) -> Option<Data> {
        match path {
            [] => Some(Data::List(self.len())),
            [Seg::Index(i), rest @ ..] => self.as_slice().get(*i)?.get(rest),
            [Seg::Field(name)] if matches!(&**name, "count" | "len" | "length") => {
                Some(self.len().into())
            }
            _ => None,
        }
    }

    fn set(&mut self, path: &[Seg], value: Data) -> bool {
        match path {
            [Seg::Index(i), rest @ ..] => {
                self.as_mut_slice().get_mut(*i).is_some_and(|x| x.set(rest, value))
            }
            _ => false,
        }
    }

    fn call(&mut self, path: &[Seg], argument: &Data) -> bool {
        match path {
            [Seg::Index(i), rest @ ..] => {
                self.as_mut_slice().get_mut(*i).is_some_and(|x| x.call(rest, argument))
            }
            _ => false,
        }
    }

    fn can(&self, path: &[Seg]) -> Option<bool> {
        match path {
            [Seg::Index(i), rest @ ..] => self.as_slice().get(*i)?.can(rest),
            _ => None,
        }
    }
}

impl<X: Bindable + FromData> Bindable for Option<X> {
    fn get(&self, path: &[Seg]) -> Option<Data> {
        match self {
            Some(x) => x.get(path),
            None => Some(Data::Null),
        }
    }

    fn set(&mut self, path: &[Seg], value: Data) -> bool {
        if path.is_empty() {
            let empty = matches!(&value, Data::Null) || matches!(&value, Data::Text(t) if t.is_empty());
            if empty {
                *self = None;
                return true;
            }
            return match X::from_data(&value) {
                Some(x) => {
                    *self = Some(x);
                    true
                }
                None => false,
            };
        }
        self.as_mut().is_some_and(|x| x.set(path, value))
    }
}

impl<X: Bindable + ?Sized> Bindable for Box<X> {
    fn get(&self, path: &[Seg]) -> Option<Data> {
        (**self).get(path)
    }

    fn set(&mut self, path: &[Seg], value: Data) -> bool {
        (**self).set(path, value)
    }

    fn call(&mut self, path: &[Seg], argument: &Data) -> bool {
        (**self).call(path, argument)
    }

    fn can(&self, path: &[Seg]) -> Option<bool> {
        (**self).can(path)
    }
}

/// Запасной вариант для моделей без `#[commands]`: методы, которые пишет этот атрибут,
/// имеют преимущество перед методами трейта.
#[doc(hidden)]
pub trait NoCommands {
    #[allow(non_upper_case_globals)]
    const __COMMANDS: &'static [&'static str] = &[];
    #[allow(non_upper_case_globals)]
    const __COMPUTED: &'static [&'static str] = &[];

    fn __computed(&self, _name: &str) -> Option<Data> {
        None
    }

    fn __call(&mut self, _name: &str, _argument: &Data) -> bool {
        false
    }

    fn __can(&self, _name: &str) -> Option<bool> {
        None
    }
}
impl<X> NoCommands for X {}

/// `{0:F1}`, `{0:N0}`, `{0:P0}` и просто `{0}` внутри текста.
pub(crate) fn format(pattern: &str, data: &Data) -> String {
    if !pattern.contains('{') {
        // Короткая запись: StringFormat=F2.
        return format_one(pattern, data);
    }
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let Some(end) = rest[i..].find('}') else { break };
        let inner = &rest[i + 1..i + end];
        out.push_str(&format_one(inner.split_once(':').map_or("", |(_, spec)| spec), data));
        rest = &rest[i + end + 1..];
    }
    out + rest
}

fn format_one(spec: &str, data: &Data) -> String {
    let Data::Number(value) = data else { return data.to_text() };
    let (kind, digits) = spec.split_at(spec.chars().next().map_or(0, char::len_utf8));
    let digits: Option<usize> = digits.parse().ok();
    match kind.to_ascii_uppercase().as_str() {
        "F" => format!("{value:.*}", digits.unwrap_or(2)),
        "P" => format!("{:.*} %", digits.unwrap_or(0), value * 100.0),
        "D" => format!("{:0>1$}", value.trunc(), digits.unwrap_or(1)),
        "N" => {
            let text = format!("{:.*}", digits.unwrap_or(0), value.abs());
            let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
            let mut grouped = String::new();
            for (i, c) in whole.chars().enumerate() {
                if i > 0 && (whole.len() - i).is_multiple_of(3) {
                    grouped.push('\u{a0}');
                }
                grouped.push(c);
            }
            let sign = if *value < 0.0 { "-" } else { "" };
            let dot = if part.is_empty() { "" } else { "," };
            format!("{sign}{grouped}{dot}{part}")
        }
        _ => data.to_text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_text_and_lists_are_reachable_by_path() {
        let mut names = vec!["а".to_owned(), "б".to_owned()];
        assert_eq!(names.get(&[]), Some(Data::List(2)));
        assert!(names.set(&[Seg::Index(1)], "в".into()));
        assert_eq!(Bindable::get(&names, &[Seg::Index(1)]), Some("в".into()));
        assert!(!names.set(&[Seg::Index(5)], "г".into()));
        let mut n = 5i32;
        assert!(n.set(&[], " 12 ".into()) && n == 12);
        assert!(!n.set(&[], "1.5".into()) && !n.set(&[], "x".into()) && n == 12);
        let mut maybe = Some(1.5f32);
        assert!(maybe.set(&[], "2,5".into()) && maybe == Some(2.5));
        assert!(maybe.set(&[], "".into()) && maybe.is_none());
        assert_eq!(Data::from(0.1f32).to_text(), "0.1");
    }

    #[test]
    fn formats() {
        assert_eq!(format("{0:F1} °C", &21.456.into()), "21.5 °C");
        assert_eq!(format("N2", &1234567.5.into()), "1\u{a0}234\u{a0}567,50");
        assert_eq!(format("{0:P0}", &0.25.into()), "25 %");
        assert_eq!(format("Всего: {0}", &3.into()), "Всего: 3");
        assert_eq!(format("D3", &7.into()), "007");
        const { assert!(contains(&["name", "done"], "done") && !contains(&["name"], "nam")) }
    }
}
