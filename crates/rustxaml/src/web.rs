//! `WebView` и `MediaElement`: страница поверх окна, которую рисует движок самой системы.
//!
//! Система кладёт её над всем, что рисует окно, поэтому под раскрытым меню страница прячется.

#[cfg(not(all(feature = "web", any(windows, target_os = "macos"))))]
use crate::tree::{NodeId, Tree};

/// Что код просит у страницы.
#[derive(Clone, Debug)]
#[cfg_attr(not(all(feature = "web", any(windows, target_os = "macos"))), allow(dead_code))]
pub(crate) enum WebCall {
    /// Выполнить JavaScript.
    Eval(String),
    Reload,
}

/// Возможности `web` нет: на месте страницы остаётся рамка с её адресом.
#[cfg(not(all(feature = "web", any(windows, target_os = "macos"))))]
#[derive(Default)]
pub(crate) struct Webs;

#[cfg(not(all(feature = "web", any(windows, target_os = "macos"))))]
impl Webs {
    pub fn sync(&mut self, _: &winit::window::Window, tree: &mut Tree) {
        let _: Vec<(NodeId, WebCall)> = std::mem::take(&mut tree.web_calls);
    }

    pub fn take_events(&mut self) -> Vec<(NodeId, rustxaml_markup::schema::Event, String)> {
        Vec::new()
    }
}

#[cfg(all(feature = "web", any(windows, target_os = "macos")))]
pub(crate) use native::Webs;

#[cfg(all(feature = "web", any(windows, target_os = "macos")))]
mod native {
    use std::{
        borrow::Cow,
        cell::RefCell,
        collections::HashMap,
        fs::File,
        io::{Read, Seek, SeekFrom},
        path::PathBuf,
        rc::Rc,
        sync::{Arc, Mutex},
    };

    use rustxaml_markup::schema::{Event, T, p};
    use rustxaml_render::Rect;
    use winit::{
        dpi::{LogicalPosition, LogicalSize},
        window::Window,
    };
    use wry::{
        PageLoadEvent, WebContext, WebView, WebViewBuilder,
        http::{Request, Response, header},
    };

    use super::WebCall;
    use crate::tree::{NodeId, Tree};

    /// Больше за один запрос не отдаётся: видео читается по мере показа.
    const PIECE: u64 = 2 << 20;

    struct View {
        web: WebView,
        source: String,
        settings: String,
        bounds: Rect,
        shown: bool,
        /// Файл, который отдаёт свой протокол `MediaElement`.
        file: Arc<Mutex<PathBuf>>,
    }

    type Events = Rc<RefCell<Vec<(NodeId, Event, String)>>>;

    #[derive(Default)]
    pub(crate) struct Webs {
        views: HashMap<NodeId, View>,
        /// Не создались: повторять на каждом кадре незачем.
        failed: Vec<NodeId>,
        events: Events,
        context: Option<WebContext>,
    }

    fn is_url(source: &str) -> bool {
        ["https://", "http://", "data:", "about:"].iter().any(|s| source.starts_with(s))
    }

    fn kind(file: &std::path::Path) -> &'static str {
        let extension = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        match extension.as_str() {
            "mp4" | "m4v" => "video/mp4",
            "webm" => "video/webm",
            "mov" => "video/quicktime",
            "mp3" => "audio/mpeg",
            "ogg" => "audio/ogg",
            "wav" => "audio/wav",
            "m4a" => "audio/mp4",
            _ => "application/octet-stream",
        }
    }

    /// Начало и конец из `Range: bytes=10-20`.
    pub(super) fn range(header: Option<&str>, len: u64) -> Option<(u64, u64)> {
        let (from, to) = header?.trim().strip_prefix("bytes=")?.split(',').next()?.split_once('-')?;
        let last = len.checked_sub(1)?;
        let (from, to) = match (from.trim(), to.trim()) {
            ("", tail) => (len.saturating_sub(tail.parse().ok()?), last),
            (from, "") => (from.parse().ok()?, last),
            (from, to) => (from.parse().ok()?, to.parse::<u64>().ok()?.min(last)),
        };
        (from <= to).then_some((from, to))
    }

    fn answer(status: u16, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
        let mut response = Response::new(Cow::Owned(body));
        if let Ok(status) = status.try_into() {
            *response.status_mut() = status;
        }
        response
    }

    /// Страница проигрывателя и сам файл по частям.
    fn serve(request: &Request<Vec<u8>>, file: &std::path::Path) -> Response<Cow<'static, [u8]>> {
        if request.uri().path() != "/file" {
            let mut page = answer(200, PLAYER.into());
            page.headers_mut().insert(header::CONTENT_TYPE, header::HeaderValue::from_static("text/html; charset=utf-8"));
            return page;
        }
        let Ok(mut source) = File::open(file) else { return answer(404, Vec::new()) };
        let len = source.metadata().map_or(0, |m| m.len());
        let asked = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok());
        let (from, to) = match range(asked, len) {
            Some((from, to)) => (from, to.min(from + PIECE - 1)),
            None if asked.is_some() || len == 0 => return answer(416, Vec::new()),
            None => (0, len.min(PIECE) - 1),
        };
        let mut body = vec![0; (to - from + 1) as usize];
        if source.seek(SeekFrom::Start(from)).and_then(|_| source.read_exact(&mut body)).is_err() {
            return answer(500, Vec::new());
        }
        let mut response = answer(206, body);
        let mut set = |name, value: String| {
            if let Ok(value) = header::HeaderValue::from_str(&value) {
                response.headers_mut().insert(name, value);
            }
        };
        set(header::CONTENT_TYPE, kind(file).into());
        set(header::ACCEPT_RANGES, "bytes".into());
        set(header::CONTENT_RANGE, format!("bytes {from}-{to}/{len}"));
        response
    }

    const PLAYER: &str = r#"<!doctype html><style>html,body{margin:0;height:100%;background:#000;overflow:hidden}video{width:100%;height:100%}</style>
<video id=v playsinline></video><script>
const say=t=>window.ipc.postMessage(t);
v.onloadeddata=()=>say('MediaOpened');v.onended=()=>say('MediaEnded');v.onerror=()=>say('MediaFailed');
function setup(s){v.loop=s.loop;v.controls=s.controls;v.volume=s.volume;v.autoplay=s.auto}
function open_(s){v.src=s;if(v.autoplay)v.play().catch(()=>{})}
say('ready')</script>"#;

    /// Текст внутри кавычек JavaScript.
    fn quoted(text: &str) -> String {
        let mut out = String::from("\"");
        for c in text.chars() {
            match c {
                '"' | '\\' => out.extend(['\\', c]),
                '<' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out + "\""
    }

    fn place(r: Rect) -> wry::Rect {
        wry::Rect {
            position: LogicalPosition::new(f64::from(r.x), f64::from(r.y)).into(),
            size: LogicalSize::new(f64::from(r.width.max(1.0)), f64::from(r.height.max(1.0))).into(),
        }
    }

    impl Webs {
        /// Создаёт, двигает, прячет и удаляет страницы вслед за элементами.
        pub fn sync(&mut self, window: &Window, tree: &mut Tree) {
            let Some(root) = tree.root else { return };
            self.views.retain(|&id, _| tree.exists(id));
            let nodes = tree.subtree(root).into_iter().filter(|&n| matches!(tree[n].ty, T::WebView | T::MediaElement));
            let nodes: Vec<NodeId> = nodes.collect();
            for (&id, view) in &mut self.views {
                // Невыбранная вкладка: элемент жив, но его нет на экране.
                if !nodes.contains(&id) && std::mem::take(&mut view.shown) {
                    let _ = view.web.set_visible(false);
                }
            }
            for id in nodes {
                let bounds = tree.window_rect(id);
                let covered = tree.popups.iter().any(|&q| {
                    Some(q) != tree.input.tooltip
                        && tree[q].children.first().is_some_and(|&c| !tree.window_rect(c).intersect(&bounds).is_empty())
                });
                let shown = !covered
                    && bounds.width > 1.0
                    && bounds.height > 1.0
                    && tree.ancestors(id).all(|n| tree.option(n, p::Visibility) == 0);
                if !self.views.contains_key(&id) {
                    if !shown || self.failed.contains(&id) {
                        continue;
                    }
                    match self.create(window, tree, id, bounds) {
                        Ok(view) => drop(self.views.insert(id, view)),
                        Err(error) => {
                            self.failed.push(id);
                            tree.warn(format!("страница не создана: {error}"));
                            continue;
                        }
                    }
                }
                let view = self.views.get_mut(&id).expect("создан выше");
                if view.bounds != bounds && shown {
                    let _ = view.web.set_bounds(place(bounds));
                    view.bounds = bounds;
                }
                if view.shown != shown {
                    let _ = view.web.set_visible(shown);
                    view.shown = shown;
                }
                view.update(tree, id);
            }
            for (id, call) in std::mem::take(&mut tree.web_calls) {
                if let Some(view) = self.views.get(&id) {
                    let _ = match call {
                        WebCall::Eval(script) => view.web.evaluate_script(&script),
                        WebCall::Reload => view.web.reload(),
                    };
                }
            }
        }

        fn create(&mut self, window: &Window, tree: &Tree, id: NodeId, bounds: Rect) -> wry::Result<View> {
            // Рядом с программой писать часто нельзя, а WebView2 нужна своя папка.
            let context = self.context.get_or_insert_with(|| {
                let name = std::env::current_exe().ok().and_then(|q| Some(q.file_stem()?.to_owned()));
                let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
                WebContext::new(base.zip(name).map(|(base, name)| base.join(name).join("WebView")))
            });
            let media = tree[id].ty == T::MediaElement;
            let file: Arc<Mutex<PathBuf>> = Arc::default();
            let (events, loaded) = (self.events.clone(), self.events.clone());
            let ipc = move |request: Request<String>| {
                let text = request.into_body();
                let event = match text.as_str() {
                    _ if !media => Event::WebMessageReceived,
                    "MediaEnded" => Event::MediaEnded,
                    "MediaFailed" => Event::MediaFailed,
                    "ready" => Event::NavigationCompleted,
                    _ => Event::MediaOpened,
                };
                events.borrow_mut().push((id, event, text));
                crate::window_handle::wake();
            };
            let mut builder = WebViewBuilder::new_with_web_context(context)
                .with_bounds(place(bounds))
                .with_focused(false)
                .with_autoplay(true)
                // Как в браузере: в тёмной системе страница без стилей не должна стать чёрной по чёрному.
                .with_background_color(if media { (0, 0, 0, 255) } else { (255, 255, 255, 255) })
                .with_ipc_handler(ipc);
            if media {
                let served = file.clone();
                builder = builder.with_custom_protocol("rxmedia".into(), move |_, request| {
                    let file = served.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    serve(&request, &file)
                });
                builder = builder.with_url(if cfg!(windows) { "http://rxmedia.localhost/" } else { "rxmedia://localhost/" });
            } else {
                builder = builder.with_on_page_load_handler(move |event, url| {
                    if matches!(event, PageLoadEvent::Finished) {
                        loaded.borrow_mut().push((id, Event::NavigationCompleted, url));
                        crate::window_handle::wake();
                    }
                });
            }
            let web = builder.build_as_child(window)?;
            Ok(View { web, source: String::new(), settings: String::new(), bounds, shown: true, file })
        }

        pub fn take_events(&mut self) -> Vec<(NodeId, Event, String)> {
            let mut events = std::mem::take(&mut *self.events.borrow_mut());
            // Проигрыватель загрузился: теперь ему можно сказать, что показывать.
            events.retain(|(id, event, text)| {
                let ready = *event == Event::NavigationCompleted && text == "ready";
                if ready && let Some(view) = self.views.get_mut(id) {
                    (view.source, view.settings) = ("?".into(), String::new());
                }
                !ready
            });
            events
        }
    }

    impl View {
        /// Переносит изменившиеся свойства элемента в страницу.
        fn update(&mut self, tree: &Tree, id: NodeId) {
            let source = tree.text(id, p::WebSource).to_string();
            if tree[id].ty == T::WebView {
                let html = tree.text(id, p::Html);
                let wanted = if source.is_empty() { format!("html:{html}") } else { source.clone() };
                if wanted != self.source {
                    let _ = if !source.is_empty() { self.web.load_url(&source) } else { self.web.load_html(&html) };
                    self.source = wanted;
                }
                return;
            }
            // Пустой источник — страница проигрывателя ещё не ответила.
            if self.source.is_empty() {
                return;
            }
            let settings = format!(
                "setup({{loop:{},controls:{},auto:{},volume:{}}})",
                tree.flag(id, p::IsLooping),
                tree.flag(id, p::AreTransportControlsEnabled),
                tree.flag(id, p::AutoPlay),
                tree.number(id, p::Volume).clamp(0.0, 1.0),
            );
            if settings != self.settings {
                let _ = self.web.evaluate_script(&settings);
                self.settings = settings;
            }
            if source != self.source {
                let address = if is_url(&source) {
                    source.clone()
                } else {
                    let beside = std::env::current_exe().ok().and_then(|q| Some(q.parent()?.join(&source)));
                    let path = [Some(PathBuf::from(&source)), beside].into_iter().flatten().find(|q| q.is_file());
                    *self.file.lock().unwrap_or_else(|e| e.into_inner()) = path.unwrap_or_else(|| source.clone().into());
                    // Новый адрес, чтобы прежний файл не взялся из кэша.
                    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                    format!("/file?{stamp}")
                };
                if !source.is_empty() {
                    let _ = self.web.evaluate_script(&format!("open_({})", quoted(&address)));
                }
                self.source = source;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn file_is_served_in_pieces() {
            assert_eq!(range(Some("bytes=0-"), 100), Some((0, 99)));
            assert_eq!(range(Some("bytes=10-20"), 100), Some((10, 20)));
            assert_eq!(range(Some("bytes=-5"), 100), Some((95, 99)));
            assert_eq!(range(Some("bytes=90-500"), 100), Some((90, 99)));
            assert_eq!((range(Some("bytes=100-"), 100), range(None, 100)), (None, None));
            let path = std::env::temp_dir().join(format!("rustxaml-media-{}.mp4", std::process::id()));
            std::fs::write(&path, b"0123456789").unwrap();
            let ask = |uri: &str, range: &str| {
                serve(&Request::builder().uri(uri).header("Range", range).body(Vec::new()).unwrap(), &path)
            };
            let part = ask("http://rxmedia.localhost/file?1", "bytes=2-4");
            assert_eq!((part.status().as_u16(), &part.body()[..]), (206, &b"234"[..]));
            assert_eq!(part.headers()["Content-Range"], "bytes 2-4/10");
            assert_eq!(ask("http://rxmedia.localhost/file", "bytes=50-").status().as_u16(), 416);
            assert!(ask("http://rxmedia.localhost/", "").body().starts_with(b"<!doctype"));
            std::fs::remove_file(path).unwrap();
            assert_eq!(quoted("a\"b</"), "\"a\\\"b\\u003c/\"");
        }
    }
}
