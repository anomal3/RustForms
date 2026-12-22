//! Общее для RustForms и RustXaml: текст, клавиши, буфер обмена, системные диалоги.

pub mod clipboard;
pub mod dialogs;
#[cfg(target_os = "freeos")]
pub mod fossai;
pub mod geometry;
pub mod input;
pub mod text;
