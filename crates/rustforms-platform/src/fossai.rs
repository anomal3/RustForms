//! FossAi (цель `<арх>-unknown-freeos`): окна стола, ввод, буфер обмена, масштаб, тема,
//! часовой пояс и запуск программ — системными вызовами FossAi.
//!
//! Номера вызовов и раскладки структур — договор ядра и программ FossAi (`user-abi`): номер
//! не меняет значения и не переиспользуется, поэтому они повторены здесь числами, а не
//! взяты из крейта FossAi — RustForms от FossAi не зависит.

use std::{
    io::{Read, Write},
    path::PathBuf,
};

const SYS_SPAWN: usize = 21;
const SYS_WAIT: usize = 22;
const SYS_LAUNCH: usize = 40;
const SYS_WINOPEN: usize = 53;
const SYS_WINCOMMIT: usize = 54;
const SYS_WINEVENT: usize = 55;
const SYS_WINCLOSE: usize = 56;
const SYS_SYSINFO: usize = 57;
const SYS_WINRESIZE: usize = 62;
const SYS_WINSTYLE: usize = 74;
const SYS_WINTITLE: usize = 75;
const SYS_WINOWNER: usize = 76;
const SYS_CLIPBOARD: usize = 85;
const SYS_WINCURSOR: usize = 89;
const SYS_TZINFO: usize = 90;
const SYS_WINLIMITS: usize = 96;

const CLIP_SET: usize = 1;
const CLIP_GET: usize = 2;
const WAIT_NOHANG: usize = 1;
const SPAWN_INHERIT: usize = usize::MAX;
const LAUNCH_KEEP: i64 = -1;
/// Стол занят сборкой кадра: спросить ещё раз.
pub const ERR_AGAIN: i64 = -17;

pub const WIN_KEY: u32 = 1;
pub const WIN_POINTER: u32 = 2;
pub const WIN_CLOSE: u32 = 3;
pub const WIN_MOVE: u32 = 4;
pub const WIN_LEAVE: u32 = 5;
pub const WIN_RELEASE: u32 = 6;
pub const WIN_RESIZE: u32 = 7;
pub const WIN_FOCUS: u32 = 8;
pub const WIN_KEYUP: u32 = 9;
pub const WIN_WHEEL: u32 = 10;
pub const WIN_MODS: u32 = 11;
/// Окно свернули (`code` 0) или вернули на экран (`code` 1).
pub const WIN_SHOWN: u32 = 12;
pub const WIN_MOD_SHIFT: i32 = 1;
pub const WIN_MOD_CTRL: i32 = 2;
pub const WIN_MOD_ALT: i32 = 4;
/// Клавиши без символа: `WIN_KEY_NAMED + n`.
pub const WIN_KEY_NAMED: u32 = 0x0100_0000;
pub const WIN_STYLE_RESIZABLE: u32 = 1;
pub const WIN_OWNER_MODAL: u32 = 1;
pub const WIN_OWNER_CENTER: u32 = 2;
/// Правая и средняя кнопки в `code` события `WIN_POINTER`.
pub const BUTTON_RIGHT: u32 = 2;
pub const BUTTON_MIDDLE: u32 = 4;

const SYSINFO_DARK: u32 = 1;
const SYSINFO_SCALE_100: u32 = 2;
const SYSINFO_SCALE_200: u32 = 4;
const SYSINFO_SCALE_PCT_SHIFT: u32 = 8;
const PIXEL_RGB: u32 = 1;
/// Заголовок окна — не длиннее этого (UTF-8).
const MAX_TITLE: usize = 64;

/// Формы указателя (`WIN_CURSOR_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow = 0,
    Text = 1,
    Hand = 2,
    Move = 3,
    NotAllowed = 4,
    ResizeEw = 5,
    ResizeNs = 6,
}

/// Ловушка ядра FossAi: номер и три аргумента.
///
/// # Safety
/// Адреса среди аргументов должны быть верны для вызова `number`.
pub unsafe fn syscall(number: usize, a0: usize, a1: usize, a2: usize) -> i64 {
    let result: i64;
    // SAFETY: договор ловушки FossAi; адреса проверяет вызывающий.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        std::arch::asm!("int 0x80", inlateout("rax") number as i64 => result,
            in("rdi") a0, in("rsi") a1, in("rdx") a2, options(nostack));
        #[cfg(target_arch = "aarch64")]
        std::arch::asm!("svc #0", in("x8") number, inlateout("x0") a0 as i64 => result,
            in("x1") a1, in("x2") a2, options(nostack));
    }
    result
}

/// Вызов окна, повторённый, пока стол занят (как `insist` у программ FossAi).
fn insist(f: impl Fn() -> i64) -> i64 {
    let mut code = ERR_AGAIN;
    for _ in 0..40 {
        code = f();
        if code != ERR_AGAIN {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    code
}

fn pack(high: i32, low: i32) -> usize {
    ((high as u32 as u64) << 32 | low as u32 as u64) as usize
}

fn pack_size(w: u32, h: u32) -> usize {
    ((w.min(0xFFFF) as usize) << 16) | h.min(0xFFFF) as usize
}

/// Событие окна (`WinEvent` договора).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WinEvent {
    pub kind: u32,
    pub code: u32,
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Default)]
struct WindowSpec {
    title: u64,
    title_len: u64,
    surface: u64,
    width: u32,
    height: u32,
    id: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SysInfo {
    counters: [u64; 14],
    windows: u32,
    tasks_alive: u32,
    flags: u32,
    pixel_format: u32,
    screen_w: u32,
    screen_h: u32,
    cpus: u32,
}

/// Что программе с окном нужно знать о столе.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desktop {
    /// Размер экрана в точках.
    pub screen: (u32, u32),
    /// Масштаб интерфейса — тот же, что у программ на `mini_ui`.
    pub scale: f32,
    pub dark: bool,
    /// Точка поверхности — R,G,B,A (иначе B,G,R,A).
    pub rgb: bool,
}

/// Масштаб стола: выбор человека в «Параметрах» (проценты), иначе по экрану — как
/// `mini_ui::theme::geometry_scale_for`: 4K и портретный экран телефона — 200 %.
pub fn scale_of(flags: u32, width: u32, height: u32) -> f32 {
    let pct = (flags >> SYSINFO_SCALE_PCT_SHIFT) & 0xFF;
    if pct != 0 {
        return pct as f32 / 100.0;
    }
    if flags & SYSINFO_SCALE_200 != 0 {
        return 2.0;
    }
    if flags & SYSINFO_SCALE_100 != 0 {
        return 1.0;
    }
    let mobile = height > width && width <= 900;
    if width >= 3840 || mobile { 2.0 } else { 1.0 }
}

/// Сведения о столе; `None` — графики нет (система работает в серийной линии).
pub fn desktop() -> Option<Desktop> {
    let mut info = SysInfo::default();
    // SAFETY: структура своя, ядро пишет ровно её 144 байта.
    let code = unsafe { syscall(SYS_SYSINFO, &mut info as *mut SysInfo as usize, 0, 0) };
    if code < 0 || info.pixel_format == 0 || info.screen_w == 0 {
        return None;
    }
    Some(Desktop {
        screen: (info.screen_w, info.screen_h),
        scale: scale_of(info.flags, info.screen_w, info.screen_h),
        dark: info.flags & SYSINFO_DARK != 0,
        rgb: info.pixel_format == PIXEL_RGB,
    })
}

/// Тёмная ли тема стола сейчас.
pub fn dark() -> bool {
    desktop().is_some_and(|d| d.dark)
}

/// Смещение местного времени от UTC в минутах (часовой пояс из «Параметров»).
pub fn tz_offset_minutes() -> i32 {
    // SAFETY: вызов без адресов.
    unsafe { syscall(SYS_TZINFO, 0, 0, 0) as i32 }
}

/// Окно стола: поверхность — `width × height` точек по 4 байта, строки подряд.
pub struct Window {
    id: i64,
    surface: *mut [u8; 4],
    width: u32,
    height: u32,
    cursor: Cursor,
}

impl Window {
    /// Открывает окно (размер — в точках экрана). Стол бывает занят при загрузке: ждём до
    /// `patience` секунд, как программы на `mini_ui`.
    pub fn open(title: &str, width: u32, height: u32, patience: u64) -> Result<Window, i64> {
        let title = clip_title(title);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(patience);
        loop {
            let mut spec = WindowSpec {
                title: title.as_ptr() as u64,
                title_len: title.len() as u64,
                width: width.max(1),
                height: height.max(1),
                ..Default::default()
            };
            // SAFETY: заявка и заголовок живут до конца вызова.
            let code = unsafe { syscall(SYS_WINOPEN, &mut spec as *mut WindowSpec as usize, 0, 0) };
            if code >= 0 && spec.surface != 0 {
                return Ok(Window {
                    id: spec.id,
                    surface: spec.surface as *mut [u8; 4],
                    width: spec.width,
                    height: spec.height,
                    cursor: Cursor::Arrow,
                });
            }
            if code != ERR_AGAIN || std::time::Instant::now() >= deadline {
                return Err(code.min(-1));
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }

    pub fn id(&self) -> i64 {
        self.id
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Следующее событие или `None`, если очередь пуста.
    pub fn next_event(&self) -> Option<WinEvent> {
        let mut event = WinEvent::default();
        // SAFETY: структура своя, по договору `WinEvent`.
        let code = unsafe { syscall(SYS_WINEVENT, self.id as usize, &mut event as *mut WinEvent as usize, 0) };
        (code == 1).then_some(event)
    }

    /// Новый размер поверхности; прежние точки после вызова недействительны.
    pub fn resize(&mut self, width: u32, height: u32) -> bool {
        let (width, height) = (width.max(1), height.max(1));
        let id = self.id as usize;
        // SAFETY: вызов без адресов.
        let code = insist(|| unsafe { syscall(SYS_WINRESIZE, id, pack(width as i32, height as i32), 0) });
        if code <= 0 {
            return false;
        }
        self.surface = code as usize as *mut [u8; 4];
        (self.width, self.height) = (width, height);
        true
    }

    /// Точки поверхности.
    pub fn pixels(&mut self) -> &mut [[u8; 4]] {
        let len = self.width as usize * self.height as usize;
        // SAFETY: ядро отобразило ровно `width * height` точек по этому адресу и держит их до
        // следующего `resize` или закрытия; ссылка живёт не дольше заимствования окна.
        unsafe { std::slice::from_raw_parts_mut(self.surface, len) }
    }

    /// Показать прямоугольник поверхности (пустой — всё окно). `false` — стол занят:
    /// кадр стоит показать ещё раз.
    pub fn commit(&self, x: u32, y: u32, width: u32, height: u32) -> bool {
        // SAFETY: вызов без адресов.
        let code = unsafe {
            syscall(SYS_WINCOMMIT, self.id as usize, pack(x as i32, y as i32), pack(width as i32, height as i32))
        };
        code >= 0
    }

    pub fn set_title(&self, title: &str) {
        let title = clip_title(title);
        let id = self.id as usize;
        // SAFETY: строка живёт до конца вызова.
        insist(|| unsafe { syscall(SYS_WINTITLE, id, title.as_ptr() as usize, title.len()) });
    }

    /// Флаги `WIN_STYLE_*`.
    pub fn set_style(&self, flags: u32) {
        let id = self.id as usize;
        // SAFETY: вызов без адресов.
        insist(|| unsafe { syscall(SYS_WINSTYLE, id, flags as usize, 0) });
    }

    /// Пределы размера содержимого в точках макета (стол умножает их на масштаб); ноль —
    /// без предела.
    pub fn set_limits(&self, min: (u32, u32), max: (u32, u32)) {
        let id = self.id as usize;
        // SAFETY: вызов без адресов.
        insist(|| unsafe { syscall(SYS_WINLIMITS, id, pack_size(min.0, min.1), pack_size(max.0, max.1)) });
    }

    /// Окно подчинено `owner` (`WIN_OWNER_MODAL`, `WIN_OWNER_CENTER`).
    pub fn set_owner(&self, owner: i64, flags: u32) {
        let id = self.id as usize;
        // SAFETY: вызов без адресов.
        insist(|| unsafe { syscall(SYS_WINOWNER, id, owner as usize, flags as usize) });
    }

    pub fn set_cursor(&mut self, cursor: Cursor) {
        if cursor != self.cursor {
            self.cursor = cursor;
            // SAFETY: вызов без адресов.
            unsafe { syscall(SYS_WINCURSOR, self.id as usize, cursor as usize, 0) };
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let id = self.id as usize;
        // SAFETY: окно наше, вызов без адресов.
        insist(|| unsafe { syscall(SYS_WINCLOSE, id, 0, 0) });
    }
}

/// Заголовок — не длиннее `MAX_TITLE` байт, по границе символа.
fn clip_title(title: &str) -> &str {
    let mut cut = title.len().min(MAX_TITLE);
    while !title.is_char_boundary(cut) {
        cut -= 1;
    }
    &title[..cut]
}

// ---- буфер обмена ----

/// Текст в буфере обмена системы (общий с терминалом, Блокнотом, «Файлами»).
pub fn clipboard_get() -> Option<String> {
    let mut buffer = vec![0u8; 4096];
    loop {
        // SAFETY: буфер наш, длина — его.
        let got = unsafe { syscall(SYS_CLIPBOARD, CLIP_GET, buffer.as_mut_ptr() as usize, buffer.len()) };
        if got < 0 {
            return None;
        }
        let got = got as usize;
        if got <= buffer.len() {
            buffer.truncate(got);
            return String::from_utf8(buffer).ok();
        }
        buffer = vec![0u8; got];
    }
}

pub fn clipboard_set(text: &str) {
    // SAFETY: строка живёт до конца вызова.
    unsafe { syscall(SYS_CLIPBOARD, CLIP_SET, text.as_ptr() as usize, text.len()) };
}

// ---- программы ----

/// Запустить командную строку, не дожидаясь; номер задачи.
pub fn spawn(line: &str) -> Result<i64, i64> {
    // SAFETY: строка живёт до конца вызова.
    let task = unsafe { syscall(SYS_SPAWN, line.as_ptr() as usize, line.len(), SPAWN_INHERIT) };
    if task < 0 { Err(task) } else { Ok(task) }
}

#[repr(C)]
struct Launch {
    command: u64,
    command_len: u64,
    who: u64,
    stdin: i64,
    stdout: i64,
}

/// Запустить строку с концами каналов вместо стандартных ввода и вывода.
fn launch(line: &str, stdin: Option<i32>, stdout: Option<i32>) -> Result<i64, i64> {
    let request = Launch {
        command: line.as_ptr() as u64,
        command_len: line.len() as u64,
        who: u64::MAX,
        stdin: stdin.map_or(LAUNCH_KEEP, i64::from),
        stdout: stdout.map_or(LAUNCH_KEEP, i64::from),
    };
    // SAFETY: заявка и строка живут до конца вызова.
    let task = unsafe { syscall(SYS_LAUNCH, &request as *const Launch as usize, 0, 0) };
    if task < 0 { Err(task) } else { Ok(task) }
}

/// Код выхода задачи, если она закончилась.
pub fn exited(task: i64) -> Option<i64> {
    // SAFETY: вызов без адресов.
    let code = unsafe { syscall(SYS_WAIT, task as usize, WAIT_NOHANG, 0) };
    (code != ERR_AGAIN).then_some(code)
}

/// Дождаться задачи; её код выхода.
pub fn wait(task: i64) -> i64 {
    // SAFETY: вызов без адресов.
    unsafe { syscall(SYS_WAIT, task as usize, 0, 0) }
}

fn pipe() -> Option<(std::fs::File, std::fs::File)> {
    use std::os::fd::FromRawFd;
    let mut fds = [0i32; 2];
    // SAFETY: массив из двух чисел.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: оба конца только что открыты и больше ничьи.
    Some(unsafe { (std::fs::File::from_raw_fd(fds[0]), std::fs::File::from_raw_fd(fds[1])) })
}

// ---- окно выбора файла ----

/// Что спрашивает окно выбора файла.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileMode {
    Open,
    Save,
    Folder,
}

/// Ответ окна выбора: строка после этого знака в его выводе.
const ANSWER: &str = "\x1efiledlg-answer\t";

/// Окно «Открыть» / «Сохранить как» / «Выбор папки» системы (`/bin/filedlg`): отдельная
/// программа, модальная к окну `owner`. Возвращается, когда его закроют.
pub fn file_dialog(
    mode: FileMode,
    owner: i64,
    name: &str,
    filters: &[(&str, &[&str])],
) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    let (in_read, mut in_write) = pipe()?;
    let (mut out_read, out_write) = pipe()?;
    let task = launch("/bin/filedlg --stdin", Some(in_read.as_raw_fd()), Some(out_write.as_raw_fd()));
    // Свои копии отданных концов — закрыть сразу, иначе конца файла не будет.
    drop(in_read);
    drop(out_write);
    let task = task.ok()?;
    let clean = |text: &str| text.replace(['\n', '\r', '\t'], " ");
    let mode = match mode {
        FileMode::Open => "open",
        FileMode::Save => "save",
        FileMode::Folder => "folder",
    };
    let mut request = format!("mode\t{mode}\nowner\t{owner}\ntag\trustxaml\n");
    if !name.is_empty() {
        request += &format!("name\t{}\n", clean(name));
    }
    for (label, extensions) in filters {
        request += &format!("filter\t{}\t{}\n", clean(label), extensions.join(";"));
    }
    request += "index\t0\nextension\t1\n";
    let _ = in_write.write_all(request.as_bytes());
    drop(in_write);
    let mut text = String::new();
    let _ = out_read.read_to_string(&mut text);
    wait(task);
    let answer = text.lines().find_map(|line| line.split(ANSWER).nth(1))?;
    answer.strip_prefix("ok\t").map(PathBuf::from)
}
