//! Проверенная разметка: теги и атрибуты уже превращены в типы, свойства и значения.

use std::rc::Rc;

use crate::{
    schema::{Event, Kind, PROPS, Prop, T, find_prop, p},
    value::{Binding, BrushLiteral, Extension, GridLength, Literal, Source, TransformStep, parse_color, parse_extension, parse_grid_length, parse_literal, snake},
    xml::{self, Attribute, Content, Error, Pos, Tag},
};

/// Ошибка с именем файла: `main_window.xaml:3:5: …`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileError {
    pub file: Rc<str>,
    pub error: Error,
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.error)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Literal(Literal),
    Null,
    Static(Rc<str>),
    Dynamic(Rc<str>),
    Binding(Rc<Binding>),
    /// Свойство контрола, которому принадлежит шаблон.
    Template(Prop),
    Object(Object),
    Children(Rc<[Rc<Element>]>),
    Transitions(Rc<[Transition]>),
    Resources(Rc<Dictionary>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    Element(Rc<Element>),
    Style(Rc<Style>),
    ControlTemplate(Rc<Template>),
    DataTemplate(Rc<Template>),
    Literal(Literal),
    /// Другое имя того же ресурса.
    Alias(Rc<str>),
    /// Цвет из ресурса с другой прозрачностью.
    Tint { key: Rc<str>, opacity: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub prop: Prop,
    /// Секунды.
    pub duration: f32,
    pub delay: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub prop: Prop,
    pub value: Expr,
    pub pos: Pos,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Handler {
    pub event: Event,
    /// Имя метода в Rust.
    pub method: Rc<str>,
    pub pos: Pos,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub ty: T,
    /// Номер в [`Context::users`] для своих контролов.
    pub user: Option<usize>,
    pub file: usize,
    pub pos: Pos,
    pub end: usize,
    pub name: Option<Rc<str>>,
    pub sets: Vec<Set>,
    pub handlers: Vec<Handler>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub target: T,
    pub based_on: Option<Expr>,
    pub setters: Vec<Set>,
    pub triggers: Vec<Trigger>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// Свойство элемента (или названной части шаблона) равно значению.
    Property { source: Option<Rc<str>>, prop: Prop, value: Literal },
    Data { binding: Rc<Binding>, value: Rc<str> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub conditions: Vec<Condition>,
    /// Имя части шаблона и что в ней поменять.
    pub setters: Vec<(Option<Rc<str>>, Set)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub target: T,
    pub root: Rc<Element>,
    pub triggers: Vec<Trigger>,
    /// Вложенные строки дерева: `HierarchicalDataTemplate ItemsSource="{Binding Children}"`.
    pub items: Option<Rc<Binding>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Name(Rc<str>),
    /// Стиль без имени — для всех элементов типа.
    Type(T),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dictionary {
    pub entries: Vec<(Key, Object, Pos)>,
    pub merged: Vec<Rc<Dictionary>>,
    pub light: Option<Rc<Dictionary>>,
    pub dark: Option<Rc<Dictionary>>,
}

/// Привязка, которую макрос проверит по типу модели.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub data_type: String,
    pub field: String,
    pub command: bool,
    pub pos: Pos,
}

/// Именованный элемент.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub name: String,
    pub ty: T,
    pub user: Option<usize>,
    pub pos: Pos,
}

#[derive(Debug)]
pub struct Document {
    pub file: usize,
    /// `x:Class` без пространства имён.
    pub class: Option<String>,
    pub data_type: Option<String>,
    /// Файл с данными для просмотра, `d:DataContext`.
    pub design_data: Option<String>,
    /// Для словаря ресурсов — пустой элемент со свойством `Resources`.
    pub root: Rc<Element>,
    pub names: Vec<Named>,
    pub handlers: Vec<Handler>,
    pub checks: Vec<Check>,
    /// Свои контролы, написанные прямо в этом файле: номера в [`Context::users`].
    pub used: Vec<usize>,
}

impl Document {
    pub fn dictionary(&self) -> Option<Rc<Dictionary>> {
        self.root.sets.iter().find_map(|s| match &s.value {
            Expr::Resources(d) => Some(d.clone()),
            _ => None,
        })
    }
}

/// Свой контрол, описанный в `.xaml`.
#[derive(Debug)]
pub struct UserType {
    pub name: String,
    /// Модуль Rust из `xmlns:local="using:crate::card"`.
    pub module: String,
    pub file: Rc<str>,
    /// Пусто, пока файл ещё разбирается или с ошибкой.
    pub document: Option<Rc<Document>>,
}

/// Своё свойство: `<x:Property Name="Title" Type="Text"/>`.
#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    pub user: usize,
    pub name: String,
    pub kind: Kind,
    pub default: Literal,
}

/// Отдаёт текст файла по пути.
type Read<'a> = Box<dyn Fn(&str) -> Option<String> + 'a>;

/// Общее для всех файлов программы.
pub struct Context<'a> {
    read: Read<'a>,
    pub files: Vec<Rc<str>>,
    pub users: Vec<UserType>,
    pub custom: Vec<Custom>,
    /// Картинки из всех файлов: путь, файл и место.
    pub assets: Vec<(String, Rc<str>, Pos)>,
    pub errors: Vec<FileError>,
    /// Файлы, которые разбираются прямо сейчас: по ним видно ссылки по кругу.
    stack: Vec<String>,
}

/// Состояние разбора одного файла.
struct Reader {
    file: usize,
    /// Псевдоним → модуль Rust.
    modules: Vec<(String, String)>,
    names: Vec<Named>,
    handlers: Vec<Handler>,
    checks: Vec<Check>,
    used: Vec<usize>,
    data_type: Option<String>,
    /// Тип, для которого пишется шаблон или стиль.
    target: Option<(T, Option<usize>)>,
    /// Внутри шаблона имена не становятся полями окна.
    in_template: bool,
}

fn error(pos: Pos, len: usize, message: impl Into<String>) -> Error {
    Error { pos, len, message: message.into() }
}

/// Самое похожее имя для подсказки «может быть».
fn similar<'a>(name: &str, all: impl Iterator<Item = &'a str>) -> String {
    let distance = |a: &str, b: &str| {
        let (a, b): (Vec<char>, Vec<char>) =
            (a.to_lowercase().chars().collect(), b.to_lowercase().chars().collect());
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.iter().enumerate() {
            let mut diagonal = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let next = (diagonal + usize::from(ca != cb)).min(row[j] + 1).min(row[j + 1] + 1);
                diagonal = std::mem::replace(&mut row[j + 1], next);
            }
        }
        row[b.len()]
    };
    all.map(|n| (distance(name, n), n))
        .min()
        .filter(|(d, n)| *d <= 2.max(n.chars().count() / 4))
        .map(|(_, n)| format!("; может быть, `{n}`?"))
        .unwrap_or_default()
}

/// Соединяет путь файла и ссылку из него.
pub fn join(from: &str, to: &str) -> String {
    let to = to.replace('\\', "/");
    let to = to.trim_start_matches("./");
    if to.starts_with('/') || to.contains(":/") {
        return to.to_owned();
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in to.split('/') {
        if part == ".." && parts.last().is_some_and(|p| *p != "..") {
            parts.pop();
        } else {
            parts.push(part);
        }
    }
    parts.join("/")
}

/// `0:0:0.2`, `0:0:1` или просто секунды.
fn seconds(text: &str) -> Option<f32> {
    text.split(':')
        .map(|p| p.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0))
        .try_fold(0.0, |all, part| Some(all * 60.0 + part?))
}

impl<'a> Context<'a> {
    /// `read` отдаёт текст файла по пути; пути разделяются знаком `/`.
    pub fn new(read: impl Fn(&str) -> Option<String> + 'a) -> Self {
        Self {
            read: Box::new(read),
            files: Vec::new(),
            users: Vec::new(),
            custom: Vec::new(),
            assets: Vec::new(),
            errors: Vec::new(),
            stack: Vec::new(),
        }
    }

    pub fn load(&mut self, path: &str) -> Option<Rc<Document>> {
        let problem = if self.stack.iter().any(|p| p == path) {
            "файл подключает сам себя, прямо или через другие"
        } else if let Some(text) = (self.read)(path) {
            return self.parse(path, &text);
        } else {
            "файл не читается"
        };
        let start = Pos { offset: 0, line: 1, column: 1 };
        self.errors.push(FileError { file: path.into(), error: error(start, 0, problem) });
        None
    }

    /// Разбирает текст. Ошибки складываются в [`errors`](Self::errors); `None` — разобрать не
    /// удалось совсем.
    pub fn parse(&mut self, path: &str, text: &str) -> Option<Rc<Document>> {
        self.stack.push(path.to_owned());
        let document = self.parse_file(path, text);
        self.stack.pop();
        document
    }

    fn parse_file(&mut self, path: &str, text: &str) -> Option<Rc<Document>> {
        let file = self.files.len();
        self.files.push(path.into());
        let tag = match xml::parse(text) {
            Ok(tag) => tag,
            Err(error) => {
                self.errors.push(FileError { file: path.into(), error });
                return None;
            }
        };
        let mut r = Reader {
            file,
            modules: Vec::new(),
            names: Vec::new(),
            handlers: Vec::new(),
            checks: Vec::new(),
            used: Vec::new(),
            data_type: None,
            target: None,
            in_template: false,
        };
        let mut class = None;
        let mut design_data = None;
        for a in &tag.attributes {
            if let Some(alias) = a.name.strip_prefix("xmlns:")
                && let Some(module) = a.value.strip_prefix("using:").or_else(|| a.value.strip_prefix("clr-namespace:"))
            {
                r.modules.push((alias.to_owned(), module.trim().replace('.', "::")));
            }
            match a.name.as_str() {
                "x:Class" => class = a.value.rsplit(['.', ':']).next().map(str::to_owned),
                "x:DataType" => r.data_type = Some(type_name(&a.value)),
                "d:DataContext" => design_data = Some(join(path, &a.value)),
                _ => {}
            }
        }
        let data_type = r.data_type.clone();
        let root = match tag.name.as_str() {
            "ResourceDictionary" | "Application" => {
                let dictionary = self.dictionary(&mut r, &tag);
                Rc::new(Element {
                    ty: T::FrameworkElement,
                    user: None,
                    file,
                    pos: tag.pos,
                    end: tag.end,
                    name: None,
                    sets: vec![Set { prop: p::Resources, value: Expr::Resources(Rc::new(dictionary)), pos: tag.pos }],
                    handlers: Vec::new(),
                })
            }
            _ => self.element(&mut r, &tag)?,
        };
        Some(Rc::new(Document {
            file,
            class,
            data_type,
            design_data,
            root,
            names: r.names,
            handlers: r.handlers,
            checks: r.checks,
            used: r.used,
        }))
    }

    fn fail(&mut self, r: &Reader, pos: Pos, len: usize, message: impl Into<String>) {
        let file = self.files[r.file].clone();
        self.errors.push(FileError { file, error: error(pos, len, message) });
    }

    /// Вид значения свойства, в том числе своего.
    pub fn kind(&self, prop: Prop) -> Kind {
        match PROPS.get(prop as usize) {
            Some(def) => def.kind,
            None => self.custom[(prop - p::FIRST_CUSTOM) as usize].kind,
        }
    }

    pub fn prop_name(&self, prop: Prop) -> &str {
        match PROPS.get(prop as usize) {
            Some(def) => def.name,
            None => &self.custom[(prop - p::FIRST_CUSTOM) as usize].name,
        }
    }

    pub fn find_prop(&self, ty: T, user: Option<usize>, name: &str) -> Option<Prop> {
        find_prop(ty, name).or_else(|| {
            let user = user?;
            self.custom
                .iter()
                .position(|c| c.user == user && c.name == name)
                .map(|i| p::FIRST_CUSTOM + i as Prop)
        })
    }

    /// Встроенный тип или свой контрол по тегу.
    fn resolve(&mut self, r: &Reader, name: &str, pos: Pos) -> Option<(T, Option<usize>)> {
        if let Some((alias, name)) = name.split_once(':') {
            let Some(module) = r.modules.iter().find(|m| m.0 == alias).map(|m| m.1.clone()) else {
                self.fail(r, pos, alias.len(), format!("нет xmlns:{alias}=\"using:модуль\""));
                return None;
            };
            return self.user(r, &module, name, pos).map(|(ty, i)| (ty, Some(i)));
        }
        match T::find(name) {
            Some(ty) if ty.def().creatable => Some((ty, None)),
            Some(ty) => {
                self.fail(r, pos, name.len(), format!("`{}` — общий предок, тегом его не пишут", ty.name()));
                None
            }
            None => {
                let hint = similar(name, T::ALL.iter().filter(|t| t.def().creatable).map(|t| t.name()));
                self.fail(r, pos, name.len(), format!("неизвестный элемент `{name}`{hint}"));
                None
            }
        }
    }

    /// Свой контрол `local:Card` — это `card.xaml` рядом с файлом, где он использован.
    fn user(&mut self, r: &Reader, module: &str, name: &str, pos: Pos) -> Option<(T, usize)> {
        let file = join(&self.files[r.file], &format!("{}.xaml", snake(name)));
        let index = match self.users.iter().position(|u| u.name == name && *u.file == *file) {
            Some(index) => {
                if self.stack.contains(&file) {
                    self.fail(r, pos, name.len(), format!("`{name}` содержит сам себя"));
                    return None;
                }
                index
            }
            None => {
                let index = self.users.len();
                self.users.push(UserType {
                    name: name.to_owned(),
                    module: module.to_owned(),
                    file: file.as_str().into(),
                    document: None,
                });
                if (self.read)(&file).is_none() {
                    // Контрол целиком на Rust: разметка о нём ничего не знает.
                    self.fail(r, pos, name.len(), format!("для `{name}` нет файла {file}"));
                    return None;
                }
                let document = self.load(&file);
                self.users[index].document = document;
                index
            }
        };
        Some((T::UserControl, index))
    }

    fn element(&mut self, r: &mut Reader, tag: &Tag) -> Option<Rc<Element>> {
        let (ty, user) = self.resolve(r, &tag.name, tag.pos)?;
        if let Some(user) = user
            && !r.used.contains(&user)
        {
            r.used.push(user);
        }
        let mut out = Element {
            ty,
            user,
            file: r.file,
            pos: tag.pos,
            end: tag.end,
            name: None,
            sets: Vec::new(),
            handlers: Vec::new(),
        };
        let outer_type = r.data_type.clone();
        // Тип данных и свои свойства нужны раньше остальных атрибутов.
        if let Some(a) = tag.attributes.iter().find(|a| a.name == "x:DataType") {
            r.data_type = Some(type_name(&a.value));
        } else if tag.attributes.iter().any(|a| a.name == "DataContext") {
            r.data_type = None;
        }
        for c in &tag.content {
            if let Content::Element(t) = c
                && t.name == "x:Members"
            {
                self.members(r, t);
            }
        }
        for a in &tag.attributes {
            match a.name.as_str() {
                "x:Name" | "Name" => self.name(r, &mut out, a),
                "DataContext" => {
                    // Привязка контекста отсчитывается от внешних данных.
                    let inner = std::mem::replace(&mut r.data_type, outer_type.clone());
                    self.attribute(r, &mut out, a);
                    r.data_type = inner;
                }
                "xmlns" | "x:Class" | "x:DataType" | "x:Key" => {}
                name if ["xmlns:", "d:", "mc:"].iter().any(|s| name.starts_with(s)) => {}
                _ => self.attribute(r, &mut out, a),
            }
        }
        self.content(r, tag, &mut out);
        r.data_type = outer_type;
        Some(Rc::new(out))
    }

    fn name(&mut self, r: &mut Reader, out: &mut Element, a: &Attribute) {
        let valid = a.value.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && a.value.chars().all(|c| c.is_alphanumeric() || c == '_');
        if !valid {
            self.fail(r, a.value_pos, a.value.len(), format!("`{}` не годится для имени", a.value));
            return;
        }
        out.name = Some(a.value.as_str().into());
        if r.in_template {
            return;
        }
        if r.names.iter().any(|n| snake(&n.name) == snake(&a.value)) {
            self.fail(r, a.value_pos, a.value.len(), format!("имя `{}` уже занято", a.value));
            return;
        }
        r.names.push(Named {
            name: a.value.clone(),
            ty: out.ty,
            user: out.user,
            pos: a.value_pos,
        });
    }

    fn members(&mut self, r: &Reader, tag: &Tag) {
        let own = self.files[r.file].clone();
        let Some(user) = self.users.iter().position(|u| u.file == own) else {
            // Файл открыт сам по себе (в просмотре), а не через внешний.
            let name = own.rsplit('/').next().unwrap_or(&own).trim_end_matches(".xaml").to_owned();
            self.users.push(UserType { name, module: String::new(), file: own, document: None });
            return self.members(r, tag);
        };
        for c in &tag.content {
            let Content::Element(t) = c else { continue };
            let get = |n: &str| t.attributes.iter().find(|a| a.name == n);
            let (Some(name), "x:Property") = (get("Name"), t.name.as_str()) else {
                self.fail(r, t.pos, t.name.len(), "ожидалось <x:Property Name=\"Имя\" Type=\"Text\"/>");
                continue;
            };
            let ty = get("Type").map_or("Text", |a| a.value.as_str());
            let kind = match ty.trim_start_matches("x:") {
                "Text" | "String" => Kind::Text,
                "Number" | "Double" | "Int32" => Kind::Number,
                "Bool" | "Boolean" => Kind::Bool,
                "Brush" => Kind::Brush,
                "Object" => Kind::Object,
                "Length" => Kind::Length,
                "Thickness" => Kind::Thickness,
                "Image" => Kind::Image,
                "Geometry" => Kind::Geometry,
                _ => {
                    self.fail(r, t.pos, t.name.len(), format!(
                        "тип `{ty}`: можно Text, Number, Bool, Brush, Object, Length, Thickness, Image, Geometry"
                    ));
                    continue;
                }
            };
            let default = match (get("Default"), kind) {
                (Some(a), _) => match parse_literal(kind, &a.value) {
                    Ok(value) => value,
                    Err(message) => {
                        self.fail(r, a.value_pos, a.value.len(), message);
                        continue;
                    }
                },
                (None, Kind::Number) => Literal::Number(0.0),
                (None, Kind::Length) => Literal::Number(f32::NAN),
                (None, Kind::Bool) => Literal::Bool(false),
                (None, Kind::Thickness) => Literal::Thickness([0.0; 4]),
                (None, Kind::Brush) => Literal::Brush(Rc::new(BrushLiteral::Solid(0))),
                (None, _) => Literal::Text("".into()),
            };
            if find_prop(T::UserControl, &name.value).is_some() {
                self.fail(r, name.value_pos, name.value.len(), format!("`{}` уже есть у UserControl", name.value));
                continue;
            }
            self.custom.push(Custom { user, name: name.value.clone(), kind, default });
        }
    }

    fn attribute(&mut self, r: &mut Reader, out: &mut Element, a: &Attribute) {
        if let Some(event) = Event::find(out.ty, &a.name) {
            let method = snake(a.value.trim());
            let valid = !method.is_empty()
                && method.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !method.starts_with(|c: char| c.is_numeric());
            if !valid {
                self.fail(r, a.value_pos, a.value.len(), "нужно имя метода, например save_click");
                return;
            }
            let handler = Handler { event, method: method.as_str().into(), pos: a.value_pos };
            r.handlers.push(handler.clone());
            out.handlers.push(handler);
            return;
        }
        let Some(prop) = self.find_prop(out.ty, out.user, &a.name) else {
            let hint = self.prop_hint(out.ty, &a.name);
            let name = out.user.map_or(out.ty.name().to_owned(), |u| self.users[u].name.clone());
            self.fail(r, a.pos, a.name.len(), format!("у `{name}` нет свойства `{}`{hint}", a.name));
            return;
        };
        if let Some(value) = self.value(r, prop, a) {
            self.set(r, out, prop, value, a.pos, a.name.len());
        }
    }

    fn prop_hint(&self, ty: T, name: &str) -> String {
        let props = PROPS.iter().filter(|d| !d.attached && d.owners.iter().any(|&o| ty.is(o))).map(|d| d.name);
        let events = crate::schema::EVENTS.iter().filter(|e| e.owners.iter().any(|&o| ty.is(o))).map(|e| e.name);
        similar(name, props.chain(events))
    }

    fn set(&mut self, r: &Reader, out: &mut Element, prop: Prop, value: Expr, pos: Pos, len: usize) {
        if out.sets.iter().any(|s| s.prop == prop) {
            let name = self.prop_name(prop).to_owned();
            self.fail(r, pos, len, format!("`{name}` задано дважды"));
            return;
        }
        out.sets.push(Set { prop, value, pos });
    }

    /// Значение атрибута для свойства.
    fn value(&mut self, r: &mut Reader, prop: Prop, a: &Attribute) -> Option<Expr> {
        let kind = self.kind(prop);
        let result = match parse_extension(&a.value) {
            None => {
                let text = a.value.strip_prefix("{}").unwrap_or(&a.value);
                if kind == Kind::Image && !text.trim().is_empty() {
                    let file = self.files[r.file].clone();
                    self.assets.push((join(&file, text.trim()), file, a.value_pos));
                }
                parse_literal(kind, text).map(Expr::Literal)
            }
            Some(Err(message)) => Err(message),
            Some(Ok(extension)) => match extension {
                Extension::Literal(l) => Ok(Expr::Literal(l)),
                Extension::Null => Ok(Expr::Null),
                Extension::Static(key) => Ok(Expr::Static(key)),
                Extension::Dynamic(key) => Ok(Expr::Dynamic(key)),
                Extension::Binding(b) => {
                    if kind == Kind::Binding && b.source != Source::DataContext {
                        self.fail(r, a.value_pos, a.value.len(), "столбец показывает поле строки: {Binding Поле}");
                    }
                    self.check(r, &b, kind == Kind::Command, a.value_pos);
                    Ok(Expr::Binding(b))
                }
                Extension::Template(name) => match r.target {
                    Some((ty, user)) => match self.find_prop(ty, user, &name) {
                        Some(prop) => Ok(Expr::Template(prop)),
                        None => Err(format!("у `{}` нет свойства `{name}`{}", ty.name(), self.prop_hint(ty, &name))),
                    },
                    None => {
                        // В UserControl — его собственные свойства.
                        let own = self.files[r.file].clone();
                        let user = self.users.iter().position(|u| u.file == own);
                        match self.find_prop(T::UserControl, user, &name) {
                            Some(prop) => Ok(Expr::Template(prop)),
                            None => Err(format!("свойство `{name}` не объявлено в x:Members, а шаблона здесь нет")),
                        }
                    }
                },
            },
        };
        match result {
            Ok(value) => Some(value),
            Err(message) => {
                self.fail(r, a.value_pos, a.value.len(), message);
                None
            }
        }
    }

    fn check(&mut self, r: &mut Reader, b: &Binding, command: bool, pos: Pos) {
        if b.source == Source::DataContext
            && let Some(ty) = &r.data_type
            && let Some(crate::value::Seg::Field(field)) = b.path.first()
        {
            // У вложенного пути команда — последнее имя, а проверяется первое, поле.
            let command = command && b.path.len() == 1;
            r.checks.push(Check { data_type: ty.clone(), field: field.to_string(), command, pos });
        }
    }

    /// Содержимое тега: вложенные элементы, текст и свойства вида `Grid.RowDefinitions`.
    fn content(&mut self, r: &mut Reader, tag: &Tag, out: &mut Element) {
        let inline = |t: &Tag| T::find(&t.name).is_some_and(|t| t.is(T::Inline));
        let mixed = tag.content.iter().any(|c| matches!(c, Content::Element(t) if inline(t)));
        if out.ty.is(T::Span) || (out.ty == T::TextBlock && mixed) {
            return self.inlines(r, tag, out);
        }
        let mut items: Vec<Rc<Element>> = Vec::new();
        let mut text: Option<(String, Pos)> = None;
        for c in &tag.content {
            match c {
                Content::Text(t, pos) => match &mut text {
                    Some((all, _)) => {
                        all.push(' ');
                        all.push_str(t);
                    }
                    None => text = Some((t.clone(), *pos)),
                },
                Content::Element(t) if t.name == "x:Members" => {}
                Content::Element(t) if t.name.contains('.') => self.property(r, out, t),
                Content::Element(t) => items.extend(self.item(r, t)),
            }
        }
        if items.is_empty() && text.is_none() {
            return;
        }
        let first = items.first().map_or_else(|| text.as_ref().expect("проверено выше").1, |e| e.pos);
        let Some(prop) = out.ty.def().content else {
            self.fail(r, first, 1, format!("у `{}` не бывает содержимого", out.ty.name()));
            return;
        };
        let kind = self.kind(prop);
        let value = match (kind, text) {
            (Kind::Children, None) => {
                self.fitting(r, prop, &mut items);
                Expr::Children(items.into())
            }
            (Kind::Children, Some((_, pos))) => {
                self.fail(r, pos, 1, "здесь только элементы; текст пишут в <TextBlock>");
                return;
            }
            (_, Some((t, _))) if items.is_empty() => Expr::Literal(Literal::Text(t.as_str().into())),
            (Kind::Object, None) if items.len() == 1 => {
                Expr::Object(Object::Element(items.remove(0)))
            }
            (Kind::Object, _) => {
                let at = items.get(1).unwrap_or(&items[0]).pos;
                self.fail(r, at, 1, format!(
                    "в `{}` помещается один элемент; оберните в <StackPanel> или <Grid>", out.ty.name()
                ));
                return;
            }
            _ => {
                self.fail(r, first, 1, format!("в `{}` пишут только текст", out.ty.name()));
                return;
            }
        };
        self.set(r, out, prop, value, first, 1);
    }

    /// Текст вперемешку с `Run`, `Bold`, `Hyperlink`; пробелы между частями сохраняются.
    fn inlines(&mut self, r: &mut Reader, tag: &Tag, out: &mut Element) {
        let file = r.file;
        let run = |text: &str, pos: Pos| {
            Rc::new(Element {
                ty: T::Run,
                user: None,
                file,
                // Щелчок по тексту в просмотре должен найти внешний тег, а не это место.
                pos: tag.pos,
                end: tag.end,
                name: None,
                sets: vec![Set { prop: p::Text, value: Expr::Literal(Literal::Text(text.into())), pos }],
                handlers: Vec::new(),
            })
        };
        // У самого TextBlock пробелы по краям не нужны, у вложенного — разделяют слова.
        let edges = out.ty.is(T::Span);
        let mut parts: Vec<(Rc<Element>, bool)> = Vec::new();
        for (i, c) in tag.content.iter().enumerate() {
            if tag.gaps[i] && (i > 0 || edges) {
                parts.push((run(" ", tag.pos), true));
            }
            match c {
                Content::Text(t, pos) => parts.push((run(t, *pos), true)),
                Content::Element(t) if t.name.contains('.') => self.property(r, out, t),
                Content::Element(t) => parts.extend(self.element(r, t).map(|e| (e, false))),
            }
        }
        if edges && tag.gaps.last() == Some(&true) && !tag.content.is_empty() {
            parts.push((run(" ", tag.pos), true));
        }
        let mut items: Vec<_> = parts.into_iter().map(|q| q.0).collect();
        self.fitting(r, p::Inlines, &mut items);
        if !items.is_empty() {
            self.set(r, out, p::Inlines, Expr::Children(items.into()), tag.pos, tag.name.len());
        }
    }

    /// Столбцы бывают только в таблице, а в списке столбцов — только столбцы.
    fn fitting(&mut self, r: &Reader, prop: Prop, items: &mut Vec<Rc<Element>>) {
        items.retain(|e| {
            let fits = e.ty.is(T::DataGridColumn) == (prop == p::Columns) && e.ty.is(T::Inline) == (prop == p::Inlines);
            if !fits {
                let message = if prop == p::Inlines {
                    "внутри текста пишут Run, Span, Bold, Italic, Underline, Hyperlink, LineBreak"
                } else if e.ty.is(T::Inline) {
                    "части текста пишут внутри <TextBlock>"
                } else if prop == p::Columns {
                    "в DataGrid.Columns пишут DataGridTextColumn, DataGridCheckBoxColumn, DataGridTemplateColumn"
                } else {
                    "столбцы пишут внутри <DataGrid.Columns>"
                };
                self.fail(r, e.pos, e.ty.name().len(), message);
            }
            fits
        });
    }

    /// Вложенный элемент; `<x:String>` становится текстом.
    fn item(&mut self, r: &mut Reader, tag: &Tag) -> Option<Rc<Element>> {
        if tag.name == "x:String" {
            let set = Set { prop: p::Text, value: Expr::Literal(Literal::Text(inner_text(tag).as_str().into())), pos: tag.pos };
            return Some(Rc::new(Element {
                ty: T::TextBlock,
                user: None,
                file: r.file,
                pos: tag.pos,
                end: tag.end,
                name: None,
                sets: vec![set],
                handlers: Vec::new(),
            }));
        }
        self.element(r, tag)
    }

    /// Свойство отдельным тегом: `<Border.Background>…</Border.Background>`.
    fn property(&mut self, r: &mut Reader, out: &mut Element, tag: &Tag) {
        let (owner, name) = tag.name.split_once('.').expect("проверено вызывающим");
        let own = out.user.is_some_and(|u| self.users[u].name == owner.rsplit(':').next().unwrap_or(owner));
        let found = if own { self.find_prop(out.ty, out.user, name) } else { find_prop(out.ty, &tag.name) };
        let Some(prop) = found else {
            let hint = self.prop_hint(out.ty, name);
            self.fail(r, tag.pos, tag.name.len(), format!("у `{}` нет свойства `{}`{hint}", out.ty.name(), tag.name));
            return;
        };
        // Столбцы и стиль строк относятся к данным строки, а не окна.
        let outer = r.data_type.clone();
        if prop == p::Columns || prop == p::ItemContainerStyle {
            r.data_type = tag.attributes.iter().find(|a| a.name == "x:DataType").map(|a| type_name(&a.value));
        }
        if let Some(value) = self.nested(r, prop, tag) {
            self.set(r, out, prop, value, tag.pos, tag.name.len());
        }
        r.data_type = outer;
    }

    /// Значение свойства из вложенных тегов.
    fn nested(&mut self, r: &mut Reader, prop: Prop, tag: &Tag) -> Option<Expr> {
        let kind = self.kind(prop);
        let children: Vec<&Tag> = tag
            .content
            .iter()
            .filter_map(|c| match c {
                Content::Element(t) => Some(t),
                Content::Text(..) => None,
            })
            .collect();
        match kind {
            Kind::Resources => {
                let dictionary = match children.as_slice() {
                    [one] if one.name == "ResourceDictionary" => self.dictionary(r, one),
                    _ => self.dictionary(r, tag),
                };
                Some(Expr::Resources(Rc::new(dictionary)))
            }
            Kind::Children => {
                let mut items: Vec<_> = children.iter().filter_map(|t| self.item(r, t)).collect();
                self.fitting(r, prop, &mut items);
                Some(Expr::Children(items.into()))
            }
            Kind::GridLengths => {
                let mut all = Vec::new();
                for t in children {
                    let (name, side) =
                        if prop == p::RowDefinitions { ("RowDefinition", "Height") } else { ("ColumnDefinition", "Width") };
                    if t.name != name {
                        self.fail(r, t.pos, t.name.len(), format!("ожидалось <{name}/>"));
                        continue;
                    }
                    let mut length = GridLength::Star(1.0);
                    for a in &t.attributes {
                        if a.name != side {
                            self.fail(r, a.pos, a.name.len(), format!("у {name} есть только {side}"));
                            continue;
                        }
                        match parse_grid_length(&a.value) {
                            Ok(value) => length = value,
                            Err(message) => self.fail(r, a.value_pos, a.value.len(), message),
                        }
                    }
                    all.push(length);
                }
                Some(Expr::Literal(Literal::GridLengths(all.into())))
            }
            Kind::Transitions => {
                let all: Vec<_> = children.iter().filter_map(|t| self.transition(r, t)).collect();
                Some(Expr::Transitions(all.into()))
            }
            Kind::Transform => {
                let mut steps = Vec::new();
                self.transforms(r, &children, &mut steps);
                Some(Expr::Literal(Literal::Transform(steps.into())))
            }
            _ => match children.as_slice() {
                [] => {
                    let text = inner_text(tag);
                    match parse_literal(kind, &text) {
                        Ok(value) => Some(Expr::Literal(value)),
                        Err(message) => {
                            self.fail(r, tag.pos, tag.name.len(), message);
                            None
                        }
                    }
                }
                [one] => {
                    let object = self.object(r, one)?;
                    let fits = matches!(
                        (&object, kind),
                        (Object::Alias(_), _)
                            | (Object::Element(_), Kind::Object)
                            | (Object::Style(_), Kind::Style)
                            | (Object::ControlTemplate(_), Kind::ControlTemplate)
                            | (Object::DataTemplate(_), Kind::DataTemplate)
                            | (Object::Literal(Literal::Brush(_)) | Object::Tint { .. }, Kind::Brush)
                            | (Object::Literal(Literal::Text(_)), Kind::Text | Kind::Object)
                            | (Object::Literal(Literal::Number(_)), Kind::Number | Kind::Length)
                            | (Object::Literal(Literal::Thickness(_)), Kind::Thickness)
                            | (Object::Literal(Literal::CornerRadius(_)), Kind::CornerRadius)
                    );
                    if !fits {
                        let name = self.prop_name(prop).to_owned();
                        self.fail(r, one.pos, one.name.len(), format!("`{}` не подходит для `{name}`", one.name));
                        return None;
                    }
                    Some(match object {
                        Object::Literal(literal) => Expr::Literal(literal),
                        Object::Alias(key) => Expr::Static(key),
                        other => Expr::Object(other),
                    })
                }
                [_, second, ..] => {
                    self.fail(r, second.pos, second.name.len(), "здесь помещается одно значение");
                    None
                }
            },
        }
    }

    fn transforms(&mut self, r: &Reader, tags: &[&Tag], steps: &mut Vec<TransformStep>) {
        for t in tags {
            if t.name == "TransformGroup" {
                let inner: Vec<&Tag> = t.content.iter().filter_map(|c| match c {
                    Content::Element(t) => Some(t),
                    Content::Text(..) => None,
                }).collect();
                self.transforms(r, &inner, steps);
                continue;
            }
            let mut get = |name: &str, default: f32| {
                t.attributes.iter().find(|a| a.name == name).map_or(default, |a| {
                    a.value.trim().parse().unwrap_or_else(|_| {
                        self.fail(r, a.value_pos, a.value.len(), "ожидалось число");
                        default
                    })
                })
            };
            let step = match t.name.as_str() {
                "TranslateTransform" => TransformStep::Translate(get("X", 0.0), get("Y", 0.0)),
                "ScaleTransform" => TransformStep::Scale(get("ScaleX", 1.0), get("ScaleY", 1.0)),
                "RotateTransform" => TransformStep::Rotate(get("Angle", 0.0)),
                _ => {
                    self.fail(r, t.pos, t.name.len(), "можно TranslateTransform, ScaleTransform, RotateTransform, TransformGroup");
                    continue;
                }
            };
            steps.push(step);
        }
    }

    fn transition(&mut self, r: &Reader, tag: &Tag) -> Option<Transition> {
        if !tag.name.ends_with("Transition") {
            self.fail(r, tag.pos, tag.name.len(), "ожидалось <Transition Property=\"Opacity\" Duration=\"0:0:0.2\"/>");
            return None;
        }
        let mut out = Transition { prop: p::Opacity, duration: 0.2, delay: 0.0 };
        for a in &tag.attributes {
            match a.name.as_str() {
                "Property" => {
                    let found = PROPS.iter().position(|d| !d.attached && d.name == a.value);
                    match found.filter(|&i| {
                        matches!(PROPS[i].kind, Kind::Number | Kind::Length | Kind::Brush | Kind::Thickness | Kind::CornerRadius | Kind::Transform)
                    }) {
                        Some(i) => out.prop = i as Prop,
                        None => {
                            self.fail(r, a.value_pos, a.value.len(), format!("`{}` нельзя менять плавно", a.value));
                            return None;
                        }
                    }
                }
                "Duration" | "Delay" => match seconds(&a.value) {
                    Some(v) if a.name == "Delay" => out.delay = v,
                    Some(v) => out.duration = v,
                    None => self.fail(r, a.value_pos, a.value.len(), "время пишется так: 0:0:0.2"),
                },
                _ => self.fail(r, a.pos, a.name.len(), "можно Property, Duration, Delay"),
            }
        }
        Some(out)
    }

    /// Ресурс или сложное значение.
    fn object(&mut self, r: &mut Reader, tag: &Tag) -> Option<Object> {
        let literal = |kind: Kind| parse_literal(kind, &inner_text(tag)).map(Object::Literal);
        let result = match tag.name.as_str() {
            "Style" => return self.style(r, tag).map(|s| Object::Style(Rc::new(s))),
            "ControlTemplate" | "ItemsPanelTemplate" => {
                return self.template(r, tag, false).map(|t| Object::ControlTemplate(Rc::new(t)));
            }
            "DataTemplate" | "HierarchicalDataTemplate" => return self.template(r, tag, true).map(|t| Object::DataTemplate(Rc::new(t))),
            "SolidColorBrush" | "LinearGradientBrush" | "RadialGradientBrush" => return self.brush(r, tag),
            "StaticResource" => {
                match tag.attributes.iter().find(|a| a.name == "ResourceKey") {
                    Some(a) => Ok(Object::Alias(a.value.as_str().into())),
                    None => Err("нужен ResourceKey".to_owned()),
                }
            }
            "Color" => literal(Kind::Brush),
            "x:Double" | "x:Int32" => literal(Kind::Number),
            "x:String" => literal(Kind::Text),
            "x:Boolean" => literal(Kind::Bool),
            "Thickness" => literal(Kind::Thickness),
            "CornerRadius" => literal(Kind::CornerRadius),
            _ => return self.element(r, tag).map(Object::Element),
        };
        match result {
            Ok(object) => Some(object),
            Err(message) => {
                self.fail(r, tag.pos, tag.name.len(), message);
                None
            }
        }
    }

    fn brush(&mut self, r: &Reader, tag: &Tag) -> Option<Object> {
        let get = |name: &str| tag.attributes.iter().find(|a| a.name == name);
        let mut opacity = 1.0;
        if let Some(a) = get("Opacity") {
            match a.value.trim().parse::<f32>() {
                Ok(v) => opacity = v.clamp(0.0, 1.0),
                Err(_) => self.fail(r, a.value_pos, a.value.len(), "ожидалось число от 0 до 1"),
            }
        }
        let fade = |c: u32| {
            let a = ((c >> 24) as f32 * opacity).round() as u32;
            a << 24 | c & 0x00ff_ffff
        };
        if tag.name == "SolidColorBrush" {
            let Some(a) = get("Color") else {
                self.fail(r, tag.pos, tag.name.len(), "нужен Color");
                return None;
            };
            return match parse_extension(&a.value) {
                Some(Ok(Extension::Static(key) | Extension::Dynamic(key))) => Some(Object::Tint { key, opacity }),
                _ => match parse_color(&a.value) {
                    Some(c) => Some(Object::Literal(Literal::Brush(Rc::new(BrushLiteral::Solid(fade(c)))))),
                    None => {
                        self.fail(r, a.value_pos, a.value.len(), format!("`{}` — не цвет", a.value));
                        None
                    }
                },
            };
        }
        let mut stops = Vec::new();
        let mut tags: Vec<&Tag> = Vec::new();
        for c in &tag.content {
            if let Content::Element(t) = c {
                if t.name.ends_with(".GradientStops") {
                    tags.extend(t.content.iter().filter_map(|c| match c {
                        Content::Element(t) => Some(t),
                        Content::Text(..) => None,
                    }));
                } else {
                    tags.push(t);
                }
            }
        }
        for t in tags {
            let get = |name: &str| t.attributes.iter().find(|a| a.name == name);
            let offset = get("Offset").map_or(Some(0.0), |a| a.value.trim().parse::<f32>().ok());
            let color = get("Color").and_then(|a| parse_color(&a.value));
            match (t.name.as_str(), offset, color) {
                ("GradientStop", Some(offset), Some(color)) => stops.push((offset, fade(color))),
                _ => self.fail(r, t.pos, t.name.len(), "ожидалось <GradientStop Offset=\"0\" Color=\"#0078D4\"/>"),
            }
        }
        let mut point = |name: &str, default: [f32; 2]| match get(name) {
            None => default,
            Some(a) => match parse_literal(Kind::Point, &a.value) {
                Ok(Literal::Point(v)) => v,
                _ => {
                    self.fail(r, a.value_pos, a.value.len(), "нужно два числа, например 0,1");
                    default
                }
            },
        };
        let brush = if tag.name == "LinearGradientBrush" {
            BrushLiteral::Linear {
                start: point("StartPoint", [0.0, 0.0]),
                end: point("EndPoint", [1.0, 1.0]),
                stops,
            }
        } else {
            let number = |name: &str| get(name).and_then(|a| a.value.trim().parse().ok()).unwrap_or(0.5);
            BrushLiteral::Radial {
                center: point("Center", [0.5, 0.5]),
                radius: [number("RadiusX"), number("RadiusY")],
                stops,
            }
        };
        Some(Object::Literal(Literal::Brush(Rc::new(brush))))
    }

    /// Тип из `TargetType="Button"` или `TargetType="{x:Type Button}"`.
    fn target(&mut self, r: &Reader, tag: &Tag) -> Option<Option<(T, Option<usize>)>> {
        let Some(a) = tag.attributes.iter().find(|a| a.name == "TargetType") else { return Some(None) };
        let name = type_name(&a.value);
        // Стиль бывает и для общего предка: Control, ButtonBase.
        if let Some(ty) = T::find(&name) {
            return Some(Some((ty, None)));
        }
        if let Some((alias, short)) = name.split_once(':')
            && let Some(module) = r.modules.iter().find(|m| m.0 == alias).map(|m| m.1.clone())
        {
            return self.user(r, &module, short, a.value_pos).map(|(ty, i)| Some((ty, Some(i))));
        }
        let hint = similar(&name, T::ALL.iter().map(|t| t.name()));
        self.fail(r, a.value_pos, a.value.len(), format!("неизвестный тип `{name}`{hint}"));
        None
    }

    fn style(&mut self, r: &mut Reader, tag: &Tag) -> Option<Style> {
        let Some(target) = self.target(r, tag)? else {
            self.fail(r, tag.pos, tag.name.len(), "у Style нужен TargetType, например TargetType=\"Button\"");
            return None;
        };
        let mut out = Style { target: target.0, based_on: None, setters: Vec::new(), triggers: Vec::new() };
        for a in &tag.attributes {
            match a.name.as_str() {
                "TargetType" | "x:Key" => {}
                "BasedOn" => {
                    out.based_on = match parse_extension(&a.value) {
                        Some(Ok(Extension::Static(key))) => Some(Expr::Static(key)),
                        Some(Ok(Extension::Dynamic(key))) => Some(Expr::Dynamic(key)),
                        _ => {
                            self.fail(r, a.value_pos, a.value.len(), "нужно {StaticResource ИмяСтиля}");
                            None
                        }
                    }
                }
                _ => self.fail(r, a.pos, a.name.len(), "у Style можно TargetType, BasedOn, x:Key"),
            }
        }
        for c in &tag.content {
            let Content::Element(t) = c else { continue };
            match t.name.as_str() {
                "Setter" => out.setters.extend(self.setter(r, t, target, None).map(|s| s.1)),
                "Style.Triggers" => out.triggers = self.triggers(r, t, target, None),
                "Style.Setters" => {
                    for c in &t.content {
                        if let Content::Element(t) = c {
                            out.setters.extend(self.setter(r, t, target, None).map(|s| s.1));
                        }
                    }
                }
                _ => self.fail(r, t.pos, t.name.len(), "в Style пишут Setter и Style.Triggers"),
            }
        }
        Some(out)
    }

    /// `parts` — именованные части шаблона, на которые можно сослаться.
    fn setter(
        &mut self,
        r: &mut Reader,
        tag: &Tag,
        target: (T, Option<usize>),
        parts: Option<&[Named]>,
    ) -> Option<(Option<Rc<str>>, Set)> {
        let get = |name: &str| tag.attributes.iter().find(|a| a.name == name);
        let (Some(property), "Setter") = (get("Property"), tag.name.as_str()) else {
            self.fail(r, tag.pos, tag.name.len(), "ожидалось <Setter Property=\"Имя\" Value=\"…\"/>");
            return None;
        };
        let mut owner = target;
        let mut part = None;
        if let Some(a) = get("TargetName") {
            let Some(found) = parts.and_then(|p| p.iter().find(|n| n.name == a.value)) else {
                self.fail(r, a.value_pos, a.value.len(), format!("в шаблоне нет части `{}`", a.value));
                return None;
            };
            owner = (found.ty, found.user);
            part = Some(a.value.as_str().into());
        }
        let Some(prop) = self.find_prop(owner.0, owner.1, &property.value) else {
            let hint = self.prop_hint(owner.0, &property.value);
            self.fail(r, property.value_pos, property.value.len(), format!("у `{}` нет свойства `{}`{hint}", owner.0.name(), property.value));
            return None;
        };
        let value = if let Some(a) = get("Value") {
            self.value(r, prop, a)?
        } else {
            let nested = tag.content.iter().find_map(|c| match c {
                Content::Element(t) if t.name == "Setter.Value" => Some(t),
                _ => None,
            });
            let Some(t) = nested else {
                self.fail(r, tag.pos, tag.name.len(), "у Setter нет Value");
                return None;
            };
            let outer = r.target.replace(owner);
            let value = self.nested(r, prop, t);
            r.target = outer;
            value?
        };
        Some((part, Set { prop, value, pos: property.value_pos }))
    }

    fn triggers(
        &mut self,
        r: &mut Reader,
        tag: &Tag,
        target: (T, Option<usize>),
        parts: Option<&[Named]>,
    ) -> Vec<Trigger> {
        let mut all = Vec::new();
        for c in &tag.content {
            let Content::Element(t) = c else { continue };
            let mut trigger = Trigger { conditions: Vec::new(), setters: Vec::new() };
            match t.name.as_str() {
                "Trigger" | "DataTrigger" => trigger.conditions.extend(self.condition(r, t, target, parts)),
                "MultiTrigger" | "MultiDataTrigger" => {}
                _ => {
                    self.fail(r, t.pos, t.name.len(), "ожидалось <Trigger Property=\"IsPointerOver\" Value=\"True\">");
                    continue;
                }
            }
            let multi = t.name.starts_with("Multi");
            for c in &t.content {
                let Content::Element(inner) = c else { continue };
                if inner.name.ends_with(".Conditions") {
                    for c in &inner.content {
                        if let Content::Element(t) = c {
                            trigger.conditions.extend(self.condition(r, t, target, parts));
                        }
                    }
                } else if inner.name.ends_with(".Setters") {
                    for c in &inner.content {
                        if let Content::Element(t) = c {
                            trigger.setters.extend(self.setter(r, t, target, parts));
                        }
                    }
                } else if inner.name == "Condition" && multi {
                    trigger.conditions.extend(self.condition(r, inner, target, parts));
                } else {
                    trigger.setters.extend(self.setter(r, inner, target, parts));
                }
            }
            if trigger.conditions.is_empty() {
                if multi {
                    self.fail(r, t.pos, t.name.len(), "нет ни одного Condition");
                }
                continue;
            }
            all.push(trigger);
        }
        all
    }

    fn condition(
        &mut self,
        r: &mut Reader,
        tag: &Tag,
        target: (T, Option<usize>),
        parts: Option<&[Named]>,
    ) -> Option<Condition> {
        let get = |name: &str| tag.attributes.iter().find(|a| a.name == name);
        let Some(value) = get("Value") else {
            self.fail(r, tag.pos, tag.name.len(), "у условия нет Value");
            return None;
        };
        if let Some(a) = get("Binding") {
            return match parse_extension(&a.value) {
                Some(Ok(Extension::Binding(binding))) => {
                    self.check(r, &binding, false, a.value_pos);
                    Some(Condition::Data { binding, value: value.value.as_str().into() })
                }
                _ => {
                    self.fail(r, a.value_pos, a.value.len(), "нужно {Binding Поле}");
                    None
                }
            };
        }
        let Some(property) = get("Property") else {
            self.fail(r, tag.pos, tag.name.len(), "у условия нет Property");
            return None;
        };
        let mut owner = target;
        let mut source = None;
        if let Some(a) = get("SourceName") {
            let Some(found) = parts.and_then(|p| p.iter().find(|n| n.name == a.value)) else {
                self.fail(r, a.value_pos, a.value.len(), format!("в шаблоне нет части `{}`", a.value));
                return None;
            };
            owner = (found.ty, found.user);
            source = Some(a.value.as_str().into());
        }
        // Имена из WPF.
        let name = match property.value.as_str() {
            "IsMouseOver" => "IsPointerOver",
            other => other,
        };
        let Some(prop) = self.find_prop(owner.0, owner.1, name) else {
            let hint = self.prop_hint(owner.0, name);
            self.fail(r, property.value_pos, property.value.len(), format!("у `{}` нет свойства `{name}`{hint}", owner.0.name()));
            return None;
        };
        match parse_literal(self.kind(prop), &value.value) {
            Ok(value) => Some(Condition::Property { source, prop, value }),
            Err(message) => {
                self.fail(r, value.value_pos, value.value.len(), message);
                None
            }
        }
    }

    fn template(&mut self, r: &mut Reader, tag: &Tag, data: bool) -> Option<Template> {
        // Без TargetType шаблон внутри стиля относится к типу стиля.
        let target = self.target(r, tag)?.or(if data { None } else { r.target });
        let mut items = None;
        for a in &tag.attributes {
            if a.name == "ItemsSource" && tag.name == "HierarchicalDataTemplate" {
                match parse_extension(&a.value) {
                    Some(Ok(Extension::Binding(b))) => items = Some((b, a.value_pos)),
                    _ => self.fail(r, a.value_pos, a.value.len(), "нужно {Binding Поле}"),
                }
                continue;
            }
            let allowed = matches!(a.name.as_str(), "TargetType" | "x:Key" | "x:DataType" | "DataType");
            if !allowed {
                self.fail(r, a.pos, a.name.len(), "у шаблона можно TargetType, x:DataType, x:Key");
            }
        }
        let outer_type = r.data_type.take();
        let outer_target = r.target;
        let outer_template = std::mem::replace(&mut r.in_template, true);
        if data {
            let given = tag.attributes.iter().find(|a| matches!(a.name.as_str(), "x:DataType" | "DataType"));
            r.data_type = given.map(|a| type_name(&a.value));
            if let Some((b, pos)) = &items {
                self.check(r, b, false, *pos);
            }
        } else {
            r.target = Some(target.unwrap_or((T::Control, None)));
        }
        let mut root = None;
        let mut triggers = None;
        for c in &tag.content {
            match c {
                Content::Element(t) if t.name.ends_with(".Triggers") => triggers = Some(t),
                Content::Element(t) if root.is_none() => root = Some(self.element(r, t)),
                Content::Element(t) => self.fail(r, t.pos, t.name.len(), "в шаблоне один корневой элемент"),
                Content::Text(_, pos) => self.fail(r, *pos, 1, "в шаблоне нужен элемент, а не текст"),
            }
        }
        let own = target.unwrap_or((if data { T::ContentPresenter } else { T::Control }, None));
        let result = match root {
            None => {
                self.fail(r, tag.pos, tag.name.len(), "пустой шаблон");
                None
            }
            Some(None) => None,
            Some(Some(root)) => {
                let mut parts = Vec::new();
                named(&root, &mut parts);
                let triggers =
                    triggers.map_or_else(Vec::new, |t| self.triggers(r, t, own, Some(&parts)));
                Some(Template { target: own.0, root, triggers, items: items.map(|i| i.0) })
            }
        };
        r.data_type = outer_type;
        r.target = outer_target;
        r.in_template = outer_template;
        result
    }

    fn dictionary(&mut self, r: &mut Reader, tag: &Tag) -> Dictionary {
        let mut out = Dictionary::default();
        if let Some(a) = tag.attributes.iter().find(|a| a.name == "Source") {
            out.merged.extend(self.source(r, a));
        }
        // Ресурсы описываются вне элемента, для которого, возможно, пишется стиль.
        let outer = r.target.take();
        let outer_template = std::mem::replace(&mut r.in_template, true);
        self.entries(r, tag, &mut out);
        r.target = outer;
        r.in_template = outer_template;
        out
    }

    fn source(&mut self, r: &Reader, a: &Attribute) -> Option<Rc<Dictionary>> {
        let path = join(&self.files[r.file], &a.value);
        if (self.read)(&path).is_none() {
            self.fail(r, a.value_pos, a.value.len(), format!("нет файла {path}"));
            return None;
        }
        self.load(&path)?.dictionary()
    }

    fn entries(&mut self, r: &mut Reader, tag: &Tag, out: &mut Dictionary) {
        for c in &tag.content {
            let Content::Element(t) = c else { continue };
            match t.name.as_str() {
                "ResourceDictionary.MergedDictionaries" => {
                    for c in &t.content {
                        if let Content::Element(t) = c {
                            let inner = self.dictionary(r, t);
                            out.merged.push(Rc::new(inner));
                        }
                    }
                }
                "ResourceDictionary.ThemeDictionaries" => {
                    for c in &t.content {
                        let Content::Element(t) = c else { continue };
                        let key = t.attributes.iter().find(|a| a.name == "x:Key").map(|a| a.value.as_str());
                        let inner = Rc::new(self.dictionary(r, t));
                        match key {
                            Some("Light" | "Default") => out.light = Some(inner),
                            Some("Dark") => out.dark = Some(inner),
                            _ => self.fail(r, t.pos, t.name.len(), "ключ темы — Light или Dark"),
                        }
                    }
                }
                "Application.Resources" | "ResourceDictionary" => {
                    let inner = self.dictionary(r, t);
                    out.merged.push(Rc::new(inner));
                }
                _ => {
                    let key = t.attributes.iter().find(|a| a.name == "x:Key").map(|a| type_key(&a.value));
                    let Some(object) = self.object(r, t) else { continue };
                    let key = match (key, &object) {
                        (Some(key), _) => key,
                        (None, Object::Style(style)) => Key::Type(style.target),
                        _ => {
                            self.fail(r, t.pos, t.name.len(), "у ресурса нет x:Key");
                            continue;
                        }
                    };
                    if out.entries.iter().any(|e| e.0 == key) {
                        self.fail(r, t.pos, t.name.len(), "ресурс с таким ключом уже есть");
                        continue;
                    }
                    out.entries.push((key, object, t.pos));
                }
            }
        }
    }
}

fn type_key(text: &str) -> Key {
    match text.trim().strip_prefix("{x:Type") {
        Some(rest) => T::find(rest.trim_end_matches('}').trim())
            .map_or_else(|| Key::Name(text.into()), Key::Type),
        None => Key::Name(text.into()),
    }
}

fn type_name(text: &str) -> String {
    let text = text.trim();
    let text = text.strip_prefix("{x:Type").and_then(|t| t.strip_suffix('}')).unwrap_or(text).trim();
    text.to_owned()
}

fn inner_text(tag: &Tag) -> String {
    tag.content
        .iter()
        .filter_map(|c| match c {
            Content::Text(t, _) => Some(t.as_str()),
            Content::Element(_) => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Все именованные элементы шаблона.
fn named(element: &Rc<Element>, out: &mut Vec<Named>) {
    if let Some(name) = &element.name {
        out.push(Named { name: name.to_string(), ty: element.ty, user: element.user, pos: element.pos });
    }
    for set in &element.sets {
        match &set.value {
            Expr::Children(items) => items.iter().for_each(|e| named(e, out)),
            Expr::Object(Object::Element(e)) => named(e, out),
            _ => {}
        }
    }
}
