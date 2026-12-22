//! Подсказки при наборе разметки. Текст в этот момент почти всегда недописан, поэтому место
//! курсора ищется прямо по тексту, без полного разбора.

use crate::{
    schema::{EVENTS, Event, Kind, PROPS, T, find_prop},
    value::{color_names, snake, weight_names},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    /// Что вставить. `|` — где останется курсор.
    pub insert: String,
    pub doc: String,
    pub kind: CompletionKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionKind {
    Element,
    Property,
    Event,
    Value,
    Resource,
    Field,
}

/// То, что известно только проекту.
#[derive(Clone, Debug, Default)]
pub struct Project {
    /// Имена ресурсов.
    pub resources: Vec<String>,
    /// Поля модели и её команды.
    pub fields: Vec<String>,
    pub commands: Vec<String>,
    /// Методы структуры окна.
    pub methods: Vec<String>,
    /// Имена элементов.
    pub names: Vec<String>,
}

/// Где стоит курсор.
#[derive(Debug, PartialEq)]
enum Place<'a> {
    /// Имя тега после `<`.
    Tag(&'a str),
    /// Имя атрибута в теге.
    Attribute { tag: &'a str, start: &'a str, used: Vec<&'a str> },
    /// Значение атрибута.
    Value { tag: &'a str, attribute: &'a str, start: &'a str },
    Text,
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

fn place(before: &str) -> Place<'_> {
    // Начало тега — последний `<` вне кавычек; кавычка с `<` внутри уже ошибка.
    let Some(open) = before.rfind('<') else { return Place::Text };
    let inner = &before[open + 1..];
    if inner.starts_with('!') || inner.starts_with('?') {
        return Place::Text;
    }
    let name_end = inner.find(|c| !is_name(c)).unwrap_or(inner.len());
    if name_end == inner.len() {
        return Place::Tag(inner);
    }
    let tag = &inner[..name_end];
    if tag.is_empty() {
        return if inner.starts_with('/') { Place::Tag(inner) } else { Place::Text };
    }
    let mut rest = &inner[name_end..];
    let mut used = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return Place::Attribute { tag, start: "", used };
        }
        if rest.starts_with('>') || rest.starts_with("/>") {
            return Place::Text;
        }
        let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        if end == rest.len() {
            return Place::Attribute { tag, start: rest, used };
        }
        if end == 0 {
            return Place::Text;
        }
        let attribute = &rest[..end];
        used.push(attribute);
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=').map(str::trim_start) else { continue };
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            return Place::Text;
        };
        match value[1..].find(quote) {
            Some(close) => rest = &value[1 + close + 1..],
            None => return Place::Value { tag, attribute, start: &value[1..] },
        }
    }
}

/// Открытые теги от внешнего к внутреннему.
fn open_tags(before: &str) -> Vec<&str> {
    let mut open = Vec::new();
    let mut rest = before;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let closing = rest.starts_with('/');
        let body = rest.trim_start_matches('/');
        let name = &body[..body.find(|c| !is_name(c)).unwrap_or(body.len())];
        // Конец тега — `>` вне кавычек.
        let mut quote = None;
        let mut end = None;
        for (k, c) in body.char_indices() {
            match (quote, c) {
                (None, '"' | '\'') => quote = Some(c),
                (Some(q), c) if q == c => quote = None,
                (None, '>') => {
                    end = Some(k);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        if closing {
            if let Some(at) = open.iter().rposition(|n| *n == name) {
                open.truncate(at);
            }
        } else if !name.is_empty() && !body[..end].ends_with('/') {
            open.push(name);
        }
        rest = &body[end + 1..];
    }
    open
}

fn item(label: &str, insert: impl Into<String>, doc: &str, kind: CompletionKind) -> Completion {
    Completion { label: label.to_owned(), insert: insert.into(), doc: doc.to_owned(), kind }
}

/// Какие подсказки показать и сколько байтов перед курсором они заменят.
pub fn complete(text: &str, offset: usize, project: &Project) -> (Vec<Completion>, usize) {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &text[..offset];
    let (all, start) = match place(before) {
        Place::Text => return (Vec::new(), 0),
        Place::Tag(start) => (tags(before, start), start),
        Place::Attribute { tag, start, used } => (attributes(before, tag, &used), start),
        Place::Value { tag, attribute, start } => {
            let (all, start) = values(before, tag, attribute, start, project);
            (all, start)
        }
    };
    let wanted = start.to_lowercase();
    // Сначала то, что начинается с набранного, затем содержащее его.
    let mut found: Vec<Completion> =
        all.into_iter().filter(|c| c.label.to_lowercase().contains(&wanted)).collect();
    found.sort_by_key(|c| !c.label.to_lowercase().starts_with(&wanted));
    (found, start.len())
}

fn tags(before: &str, start: &str) -> Vec<Completion> {
    use CompletionKind::{Element, Property};
    let open = open_tags(&before[..before.len() - start.len() - 1]);
    let parent = open.last().copied();
    let mut out = Vec::new();
    if let Some(name) = start.strip_prefix('/') {
        return match parent {
            Some(parent) if parent.starts_with(name) => {
                vec![item(&format!("/{parent}"), format!("/{parent}>"), "Закрыть тег.", Element)]
            }
            _ => Vec::new(),
        };
    }
    if let Some(parent) = parent {
        let object = |names: &[&str]| -> Vec<Completion> {
            names.iter().map(|n| item(n, format!("{n} |"), "", Element)).collect()
        };
        match parent {
            p if p.ends_with(".Triggers") => return object(&["Trigger", "MultiTrigger", "DataTrigger"]),
            "Trigger" | "DataTrigger" | "Style" | "Style.Setters" => {
                let mut all = object(&["Setter"]);
                if parent == "Style" {
                    all.push(item("Style.Triggers", "Style.Triggers>|</Style.Triggers>", "", Property));
                }
                return all;
            }
            "MultiTrigger" => return object(&["Condition", "Setter"]),
            p if p.ends_with("GradientBrush") => return object(&["GradientStop"]),
            p if p.ends_with(".Transitions") => {
                return object(&["BrushTransition", "DoubleTransition", "ThicknessTransition", "TransformTransition"]);
            }
            p if p.ends_with(".RowDefinitions") => return object(&["RowDefinition"]),
            p if p.ends_with(".ColumnDefinitions") => return object(&["ColumnDefinition"]),
            p if p.ends_with(".Resources") || p == "ResourceDictionary" => {
                out.extend(object(&[
                    "Style",
                    "SolidColorBrush",
                    "LinearGradientBrush",
                    "DataTemplate",
                    "HierarchicalDataTemplate",
                    "ControlTemplate",
                    "ResourceDictionary",
                ]));
                if p == "ResourceDictionary" {
                    for name in ["MergedDictionaries", "ThemeDictionaries"] {
                        let full = format!("ResourceDictionary.{name}");
                        out.push(item(&full, format!("{full}>|</{full}>"), "", Property));
                    }
                }
                return out;
            }
            "Setter.Value" => return object(&["ControlTemplate", "DataTemplate", "LinearGradientBrush"]),
            "DataGrid.Columns" => {
                for ty in T::ALL.iter().filter(|t| t.is(T::DataGridColumn) && t.def().creatable) {
                    let def = ty.def();
                    out.push(item(def.name, format!("{} |/>", def.name), def.doc, Element));
                }
                return out;
            }
            _ => {}
        }
        if let Some(ty) = T::find(parent) {
            // Свойства отдельным тегом: <Grid.RowDefinitions>.
            for (i, d) in PROPS.iter().enumerate() {
                let nested = matches!(
                    d.kind,
                    Kind::GridLengths
                        | Kind::Transitions
                        | Kind::Resources
                        | Kind::Brush
                        | Kind::Object
                        | Kind::DataTemplate
                        | Kind::ControlTemplate
                );
                if (nested || i as u16 == crate::schema::p::Columns) && !d.attached && crate::schema::has_prop(ty, i as u16) {
                    let full = format!("{parent}.{}", d.name);
                    out.push(item(&full, format!("{full}>|</{full}>"), d.doc, Property));
                }
            }
        }
    }
    for ty in T::ALL.iter().filter(|t| t.def().creatable && **t != T::Window || open.is_empty()) {
        let def = ty.def();
        if !def.creatable || ty.is(T::DataGridColumn) {
            continue;
        }
        let holds = def.content.is_some() && !ty.is(T::TextBlock) && !ty.is(T::ButtonBase) && !ty.is(T::TextBox);
        let insert = if holds { format!("{0}>|</{0}>", def.name) } else { format!("{} |/>", def.name) };
        out.push(item(def.name, insert, def.doc, Element));
    }
    // Более частые элементы — раньше свойств.
    out.sort_by_key(|c| c.kind != Element);
    out
}

fn attributes(before: &str, tag: &str, used: &[&str]) -> Vec<Completion> {
    let known: Option<&[(&str, &str)]> = match tag {
        "Setter" => Some(&[("Property", ""), ("Value", ""), ("TargetName", "Часть шаблона.")]),
        "Trigger" | "Condition" => {
            Some(&[("Property", ""), ("Value", ""), ("SourceName", ""), ("Binding", "Данные модели.")])
        }
        "DataTrigger" => Some(&[("Binding", ""), ("Value", "")]),
        "Style" => Some(&[("TargetType", ""), ("x:Key", "Имя ресурса."), ("BasedOn", "Стиль-основа.")]),
        "ControlTemplate" => Some(&[("TargetType", ""), ("x:Key", "")]),
        "HierarchicalDataTemplate" => Some(&[
            ("ItemsSource", "Поле с вложенными строками: {Binding Children}."),
            ("x:DataType", "Тип данных для проверки привязок."),
            ("x:Key", ""),
        ]),
        "DataTemplate" => Some(&[("x:DataType", "Тип данных для проверки привязок."), ("x:Key", "")]),
        "SolidColorBrush" => Some(&[("x:Key", ""), ("Color", ""), ("Opacity", "")]),
        "LinearGradientBrush" => Some(&[("x:Key", ""), ("StartPoint", ""), ("EndPoint", "")]),
        "GradientStop" => Some(&[("Offset", "Место от 0 до 1."), ("Color", "")]),
        "RowDefinition" => Some(&[("Height", "Auto, *, 2*, 40")]),
        "ColumnDefinition" => Some(&[("Width", "Auto, *, 2*, 40")]),
        "ResourceDictionary" => Some(&[("Source", "Файл со словарём."), ("x:Key", "")]),
        t if t.ends_with("Transition") => {
            Some(&[("Property", "Что менять плавно."), ("Duration", "0:0:0.2"), ("Delay", "")])
        }
        _ => None,
    };
    let quoted = |name: &str| format!("{name}=\"|\"");
    if let Some(known) = known {
        return known
            .iter()
            .filter(|(n, _)| !used.contains(n))
            .map(|(n, doc)| item(n, quoted(n), doc, CompletionKind::Property))
            .collect();
    }
    let ty = T::find(tag).unwrap_or(T::UserControl);
    let mut out = Vec::new();
    for d in PROPS {
        let simple = !matches!(d.kind, Kind::Children | Kind::Resources | Kind::Transitions);
        if !d.attached && simple && d.owners.iter().any(|&o| ty.is(o)) && !used.contains(&d.name) {
            out.push(item(d.name, quoted(d.name), d.doc, CompletionKind::Property));
        }
    }
    for e in EVENTS.iter().filter(|e| e.owners.iter().any(|&o| ty.is(o)) && !used.contains(&e.name)) {
        out.push(item(e.name, quoted(e.name), e.doc, CompletionKind::Event));
    }
    // Свойства, которые даёт внешняя панель: Grid.Row внутри Grid.
    let open = open_tags(&before[..before.rfind('<').unwrap_or(0)]);
    if let Some(parent) = open.iter().rev().find_map(|n| T::find(n)) {
        for d in PROPS.iter().filter(|d| d.attached && d.owners.iter().any(|&o| parent.is(o))) {
            let full = format!("{}.{}", d.owners[0].name(), d.name);
            if !used.contains(&full.as_str()) {
                out.insert(0, item(&full, quoted(&full), d.doc, CompletionKind::Property));
            }
        }
    }
    for (name, doc) in [("x:Name", "Имя: появится поле в структуре."), ("x:Key", "Имя ресурса.")] {
        if !used.contains(&name) {
            out.push(item(name, quoted(name), doc, CompletionKind::Property));
        }
    }
    out
}

fn values<'a>(
    before: &str,
    tag: &str,
    attribute: &str,
    start: &'a str,
    project: &Project,
) -> (Vec<Completion>, &'a str) {
    use CompletionKind::{Element, Field, Property, Value};
    if let Some(open) = start.rfind('{').filter(|&i| !start[i..].contains('}')) {
        return extension(before, &start[open + 1..], project, attribute);
    }
    let list = |names: &mut dyn Iterator<Item = &'static str>| -> Vec<Completion> {
        names.map(|n| item(n, n, "", Value)).collect()
    };
    let types = || T::ALL.iter().map(|t| item(t.name(), t.name(), t.def().doc, Element)).collect();
    match (tag, attribute) {
        (_, "TargetType") => return (types(), start),
        ("Setter" | "Trigger" | "Condition", "Property") => {
            let ty = target_type(before).unwrap_or(T::Control);
            let props = PROPS.iter().filter(|d| !d.attached && d.owners.iter().any(|&o| ty.is(o)));
            return (props.map(|d| item(d.name, d.name, d.doc, Property)).collect(), start);
        }
        (t, "Property") if t.ends_with("Transition") => {
            let smooth = |k: Kind| {
                matches!(k, Kind::Brush | Kind::Number | Kind::Length | Kind::Thickness | Kind::CornerRadius | Kind::Transform)
            };
            let props = PROPS.iter().filter(|d| !d.attached && smooth(d.kind));
            return (props.map(|d| item(d.name, d.name, d.doc, Property)).collect(), start);
        }
        (_, "Color") => return (list(&mut color_names()), start),
        _ => {}
    }
    let ty = T::find(tag).unwrap_or(T::UserControl);
    if Event::find(ty, attribute).is_some() {
        return (project.methods.iter().map(|m| item(m, m, "", Field)).collect(), start);
    }
    // У Setter вид значения задаёт соседний атрибут Property.
    let prop = if attribute == "Value" && matches!(tag, "Setter" | "Trigger" | "Condition") {
        let own = &before[before.rfind('<').unwrap_or(0)..];
        let name = own.split("Property=\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("");
        PROPS.iter().position(|d| d.name == name).map(|i| i as u16)
    } else {
        find_prop(ty, attribute)
    };
    let Some(def) = prop.and_then(|p| PROPS.get(p as usize)) else { return (Vec::new(), start) };
    let mut out = match def.kind {
        Kind::Bool => list(&mut ["True", "False"].into_iter()),
        Kind::Enum(names) => list(&mut names.iter().copied()),
        Kind::FontWeight => list(&mut weight_names()),
        Kind::Length => list(&mut ["Auto"].into_iter()),
        _ => Vec::new(),
    };
    for name in ["Binding", "StaticResource", "DynamicResource", "TemplateBinding"] {
        out.push(item(&format!("{{{name}}}"), format!("{{{name} |}}"), "", Value));
    }
    if def.kind == Kind::Brush {
        out.extend(list(&mut color_names()));
    }
    (out, start)
}

/// Тип из ближайшего открытого `TargetType`.
fn target_type(before: &str) -> Option<T> {
    let i = before.rfind("TargetType=\"")?;
    let rest = &before[i + 12..];
    T::find(rest[..rest.find('"')?].trim_start_matches("{x:Type").trim_end_matches('}').trim())
}

/// Внутри `{…}`.
fn extension<'a>(
    before: &str,
    inner: &'a str,
    project: &Project,
    attribute: &str,
) -> (Vec<Completion>, &'a str) {
    use CompletionKind::{Field, Property, Resource, Value};
    let Some((name, rest)) = inner.split_once(' ') else {
        let all = ["Binding", "StaticResource", "DynamicResource", "TemplateBinding"];
        return (all.iter().map(|n| item(n, format!("{n} |"), "", Value)).collect(), inner);
    };
    let last = rest.rsplit([',', ' ', '!']).next().unwrap_or(rest);
    let named = |names: &[String], kind| names.iter().map(|n| item(n, n.as_str(), "", kind)).collect::<Vec<_>>();
    match name {
        "StaticResource" | "DynamicResource" | "ThemeResource" => {
            (named(&project.resources, Resource), last)
        }
        "TemplateBinding" => {
            let ty = target_type(before).unwrap_or(T::Control);
            let props = PROPS.iter().filter(|d| !d.attached && d.owners.iter().any(|&o| ty.is(o)));
            (props.map(|d| item(d.name, d.name, d.doc, Property)).collect(), last)
        }
        "Binding" => {
            if let Some((parameter, value)) = last.split_once('=') {
                let options: &[&str] = match parameter {
                    "Mode" => &["OneWay", "TwoWay", "OneTime"],
                    "UpdateSourceTrigger" => &["PropertyChanged", "LostFocus"],
                    "Converter" => &["Not", "Equals", "BoolToVisibility", "IsNull", "IsNotNull", "ToUpper", "ToLower"],
                    "ElementName" => return (named(&project.names, Field), value),
                    _ => &[],
                };
                return (options.iter().map(|n| item(n, *n, "", Value)).collect(), value);
            }
            if rest.contains(',') {
                let all = ["Mode", "ElementName", "Converter", "ConverterParameter", "StringFormat", "FallbackValue", "UpdateSourceTrigger"];
                return (all.iter().map(|n| item(n, format!("{n}=|"), "", Property)).collect(), last);
            }
            let source = if attribute == "Command" { &project.commands } else { &project.fields };
            // В разметке принято писать имена с заглавной.
            let names = source.iter().map(|n| pascal(n)).collect::<Vec<_>>();
            (named(&names, Field), last)
        }
        _ => (Vec::new(), last),
    }
}

/// `user_name` → `UserName`: обратное к [`snake`].
pub fn pascal(name: &str) -> String {
    let out: String = name
        .split('_')
        .flat_map(|part| {
            let mut chars = part.chars();
            chars.next().into_iter().flat_map(char::to_uppercase).chain(chars)
        })
        .collect();
    // Если обратно не получается то же имя, пишем как в Rust.
    if snake(&out) == name { out } else { name.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Подсказки в месте знака `^`.
    fn at(text: &str) -> Vec<String> {
        let project = Project {
            resources: vec!["TitleStyle".into()],
            fields: vec!["user_name".into(), "age".into()],
            commands: vec!["save".into()],
            methods: vec!["save_click".into()],
            names: vec!["Box".into()],
        };
        let offset = text.find('^').unwrap();
        let (found, _) = complete(&text.replace('^', ""), offset, &project);
        found.into_iter().map(|c| c.label).collect()
    }

    #[test]
    fn suggestions_depend_on_the_place() {
        assert_eq!(at("<Window><Gri^")[0], "Grid");
        assert!(at("<Grid><^").contains(&"Grid.RowDefinitions".to_owned()));
        assert_eq!(at("<Grid><Button/></^"), ["/Grid"]);
        assert!(at("<Grid><Button Cl^/></Grid>").contains(&"Click".to_owned()));
        assert!(at("<Grid><Button ^").contains(&"Grid.Row".to_owned()));
        assert!(!at("<Grid><Button Content='x' ^").contains(&"Content".to_owned()));
        assert_eq!(at("<Button HorizontalAlignment=\"C^"), ["Center", "Stretch", "{StaticResource}", "{DynamicResource}"]);
        assert_eq!(at("<Button Click=\"^"), ["save_click"]);
        assert_eq!(at("<TextBlock Text=\"{Binding U^"), ["UserName"]);
        assert_eq!(at("<Button Command=\"{Binding ^"), ["Save"]);
        assert_eq!(at("<TextBlock Style=\"{StaticResource T^"), ["TitleStyle"]);
        assert!(at("<TextBox Text=\"{Binding Age, Mode=T^").starts_with(&["TwoWay".to_owned()]));
        assert!(at("<Style TargetType=\"Slider\"><Setter Property=\"^").contains(&"StepFrequency".to_owned()));
        assert_eq!(at("<Style TargetType=\"Button\"><Setter Property=\"IsEnabled\" Value=\"T^")[0], "True");
        assert_eq!(at("<Grid>текст^"), Vec::<String>::new());
        assert_eq!(pascal("user_name"), "UserName");
    }
}
