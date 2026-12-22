//! Окно прямо из текста разметки, без структур Rust: для живого просмотра и проверок.

use std::{any::Any, cell::RefCell, rc::Rc};

use rustxaml_markup::{
    Context, Element as Markup, Expr, FileError, Object,
    document::Set,
    schema::{Kind, Prop, T, p},
    value::BrushLiteral,
};
use rustxaml_render::Point;

use crate::{
    controls::State,
    data::{Bindable, Data, Seg},
    events::RoutedArgs,
    host::{Component, Host, Names, plant, prepare},
    tree::{NodeId, Tree},
    value::Value,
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

fn round(v: f32) -> String {
    ((v * 100.0).round() / 100.0).to_string()
}

fn written(kind: Kind, value: &Value) -> String {
    match (kind, value) {
        (_, Value::Number(v)) if v.is_nan() => "Auto".into(),
        (_, Value::Number(v)) if v.is_infinite() => "Infinity".into(),
        (_, Value::Number(v)) => round(*v),
        (_, Value::Bool(v)) => if *v { "True" } else { "False" }.into(),
        (Kind::Enum(names), Value::Enum(i)) => names.get(*i as usize).copied().unwrap_or("").into(),
        (_, Value::Thickness(v) | Value::CornerRadius(v)) => {
            let all = v.map(round);
            if all.iter().all(|x| *x == all[0]) { all[0].clone() } else { all.join(",") }
        }
        (_, Value::Brush(b)) => match &**b {
            BrushLiteral::Solid(c) if c >> 24 == 255 => format!("#{:06X}", c & 0x00ff_ffff),
            BrushLiteral::Solid(c) => format!("#{c:08X}"),
            _ => String::new(),
        },
        (_, value) => value.shown(),
    }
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

/// Как панель расставляет вложенное.
#[derive(Clone, Debug, PartialEq)]
pub enum Layout {
    /// Начало и длина каждой строки и каждого столбца.
    Grid { rows: Vec<[f32; 2]>, columns: Vec<[f32; 2]> },
    /// Друг за другом: `StackPanel`, списки, заголовки вкладок.
    Stack { vertical: bool },
    Wrap { vertical: bool },
    Dock,
    Canvas,
    /// Один вложенный элемент или ни одного.
    Single,
}

/// Элемент разметки и всё, что нужно, чтобы двигать его мышью. Прямоугольники — в окне.
#[derive(Clone, Debug)]
pub struct Part {
    /// Место тега в файле.
    pub start: usize,
    pub end: usize,
    pub ty: T,
    pub bounds: [f32; 4],
    /// Место, которое отвёл элементу внешний: ячейка таблицы или вся рамка.
    pub slot: [f32; 4],
    pub margin: [f32; 4],
    /// `HorizontalAlignment` и `VerticalAlignment`: 0 — к началу, 1 — центр, 2 — к концу, 3 — растянут.
    pub align: [u8; 2],
    /// Заданы ли `Width` и `Height`.
    pub sized: [bool; 2],
    pub layout: Layout,
    /// Где стоит вложенное: без рамки и отступа.
    pub content: [f32; 4],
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

    fn node_at_start(tree: &Tree, start: usize) -> Option<NodeId> {
        let file = tree[tree.root?].origin?.0;
        tree.everything()
            .into_iter()
            .filter(|&n| tree[n].origin.is_some_and(|o| o.0 == file && o.1 == start))
            // Текст между тегами хранится в Run с местом внешнего тега.
            .min_by_key(|&n| tree[n].ty == T::Run)
    }

    /// Элемент, тег которого начинается здесь.
    pub fn part(&self, start: usize) -> Option<Part> {
        let mut tree = self.host.tree.borrow_mut();
        let id = Self::node_at_start(&tree, start)?;
        let (_, start, end) = tree[id].origin?;
        let flat = |r: rustxaml_render::Rect| [r.x, r.y, r.width, r.height];
        let own = tree.window_rect(id);
        let outer = tree[id].parent.filter(|&q| tree.exists(q));
        let slot = match outer {
            Some(outer) => {
                let content = tree.content_rect(outer);
                if tree[outer].ty == T::Grid {
                    let (rows, columns) = tree.grid_lines(outer);
                    let cell = |lines: &[[f32; 2]], at: f32, span: f32| {
                        let last = lines.len().saturating_sub(1);
                        let first = (at.max(0.0) as usize).min(last);
                        let end = (first + span.max(1.0) as usize - 1).min(last);
                        lines.get(first).map_or([0.0; 2], |l| [l[0], lines[end][0] + lines[end][1] - l[0]])
                    };
                    let x = cell(&columns, tree.number(id, p::GridColumn), tree.number(id, p::GridColumnSpan));
                    let y = cell(&rows, tree.number(id, p::GridRow), tree.number(id, p::GridRowSpan));
                    [x[0], y[0], x[1], y[1]]
                } else {
                    content
                }
            }
            None => flat(own),
        };
        let content = tree.content_rect(id);
        let layout = match tree[id].ty {
            T::Grid => {
                let (rows, columns) = tree.grid_lines(id);
                Layout::Grid { rows, columns }
            }
            T::WrapPanel => {
                Layout::Wrap { vertical: tree.option(id, p::Orientation) == 0 && tree.is_set(id, p::Orientation) }
            }
            T::StackPanel => Layout::Stack { vertical: tree.option(id, p::Orientation) == 0 },
            T::TabControl | T::Menu | T::ToolBar | T::StatusBar => Layout::Stack { vertical: false },
            T::UniformGrid => Layout::Wrap { vertical: false },
            ty if ty.is(T::ItemsControl) => Layout::Stack { vertical: true },
            T::DockPanel => Layout::Dock,
            T::Canvas => Layout::Canvas,
            _ => Layout::Single,
        };
        Some(Part {
            start,
            end,
            ty: tree[id].ty,
            bounds: flat(own),
            slot,
            margin: tree.sides(id, p::Margin),
            align: [tree.option(id, p::HorizontalAlignment), tree.option(id, p::VerticalAlignment)],
            sized: [!tree.number(id, p::Width).is_nan(), !tree.number(id, p::Height).is_nan()],
            layout,
            content,
        })
    }

    /// Теги элементов этого файла, внутри которых лежит точка, от внутреннего к внешнему.
    /// Прозрачные панели, которых мышь не замечает, тоже здесь.
    pub fn stack_at(&self, x: f32, y: f32) -> Vec<usize> {
        let tree = self.host.tree.borrow();
        let Some(root) = tree.root else { return Vec::new() };
        let Some(file) = tree[root].origin.map(|o| o.0) else { return Vec::new() };
        let mut out = Vec::new();
        let mut at = Some(root);
        while let Some(id) = at {
            if let Some(origin) = tree[id].origin.filter(|o| o.0 == file) {
                out.push(origin.1);
            }
            // Пустая вкладка места не занимает, но класть в неё можно.
            if tree[id].ty == T::TabControl
                && let State::Items(items) = &tree[id].state
                && let Some(item) = items.get(tree.number(id, p::SelectedIndex).max(0.0) as usize)
                && let Some(origin) = tree[*item].origin.filter(|o| o.0 == file)
                && !tree.presenter_of(id).is_some_and(|q| tree.window_rect(q).contains(Point::new(x, y)))
            {
                out.push(origin.1);
            }
            at = tree.painted_children(id).into_iter().rev().find(|&c| {
                tree[c].ty != T::Popup
                    && tree.option(c, p::Visibility) == 0
                    && tree.window_rect(c).contains(Point::new(x, y))
                    && tree.has_origin_inside(c, file)
            });
        }
        out.reverse();
        out.dedup();
        out
    }

    /// Действующее значение свойства в том виде, как его пишут в разметке.
    pub fn effective(&self, start: usize, prop: Prop) -> String {
        let tree = self.host.tree.borrow();
        match Self::node_at_start(&tree, start) {
            Some(id) => written(tree.context.kind(prop), &tree.get(id, prop)),
            None => String::new(),
        }
    }

    fn describe(&self, tree: &Tree, id: NodeId) -> Option<Found> {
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
