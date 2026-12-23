//! Настоящие окна в FossAi: окна стола FossAi вместо winit.
//!
//! Цикл как у программ на `mini_ui`: очередь событий окна спрашивается раз в 30 мс (16 мс, пока
//! идёт переход), кадр рисует процессор прямо в поверхность окна и показывает только
//! изменившийся прямоугольник. Программа живёт, пока открыто её главное окно, — служб и
//! потоков в простое нет.

use std::{error::Error, time::{Duration, Instant}};

use rustforms_platform::{
    fossai::{
        self, BUTTON_MIDDLE, BUTTON_RIGHT, Cursor, WIN_CLOSE, WIN_FOCUS, WIN_KEY, WIN_KEY_NAMED, WIN_KEYUP, WIN_LEAVE,
        WIN_MOD_ALT, WIN_MOD_CTRL, WIN_MODS, WIN_MOVE, WIN_OWNER_CENTER, WIN_OWNER_MODAL, WIN_POINTER, WIN_RELEASE,
        WIN_RESIZE, WIN_SHOWN, WIN_STYLE_RESIZABLE, WIN_WHEEL, WinEvent,
    },
    input::{fossai_key, fossai_modifiers},
};
use rustxaml_markup::schema::p;
use rustxaml_render::{Canvas, Color};

use crate::{
    host::{Host, XamlWindow, engine},
    window_handle::Request,
};

pub type RunError = Box<dyn Error>;

/// Окно системы глазами дерева: номер окна стола.
pub(crate) type Native = i64;

type Finish = Box<dyn FnOnce(&mut dyn std::any::Any, &mut dyn std::any::Any, bool)>;

/// Сколько ждать стола при открытии окна: при загрузке он занят.
const OPEN_PATIENCE_S: u64 = 30;
/// Как часто спрашивать очередь событий в покое и во время переходов.
const POLL: Duration = Duration::from_millis(30);
const FRAME: Duration = Duration::from_millis(16);
/// Как часто сверять тему и масштаб стола.
const DESKTOP_CHECK: Duration = Duration::from_secs(2);
/// Окно, занятое работой дольше этой доли времени, пишет в журнал, на что оно уходит.
const BUSY_REPORT: Duration = Duration::from_secs(10);
const BUSY_SHARE: f64 = 0.1;

/// На что уходит время окна (журнал при занятости, см. [`BUSY_SHARE`]).
#[derive(Default)]
struct Stats {
    tick: Duration,
    scene: Duration,
    paint: Duration,
    /// Сдвиг живых графиков в готовом кадре.
    charts: Duration,
    frames: u32,
    pixels: u64,
}

/// Показывает окно и работает, пока его не закроют.
pub fn run<W: XamlWindow>(window: W) -> Result<(), RunError> {
    let desktop = fossai::desktop().ok_or("rustxaml: на этой машине нет графики")?;
    let mut runtime = Runtime::new(desktop);
    let main = runtime.create(Box::new(Host::new(window)), None, false, None)?;
    runtime.settle()?;
    loop {
        let input = runtime.pump();
        if !runtime.windows.iter().any(|o| o.window.id() == main) {
            return Ok(());
        }
        let running = runtime.advance(input)?;
        std::thread::sleep(if running { FRAME } else { POLL });
    }
}

/// Сообщение или вопрос «Да / Нет» отдельным окном над `owner`: возвращается после закрытия.
pub(crate) fn message(owner: Native, title: &str, text: &str, yes_no: bool) -> bool {
    let Some(desktop) = fossai::desktop() else { return false };
    let mut dialog = crate::message::MessageWindow::load();
    dialog.vm.text = text.to_owned();
    dialog.vm.yes_no = yes_no;
    dialog.window.set_title(title);
    let mut runtime = Runtime::new(desktop);
    let Ok(id) = runtime.create(Box::new(Host::new(dialog)), Some(owner), true, None) else { return false };
    if runtime.settle().is_err() {
        return false;
    }
    loop {
        let input = runtime.pump();
        if let Some(&(_, accepted)) = runtime.closed.iter().find(|c| c.0 == id) {
            return accepted;
        }
        match runtime.advance(input) {
            Ok(running) => std::thread::sleep(if running { FRAME } else { POLL }),
            Err(_) => return false,
        }
        if let Some(&(_, accepted)) = runtime.closed.iter().find(|c| c.0 == id) {
            return accepted;
        }
    }
}

struct Open {
    /// `WebView` и `MediaElement`: движка страниц в FossAi нет — на их месте рамка с адресом.
    webs: crate::web::Webs,
    window: fossai::Window,
    canvas: Canvas,
    host: Box<Host>,
    parent: Option<Native>,
    modal: bool,
    finish: Option<Finish>,
    title: String,
    limits: ((u32, u32), (u32, u32)),
    /// Маска `WIN_MOD_*` последнего события.
    mods: i32,
    /// Стол не принял прошлый кадр: показать окно целиком ещё раз.
    unshown: bool,
    running: bool,
    /// Окно свёрнуто: ни кадров, ни привязок, только таймеры программы.
    minimized: bool,
    stats: Stats,
}

struct Runtime {
    windows: Vec<Open>,
    desktop: fossai::Desktop,
    started: Instant,
    checked: Instant,
    /// Когда окна последний раз отчитались о занятости.
    reported: Instant,
    /// Закрытые окна и согласился ли пользователь.
    closed: Vec<(Native, bool)>,
}

fn cursor(kind: u8) -> Cursor {
    match kind {
        1 => Cursor::Hand,
        2 => Cursor::Text,
        3 => Cursor::ResizeEw,
        4 => Cursor::ResizeNs,
        5 | 6 => Cursor::Move,
        7 => Cursor::NotAllowed,
        _ => Cursor::Arrow,
    }
}

/// Размер в точках макета: 0 — без предела.
fn limit(value: f32) -> u32 {
    if value.is_finite() && value > 0.0 { value.round() as u32 } else { 0 }
}

impl Open {
    fn scale(&self) -> f32 {
        self.host.tree.borrow().scale
    }

    fn paint(&mut self) {
        let started = Instant::now();
        let scene = self.host.scene();
        let built = Instant::now();
        self.stats.scene += built - started;
        self.stats.frames += 1;
        let (width, height) = self.window.size();
        let scale = self.scale();
        let rgb = fossai::desktop().is_none_or(|d| d.rgb);
        let drawn = self.canvas.draw_into(
            &scene,
            Color::WHITE,
            &mut engine().borrow_mut(),
            scale,
            (width, height),
            self.window.pixels(),
            rgb,
        );
        // Только изменившиеся прямоугольники: таблица, где сменилось одно число, не
        // гонит через стол всё окно.
        self.stats.paint += built.elapsed();
        if self.unshown {
            self.stats.pixels += u64::from(width) * u64::from(height);
            self.unshown = !self.window.commit(0, 0, width, height);
            return;
        }
        for (x, y, w, h) in drawn {
            self.stats.pixels += u64::from(w) * u64::from(h);
            if !self.window.commit(x, y, w, h) {
                self.unshown = true;
            }
        }
    }

    /// Живые графики едут, пока остальное окно стоит.
    fn move_charts(&mut self, time: f64) {
        if !self.host.charts_due(time) {
            return;
        }
        let rgb = fossai::desktop().is_none_or(|d| d.rgb);
        let started = Instant::now();
        let moved = self.host.move_charts(time, &mut self.canvas, self.window.pixels(), rgb);
        for (x, y, w, h) in moved {
            self.stats.pixels += u64::from(w) * u64::from(h);
            if !self.window.commit(x, y, w, h) {
                self.unshown = true;
            }
        }
        self.stats.charts += started.elapsed();
    }

    /// Переносит в окно стола то, что изменилось в дереве.
    fn sync(&mut self) {
        self.webs.sync(&self.window, &mut self.host.tree.borrow_mut());
        let tree = self.host.tree.borrow();
        let root = tree.root.expect("окно создано");
        let title = tree.text(root, p::Title);
        if *title != *self.title {
            self.window.set_title(&title);
            self.title = title.to_string();
        }
        let limits = (
            (limit(tree.number(root, p::MinWidth)), limit(tree.number(root, p::MinHeight))),
            (limit(tree.number(root, p::MaxWidth)), limit(tree.number(root, p::MaxHeight))),
        );
        if limits != self.limits {
            self.window.set_limits(limits.0, limits.1);
            self.limits = limits;
        }
        let under = tree.input.pressed.or(tree.input.hover.first().copied());
        let border = under.filter(|&id| tree[id].ty == rustxaml_markup::schema::T::GridSplitter);
        let icon = border
            .map(|id| if tree.splits_columns(id) { Cursor::ResizeEw } else { Cursor::ResizeNs })
            .or_else(|| {
                under
                    .and_then(|id| tree.ancestors(id).find(|&n| tree.is_set(n, p::Cursor)))
                    .map(|n| cursor(tree.option(n, p::Cursor)))
            })
            .or_else(|| {
                // Как в Windows: над полем ввода — курсор текста.
                under.filter(|&id| tree.edit(id).is_some()).map(|_| Cursor::Text)
            })
            .unwrap_or(Cursor::Arrow);
        drop(tree);
        self.window.set_cursor(icon);
    }

    /// Событие окна стола. `true` — окно просят закрыть.
    fn event(&mut self, event: WinEvent) -> bool {
        let scale = self.scale();
        let point = |e: &WinEvent| (e.x as f32 / scale, e.y as f32 / scale);
        let host = &mut self.host;
        match event.kind {
            WIN_CLOSE => return true,
            WIN_RESIZE => {
                let (w, h) = (event.x.max(1) as u32, event.y.max(1) as u32);
                if self.window.resize(w, h) {
                    host.resize(w as f32 / scale, h as f32 / scale, scale);
                    self.unshown = true;
                }
            }
            WIN_MOVE => {
                let (x, y) = point(&event);
                host.mouse_move(x, y);
            }
            WIN_LEAVE => host.mouse_leave(),
            WIN_MODS => {
                self.mods = event.code as i32;
                host.set_modifiers(fossai_modifiers(self.mods));
            }
            WIN_POINTER => {
                let (x, y) = point(&event);
                host.mouse_move(x, y);
                match event.code {
                    BUTTON_RIGHT => host.right_click(),
                    BUTTON_MIDDLE => {}
                    _ => host.mouse_down(),
                }
            }
            WIN_RELEASE if event.code & 1 != 0 => {
                let (x, y) = point(&event);
                host.mouse_move(x, y);
                host.mouse_up();
            }
            WIN_WHEEL => host.wheel(event.x as f32 * 3.0),
            WIN_KEY | WIN_KEYUP => {
                self.mods = event.x;
                let mods = fossai_modifiers(self.mods);
                host.set_modifiers(mods);
                let (key, name) = fossai_key(event.code, event.x, event.y.max(0) as u32);
                if event.kind == WIN_KEYUP {
                    host.key_up(key, &name);
                } else {
                    host.key_down(key, &name);
                    let ctrl = self.mods & WIN_MOD_CTRL != 0;
                    let alt = self.mods & WIN_MOD_ALT != 0;
                    // AltGr европейских раскладок приходит как Ctrl+Alt и печатает знак.
                    let printable = event.code >= 32 && event.code != 127 && event.code < WIN_KEY_NAMED;
                    if printable && (!ctrl || alt) && (!alt || ctrl)
                        && let Some(c) = char::from_u32(event.code)
                    {
                        host.text_input(c.encode_utf8(&mut [0; 4]));
                    }
                }
            }
            WIN_FOCUS if event.code == 0 => host.focus_lost(),
            WIN_FOCUS => host.focus_gained(),
            WIN_SHOWN => {
                self.minimized = event.code == 0;
                host.set_minimized(self.minimized);
            }
            _ => {}
        }
        false
    }
}

impl Runtime {
    fn new(desktop: fossai::Desktop) -> Self {
        Self {
            windows: Vec::new(),
            desktop,
            started: Instant::now(),
            checked: Instant::now(),
            reported: Instant::now(),
            closed: Vec::new(),
        }
    }

    fn create(
        &mut self,
        mut host: Box<Host>,
        parent: Option<Native>,
        modal: bool,
        finish: Option<Finish>,
    ) -> Result<Native, RunError> {
        let scale = self.desktop.scale;
        let (screen_w, screen_h) = self.desktop.screen;
        let (title, size, resizable) = {
            let mut tree = host.tree.borrow_mut();
            let root = tree.root.expect("окно создано");
            let fit = tree.option(root, p::SizeToContent);
            if fit != 0 {
                let size = tree.wanted_size((screen_w as f32 / scale, screen_h as f32 / scale));
                if fit != 3 {
                    tree.size.0 = size.0;
                }
                if fit != 2 {
                    tree.size.1 = size.1;
                }
            }
            (tree.text(root, p::Title).to_string(), tree.size, tree.option(root, p::ResizeMode) == 0)
        };
        // Окно не больше экрана: поля под рамку и панель задач.
        let width = ((size.0 * scale).round() as u32).min(screen_w.saturating_sub((40.0 * scale) as u32)).max(64);
        let height = ((size.1 * scale).round() as u32).min(screen_h.saturating_sub((96.0 * scale) as u32)).max(48);
        let window = fossai::Window::open(&title, width, height, OPEN_PATIENCE_S)
            .map_err(|code| format!("rustxaml: стол не дал окна (код {code})"))?;
        if resizable {
            window.set_style(WIN_STYLE_RESIZABLE);
        }
        if let Some(owner) = parent {
            window.set_owner(owner, if modal { WIN_OWNER_MODAL | WIN_OWNER_CENTER } else { WIN_OWNER_CENTER });
        }
        let id = window.id();
        {
            let mut tree = host.tree.borrow_mut();
            tree.window = Some(id);
            tree.backdrop = false;
            tree.input.clipboard.connect();
            tree.direct_charts = true;
            tree.forced_dark = Some(self.desktop.dark);
            tree.input.theme_changed = true;
        }
        let (w, h) = window.size();
        host.resize(w as f32 / scale, h as f32 / scale, scale);
        host.tick(self.started.elapsed().as_secs_f64());
        let mut open = Open {
            window,
            canvas: Canvas::new(),
            host,
            parent,
            modal,
            finish,
            webs: Default::default(),
            title,
            limits: ((0, 0), (0, 0)),
            mods: 0,
            unshown: true,
            running: false,
            minimized: false,
            stats: Stats::default(),
        };
        open.sync();
        open.paint();
        self.windows.push(open);
        Ok(id)
    }

    fn find(&mut self, id: Native) -> Option<&mut Open> {
        self.windows.iter_mut().find(|o| o.window.id() == id)
    }

    /// Разбирает очереди событий всех окон. `true` — был ввод.
    fn pump(&mut self) -> bool {
        let mut any = false;
        let ids: Vec<Native> = self.windows.iter().map(|o| o.window.id()).collect();
        for id in ids {
            // Пока над окном диалог, его ввод не принимается (стол и так его не отдаёт).
            let blocked = self.windows.iter().any(|o| o.parent == Some(id) && o.modal);
            loop {
                let Some(open) = self.find(id) else { break };
                let Some(event) = open.window.next_event() else { break };
                any = true;
                if blocked && event.kind != WIN_RESIZE && event.kind != WIN_CLOSE {
                    continue;
                }
                if open.event(event) {
                    self.close(id);
                    break;
                }
            }
        }
        any
    }

    /// Время, таймеры, работа из других потоков, просьбы окон и кадры. `true` — идёт
    /// переход: следующий кадр нужен скоро.
    fn advance(&mut self, input: bool) -> Result<bool, RunError> {
        let time = self.started.elapsed().as_secs_f64();
        if self.checked.elapsed() >= DESKTOP_CHECK {
            self.checked = Instant::now();
            self.check_desktop();
        }
        let mut running = false;
        for open in &mut self.windows {
            for (node, event, text) in open.webs.take_events() {
                open.host.web_event(node, event, text);
            }
            open.host.run_posted();
            if open.minimized {
                open.host.tick_minimized(time);
                continue;
            }
            let due = open.host.next_wakeup().is_some_and(|t| t <= time);
            if input || open.running || due {
                let started = Instant::now();
                open.running = open.host.tick(time);
                open.stats.tick += started.elapsed();
            }
            running |= open.running;
            open.move_charts(time);
        }
        self.settle()?;
        if self.reported.elapsed() >= BUSY_REPORT {
            let span = self.reported.elapsed();
            self.reported = Instant::now();
            for open in &mut self.windows {
                let stats = std::mem::take(&mut open.stats);
                let busy = stats.tick + stats.scene + stats.paint + stats.charts;
                if busy.as_secs_f64() > span.as_secs_f64() * BUSY_SHARE {
                    println!(
                        "rustxaml: '{}' busy {:.0}% of {:.0} s: tick {} ms, scene {} ms, paint {} ms, charts {} ms, {} frame(s), {} kpx",
                        open.title,
                        busy.as_secs_f64() * 100.0 / span.as_secs_f64(),
                        span.as_secs_f64(),
                        stats.tick.as_millis(),
                        stats.scene.as_millis(),
                        stats.paint.as_millis(),
                        stats.charts.as_millis(),
                        stats.frames,
                        stats.pixels / 1000
                    );
                }
            }
        }
        Ok(running)
    }

    /// Тема и масштаб стола сменились на ходу.
    fn check_desktop(&mut self) {
        let Some(fresh) = fossai::desktop() else { return };
        let (dark, scale) = (fresh.dark != self.desktop.dark, fresh.scale != self.desktop.scale);
        self.desktop = fresh;
        for open in &mut self.windows {
            if dark {
                let mut tree = open.host.tree.borrow_mut();
                tree.forced_dark = Some(fresh.dark);
                tree.input.theme_changed = true;
            }
            if scale {
                let (w, h) = open.window.size();
                open.host.resize(w as f32 / fresh.scale, h as f32 / fresh.scale, fresh.scale);
                open.unshown = true;
            }
            if dark || scale {
                open.host.tick(self.started.elapsed().as_secs_f64());
            }
        }
    }

    fn close(&mut self, id: Native) {
        let Some(open) = self.find(id) else { return };
        if !open.host.try_close() {
            return;
        }
        // Диалоги окна уходят вместе с ним.
        let children: Vec<Native> =
            self.windows.iter().filter(|o| o.parent == Some(id) && o.modal).map(|o| o.window.id()).collect();
        self.windows.retain(|o| !children.contains(&o.window.id()));
        let Some(at) = self.windows.iter().position(|o| o.window.id() == id) else { return };
        let mut closed = self.windows.remove(at);
        let accepted = closed.host.tree.borrow().accepted;
        self.closed.push((id, accepted));
        if let Some(parent) = closed.parent.and_then(|p| self.find(p)) {
            if let Some(finish) = closed.finish.take()
                && let (Some(me), Some(dialog)) = (parent.host.window_any(), closed.host.window_any())
            {
                finish(me, dialog, accepted);
            }
            parent.host.settle();
        }
    }

    /// Выполняет просьбы окон, переносит изменения в окна стола и рисует.
    fn settle(&mut self) -> Result<(), RunError> {
        loop {
            let next = self.windows.iter_mut().find_map(|o| {
                let requests = o.host.take_requests();
                (!requests.is_empty()).then(|| (o.window.id(), requests))
            });
            let Some((id, requests)) = next else { break };
            for request in requests {
                match request {
                    Request::Close => self.close(id),
                    Request::Open { host, modal, finish } => {
                        self.create(host, Some(id), modal, finish)?;
                    }
                }
            }
        }
        for open in &mut self.windows {
            if open.minimized {
                continue;
            }
            open.sync();
            if open.host.needs_paint() || open.unshown {
                open.paint();
            }
        }
        Ok(())
    }
}
