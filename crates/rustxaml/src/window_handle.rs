//! Окно глазами кода: заголовок, диалоги, другие окна, таймеры, работа из потоков.

use std::{
    any::Any,
    cell::RefCell,
    ops::Deref,
    path::PathBuf,
    rc::Rc,
    sync::Mutex,
    time::Duration,
};

use rustforms_platform::dialogs::{self, FileFilter};
use rustxaml_markup::schema::p;
#[cfg(not(target_os = "freeos"))]
use winit::event_loop::EventLoopProxy;

use crate::{
    element::{Element, Shared},
    host::{Host, XamlWindow},
    value::Value,
};

type Finish = Box<dyn FnOnce(&mut dyn Any, &mut dyn Any, bool)>;

/// Просьба к системе окон.
pub(crate) enum Request {
    Close,
    Open { host: Box<Host>, modal: bool, finish: Option<Finish> },
}

type Tick = Rc<RefCell<dyn FnMut(&mut dyn Any)>>;

pub(crate) struct Timer {
    id: u64,
    pub next: f64,
    pub every: Option<f64>,
    pub action: Tick,
}

/// Работающий таймер.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerId(u64);

/// Тема окна.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    /// Как в системе.
    #[default]
    System,
    Light,
    Dark,
}

/// Своё окно. Это поле `window` в структуре окна.
#[derive(Clone, Debug, PartialEq)]
pub struct Window(Element);

impl Deref for Window {
    type Target = Element;

    fn deref(&self) -> &Element {
        &self.0
    }
}

impl From<Element> for Window {
    fn from(element: Element) -> Self {
        Self(element)
    }
}

impl Default for Window {
    fn default() -> Self {
        Self(Element::empty())
    }
}

impl Window {
    pub(crate) fn shared(&self) -> Shared {
        self.0.tree.clone().expect("окно создаётся через load()")
    }

    fn native(&self) -> Option<crate::window::Native> {
        self.0.tree.as_ref()?.borrow().window.clone()
    }

    pub fn title(&self) -> String {
        self.0.read(p::Title).text().to_string()
    }

    pub fn set_title(&self, title: impl Into<String>) {
        self.0.write(p::Title, title.into().into());
    }

    /// Свёрнуто ли окно: считать и показывать данные незачем, его никто не видит. Сообщает
    /// только стол FossAi. Вернувшемуся окну его таймеры срабатывают сразу.
    pub fn is_minimized(&self) -> bool {
        self.0.tree.as_ref().is_some_and(|t| t.borrow().minimized)
    }

    /// Даёт картинке имя: `<Image Source="имя"/>` или привязка с этим текстом покажет её.
    /// Для картинок, которых нет файлами, - например значков программ от системы.
    pub fn add_image(&self, name: &str, image: rustxaml_render::Image) {
        if let Some(tree) = &self.0.tree {
            tree.borrow_mut().add_image(name, Rc::new(image));
        }
    }

    pub fn set_theme(&self, theme: Theme) {
        self.0.write(p::RequestedTheme, Value::Enum(theme as u8));
    }

    /// Тёмная ли тема сейчас.
    pub fn is_dark(&self) -> bool {
        self.0.tree.as_ref().is_some_and(|t| t.borrow().dark)
    }

    /// Закрывает окно после текущего обработчика.
    pub fn close(&self) {
        if let Some(tree) = &self.0.tree {
            tree.borrow_mut().requests.push(Request::Close);
        }
    }

    /// Закрывает диалог с согласием: в `show_dialog` придёт `true`.
    pub fn accept(&self) {
        if let Some(tree) = &self.0.tree {
            let mut tree = tree.borrow_mut();
            tree.accepted = true;
            tree.requests.push(Request::Close);
        }
    }

    /// Открывает ещё одно окно.
    pub fn show<W: XamlWindow>(&self, window: W) {
        let host = Box::new(Host::new(window));
        if let Some(tree) = &self.0.tree {
            tree.borrow_mut().requests.push(Request::Open { host, modal: false, finish: None });
        }
    }

    /// Открывает окно, которое не даёт работать с этим, пока не закроется. Затем вызывает
    /// `done`: это окно, закрытый диалог и согласился ли пользователь.
    pub fn show_dialog<Me: 'static, W: XamlWindow>(
        &self,
        window: W,
        done: impl FnOnce(&mut Me, &mut W, bool) + 'static,
    ) {
        let host = Box::new(Host::new(window));
        let finish: Finish = Box::new(move |me, dialog, accepted| {
            if let (Some(me), Some(dialog)) = (me.downcast_mut(), dialog.downcast_mut()) {
                done(me, dialog, accepted);
            }
        });
        if let Some(tree) = &self.0.tree {
            let request = Request::Open { host, modal: true, finish: Some(finish) };
            tree.borrow_mut().requests.push(request);
        }
    }

    // Без настоящего окна (тесты) системные диалоги не показываются.

    #[cfg(not(target_os = "freeos"))]
    pub fn message_box(&self, title: &str, text: &str) {
        if let Some(window) = self.native() {
            dialogs::message_box(&window, title, text);
        }
    }

    /// Вопрос «Да / Нет».
    #[cfg(not(target_os = "freeos"))]
    pub fn confirm(&self, title: &str, text: &str) -> bool {
        self.native().is_some_and(|w| dialogs::confirm(&w, title, text))
    }

    #[cfg(not(target_os = "freeos"))]
    pub fn open_file(&self, filters: &[FileFilter]) -> Option<PathBuf> {
        dialogs::open_file(&*self.native()?, filters)
    }

    #[cfg(not(target_os = "freeos"))]
    pub fn save_file(&self, name: &str, filters: &[FileFilter]) -> Option<PathBuf> {
        dialogs::save_file(&*self.native()?, name, filters)
    }

    #[cfg(not(target_os = "freeos"))]
    pub fn pick_folder(&self) -> Option<PathBuf> {
        dialogs::pick_folder(&*self.native()?)
    }

    // FossAi: выбор файла — окно системы `/bin/filedlg`, сообщения — своё окно RustXaml.

    #[cfg(target_os = "freeos")]
    pub fn message_box(&self, title: &str, text: &str) {
        if let Some(window) = self.native() {
            crate::window::message(window, title, text, false);
        }
    }

    /// Вопрос «Да / Нет».
    #[cfg(target_os = "freeos")]
    pub fn confirm(&self, title: &str, text: &str) -> bool {
        self.native().is_some_and(|w| crate::window::message(w, title, text, true))
    }

    #[cfg(target_os = "freeos")]
    pub fn open_file(&self, filters: &[FileFilter]) -> Option<PathBuf> {
        dialogs::open_file(self.native()?, filters)
    }

    #[cfg(target_os = "freeos")]
    pub fn save_file(&self, name: &str, filters: &[FileFilter]) -> Option<PathBuf> {
        dialogs::save_file(self.native()?, name, filters)
    }

    #[cfg(target_os = "freeos")]
    pub fn pick_folder(&self) -> Option<PathBuf> {
        dialogs::pick_folder(self.native()?)
    }

    fn timer<Me: 'static>(
        &self,
        delay: Duration,
        repeat: bool,
        mut action: impl FnMut(&mut Me) + 'static,
    ) -> TimerId {
        let Some(tree) = &self.0.tree else { return TimerId(0) };
        let mut tree = tree.borrow_mut();
        tree.last_timer += 1;
        let id = tree.last_timer;
        let every = delay.as_secs_f64().max(0.001);
        let next = tree.time + every;
        tree.timers.push(Timer {
            id,
            next,
            every: repeat.then_some(every),
            action: Rc::new(RefCell::new(move |me: &mut dyn Any| {
                if let Some(me) = me.downcast_mut() {
                    action(me);
                }
            })),
        });
        TimerId(id)
    }

    /// Вызывает действие через равные промежутки:
    /// `self.window.every(Duration::from_millis(30), |me: &mut MainWindow| me.step())`.
    pub fn every<Me: 'static>(&self, period: Duration, action: impl FnMut(&mut Me) + 'static) -> TimerId {
        self.timer(period, true, action)
    }

    /// Вызывает действие один раз через заданное время.
    pub fn after<Me: 'static>(&self, delay: Duration, action: impl FnMut(&mut Me) + 'static) -> TimerId {
        self.timer(delay, false, action)
    }

    pub fn stop(&self, timer: TimerId) {
        if let Some(tree) = &self.0.tree {
            tree.borrow_mut().timers.retain(|t| t.id != timer.0);
        }
    }

    /// Ручка для других потоков.
    pub fn dispatcher(&self) -> Dispatcher {
        Dispatcher { key: self.0.tree.as_ref().map_or(0, |t| t.borrow().key) }
    }
}

type Posted = Box<dyn FnOnce(&mut dyn Any) + Send>;

static POSTED: Mutex<Vec<(usize, Posted)>> = Mutex::new(Vec::new());
#[cfg(not(target_os = "freeos"))]
static PROXY: std::sync::OnceLock<EventLoopProxy<()>> = std::sync::OnceLock::new();

#[cfg(not(target_os = "freeos"))]
pub(crate) fn set_proxy(proxy: EventLoopProxy<()>) {
    let _ = PROXY.set(proxy);
}

/// Будит цикл окон: есть что обработать.
#[cfg(not(target_os = "freeos"))]
pub(crate) fn wake() {
    if let Some(proxy) = PROXY.get() {
        let _ = proxy.send_event(());
    }
}

/// FossAi: цикл окон сам заглядывает в очередь каждые 30 мс.
#[cfg(target_os = "freeos")]
pub(crate) fn wake() {}

fn posted() -> std::sync::MutexGuard<'static, Vec<(usize, Posted)>> {
    POSTED.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn take_posted(key: usize) -> Vec<Posted> {
    posted().extract_if(.., |p| p.0 == key).map(|p| p.1).collect()
}

/// Передаёт работу из другого потока в поток окна: менять окно можно только там.
#[derive(Clone, Copy, Debug)]
pub struct Dispatcher {
    key: usize,
}

impl Dispatcher {
    /// `dispatcher.post(move |me: &mut MainWindow| me.vm.progress = 50);`
    pub fn post<Me: 'static>(&self, action: impl FnOnce(&mut Me) + Send + 'static) {
        let action: Posted = Box::new(move |me| {
            if let Some(me) = me.downcast_mut() {
                action(me);
            }
        });
        posted().push((self.key, action));
        wake();
    }
}

/// Открывает адрес в браузере. Только сайты и почта: программу так не запустить.
pub(crate) fn open_uri(uri: &str) {
    let allowed = ["https://", "http://", "mailto:"].iter().any(|s| uri.starts_with(s));
    if !allowed || uri.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | ' ')) {
        eprintln!("rustxaml: адрес не открыт: {uri}");
        return;
    }
    // FossAi: родной браузер OBSOS, если он установлен.
    #[cfg(target_os = "freeos")]
    {
        const OBSOS: &str = "/opt/obsos/bin/obsos";
        if std::path::Path::new(OBSOS).exists() {
            let _ = rustforms_platform::fossai::spawn(&format!("{OBSOS} {uri}"));
        }
        return;
    }
    #[cfg_attr(target_os = "freeos", allow(unreachable_code))]
    let (program, before): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let _ = std::process::Command::new(program).args(before).arg(uri).spawn();
}
