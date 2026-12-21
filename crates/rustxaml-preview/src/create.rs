//! Новые окна и проекты.

use std::{
    fs,
    path::{Path, PathBuf},
};

use rustxaml_markup::value::snake;

/// Откуда новый проект берёт библиотеку.
fn library() -> (String, bool) {
    // Собрано здесь же — папка с исходниками, иначе репозиторий и тег этой версии.
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).with_file_name("rustxaml");
    if local.join("Cargo.toml").is_file() {
        let path = local.display().to_string().replace('\\', "/");
        (format!("{{ path = {path:?} }}"), false)
    } else {
        let tag = concat!("v", env!("CARGO_PKG_VERSION"));
        (format!("{{ git = \"https://github.com/anomal3/RustForms.git\", tag = {tag:?} }}"), true)
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if path.exists() {
        return Err(format!("{} уже существует", path.display()));
    }
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Создаёт окно: разметку, код и пример данных.
pub fn window(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let valid = name.starts_with(|c: char| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric());
    if !valid {
        return Err("имя окна: латиница и цифры, с заглавной буквы, например MainWindow".into());
    }
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let stem = snake(name);
    let at = |extension: &str| dir.join(format!("{stem}.{extension}"));
    if let Some(taken) = [at("xaml"), at("rs"), at("design.json")].iter().find(|p| p.exists()) {
        return Err(format!("{} уже существует", taken.display()));
    }
    write(
        &at("xaml"),
        &format!(
            r#"<Window x:Class="{name}" x:DataType="{name}Model"
        xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        xmlns:d="http://schemas.microsoft.com/expression/blend/2008"
        d:DataContext="{stem}.design.json"
        Title="{name}" Width="520" Height="340">
  <StackPanel Margin="32" Spacing="16">
    <TextBlock Text="{{Binding Greeting}}" Style="{{StaticResource TitleTextBlockStyle}}"/>
    <TextBox Header="Как вас зовут?" PlaceholderText="Имя" Text="{{Binding Name}}"/>
    <Button Content="Нажмите" Style="{{StaticResource AccentButtonStyle}}" Click="button_click"/>
    <TextBlock Text="{{Binding Clicks, StringFormat='Нажато: {{0}}'}}"/>
  </StackPanel>
</Window>
"#
        ),
    )?;
    write(
        &at("rs"),
        &format!(
            r#"use rustxaml::prelude::*;

/// Данные окна: поля доступны в разметке как {{Binding Имя}}.
#[derive(Default, ViewModel)]
pub struct {name}Model {{
    name: String,
    clicks: i32,
}}

#[commands]
impl {name}Model {{
    #[computed]
    fn greeting(&self) -> String {{
        if self.name.is_empty() {{ "Привет!".into() }} else {{ format!("Привет, {{}}!", self.name) }}
    }}
}}

#[xaml("{stem}.xaml")]
pub struct {name} {{
    vm: {name}Model,
}}

impl {name} {{
    fn button_click(&mut self, _e: &RoutedArgs) {{
        self.vm.clicks += 1;
    }}
}}
"#
        ),
    )?;
    write(&at("design.json"), "{\n  \"name\": \"Анна\",\n  \"greeting\": \"Привет, Анна!\",\n  \"clicks\": 3\n}\n")?;
    Ok(at("xaml"))
}

/// Создаёт проект Cargo с главным окном.
pub fn project(dir: &Path) -> Result<PathBuf, String> {
    let dir = std::path::absolute(dir).map_err(|e| e.to_string())?;
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !valid {
        return Err("имя папки проекта: латиница, цифры, - и _, начинается с буквы".into());
    }
    if dir.join("Cargo.toml").exists() || dir.join("src/main.rs").exists() {
        return Err(format!("в {} уже есть проект", dir.display()));
    }
    let xaml = window(&dir.join("src"), "MainWindow")?;
    write(
        &dir.join("src/main.rs"),
        "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]

mod main_window;

use main_window::MainWindow;
use rustxaml::App;

fn main() -> Result<(), rustxaml::RunError> {
    App::new().run(MainWindow::load())
}
",
    )?;
    if !dir.join(".gitignore").exists() {
        write(&dir.join(".gitignore"), "/target/\n")?;
    }
    let (library, git) = library();
    if git {
        // Доступ к репозиторию берётся из настроек обычного git, в том числе к приватному.
        let config = dir.join(".cargo");
        fs::create_dir_all(&config).map_err(|e| e.to_string())?;
        write(&config.join("config.toml"), "[net]\ngit-fetch-with-cli = true\n")?;
    }
    // Пустой [workspace] не даёт проекту прицепиться к внешнему workspace.
    write(
        &dir.join("Cargo.toml"),
        &format!(
            "[package]
name = \"{name}\"
version = \"0.1.0\"
edition = \"2024\"

[dependencies]
rustxaml = {library}

# Без оптимизации зависимостей отладочная сборка рисует медленно.
[profile.dev.package.\"*\"]
opt-level = 2

[profile.release]
lto = true
codegen-units = 1
strip = true

[workspace]
"
        ),
    )?;
    Ok(xaml)
}
