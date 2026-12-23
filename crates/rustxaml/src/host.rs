//! Хозяин окна: связывает дерево элементов со структурами пользователя.
//!
//! О настоящем окне не знает, поэтому в тестах ввод подаётся прямо сюда.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};

use rustforms_platform::input::{Key, Modifiers};
use rustxaml_markup::{
    Context, Element as Markup, FileError,
    document::{Dictionary, Document},
    schema::{Event, p},
};
use rustxaml_render::{Backend, Bitmap, Color, Point, Scene, TextEngine, render_offscreen};

use crate::{
    app,
    binding::{Outgoing, command_paths},
    controls::State,
    data::{Bindable, Data, Seg},
    element::{Element, Shared},
    events::{Action, Details, RoutedArgs, bubbles},
    tree::{Level, NodeId, Scope, Tree},
    value::{Place, Value},
    window_handle::Request,
};

/// Разметка, вложенная в программу. Пишет `#[xaml("…")]`.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub path: &'static str,
    /// Этот файл и все, на которые он ссылается: путь и текст.
    pub files: &'static [(&'static str, &'static str)],
    /// Картинки из разметки.
    pub assets: &'static [(&'static str, &'static [u8])],
    /// Папка с исходниками: в отладочной сборке разметка перечитывается оттуда.
    pub folder: Option<&'static str>,
}

/// Структура окна или своего контрола. Реализует `#[xaml("…")]`.
pub trait Component: 'static {
    /// Раздаёт полям ручки именованных элементов.
    #[doc(hidden)]
    fn attach(&mut self, names: &Names);
    #[doc(hidden)]
    fn event(&mut self, method: &str, e: &RoutedArgs);
    #[doc(hidden)]
    fn model(&self) -> Option<&dyn Bindable>;
    #[doc(hidden)]
    fn model_mut(&mut self) -> Option<&mut dyn Bindable>;
    /// Создаёт структуру вложенного своего контрола.
    #[doc(hidden)]
    fn child(&self, name: &str) -> Option<Box<dyn Component>>;
    #[doc(hidden)]
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Окно с разметкой.
pub trait XamlWindow: Component + Sized {
    #[doc(hidden)]
    const SOURCE: Source;
    #[doc(hidden)]
    fn window(&self) -> &crate::Window;
}

/// Именованные элементы одной разметки.
pub struct Names {
    pub(crate) tree: Shared,
    pub(crate) component: usize,
    pub(crate) root: NodeId,
}

impl Names {
    /// Элемент по имени в стиле Rust.
    pub fn get(&self, name: &str) -> Element {
        let id = self.tree.borrow().names.get(&(self.component, name.to_owned())).copied();
        match id {
            Some(id) => Element::new(&self.tree, id),
            None => Element::empty(),
        }
    }

    /// Корень разметки: окно или сам контрол.
    pub fn root(&self) -> Element {
        Element::new(&self.tree, self.root)
    }
}

thread_local! {
    /// Перечисление шрифтов системы долгое, поэтому оно одно на все окна.
    static ENGINE: Rc<RefCell<TextEngine>> = Rc::new(RefCell::new(TextEngine::new()));
}

pub(crate) fn engine() -> Rc<RefCell<TextEngine>> {
    ENGINE.with(Rc::clone)
}

/// Готовит дерево: тема, ресурсы программы и разбор разметки.
pub(crate) fn prepare(context: Context<'static>, resources: Vec<Rc<Dictionary>>) -> Tree {
    let mut tree = Tree::new(context, crate::theme::dictionary());
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    tree.key = NEXT.fetch_add(1, Ordering::Relaxed);
    tree.resources = resources;
    tree.system = crate::theme::accent();
    tree.dark = crate::theme::system_dark();
    tree
}

/// Читает файлы из программы, а в отладочной сборке — свежие с диска.
fn reader(source: Source, extra: Vec<Source>) -> impl Fn(&str) -> Option<String> {
    move |path: &str| {
        for s in std::iter::once(&source).chain(&extra) {
            if let Some((_, text)) = s.files.iter().find(|f| f.0 == path) {
                let fresh = s.folder.and_then(|f| std::fs::read_to_string(format!("{f}/{path}")).ok());
                return Some(fresh.unwrap_or_else(|| (*text).to_owned()));
            }
        }
        None
    }
}

/// Разбирает разметку окна. Ошибок здесь быть не должно: её проверил макрос.
pub(crate) fn load_tree(source: Source) -> Result<(Tree, Rc<Document>), Vec<FileError>> {
    let app = app::state();
    let mut context = Context::new(reader(source, app.sources.clone()));
    let mut resources = Vec::new();
    for s in &app.sources {
        resources.extend(context.load(s.path).and_then(|d| d.dictionary()));
    }
    let document = context.load(source.path);
    if !context.errors.is_empty() {
        return Err(context.errors);
    }
    let document = document.ok_or_else(Vec::new)?;
    let mut tree = prepare(context, resources);
    for s in app.sources.iter().chain([&source]) {
        tree.assets.extend(s.assets.iter().map(|a| (a.0.to_owned(), a.1)));
    }
    Ok((tree, document))
}

pub(crate) const WINDOW_SCOPE: Scope = Scope { component: 0, templated: None, level: Level::Local };

/// Создаёт элементы окна.
pub(crate) fn plant(tree: &mut Tree, root: &Rc<Markup>) {
    let id = tree.instantiate(root, None, WINDOW_SCOPE);
    tree.root = Some(id);
    let number = |prop, default: f32| {
        let v = tree.number(id, prop);
        if v.is_nan() { default } else { v }
    };
    tree.size = (number(p::Width, 800.0), number(p::Height, 450.0));
    crate::theme::choose(tree);
}

/// Создаёт дерево окна для `MainWindow::load()`.
#[doc(hidden)]
pub fn open(source: Source) -> Names {
    let (mut tree, document) = load_tree(source).unwrap_or_else(|errors| {
        let all: Vec<String> = errors.iter().map(ToString::to_string).collect();
        panic!("ошибки разметки:\n{}", all.join("\n"));
    });
    plant(&mut tree, &document.root);
    let root = tree.root.expect("окно создано");
    Names { tree: Rc::new(RefCell::new(tree)), component: 0, root }
}

/// Окно без системы: принимает ввод и рисует в память.
pub struct Host {
    pub(crate) tree: Shared,
    components: Vec<Option<Box<dyn Component>>>,
    /// Элементы своих контролов: структура живёт, пока жив элемент.
    nodes: Vec<Option<NodeId>>,
    source: Option<Source>,
    /// Время изменения файлов разметки.
    stamps: Vec<Option<std::time::SystemTime>>,
    checked_at: f64,
    loaded: bool,
}

impl Host {
    pub fn new<W: XamlWindow>(window: W) -> Self {
        let tree = window.window().shared();
        Self::from_parts(tree, Some(Box::new(window)), Some(W::SOURCE))
    }

    pub(crate) fn from_parts(
        tree: Shared,
        component: Option<Box<dyn Component>>,
        source: Option<Source>,
    ) -> Self {
        let mut host = Self {
            tree,
            components: vec![component],
            nodes: vec![None],
            source: source.filter(|s| s.folder.is_some()),
            stamps: Vec::new(),
            checked_at: 0.0,
            loaded: false,
        };
        host.stamps = host.read_stamps();
        host.settle();
        host
    }

    /// Структура окна.
    pub fn window<W: 'static>(&mut self) -> &mut W {
        self.components[0]
            .as_mut()
            .and_then(|c| c.as_any_mut().downcast_mut())
            .expect("окно другого типа")
    }

    #[cfg(test)]
    pub(crate) fn edit_model(&mut self, change: impl FnOnce(&mut dyn Bindable)) {
        change(self.components[0].as_mut().and_then(|c| c.model_mut()).expect("окно с моделью"));
    }

    pub(crate) fn window_any(&mut self) -> Option<&mut dyn Any> {
        self.components[0].as_mut().map(|c| c.as_any_mut())
    }

    /// Элемент окна по имени в стиле Rust.
    pub fn element(&self, name: &str) -> Element {
        let root = self.tree.borrow().root.expect("окно создано");
        Names { tree: self.tree.clone(), component: 0, root }.get(name)
    }

    // ---- ввод ----

    pub fn resize(&mut self, width: f32, height: f32, scale: f32) {
        {
            let mut tree = self.tree.borrow_mut();
            if tree.size == (width, height) && tree.scale == scale {
                return;
            }
            tree.size = (width, height);
            tree.scale = scale;
            tree.layout_dirty = true;
        }
        self.settle();
    }

    fn input(&mut self, f: impl FnOnce(&mut Tree)) {
        f(&mut self.tree.borrow_mut());
        self.settle();
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.input(|t| t.mouse_move(Point::new(x, y)));
    }

    pub fn mouse_leave(&mut self) {
        self.input(Tree::mouse_leave);
    }

    pub fn mouse_down(&mut self) {
        self.tree.borrow_mut().mouse_preview();
        if !self.run_queue() {
            self.tree.borrow_mut().mouse_down();
        }
        self.settle();
    }

    pub fn mouse_up(&mut self) {
        self.input(Tree::mouse_up);
    }

    pub fn right_click(&mut self) {
        self.input(Tree::right_up);
    }

    /// Щелчок левой кнопкой в точке окна.
    pub fn click(&mut self, x: f32, y: f32) {
        self.mouse_move(x, y);
        self.mouse_down();
        self.mouse_up();
    }

    pub fn wheel(&mut self, lines: f32) {
        self.input(|t| t.wheel(lines));
    }

    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.tree.borrow_mut().input.modifiers = modifiers;
    }

    /// Нажатие клавиши; `name` — её имя вроде `A`, `F5`, `PageDown`.
    pub fn key_down(&mut self, key: Option<Key>, name: &str) {
        self.tree.borrow_mut().key_event(Event::PreviewKeyDown, key, name);
        if !self.run_queue() {
            let mut tree = self.tree.borrow_mut();
            tree.key_action(key, name);
            tree.key_event(Event::KeyDown, key, name);
        }
        self.settle();
    }

    pub fn key_up(&mut self, key: Option<Key>, name: &str) {
        self.input(|t| t.key_event(Event::KeyUp, key, name));
    }

    pub fn text_input(&mut self, text: &str) {
        self.input(|t| t.text_input(text));
    }

    pub fn preedit(&mut self, text: &str) {
        self.input(|t| t.preedit(text));
    }

    pub fn focus_lost(&mut self) {
        self.input(|t| {
            t.set_window_active(false);
            t.hide_tooltip();
            for popup in t.popups.clone() {
                let dialog = t.node(popup).and_then(|n| n.scope.templated).is_some_and(|o| t.dialog() == Some(o));
                if !dialog {
                    t.close_popup(popup);
                }
            }
        });
    }

    /// Окно снова активно: каретка поля с фокусом видна.
    pub fn focus_gained(&mut self) {
        self.input(|t| t.set_window_active(true));
    }

    /// Двигает время. `true` — следующий кадр нужен сразу.
    pub fn tick(&mut self, time: f64) -> bool {
        let running = self.tree.borrow_mut().tick(time);
        self.run_timers(time);
        if time - self.checked_at > 0.3 {
            self.checked_at = time;
            self.reload_if_changed();
        }
        self.settle();
        let mut tree = self.tree.borrow_mut();
        if !tree.direct_charts && !tree.step_charts(time).is_empty() {
            tree.paint_dirty = true;
        }
        running
    }

    /// Окно свернули или вернули. Вернувшееся сразу обновляет то, что делает по таймерам.
    #[doc(hidden)]
    pub fn set_minimized(&mut self, minimized: bool) {
        let mut tree = self.tree.borrow_mut();
        tree.minimized = minimized;
        if !minimized {
            let time = tree.time;
            tree.timers.iter_mut().filter(|t| t.every.is_some()).for_each(|t| t.next = t.next.min(time));
        }
    }

    /// Время свёрнутого окна: только таймеры, без привязок, раскладки и кадра.
    #[doc(hidden)]
    pub fn tick_minimized(&mut self, time: f64) {
        let due = {
            let mut tree = self.tree.borrow_mut();
            tree.time = time;
            tree.timers.iter().any(|t| t.next <= time)
        };
        if due {
            self.run_timers(time);
        }
    }

    pub fn next_wakeup(&self) -> Option<f64> {
        let tree = self.tree.borrow();
        let timers = tree.timers.iter().map(|t| t.next);
        let reload = self.source.is_some().then_some(self.checked_at + 0.35);
        let charts = if tree.direct_charts { None } else { tree.chart_wakeup() };
        tree.next_wakeup().into_iter().chain(timers).chain(reload).chain(charts).min_by(f64::total_cmp)
    }

    fn run_timers(&mut self, time: f64) {
        let due: Vec<_> = {
            let mut tree = self.tree.borrow_mut();
            let mut due = Vec::new();
            tree.timers.retain_mut(|t| {
                if t.next > time {
                    return true;
                }
                due.push(t.action.clone());
                match t.every {
                    // Пропущенные срабатывания не копятся.
                    Some(every) => t.next = (t.next + every).max(time),
                    None => return false,
                }
                true
            });
            due
        };
        for action in due {
            if let Some(window) = self.window_any() {
                (action.borrow_mut())(window);
            }
        }
    }

    /// Событие страницы `WebView` или `MediaElement`.
    pub(crate) fn web_event(&mut self, node: NodeId, event: Event, text: String) {
        self.tree.borrow_mut().emit(event, node, Details { text, ..Details::default() });
        self.settle();
    }

    /// Выполняет присланное из других потоков через `Dispatcher`.
    pub(crate) fn run_posted(&mut self) {
        let key = self.tree.borrow().key;
        let posted = crate::window_handle::take_posted(key);
        // Нечего делать - и согласовывать нечего: цикл окна FossAi спрашивает
        // раз в 30 мс, и проход по всем привязкам на каждом опросе стоил окну
        // в покое заметной доли процессора.
        if posted.is_empty() {
            return;
        }
        for action in posted {
            if let Some(window) = self.window_any() {
                action(window);
            }
        }
        self.settle();
    }

    // ---- согласование ----

    fn read(&self, component: usize, path: &[Seg]) -> Option<Data> {
        self.components.get(component)?.as_ref()?.model()?.get(path)
    }

    /// Доводит всё до покоя: события, модель, привязки, компоновка.
    pub(crate) fn settle(&mut self) {
        // Предел — на случай модели, которая меняется при каждом чтении.
        for _ in 0..32 {
            self.create_components();
            self.run_queue();
            self.store_outgoing();
            let mut changed = self.update_bindings();
            self.update_commands();
            {
                let mut tree = self.tree.borrow_mut();
                if std::mem::take(&mut tree.input.theme_changed) {
                    crate::theme::choose(&mut tree);
                    changed = true;
                }
                if tree.layout_dirty || !tree.soft.is_empty() {
                    tree.layout();
                    changed = true;
                }
                tree.focus_dialog();
                if !self.loaded || !tree.unloaded.is_empty() {
                    changed |= Self::announce_loaded(&mut tree);
                    self.loaded = true;
                }
                changed |= !tree.queue.is_empty()
                    || !tree.outgoing.is_empty()
                    || !tree.new_components.is_empty();
            }
            if !changed {
                break;
            }
        }
        let tree = self.tree.borrow();
        for n in 1..self.nodes.len() {
            if self.nodes[n].is_some_and(|id| !tree.exists(id)) {
                (self.nodes[n], self.components[n]) = (None, None);
            }
        }
        #[cfg(debug_assertions)]
        self.report(&tree);
    }

    /// В отладочной сборке неверные привязки видны в консоли.
    #[cfg(debug_assertions)]
    fn report(&self, tree: &Tree) {
        thread_local!(static SHOWN: Cell<usize> = const { Cell::new(0) });
        if self.source.is_some() {
            for warning in tree.warnings.iter().skip(SHOWN.get()) {
                eprintln!("rustxaml: {warning}");
            }
            SHOWN.set(SHOWN.get().max(tree.warnings.len()));
        }
    }

    fn announce_loaded(tree: &mut Tree) -> bool {
        let mut any = false;
        for id in std::mem::take(&mut tree.unloaded) {
            if tree.node(id).is_some_and(|n| n.handlers.iter().any(|h| h.0 == Event::Loaded)) {
                tree.emit(Event::Loaded, id, Details::default());
                any = true;
            }
        }
        any
    }

    fn create_components(&mut self) {
        loop {
            let new = std::mem::take(&mut self.tree.borrow_mut().new_components);
            if new.is_empty() {
                return;
            }
            for n in new {
                let mut component = self
                    .components
                    .get(n.parent)
                    .and_then(Option::as_ref)
                    .and_then(|c| c.child(&n.name));
                if let Some(c) = &mut component {
                    c.attach(&Names { tree: self.tree.clone(), component: n.component, root: n.node });
                    if c.model().is_some() {
                        let place = Place { component: n.component, path: Vec::new() };
                        let mut tree = self.tree.borrow_mut();
                        if tree.exists(n.node) {
                            tree[n.node].inner_context = Some(Rc::new(place));
                        }
                    }
                }
                self.components.resize_with(self.components.len().max(n.component + 1), || None);
                self.nodes.resize(self.components.len(), None);
                self.components[n.component] = component;
                self.nodes[n.component] = Some(n.node);
            }
        }
    }

    fn update_bindings(&mut self) -> bool {
        let converters = app::state().converters.clone();
        let mut tree = self.tree.borrow_mut();
        tree.update_bindings(&|component, path| self.read(component, path), &converters)
    }

    /// Записывает в модель то, что ввёл пользователь.
    fn store_outgoing(&mut self) {
        let all: Vec<Outgoing> = std::mem::take(&mut self.tree.borrow_mut().outgoing);
        for sent in all {
            let model = self
                .components
                .get_mut(sent.place.component)
                .and_then(Option::as_mut)
                .and_then(|c| c.model_mut());
            let Some(model) = model else { continue };
            let stored = model.set(&sent.place.path, sent.value.clone());
            let now = if stored { model.get(&sent.place.path) } else { None };
            let mut tree = self.tree.borrow_mut();
            if stored {
                tree.accepted(&sent, now);
            }
            if sent.prop == p::Text && tree.exists(sent.node) {
                tree.set(sent.node, p::HasError, !stored);
                tree.finish_edit(sent.node, stored);
            }
        }
    }

    fn update_commands(&mut self) {
        let commands = self.tree.borrow().commands();
        for (node, place) in commands {
            let allowed = self.find_command(&place).is_none_or(|(_, can)| can);
            let mut tree = self.tree.borrow_mut();
            if tree.exists(node) && tree[node].blocked == allowed {
                tree[node].blocked = !allowed;
                // Обновляет триггеры на IsEnabled.
                tree.enabled_changed(node);
            }
        }
    }

    /// Где находится команда и доступна ли она.
    fn find_command(&self, place: &Place) -> Option<(Vec<Seg>, bool)> {
        let model = self.components.get(place.component)?.as_ref()?.model()?;
        command_paths(place).into_iter().find_map(|path| Some((path.clone(), model.can(&path)?)))
    }

    // ---- события ----

    /// Разносит накопленные события; `true` — последнее кто-то обработал до конца.
    fn run_queue(&mut self) -> bool {
        let mut handled = false;
        // Обработчики добавляют новые события, но не бесконечно.
        for _ in 0..1000 {
            self.create_components();
            let Some(action) = self.tree.borrow_mut().queue.pop_front() else { break };
            match action {
                Action::Event { event, source, details } => {
                    let done = self.dispatch(event, source, details);
                    handled = done.0;
                    let answered =
                        matches!(event, Event::PrimaryButtonClick | Event::SecondaryButtonClick | Event::CloseButtonClick);
                    if answered && !done.1 {
                        self.tree.borrow_mut().set(source, p::IsOpen, false);
                    }
                }
                Action::Command { node, place } => self.run_command(node, &place),
                Action::OpenUri(uri) => crate::window_handle::open_uri(&uri),
            }
        }
        handled
    }

    /// Вызывает обработчики события; отдаёт «обработано» и «отменено».
    fn dispatch(&mut self, event: Event, source: NodeId, details: Details) -> (bool, bool) {
        let route: Vec<(NodeId, usize, Rc<str>)> = {
            let tree = self.tree.borrow();
            if !tree.exists(source) {
                return (false, false);
            }
            let depth = if bubbles(event) { usize::MAX } else { 1 };
            // Из меню правой кнопки события не попадают к элементу, у которого оно открыто.
            let edge = tree.ancestors(source).position(|id| tree.is_menu_edge(id)).map_or(depth, |n| n + 1);
            let mut route: Vec<_> = tree
                .ancestors(source)
                .take(depth.min(edge))
                .flat_map(|id| {
                    let node = &tree[id];
                    let component = node.scope.component;
                    node.handlers
                        .iter()
                        .filter(|h| h.0 == event)
                        .map(move |h| (id, component, h.1.clone()))
                        .collect::<Vec<_>>()
                })
                .collect();
            if event.is_preview() {
                route.reverse();
            }
            route
        };
        let (handled, cancelled) = (Cell::new(false), Cell::new(false));
        for (sender, component, method) in route {
            let index = {
                let tree = self.tree.borrow();
                if tree.exists(sender) { tree.data_row(sender) } else { None }
            };
            let args = RoutedArgs {
                sender: Element::new(&self.tree, sender),
                source: Element::new(&self.tree, source),
                details: details.clone(),
                index,
                handled: handled.clone(),
                cancelled: cancelled.clone(),
            };
            if let Some(Some(c)) = self.components.get_mut(component) {
                c.event(&method, &args);
            }
            handled.set(args.handled.get());
            cancelled.set(args.cancelled.get());
            // Введённое в обработчике должно быть видно следующему.
            self.store_outgoing();
            if handled.get() {
                break;
            }
        }
        (handled.get(), cancelled.get())
    }

    fn run_command(&mut self, node: NodeId, place: &Place) {
        let Some((path, true)) = self.find_command(place) else {
            let name = match place.path.last() {
                Some(Seg::Field(name)) => name.to_string(),
                _ => String::new(),
            };
            if self.find_command(place).is_none() {
                self.tree.borrow_mut().warn(format!("в модели нет команды `{name}`"));
            }
            return;
        };
        let argument = {
            let tree = self.tree.borrow();
            let given = if tree.exists(node) { tree.get(node, p::CommandParameter) } else { Value::Null };
            // Номер строки, если команда — у внешних данных: `self.tasks.remove(index)`.
            let own = || match place.path.get(path.len() - 1) {
                Some(Seg::Index(i)) if path.len() < place.path.len() => Some(Data::from(*i)),
                _ => place.path[path.len() - 1..].iter().find_map(|s| match s {
                    Seg::Index(i) => Some(Data::from(*i)),
                    Seg::Field(_) => None,
                }),
            };
            match &given {
                Value::Null => own().unwrap_or(Data::Null),
                Value::Data(d) => match (&d.1, d.0.path.last()) {
                    (Data::Object | Data::List(_), Some(Seg::Index(i))) => Data::from(*i),
                    (data, _) => data.clone(),
                },
                other => other.to_data(),
            }
        };
        let model = self
            .components
            .get_mut(place.component)
            .and_then(Option::as_mut)
            .and_then(|c| c.model_mut());
        if let Some(model) = model
            && !model.call(&path, &argument)
        {
            self.tree.borrow_mut().warn(format!("команда не приняла параметр {argument:?}"));
        }
    }

    /// Спрашивает окно, можно ли его закрыть.
    pub fn try_close(&mut self) -> bool {
        let root = self.tree.borrow().root.expect("окно создано");
        let (_, cancelled) = self.dispatch(Event::Closing, root, Details::default());
        if !cancelled {
            self.dispatch(Event::Closed, root, Details::default());
        }
        self.settle();
        !cancelled
    }

    pub(crate) fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.tree.borrow_mut().requests)
    }

    // ---- живая разметка ----

    fn read_stamps(&self) -> Vec<Option<std::time::SystemTime>> {
        let Some(source) = self.source else { return Vec::new() };
        app::state()
            .sources
            .iter()
            .chain([&source])
            .flat_map(|s| s.files.iter().map(|f| (s.folder, f.0)))
            .map(|(folder, file)| {
                std::fs::metadata(format!("{}/{file}", folder?)).ok()?.modified().ok()
            })
            .collect()
    }

    /// Файл `.xaml` сохранили — окно перестраивается, модель остаётся.
    fn reload_if_changed(&mut self) {
        let Some(source) = self.source else { return };
        let stamps = self.read_stamps();
        if stamps == self.stamps {
            return;
        }
        self.stamps = stamps;
        match load_tree(source) {
            Ok((fresh, document)) => self.replant(fresh, &document.root),
            Err(errors) => {
                for e in errors {
                    eprintln!("rustxaml: {e}");
                }
            }
        }
    }

    /// Заменяет содержимое окна новой разметкой.
    pub(crate) fn replant(&mut self, mut fresh: Tree, root: &Rc<Markup>) {
        {
            let mut tree = self.tree.borrow_mut();
            let (size, scale) = (tree.size, tree.scale);
            plant(&mut fresh, root);
            (fresh.size, fresh.scale, fresh.time) = (size, scale, tree.time);
            fresh.key = tree.key;
            fresh.window = tree.window.take();
            fresh.timers = std::mem::take(&mut tree.timers);
            std::mem::swap(&mut fresh.input.clipboard, &mut tree.input.clipboard);
            // Старые номера не должны указать на новые элементы.
            fresh.inherit_numbers(&tree);
            *tree = fresh;
        }
        self.components.truncate(1);
        self.nodes.truncate(1);
        self.loaded = false;
        self.reattach();
        self.settle();
    }

    fn reattach(&mut self) {
        let root = self.tree.borrow().root.expect("окно создано");
        let names = Names { tree: self.tree.clone(), component: 0, root };
        if let Some(window) = &mut self.components[0] {
            window.attach(&names);
        }
    }

    // ---- кадр ----

    pub fn needs_paint(&self) -> bool {
        self.tree.borrow().paint_dirty
    }

    pub(crate) fn scene(&mut self) -> Scene {
        self.tree.borrow_mut().paint()
    }

    /// Пора ли звать [`move_charts`](Self::move_charts).
    #[doc(hidden)]
    pub fn charts_due(&self, time: f64) -> bool {
        let tree = self.tree.borrow();
        !tree.charts.is_empty() && (tree.charts_fed || time >= tree.next_chart)
    }

    /// Кто рисует окно: `true` - цикл окна сам зовёт [`move_charts`](Self::move_charts).
    #[doc(hidden)]
    pub fn set_direct_charts(&mut self, on: bool) {
        self.tree.borrow_mut().direct_charts = on;
    }

    /// Сдвигает живые графики прямо в готовом кадре: прямоугольники перерисованного. Чего так
    /// не показать (поверх графика лежит карточка), то придёт обычным кадром.
    #[doc(hidden)]
    pub fn move_charts(
        &mut self,
        time: f64,
        plane: &mut rustxaml_render::Plane,
        target: &mut [[u8; 4]],
        rgb: bool,
    ) -> Vec<(u32, u32, u32, u32)> {
        let mut tree = self.tree.borrow_mut();
        let mut shown = Vec::new();
        for (old, new) in tree.step_charts(time) {
            match plane.replace(old, &new, target, rgb) {
                Some(area) if area.2 > 0 => shown.push(area),
                Some(_) => {}
                None => tree.paint_dirty = true,
            }
        }
        shown
    }

    /// Рисует изменившееся в `target`, как цикл окон FossAi: прямоугольники перерисованного.
    #[doc(hidden)]
    pub fn draw_into(
        &mut self,
        plane: &mut rustxaml_render::Plane,
        size: (u32, u32),
        target: &mut [[u8; 4]],
        rgb: bool,
    ) -> Vec<(u32, u32, u32, u32)> {
        let scene = self.scene();
        let scale = self.tree.borrow().scale;
        plane.draw_into(&scene, Color::WHITE, &mut engine().borrow_mut(), scale, size, target, rgb)
    }

    /// Рисует окно в память.
    pub fn render(&mut self, backend: Backend) -> Bitmap {
        let scene = self.scene();
        let (size, scale) = {
            let tree = self.tree.borrow();
            (tree.size, tree.scale)
        };
        let pixels = ((size.0 * scale).round() as u32, (size.1 * scale).round() as u32);
        render_offscreen(&scene, pixels, scale, Color::WHITE, &mut engine().borrow_mut(), backend)
            .unwrap_or_else(|e| panic!("кадр не нарисован: {e}"))
    }

    /// Сообщения о неверных привязках и ресурсах.
    pub fn warnings(&self) -> Vec<String> {
        self.tree.borrow().warnings.clone()
    }

    /// Сколько строк списка существует на самом деле.
    #[doc(hidden)]
    pub fn made_rows(&self, name: &str) -> usize {
        let Some(owner) = self.element(name).id else { return 0 };
        let tree = self.tree.borrow();
        tree.presenter_of(owner)
            .and_then(|n| match &tree[n].state {
                State::Rows(r) => Some(r.made.len()),
                _ => None,
            })
            .unwrap_or(0)
    }
}
