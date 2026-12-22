//! Встроенная тема в стиле WinUI 3 и настройки оформления системы.

use std::{collections::HashMap, rc::Rc};

use rustxaml_markup::{Context, document::Dictionary, schema::p};

use crate::tree::Tree;

const FILES: [(&str, &str); 2] = [
    ("theme/colors.xaml", include_str!("theme/colors.xaml")),
    ("theme/controls.xaml", include_str!("theme/controls.xaml")),
];

thread_local! {
    static DICTIONARY: Rc<Dictionary> = parse();
}

/// Номера файлов темы не должны совпасть с файлами программы.
const FILE_OFFSET: usize = 10_000;

fn parse() -> Rc<Dictionary> {
    let mut context =
        Context::new(|path| FILES.iter().find(|f| f.0 == path).map(|f| f.1.to_owned()));
    context.files = vec!["".into(); FILE_OFFSET];
    let mut all = Dictionary::default();
    for (path, _) in FILES {
        all.merged.extend(context.load(path).and_then(|d| d.dictionary()));
    }
    assert!(context.errors.is_empty(), "ошибки во встроенной теме: {:#?}", context.errors);
    Rc::new(all)
}

pub(crate) fn dictionary() -> Rc<Dictionary> {
    DICTIONARY.with(Rc::clone)
}

/// Имена всех ресурсов темы.
pub(crate) fn keys() -> Vec<String> {
    fn collect(d: &Dictionary, out: &mut Vec<String>) {
        for (key, _, _) in &d.entries {
            if let rustxaml_markup::document::Key::Name(name) = key {
                out.push(name.to_string());
            }
        }
        for inner in d.merged.iter().chain(&d.light) {
            collect(inner, out);
        }
    }
    let mut out: Vec<String> = accent().into_keys().map(str::to_owned).collect();
    collect(&dictionary(), &mut out);
    out
}

/// Элемент создан темой, а не разметкой программы.
pub(crate) fn is_theme_file(file: usize) -> bool {
    file >= FILE_OFFSET
}

/// Выбирает светлую или тёмную тему по свойству окна или настройке системы.
pub(crate) fn choose(tree: &mut Tree) {
    let Some(root) = tree.root else { return };
    let dark = match tree.option(root, p::RequestedTheme) {
        1 => false,
        2 => true,
        _ => tree.forced_dark.unwrap_or_else(system_dark),
    };
    if tree.dark != dark {
        tree.dark = dark;
        tree.refresh_resources();
    }
}

/// Акцентный цвет и его оттенки под именами из WinUI.
pub(crate) fn accent() -> HashMap<&'static str, u32> {
    const NAMES: [&str; 7] = [
        "SystemAccentColorLight3",
        "SystemAccentColorLight2",
        "SystemAccentColorLight1",
        "SystemAccentColor",
        "SystemAccentColorDark1",
        "SystemAccentColorDark2",
        "SystemAccentColorDark3",
    ];
    // Обычный синий, если система своего цвета не сообщает.
    const BLUE: [u32; 7] =
        [0x99EBFF, 0x4CC2FF, 0x0091F8, 0x0078D4, 0x0067C0, 0x003E92, 0x001A68];
    let palette = system_palette().unwrap_or(BLUE);
    NAMES.into_iter().zip(palette.map(|c| 0xff00_0000 | c)).collect()
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW,
    };

    fn read(key: &str, name: &str, flags: u32, out: &mut [u8]) -> bool {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, name) = (wide(key), wide(name));
        let mut size = out.len() as u32;
        // SAFETY: строки с нулём на конце живут до конца вызова, размер буфера передан верно.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                flags,
                std::ptr::null_mut(),
                out.as_mut_ptr().cast(),
                &mut size,
            )
        };
        code == 0 && size as usize == out.len()
    }

    pub fn dark() -> bool {
        let mut value = [0; 4];
        read(
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "AppsUseLightTheme",
            RRF_RT_REG_DWORD,
            &mut value,
        ) && u32::from_le_bytes(value) == 0
    }

    /// Восемь цветов RGBA: от самого светлого оттенка к самому тёмному.
    pub fn palette() -> Option<[u32; 7]> {
        let mut bytes = [0; 32];
        read(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
            "AccentPalette",
            RRF_RT_REG_BINARY,
            &mut bytes,
        )
        .then(|| {
            std::array::from_fn(|i| {
                u32::from_be_bytes([0, bytes[i * 4], bytes[i * 4 + 1], bytes[i * 4 + 2]])
            })
        })
    }
}

#[cfg(windows)]
use system::{dark as system_dark_now, palette as system_palette};

#[cfg(not(windows))]
fn system_palette() -> Option<[u32; 7]> {
    None
}

/// На Linux и macOS тему сообщает окно, см. `window.rs`.
#[cfg(not(any(windows, target_os = "freeos")))]
fn system_dark_now() -> bool {
    false
}

/// FossAi: тема стола из «Параметров».
#[cfg(target_os = "freeos")]
fn system_dark_now() -> bool {
    rustforms_platform::fossai::dark()
}

pub(crate) fn system_dark() -> bool {
    system_dark_now()
}
