//! Окно прямо из текста разметки, без структур Rust: для живого просмотра и проверок.

use std::{any::Any, cell::RefCell, rc::Rc};

use rustxaml_markup::{
    Context, Element as Markup, Expr, FileError, Object,
    document::Set,
    schema::{T, p},
};
use rustxaml_render::Point;

use crate::{
    data::{Bindable, Data, Seg},
    events::RoutedArgs,
    host::{Component, Host, Names, plant, prepare},
};

/// Стоит на месте структуры окна: данные — из примера, обработчики ничего не делают.
struct Design {
    model: DesignModel,
    /// Вызванные обработчики — для проверок.
    calls: Rc<RefCell<Vec<String>>>,
}

struct DesignModel(Option<Box<dyn Bindable>>);

impl Bindable for DesignModel {
    fn get(&self, path: &[Seg]) -> Option<Data> {
        if let Some(model) = &self.0
            && let Some(data) = model.get(path)
        {
            return Some(data);
        }
        // Без примера данных видно хотя бы, что куда привязано.
        path.iter().rev().find_map(|s| match s {
            Seg::Field(name) => Some(Data::Text(format!("{{{name}}}").into())),
            Seg::Index(_) => None,
        })
    }

    fn set(&mut self, path: &[Seg], value: Data) -> bool {
        self.0.as_mut().is_some_and(|m| m.set(path, value))
    }

    fn call(&mut self, path: &[Seg], argument: &Data) -> bool {
        self.0.as_mut().is_none_or(|m| m.call(path, argument))
    }

    fn can(&self, path: &[Seg]) -> Option<bool> {
        self.0.as_ref().map_or(Some(true), |m| m.can(path))
    }
}

impl Component for Design {
    fn attach(&mut self, _: &Names) {}

    fn event(&mut self, method: &str, _: &RoutedArgs) {
        self.calls.borrow_mut().push(method.to_owned());
    }

    fn model(&self) -> Option<&dyn Bindable> {
        Some(&self.model)
    }

    fn model_mut(&mut self) -> Option<&mut dyn Bindable> {
        Some(&mut self.model)
    }

    fn child(&self, _: &str) -> Option<Box<dyn Component>> {
        None
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Что показывать.
#[derive(Default)]
pub struct PreviewOptions {
    /// Данные вместо модели.
    pub model: Option<Box<dyn Bindable>>,
    /// Словари ресурсов программы.
    pub resources: Vec<String>,
    pub dark: Option<bool>,
    /// Папка, от которой отсчитываются пути файлов: из неё берутся картинки.
    pub folder: Option<std::path::PathBuf>,
}

/// Имена ресурсов встроенной темы — для подсказок.
pub fn theme_keys() -> Vec<String> {
    crate::theme::keys()
}

/// Окно из текста разметки.
pub struct Preview {
    pub host: Host,
    calls: Rc<RefCell<Vec<String>>>,
}

/// Строит окно по файлу `path`; тексты всех файлов отдаёт `read`.
pub fn preview(
    path: &str,
    read: impl Fn(&str) -> Option<String> + 'static,
    options: PreviewOptions,
) -> Result<Preview, Vec<FileError>> {
    let mut context = Context::new(read);
    let mut resources = Vec::new();
    for file in options.resources.iter().filter(|r| *r != path) {
        // Ошибки в чужом файле не мешают смотреть этот.
        let errors = context.errors.len();
        resources.extend(context.load(file).and_then(|d| d.dictionary()));
        context.errors.truncate(errors);
    }
    let document = context.load(path);
    if !context.errors.is_empty() {
        return Err(context.errors);
    }
    let document = document.ok_or_else(Vec::new)?;
    let mut root = document.root.clone();
    if root.ty != T::Window {
        // Свой контрол показывается внутри окна по своему размеру.
        root = Rc::new(Markup {
            ty: T::Window,
            user: None,
            file: root.file,
            pos: root.pos,
            end: root.end,
            name: None,
            sets: vec![Set {
                prop: p::Content,
                value: Expr::Object(Object::Element(root.clone())),
                pos: root.pos,
            }],
            handlers: Vec::new(),
        });
    }
    let mut tree = prepare(context, resources);
    if let Some(dark) = options.dark {
        tree.forced_dark = Some(dark);
        tree.dark = dark;
    }
    tree.folder = options.folder;
    plant(&mut tree, &root);
    let calls: Rc<RefCell<Vec<String>>> = Rc::default();
    let design = Design { model: DesignModel(options.model), calls: calls.clone() };
    let host = Host::from_parts(Rc::new(RefCell::new(tree)), Some(Box::new(design)), None);
    Ok(Preview { host, calls })
}

/// Элемент под точкой просмотра.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Место тега в файле: начало имени и конец.
    pub start: usize,
    pub end: usize,
    /// Место на экране: x, y, ширина, высота.
    pub bounds: [f32; 4],
    pub type_name: &'static str,
}

impl Preview {
    /// Размер окна из разметки.
    pub fn size(&self) -> (f32, f32) {
        self.host.tree.borrow().size
    }

    /// Имена вызванных обработчиков.
    pub fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }

    /// Самый вложенный элемент открытого файла в точке.
    pub fn find(&self, x: f32, y: f32) -> Option<Found> {
        let tree = self.host.tree.borrow();
        let found = tree.hit(Point::new(x, y))?;
        let file = tree.context.files.iter().position(|f| {
            // Словари ресурсов загружены раньше: файл окна — тот, из которого корень.
            tree.root.and_then(|r| tree[r].origin).is_some_and(|o| tree.context.files[o.0] == *f)
        })?;
        let id = tree
            .ancestors(found)
            .find(|&n| tree[n].origin.is_some_and(|o| o.0 == file && tree[n].ty != T::Window))
            .or(tree.root)?;
        self.describe(&tree, id)
    }

    /// Элемент, внутри тега которого стоит курсор.
    pub fn at_offset(&self, offset: usize) -> Option<Found> {
        let tree = self.host.tree.borrow();
        let root = tree.root?;
        let file = tree[root].origin?.0;
        let id = tree
            .subtree(root)
            .into_iter()
            .filter(|&n| {
                tree[n].origin.is_some_and(|o| o.0 == file && o.1 <= offset + 1 && offset <= o.2)
            })
            .min_by_key(|&n| tree[n].origin.map(|o| o.2 - o.1))?;
        self.describe(&tree, id)
    }

    fn describe(&self, tree: &crate::tree::Tree, id: crate::tree::NodeId) -> Option<Found> {
        let (_, start, end) = tree[id].origin?;
        let r = tree.window_rect(id);
        Some(Found {
            start,
            end,
            bounds: [r.x, r.y, r.width, r.height],
            type_name: tree[id].ty.name(),
        })
    }
}
