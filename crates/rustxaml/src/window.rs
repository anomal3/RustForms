//! Настоящие окна.

use std::{collections::HashMap, error::Error, sync::Arc, time::Instant};

use rustforms_platform::input::{key_name, map_key, modifiers};
use rustxaml_markup::schema::p;
use rustxaml_render::{Canvas, Color};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition},
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{ModifiersState, PhysicalKey},
    window::{CursorIcon, Theme, Window, WindowId, WindowLevel},
};

use crate::{
    host::{Host, XamlWindow, engine},
    value::Value,
    window_handle::{Request, set_proxy},
};

pub type RunError = Box<dyn Error>;

/// Окно системы глазами дерева.
pub(crate) type Native = Arc<Window>;

/// Показывает окно и работает, пока его не закроют.
pub fn run<W: XamlWindow>(window: W) -> Result<(), RunError> {
    let event_loop = EventLoop::new()?;
    set_proxy(event_loop.create_proxy());
    let mut runtime = Runtime {
        first: Some(Box::new(Host::new(window))),
        windows: HashMap::new(),
        main: None,
        modifiers: ModifiersState::empty(),
        started: Instant::now(),
        error: None,
    };
    event_loop.run_app(&mut runtime)?;
    runtime.error.map_or(Ok(()), Err)
}

type Finish = Box<dyn FnOnce(&mut dyn std::any::Any, &mut dyn std::any::Any, bool)>;

struct Open {
    /// Страницы должны исчезнуть раньше окна, внутри которого они стоят.
    webs: crate::web::Webs,
    window: Arc<Window>,
    canvas: Canvas,
    host: Box<Host>,
    parent: Option<WindowId>,
    modal: bool,
    finish: Option<Finish>,
    title: String,
    cursor: CursorIcon,
    theme: Option<Theme>,
    /// Идёт переход или крутится кольцо: кадры нужны подряд.
    running: bool,
}

struct Runtime {
    first: Option<Box<Host>>,
    windows: HashMap<WindowId, Open>,
    main: Option<WindowId>,
    modifiers: ModifiersState,
    started: Instant,
    error: Option<RunError>,
}

fn cursor(kind: u8) -> CursorIcon {
    match kind {
        1 => CursorIcon::Pointer,
        2 => CursorIcon::Text,
        3 => CursorIcon::EwResize,
        4 => CursorIcon::NsResize,
        5 => CursorIcon::Move,
        6 => CursorIcon::Crosshair,
        7 => CursorIcon::NotAllowed,
        8 => CursorIcon::Wait,
        _ => CursorIcon::Default,
    }
}

impl Open {
    fn paint(&mut self) -> Result<(), RunError> {
        let scene = self.host.scene();
        // Фон рисует само окно, а под прозрачным виден фон системы.
        let clear =
            if self.canvas.is_transparent() { Color::rgba(0, 0, 0, 0) } else { Color::WHITE };
        self.canvas.draw(&scene, clear, &mut engine().borrow_mut())?;
        Ok(())
    }

    /// Переносит в настоящее окно то, что изменилось в дереве.
    fn sync(&mut self) {
        self.webs.sync(&self.window, &mut self.host.tree.borrow_mut());
        let tree = self.host.tree.borrow();
        let root = tree.root.expect("окно создано");
        let title = tree.text(root, p::Title);
        if *title != *self.title {
            self.window.set_title(&title);
            self.title = title.to_string();
        }
        let under = tree.input.pressed.or(tree.input.hover.first().copied());
        let border = under.filter(|&id| tree[id].ty == rustxaml_markup::schema::T::GridSplitter);
        let icon = border
            .map(|id| if tree.splits_columns(id) { CursorIcon::EwResize } else { CursorIcon::NsResize })
            .or_else(|| under
            .and_then(|id| tree.ancestors(id).find(|&n| tree.is_set(n, p::Cursor)))
            .map(|n| cursor(tree.option(n, p::Cursor))))
            .unwrap_or(CursorIcon::Default);
        if icon != self.cursor {
            self.window.set_cursor(icon);
            self.cursor = icon;
        }
        // Заголовок окна в той же теме.
        let theme = Some(if tree.dark { Theme::Dark } else { Theme::Light });
        if theme != self.theme {
            let own = tree.option(root, p::RequestedTheme) != 0;
            self.window.set_theme(if own { theme } else { None });
            self.theme = theme;
        }
        // Окно редактора ввода — рядом с курсором.
        let editing = tree.input.focus.filter(|&f| tree.edit(f).is_some());
        self.window.set_ime_allowed(editing.is_some());
        if let Some(id) = editing {
            let r = tree.window_rect(id);
            self.window.set_ime_cursor_area(
                LogicalPosition::new(r.x, r.y),
                LogicalSize::new(r.width, r.height),
            );
        }
        if tree.paint_dirty {
            self.window.request_redraw();
        }
    }
}

impl Runtime {
    fn create(
        &mut self,
        event_loop: &ActiveEventLoop,
        mut host: Box<Host>,
        parent: Option<WindowId>,
        modal: bool,
        finish: Option<Finish>,
    ) -> Result<WindowId, RunError> {
        let owner = parent.and_then(|id| self.windows.get(&id)).map(|o| o.window.clone());
        let (attributes, place, backdrop) = {
            let mut tree = host.tree.borrow_mut();
            let root = tree.root.expect("окно создано");
            let fit = tree.option(root, p::SizeToContent);
            if fit != 0 {
                let screen = (4000.0, 4000.0);
                let size = tree.wanted_size(screen);
                if fit != 3 {
                    tree.size.0 = size.0;
                }
                if fit != 2 {
                    tree.size.1 = size.1;
                }
            }
            let (width, height) = tree.size;
            let mut a = Window::default_attributes()
                .with_title(tree.text(root, p::Title).to_string())
                .with_inner_size(LogicalSize::new(width, height))
                .with_resizable(tree.option(root, p::ResizeMode) == 0)
                // Показывается после первого кадра: без белой вспышки.
                .with_visible(false);
            let limit = |w, h| LogicalSize::new(tree.number(root, w), tree.number(root, h));
            let (min, max) = (limit(p::MinWidth, p::MinHeight), limit(p::MaxWidth, p::MaxHeight));
            if min.width > 0.0 || min.height > 0.0 {
                a = a.with_min_inner_size(min);
            }
            if max.width.is_finite() && max.height.is_finite() {
                a = a.with_max_inner_size(max);
            }
            if tree.flag(root, p::Topmost) {
                a = a.with_window_level(WindowLevel::AlwaysOnTop);
            }
            if let Value::Text(icon) = tree.get(root, p::Icon) {
                let file = tree[root].origin.and_then(|o| tree.context.files.get(o.0).cloned());
                if let Some(image) = tree.load_image(file.as_deref(), &icon) {
                    let (w, h) = image.size();
                    a = a.with_window_icon(winit::window::Icon::from_rgba(image.to_rgba(), w, h).ok());
                }
            }
            let backdrop = tree.option(root, p::SystemBackdrop) == 1 && mica_available();
            (a, tree.option(root, p::WindowStartupLocation), backdrop)
        };
        let over = owner.as_deref().filter(|_| modal);
        let build = |backdrop| -> Result<_, RunError> {
            let attributes = platform(attributes.clone(), over, backdrop);
            let window = Arc::new(event_loop.create_window(attributes)?);
            let canvas = Canvas::new(window.clone(), backdrop)?;
            Ok((window, canvas))
        };
        let (mut window, mut canvas) = build(backdrop)?;
        if backdrop && !canvas.is_transparent() {
            // Без видеокарты рисовать в прозрачное окно нечем: нужно обычное.
            drop(canvas);
            (window, canvas) = build(false)?;
        }
        let outer = window.outer_size();
        let area = match (&owner, place) {
            (Some(owner), _) => owner.outer_position().ok().map(|at| (at, owner.outer_size())),
            (None, 1) => window
                .current_monitor()
                .or_else(|| event_loop.primary_monitor())
                .map(|m| (m.position(), m.size())),
            _ => None,
        };
        if let Some((at, size)) = area {
            window.set_outer_position(PhysicalPosition::new(
                at.x + (size.width as i32 - outer.width as i32) / 2,
                (at.y + (size.height as i32 - outer.height as i32) / 2).max(at.y),
            ));
        }
        {
            let mut tree = host.tree.borrow_mut();
            tree.window = Some(window.clone());
            tree.backdrop = canvas.is_transparent();
            tree.input.clipboard.connect();
            if let Some(theme) = window.theme() {
                tree.forced_dark = Some(theme == Theme::Dark);
            }
            tree.input.theme_changed = true;
        }
        let scale = window.scale_factor();
        let size = window.inner_size().to_logical::<f32>(scale);
        host.resize(size.width, size.height, scale as f32);
        host.tick(self.started.elapsed().as_secs_f64());
        let id = window.id();
        let mut open = Open {
            webs: Default::default(),
            window,
            canvas,
            host,
            parent,
            modal,
            finish,
            title: String::new(),
            cursor: CursorIcon::Default,
            theme: None,
            running: false,
        };
        open.sync();
        open.paint()?;
        open.window.set_visible(true);
        open.window.request_redraw();
        self.windows.insert(id, open);
        Ok(id)
    }

    /// Диалог, из-за которого окно не принимает ввод.
    fn blocking(&self, id: WindowId) -> Option<Arc<Window>> {
        self.windows.values().find(|o| o.parent == Some(id) && o.modal).map(|o| o.window.clone())
    }

    fn close(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        let Some(open) = self.windows.get_mut(&id) else { return };
        if !open.host.try_close() {
            return;
        }
        let children: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|(_, o)| o.parent == Some(id) && o.modal)
            .map(|(&child, _)| child)
            .collect();
        for child in children {
            self.windows.remove(&child);
        }
        let Some(mut closed) = self.windows.remove(&id) else { return };
        if Some(id) == self.main {
            self.windows.clear();
            event_loop.exit();
            return;
        }
        if let Some(parent) = closed.parent.and_then(|p| self.windows.get_mut(&p)) {
            let accepted = closed.host.tree.borrow().accepted;
            if let Some(finish) = closed.finish.take()
                && let (Some(me), Some(dialog)) =
                    (parent.host.window_any(), closed.host.window_any())
            {
                finish(me, dialog, accepted);
            }
            parent.host.settle();
            parent.window.focus_window();
        }
    }

    /// Выполняет просьбы окон и обновляет их.
    fn settle(&mut self, event_loop: &ActiveEventLoop) {
        loop {
            let next = self.windows.iter_mut().find_map(|(&id, o)| {
                let requests = o.host.take_requests();
                (!requests.is_empty()).then_some((id, requests))
            });
            let Some((id, requests)) = next else { break };
            for request in requests {
                match request {
                    Request::Close => self.close(event_loop, id),
                    Request::Open { host, modal, finish } => {
                        if let Err(error) = self.create(event_loop, host, Some(id), modal, finish) {
                            self.error = Some(error);
                            event_loop.exit();
                            return;
                        }
                    }
                }
            }
        }
        for open in self.windows.values_mut() {
            open.sync();
        }
    }
}

/// Фон Mica есть начиная с Windows 11.
fn mica_available() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
        use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: структура своя, её размер записан в первом поле.
        unsafe { RtlGetVersion(&mut info) };
        info.dwBuildNumber >= 22621
    }
    #[cfg(not(windows))]
    false
}

#[cfg(windows)]
fn platform(
    mut attributes: winit::window::WindowAttributes,
    owner: Option<&Window>,
    backdrop: bool,
) -> winit::window::WindowAttributes {
    use winit::{
        platform::windows::{BackdropType, WindowAttributesExtWindows},
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
    };
    if backdrop {
        attributes = attributes
            .with_no_redirection_bitmap(true)
            .with_system_backdrop(BackdropType::MainWindow);
    }
    // Диалог держится поверх своего владельца.
    if let Some(owner) = owner
        && let Ok(handle) = owner.window_handle()
        && let RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        attributes = attributes.with_owner_window(handle.hwnd.get());
    }
    attributes
}

#[cfg(not(windows))]
fn platform(
    attributes: winit::window::WindowAttributes,
    _owner: Option<&Window>,
    _backdrop: bool,
) -> winit::window::WindowAttributes {
    attributes
}

impl ApplicationHandler for Runtime {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let time = self.started.elapsed().as_secs_f64();
        let mut next = f64::INFINITY;
        let mut running = false;
        for open in self.windows.values_mut() {
            for (node, event, text) in open.webs.take_events() {
                open.host.web_event(node, event, text);
            }
            open.running = open.host.tick(time);
            running |= open.running;
            next = next.min(open.host.next_wakeup().unwrap_or(f64::INFINITY));
        }
        self.settle(event_loop);
        event_loop.set_control_flow(if running {
            // Для глаза хватает 60 кадров в секунду, а батарея дольше живёт.
            ControlFlow::WaitUntil(Instant::now() + std::time::Duration::from_millis(16))
        } else if next.is_finite() {
            ControlFlow::WaitUntil(self.started + std::time::Duration::from_secs_f64(next.max(0.0)))
        } else {
            ControlFlow::Wait
        });
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _: ()) {
        for open in self.windows.values_mut() {
            open.host.run_posted();
        }
        self.settle(event_loop);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some(first) = self.first.take() else { return };
        match self.create(event_loop, first, None, false, None) {
            Ok(id) => {
                self.main = Some(id);
                self.settle(event_loop);
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let WindowEvent::ModifiersChanged(state) = &event {
            self.modifiers = state.state();
        }
        let mods = modifiers(self.modifiers);
        if let Some(dialog) = self.blocking(id) {
            match event {
                WindowEvent::MouseInput { .. }
                | WindowEvent::Focused(true)
                | WindowEvent::CloseRequested => {
                    dialog.focus_window();
                    return;
                }
                WindowEvent::KeyboardInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::Ime(_)
                | WindowEvent::CursorMoved { .. } => return,
                _ => {}
            }
        }
        let Some(open) = self.windows.get_mut(&id) else { return };
        let scale = open.window.scale_factor();
        let host = &mut open.host;
        host.set_modifiers(mods);
        match event {
            WindowEvent::CloseRequested => self.close(event_loop, id),
            WindowEvent::RedrawRequested => {
                if let Err(error) = open.paint() {
                    self.error = Some(error);
                    event_loop.exit();
                }
                return;
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    let size = size.to_logical::<f32>(scale);
                    host.resize(size.width, size.height, scale as f32);
                    // Во время растягивания кадр нужен сразу, иначе край отстаёт от мыши.
                    if let Err(error) = open.paint() {
                        self.error = Some(error);
                        event_loop.exit();
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let size = open.window.inner_size().to_logical::<f32>(scale_factor);
                host.resize(size.width, size.height, scale_factor as f32);
            }
            WindowEvent::ThemeChanged(theme) => {
                let mut tree = host.tree.borrow_mut();
                tree.forced_dark = Some(theme == Theme::Dark);
                tree.system = crate::theme::accent();
                tree.input.theme_changed = true;
                drop(tree);
                host.settle();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f32>(scale);
                host.mouse_move(p.x, p.y);
            }
            WindowEvent::CursorLeft { .. } => host.mouse_leave(),
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => host.mouse_down(),
                (MouseButton::Left, ElementState::Released) => host.mouse_up(),
                (MouseButton::Right, ElementState::Released) => host.right_click(),
                _ => return,
            },
            WindowEvent::MouseWheel { delta, .. } => host.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => y * 3.0,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / scale as f32 / 16.0,
            }),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                let (key, name) = match event.physical_key {
                    PhysicalKey::Code(code) => (map_key(code, mods), key_name(code)),
                    PhysicalKey::Unidentified(_) => (None, String::new()),
                };
                if event.state == ElementState::Released {
                    host.key_up(key, &name);
                } else {
                    host.key_down(key, &name);
                    if !mods.command
                        && let Some(text) = &event.text
                        && !text.chars().any(char::is_control)
                    {
                        host.text_input(text);
                    }
                }
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => host.preedit(&text),
            WindowEvent::Ime(Ime::Commit(text)) => host.text_input(&text),
            WindowEvent::Focused(false) => host.focus_lost(),
            WindowEvent::Focused(true) => host.focus_gained(),
            _ => return,
        }
        self.settle(event_loop);
    }
}
