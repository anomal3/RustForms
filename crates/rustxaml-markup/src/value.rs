//! Значения, записанные в атрибутах: числа, цвета, отступы, привязки.

use std::rc::Rc;

use crate::schema::{Kind, Prop, T};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GridLength {
    Auto,
    Pixels(f32),
    /// Доля остатка: `*` — 1.
    Star(f32),
}

/// `translate(x,y)`, `scale(x,y)`, `rotate(градусы)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransformStep {
    Translate(f32, f32),
    Scale(f32, f32),
    Rotate(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrushLiteral {
    /// ARGB, как в записи `#AARRGGBB`.
    Solid(u32),
    /// Точки — в долях размера элемента.
    Linear { start: [f32; 2], end: [f32; 2], stops: Vec<(f32, u32)> },
    Radial { center: [f32; 2], radius: [f32; 2], stops: Vec<(f32, u32)> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    Bool(bool),
    /// `Auto` — это NaN.
    Number(f32),
    Text(Rc<str>),
    /// Номер в списке [`Kind::Enum`].
    Enum(u8),
    Brush(Rc<BrushLiteral>),
    Thickness([f32; 4]),
    CornerRadius([f32; 4]),
    GridLengths(Rc<[GridLength]>),
    Point([f32; 2]),
    Shadow { x: f32, y: f32, blur: f32, color: u32 },
    Transform(Rc<[TransformStep]>),
}

/// Шаг пути привязки.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Seg {
    /// Имя поля в том виде, как оно записано в Rust.
    Field(Rc<str>),
    Index(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Туда и обратно для свойств, которые меняет пользователь, иначе только из модели.
    #[default]
    Default,
    OneWay,
    TwoWay,
    OneTime,
}

/// Откуда берёт значение привязка.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Source {
    #[default]
    DataContext,
    /// Свойство элемента с этим `x:Name`.
    Element(Rc<str>),
    /// Свойство самого элемента.
    Itself,
    /// Свойство ближайшего внешнего элемента такого типа.
    Ancestor(T),
    /// Свойство контрола, которому принадлежит шаблон.
    TemplatedParent,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub path: Vec<Seg>,
    /// `{Binding !Done}`.
    pub negate: bool,
    pub mode: Mode,
    pub source: Source,
    pub converter: Option<Rc<str>>,
    pub parameter: Option<Rc<str>>,
    pub format: Option<Rc<str>>,
    pub fallback: Option<Rc<str>>,
    /// Записывать в модель, когда поле теряет фокус, а не при каждом знаке.
    pub on_lost_focus: bool,
}

/// Значение атрибута.
#[derive(Clone, Debug, PartialEq)]
pub enum Extension {
    Literal(Literal),
    Null,
    Static(Rc<str>),
    Dynamic(Rc<str>),
    Binding(Rc<Binding>),
    Template(Rc<str>),
}

/// `NameBox` → `name_box`; имена в стиле Rust не меняются.
pub fn snake(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_uppercase() {
            let after_lower = i > 0 && (chars[i - 1].is_lowercase() || chars[i - 1].is_numeric());
            let ends_abbreviation = i > 0
                && chars[i - 1].is_uppercase()
                && chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if after_lower || ends_abbreviation {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn numbers(text: &str) -> Option<Vec<f32>> {
    text.split([',', ' '])
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().ok().filter(|v: &f32| v.is_finite()))
        .collect()
}

/// `#RGB`, `#ARGB`, `#RRGGBB`, `#AARRGGBB` или имя.
pub fn parse_color(text: &str) -> Option<u32> {
    let text = text.trim();
    let Some(hex) = text.strip_prefix('#') else {
        return COLORS
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(text))
            .map(|&(name, rgb)| if name == "Transparent" { 0 } else { 0xff00_0000 | rgb });
    };
    if !hex.is_ascii() {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let spread = |v: u32| {
        [12, 8, 4, 0].iter().fold(0, |all, s| (all << 8) | (((v >> s) & 15) * 17))
    };
    match hex.len() {
        3 => Some(0xff00_0000 | spread(value)),
        4 => Some(spread(value)),
        6 => Some(0xff00_0000 | value),
        8 => Some(value),
        _ => None,
    }
}

fn list(names: &[&str]) -> String {
    names.join(", ")
}

const WEIGHTS: [(&str, f32); 14] = [
    ("Thin", 100.0),
    ("ExtraLight", 200.0),
    ("UltraLight", 200.0),
    ("Light", 300.0),
    ("SemiLight", 350.0),
    ("Normal", 400.0),
    ("Regular", 400.0),
    ("Medium", 500.0),
    ("SemiBold", 600.0),
    ("DemiBold", 600.0),
    ("Bold", 700.0),
    ("ExtraBold", 800.0),
    ("UltraBold", 800.0),
    ("Black", 900.0),
];

/// Имена для подсказок в IDE.
pub fn weight_names() -> impl Iterator<Item = &'static str> {
    WEIGHTS.iter().map(|w| w.0)
}

pub fn color_names() -> impl Iterator<Item = &'static str> {
    COLORS.iter().map(|c| c.0)
}

fn transform(text: &str) -> Result<Rc<[TransformStep]>, String> {
    let mut steps = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let bad = || "ожидалось, например: translate(4,0) scale(1.1) rotate(15)".to_owned();
        let (name, tail) = rest.split_once('(').ok_or_else(bad)?;
        let (values, tail) = tail.split_once(')').ok_or_else(bad)?;
        let v = numbers(values).ok_or_else(bad)?;
        steps.push(match (name.trim().to_ascii_lowercase().as_str(), v.as_slice()) {
            ("translate", [x]) => TransformStep::Translate(*x, 0.0),
            ("translate", [x, y]) => TransformStep::Translate(*x, *y),
            ("scale", [k]) => TransformStep::Scale(*k, *k),
            ("scale", [x, y]) => TransformStep::Scale(*x, *y),
            ("rotate", [a]) => TransformStep::Rotate(*a),
            _ => return Err(bad()),
        });
        rest = tail.trim();
    }
    Ok(steps.into())
}

pub fn parse_grid_length(text: &str) -> Result<GridLength, String> {
    let text = text.trim();
    let number = |s: &str| {
        s.parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or_else(|| format!("`{text}` — не размер; примеры: Auto, *, 2*, 120"))
    };
    if text.eq_ignore_ascii_case("auto") {
        Ok(GridLength::Auto)
    } else if text == "*" {
        Ok(GridLength::Star(1.0))
    } else if let Some(share) = text.strip_suffix('*') {
        Ok(GridLength::Star(number(share)?))
    } else {
        Ok(GridLength::Pixels(number(text)?))
    }
}

/// Разбирает обычное значение (не `{…}`) для свойства такого вида.
pub fn parse_literal(kind: Kind, text: &str) -> Result<Literal, String> {
    let trimmed = text.trim();
    let number = |what: &str| {
        trimmed
            .parse::<f32>()
            .ok()
            .filter(|v| !v.is_nan())
            .map(Literal::Number)
            .ok_or_else(|| format!("`{trimmed}` — не {what}"))
    };
    let sides = |what: &str| match numbers(trimmed).as_deref() {
        Some([a]) => Ok([*a; 4]),
        Some([x, y]) => Ok([*x, *y, *x, *y]),
        Some([a, b, c, d]) => Ok([*a, *b, *c, *d]),
        _ => Err(format!("`{trimmed}` — не {what}: нужно 1, 2 или 4 числа через запятую")),
    };
    match kind {
        Kind::Bool => match trimmed.to_ascii_lowercase().as_str() {
            "true" => Ok(Literal::Bool(true)),
            "false" => Ok(Literal::Bool(false)),
            _ => Err(format!("`{trimmed}` — нужно True или False")),
        },
        Kind::Number => number("число"),
        Kind::Length if trimmed.eq_ignore_ascii_case("auto") => Ok(Literal::Number(f32::NAN)),
        Kind::Length => number("число и не Auto"),
        Kind::Enum(names) => names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(trimmed))
            .map(|i| Literal::Enum(i as u8))
            .ok_or_else(|| format!("`{trimmed}` не подходит, можно: {}", list(names))),
        Kind::FontWeight => WEIGHTS
            .iter()
            .find(|w| w.0.eq_ignore_ascii_case(trimmed))
            .map(|w| Literal::Number(w.1))
            .or_else(|| trimmed.parse().ok().filter(|v| (1.0..=1000.0).contains(v)).map(Literal::Number))
            .ok_or_else(|| format!("`{trimmed}` — не жирность; примеры: Normal, SemiBold, Bold, 600")),
        Kind::Brush => parse_color(trimmed)
            .map(|c| Literal::Brush(Rc::new(BrushLiteral::Solid(c))))
            .ok_or_else(|| format!("`{trimmed}` — не цвет; примеры: #0078D4, #800078D4, Red")),
        Kind::Thickness => sides("отступ").map(Literal::Thickness),
        Kind::CornerRadius => match numbers(trimmed).as_deref() {
            Some([a]) => Ok(Literal::CornerRadius([*a; 4])),
            Some([a, b, c, d]) => Ok(Literal::CornerRadius([*a, *b, *c, *d])),
            _ => Err(format!("`{trimmed}` — не скругление: нужно 1 или 4 числа через запятую")),
        },
        Kind::GridLengths => trimmed
            .split([',', ' '])
            .filter(|s| !s.is_empty())
            .map(parse_grid_length)
            .collect::<Result<Vec<_>, _>>()
            .map(|v| Literal::GridLengths(v.into())),
        Kind::Point => match numbers(trimmed).as_deref() {
            Some([x, y]) => Ok(Literal::Point([*x, *y])),
            _ => Err(format!("`{trimmed}` — не точка: нужно два числа, например 0.5,0.5")),
        },
        Kind::Shadow => {
            let parts: Vec<&str> = trimmed.split([' ', ',']).filter(|s| !s.is_empty()).collect();
            if let [x, y, blur, color] = parts.as_slice()
                && let (Ok(x), Ok(y), Ok(blur), Some(color)) =
                    (x.parse(), y.parse(), blur.parse(), parse_color(color))
            {
                return Ok(Literal::Shadow { x, y, blur, color });
            }
            Err(format!("`{trimmed}` — не тень; пример: 0 8 16 #40000000"))
        }
        Kind::Transform => transform(trimmed).map(Literal::Transform),
        Kind::Text | Kind::Geometry | Kind::Image | Kind::Object => {
            Ok(Literal::Text(text.into()))
        }
        Kind::Style | Kind::ControlTemplate | Kind::DataTemplate => {
            Err("нужен ресурс, например {StaticResource Имя}".into())
        }
        Kind::Command | Kind::Items | Kind::Binding => Err("нужна привязка, например {Binding Имя}".into()),
        Kind::Transitions => Err("задаётся вложенным тегом".into()),
        Kind::Children | Kind::Resources => Err("задаётся вложенными тегами".into()),
    }
}

fn parse_path(text: &str) -> Result<Vec<Seg>, String> {
    let bad = |part: &str| format!("`{part}` — не имя поля в пути `{text}`");
    let mut out = Vec::new();
    if text.is_empty() || text == "." {
        return Ok(out);
    }
    for part in text.split('.') {
        let (name, mut rest) = part.split_at(part.find('[').unwrap_or(part.len()));
        if !name.is_empty() {
            let first = name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_');
            if !first || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Err(bad(name));
            }
            out.push(Seg::Field(snake(name).into()));
        } else if rest.is_empty() {
            return Err(bad(part));
        }
        while let Some(inner) = rest.strip_prefix('[') {
            let (index, tail) = inner.split_once(']').ok_or_else(|| bad(part))?;
            out.push(Seg::Index(index.trim().parse().map_err(|_| bad(index))?));
            rest = tail;
        }
        if !rest.is_empty() {
            return Err(bad(part));
        }
    }
    Ok(out)
}

/// Делит по запятым верхнего уровня: внутри вложенных `{}` и кавычек запятые не считаются.
fn split_arguments(text: &str) -> Vec<&str> {
    let (mut depth, mut quote, mut start) = (0, false, 0);
    let mut out = Vec::new();
    for (i, c) in text.char_indices() {
        match c {
            '\'' => quote = !quote,
            '{' if !quote => depth += 1,
            '}' if !quote => depth -= 1,
            ',' if !quote && depth == 0 => {
                out.push(text[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = text[start..].trim();
    if !last.is_empty() || !out.is_empty() {
        out.push(last);
    }
    out
}

fn argument_name(text: &str) -> &str {
    // `{StaticResource X}` там, где нужно просто имя.
    let inner = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(text);
    inner.strip_prefix("StaticResource").unwrap_or(inner).trim().trim_matches('\'')
}

fn binding(text: &str) -> Result<Binding, String> {
    let mut out = Binding {
        path: Vec::new(),
        negate: false,
        mode: Mode::Default,
        source: Source::DataContext,
        converter: None,
        parameter: None,
        format: None,
        fallback: None,
        on_lost_focus: false,
    };
    for (i, part) in split_arguments(text).into_iter().enumerate() {
        let (name, value) = match part.split_once('=') {
            Some((name, value)) if !name.contains(['{', '\'', '[']) => (name.trim(), value.trim()),
            _ if i == 0 => ("Path", part),
            _ => return Err(format!("`{part}` — ожидалось Имя=Значение")),
        };
        let plain = value.trim_matches('\'');
        match name {
            "Path" => {
                let path = plain.strip_prefix('!').inspect(|_| out.negate = true).unwrap_or(plain);
                // Запись Avalonia: #Имя.Свойство.
                if let Some(rest) = path.strip_prefix('#') {
                    let (element, path) = rest.split_once('.').unwrap_or((rest, ""));
                    out.source = Source::Element(element.into());
                    out.path = parse_path(path)?;
                } else {
                    out.path = parse_path(path)?;
                }
            }
            "Mode" => {
                out.mode = match plain {
                    "OneWay" => Mode::OneWay,
                    "TwoWay" => Mode::TwoWay,
                    "OneTime" => Mode::OneTime,
                    "Default" => Mode::Default,
                    _ => return Err(format!("Mode={plain}: можно OneWay, TwoWay, OneTime")),
                }
            }
            "ElementName" => out.source = Source::Element(plain.into()),
            "RelativeSource" => {
                let inner = value.trim_start_matches('{').trim_end_matches('}').trim();
                let inner = inner.strip_prefix("RelativeSource").unwrap_or(inner).trim();
                let inner = inner.strip_prefix("Mode=").unwrap_or(inner);
                let ancestor = inner.split(',').find_map(|p| {
                    let (name, ty) = p.split_once('=')?;
                    name.trim().ends_with("AncestorType").then(|| ty.trim())
                });
                out.source = match (inner, ancestor) {
                    ("Self", _) => Source::Itself,
                    ("TemplatedParent", _) => Source::TemplatedParent,
                    (_, Some(ty)) => {
                        let ty = ty.trim_start_matches("{x:Type").trim_end_matches('}').trim();
                        Source::Ancestor(
                            T::find(ty).ok_or_else(|| format!("неизвестный тип `{ty}`"))?,
                        )
                    }
                    _ => {
                        return Err(format!(
                            "RelativeSource `{inner}`: можно Self, TemplatedParent, AncestorType=Тип"
                        ));
                    }
                };
            }
            "Converter" => out.converter = Some(argument_name(value).into()),
            "ConverterParameter" => out.parameter = Some(plain.into()),
            "StringFormat" => out.format = Some(plain.strip_prefix("{}").unwrap_or(plain).into()),
            "FallbackValue" | "TargetNullValue" => out.fallback = Some(plain.into()),
            "UpdateSourceTrigger" => match plain {
                "LostFocus" => out.on_lost_focus = true,
                "PropertyChanged" | "Default" => out.on_lost_focus = false,
                _ => {
                    return Err(format!(
                        "UpdateSourceTrigger={plain}: можно PropertyChanged, LostFocus"
                    ));
                }
            },
            _ => return Err(format!("у Binding нет параметра `{name}`")),
        }
    }
    Ok(out)
}

/// `{Binding …}`, `{StaticResource …}` и подобные; `None` — обычный текст.
pub fn parse_extension(text: &str) -> Option<Result<Extension, String>> {
    let trimmed = text.trim();
    // `{}` в начале отключает разбор: {}{0} — это текст {0}.
    if !trimmed.starts_with('{') || trimmed.starts_with("{}") {
        return None;
    }
    let Some(inner) = trimmed.strip_prefix('{').and_then(|t| t.strip_suffix('}')) else {
        return Some(Err("нет закрывающей скобки }".into()));
    };
    let inner = inner.trim();
    let (name, rest) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
    let rest = rest.trim();
    let key = |make: fn(Rc<str>) -> Extension| {
        let key = rest.strip_prefix("ResourceKey=").unwrap_or(rest).trim_matches('\'');
        if key.is_empty() { Err(format!("после {name} нужно имя")) } else { Ok(make(key.into())) }
    };
    Some(match name {
        "Binding" | "CompiledBinding" | "x:Bind" => {
            binding(rest).map(|b| Extension::Binding(Rc::new(b)))
        }
        "StaticResource" => key(Extension::Static),
        "DynamicResource" | "ThemeResource" => key(Extension::Dynamic),
        "TemplateBinding" => key(Extension::Template),
        "x:Null" => Ok(Extension::Null),
        "x:Type" => Ok(Extension::Literal(Literal::Text(rest.into()))),
        _ => Err(format!(
            "`{{{name}}}` не поддерживается; можно Binding, StaticResource, DynamicResource, TemplateBinding"
        )),
    })
}

/// Меняет ли это свойство сам пользователь (тогда привязка по умолчанию двусторонняя).
pub fn is_two_way(prop: Prop) -> bool {
    use crate::schema::p;
    [
        p::Text,
        p::Password,
        p::Document,
        p::IsChecked,
        p::IsOn,
        p::Value,
        p::SelectedIndex,
        p::IsDropDownOpen,
        p::IsSelected,
        p::IsExpanded,
        p::SelectedDate,
        p::SelectedTime,
        p::PickedColor,
        p::IsPaneOpen,
        p::IsOpen,
    ]
    .contains(&prop)
}

static COLORS: &[(&str, u32)] = &[
    ("Transparent", 0),
    ("AliceBlue", 0xf0f8ff),
    ("AntiqueWhite", 0xfaebd7),
    ("Aqua", 0x00ffff),
    ("Aquamarine", 0x7fffd4),
    ("Azure", 0xf0ffff),
    ("Beige", 0xf5f5dc),
    ("Bisque", 0xffe4c4),
    ("Black", 0x000000),
    ("BlanchedAlmond", 0xffebcd),
    ("Blue", 0x0000ff),
    ("BlueViolet", 0x8a2be2),
    ("Brown", 0xa52a2a),
    ("BurlyWood", 0xdeb887),
    ("CadetBlue", 0x5f9ea0),
    ("Chartreuse", 0x7fff00),
    ("Chocolate", 0xd2691e),
    ("Coral", 0xff7f50),
    ("CornflowerBlue", 0x6495ed),
    ("Cornsilk", 0xfff8dc),
    ("Crimson", 0xdc143c),
    ("Cyan", 0x00ffff),
    ("DarkBlue", 0x00008b),
    ("DarkCyan", 0x008b8b),
    ("DarkGoldenrod", 0xb8860b),
    ("DarkGray", 0xa9a9a9),
    ("DarkGreen", 0x006400),
    ("DarkKhaki", 0xbdb76b),
    ("DarkMagenta", 0x8b008b),
    ("DarkOliveGreen", 0x556b2f),
    ("DarkOrange", 0xff8c00),
    ("DarkOrchid", 0x9932cc),
    ("DarkRed", 0x8b0000),
    ("DarkSalmon", 0xe9967a),
    ("DarkSeaGreen", 0x8fbc8f),
    ("DarkSlateBlue", 0x483d8b),
    ("DarkSlateGray", 0x2f4f4f),
    ("DarkTurquoise", 0x00ced1),
    ("DarkViolet", 0x9400d3),
    ("DeepPink", 0xff1493),
    ("DeepSkyBlue", 0x00bfff),
    ("DimGray", 0x696969),
    ("DodgerBlue", 0x1e90ff),
    ("Firebrick", 0xb22222),
    ("FloralWhite", 0xfffaf0),
    ("ForestGreen", 0x228b22),
    ("Fuchsia", 0xff00ff),
    ("Gainsboro", 0xdcdcdc),
    ("GhostWhite", 0xf8f8ff),
    ("Gold", 0xffd700),
    ("Goldenrod", 0xdaa520),
    ("Gray", 0x808080),
    ("Green", 0x008000),
    ("GreenYellow", 0xadff2f),
    ("Honeydew", 0xf0fff0),
    ("HotPink", 0xff69b4),
    ("IndianRed", 0xcd5c5c),
    ("Indigo", 0x4b0082),
    ("Ivory", 0xfffff0),
    ("Khaki", 0xf0e68c),
    ("Lavender", 0xe6e6fa),
    ("LavenderBlush", 0xfff0f5),
    ("LawnGreen", 0x7cfc00),
    ("LemonChiffon", 0xfffacd),
    ("LightBlue", 0xadd8e6),
    ("LightCoral", 0xf08080),
    ("LightCyan", 0xe0ffff),
    ("LightGoldenrodYellow", 0xfafad2),
    ("LightGray", 0xd3d3d3),
    ("LightGreen", 0x90ee90),
    ("LightPink", 0xffb6c1),
    ("LightSalmon", 0xffa07a),
    ("LightSeaGreen", 0x20b2aa),
    ("LightSkyBlue", 0x87cefa),
    ("LightSlateGray", 0x778899),
    ("LightSteelBlue", 0xb0c4de),
    ("LightYellow", 0xffffe0),
    ("Lime", 0x00ff00),
    ("LimeGreen", 0x32cd32),
    ("Linen", 0xfaf0e6),
    ("Magenta", 0xff00ff),
    ("Maroon", 0x800000),
    ("MediumAquamarine", 0x66cdaa),
    ("MediumBlue", 0x0000cd),
    ("MediumOrchid", 0xba55d3),
    ("MediumPurple", 0x9370db),
    ("MediumSeaGreen", 0x3cb371),
    ("MediumSlateBlue", 0x7b68ee),
    ("MediumSpringGreen", 0x00fa9a),
    ("MediumTurquoise", 0x48d1cc),
    ("MediumVioletRed", 0xc71585),
    ("MidnightBlue", 0x191970),
    ("MintCream", 0xf5fffa),
    ("MistyRose", 0xffe4e1),
    ("Moccasin", 0xffe4b5),
    ("NavajoWhite", 0xffdead),
    ("Navy", 0x000080),
    ("OldLace", 0xfdf5e6),
    ("Olive", 0x808000),
    ("OliveDrab", 0x6b8e23),
    ("Orange", 0xffa500),
    ("OrangeRed", 0xff4500),
    ("Orchid", 0xda70d6),
    ("PaleGoldenrod", 0xeee8aa),
    ("PaleGreen", 0x98fb98),
    ("PaleTurquoise", 0xafeeee),
    ("PaleVioletRed", 0xdb7093),
    ("PapayaWhip", 0xffefd5),
    ("PeachPuff", 0xffdab9),
    ("Peru", 0xcd853f),
    ("Pink", 0xffc0cb),
    ("Plum", 0xdda0dd),
    ("PowderBlue", 0xb0e0e6),
    ("Purple", 0x800080),
    ("Red", 0xff0000),
    ("RosyBrown", 0xbc8f8f),
    ("RoyalBlue", 0x4169e1),
    ("SaddleBrown", 0x8b4513),
    ("Salmon", 0xfa8072),
    ("SandyBrown", 0xf4a460),
    ("SeaGreen", 0x2e8b57),
    ("SeaShell", 0xfff5ee),
    ("Sienna", 0xa0522d),
    ("Silver", 0xc0c0c0),
    ("SkyBlue", 0x87ceeb),
    ("SlateBlue", 0x6a5acd),
    ("SlateGray", 0x708090),
    ("Snow", 0xfffafa),
    ("SpringGreen", 0x00ff7f),
    ("SteelBlue", 0x4682b4),
    ("Tan", 0xd2b48c),
    ("Teal", 0x008080),
    ("Thistle", 0xd8bfd8),
    ("Tomato", 0xff6347),
    ("Turquoise", 0x40e0d0),
    ("Violet", 0xee82ee),
    ("Wheat", 0xf5deb3),
    ("White", 0xffffff),
    ("WhiteSmoke", 0xf5f5f5),
    ("Yellow", 0xffff00),
    ("YellowGreen", 0x9acd32),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::p;

    #[test]
    fn literals() {
        assert_eq!(parse_color("#1234"), Some(0x11223344));
        assert_eq!(parse_color("cornflowerblue"), Some(0xff6495ed));
        assert_eq!(parse_color("transparent"), Some(0));
        assert_eq!(parse_literal(Kind::Thickness, "4,8"), Ok(Literal::Thickness([4.0, 8.0, 4.0, 8.0])));
        assert!(parse_literal(Kind::Thickness, "4,8,1").is_err());
        let lengths = [GridLength::Auto, GridLength::Star(1.0), GridLength::Star(2.0), GridLength::Pixels(40.0)];
        assert_eq!(parse_literal(Kind::GridLengths, "Auto, *,2* 40"), Ok(Literal::GridLengths(lengths.into())));
        assert_eq!(parse_literal(Kind::FontWeight, "SemiBold"), Ok(Literal::Number(600.0)));
        assert!(parse_literal(Kind::Transform, "translate(4, 0) rotate(15)").is_ok());
        assert_eq!(snake("NameBox"), "name_box");
        assert_eq!(snake("HTMLText2D"), "html_text2_d");
        assert_eq!(snake("save_click"), "save_click");
        assert!(is_two_way(p::Text) && !is_two_way(p::Content));
    }

    #[test]
    fn bindings() {
        let parse = |t| match parse_extension(t).unwrap() {
            Ok(Extension::Binding(b)) => (*b).clone(),
            other => panic!("{other:?}"),
        };
        let b = parse("{Binding User.Names[2], Mode=TwoWay, StringFormat='{}{0:F1}, шт.'}");
        assert_eq!(b.path, [Seg::Field("user".into()), Seg::Field("names".into()), Seg::Index(2)]);
        assert_eq!((b.mode, b.format.as_deref()), (Mode::TwoWay, Some("{0:F1}, шт.")));
        assert!(parse("{Binding}").path.is_empty());
        assert!(parse("{Binding !IsBusy}").negate);
        assert_eq!(parse("{Binding #Box.Text}").source, Source::Element("Box".into()));
        let b = parse("{Binding Tag, RelativeSource={RelativeSource AncestorType=ListBox}}");
        assert_eq!(b.source, Source::Ancestor(T::ListBox));
        assert!(parse_extension("{Binding Path=1a}").unwrap().is_err());
        assert!(parse_extension("{Bind X}").unwrap().is_err());
        assert!(parse_extension("{}{0}").is_none());
    }
}
