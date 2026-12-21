//! Обмен с IDE: строка JSON на запрос, строка на ответ.
//!
//! Места в тексте — в единицах UTF-16, как их считают Java и .NET.

use std::{
    fs,
    io::{BufRead, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use rustxaml::{
    Backend,
    preview::{Preview, PreviewOptions, preview},
};
use rustxaml_markup::{FileError, complete::{CompletionKind, complete}};
use serde_json::{Value, json};

use crate::{json::Json, project::Project};

pub struct Server {
    project: Project,
    preview: Option<Preview>,
    /// Текст, по которому построен просмотр.
    text: String,
}

fn to_utf16(text: &str, byte: usize) -> usize {
    text.get(..byte).unwrap_or(text).encode_utf16().count()
}

fn to_byte(text: &str, unit: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units >= unit {
            return i;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// Файл с примером данных: из `d:DataContext` или соседний `.design.json`.
fn design(project: &Project, text: &str) -> Result<Option<Json>, String> {
    let named = text.find("d:DataContext=\"").and_then(|i| text[i + 15..].split('"').next());
    let path = match named {
        Some(name) => project.folder().join(name),
        None => project.root.join(&project.file).with_extension("design.json"),
    };
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map(|v| Some(Json(v)))
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(_) if named.is_none() => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Строит окно по тексту.
pub fn build(project: &Project, text: &str, dark: Option<bool>) -> (Result<Preview, Vec<FileError>>, Vec<String>) {
    let mut warnings = Vec::new();
    let model = design(project, text).unwrap_or_else(|e| {
        warnings.push(e);
        None
    });
    let (file, own, root) = (project.file.clone(), text.to_owned(), project.root.clone());
    let read = move |path: &str| {
        if path == file { Some(own.clone()) } else { fs::read_to_string(root.join(path)).ok() }
    };
    let options = PreviewOptions {
        model: model.map(|m| Box::new(m) as Box<dyn rustxaml::Bindable>),
        resources: project.resources(),
        dark,
        folder: Some(project.root.clone()),
    };
    (preview(&project.file, read, options), warnings)
}

impl Server {
    pub fn open(path: &Path) -> Result<Self, String> {
        Ok(Self { project: Project::open(path)?, preview: None, text: String::new() })
    }

    pub fn handle(&mut self, request: &Value) -> Value {
        // Ошибка в движке не должна лишать редактор просмотра до перезапуска.
        catch_unwind(AssertUnwindSafe(|| self.answer(request))).unwrap_or_else(|_| {
            self.preview = None;
            json!({ "error": "просмотр не справился с этой разметкой" })
        })
    }

    fn answer(&mut self, request: &Value) -> Value {
        let number = |key: &str| request[key].as_f64();
        let text = request["text"].as_str().unwrap_or(&self.text).to_owned();
        match request["op"].as_str().unwrap_or("") {
            "render" => self.render(request, &text),
            "find" => {
                let (Some(x), Some(y)) = (number("x"), number("y")) else {
                    return json!({ "error": "нужны x и y" });
                };
                self.found(|p| p.find(x as f32, y as f32))
            }
            "at" => {
                let offset = to_byte(&self.text, number("offset").unwrap_or(0.0) as usize);
                self.found(|p| p.at_offset(offset))
            }
            "complete" => {
                let offset = to_byte(&text, number("offset").unwrap_or(0.0) as usize);
                let (items, start) = complete(&text, offset, &self.project.known(&text));
                let from = offset.min(text.len()) - start;
                let items: Vec<Value> = items
                    .iter()
                    .map(|c| {
                        json!({
                            "label": c.label, "insert": c.insert, "doc": c.doc,
                            "kind": match c.kind {
                                CompletionKind::Element => "element",
                                CompletionKind::Property => "property",
                                CompletionKind::Event => "event",
                                CompletionKind::Value => "value",
                                CompletionKind::Resource => "resource",
                                CompletionKind::Field => "field",
                            },
                        })
                    })
                    .collect();
                json!({ "from": to_utf16(&text, from), "items": items })
            }
            "handler" => {
                let offset = to_byte(&text, number("offset").unwrap_or(0.0) as usize);
                match self.project.handler(&text, offset) {
                    Ok(h) => json!({
                        "insert": h.insert.map(|(at, new)| json!({ "offset": to_utf16(&text, at), "text": new })),
                        "file": h.file.display().to_string(),
                        "line": h.line,
                    }),
                    Err(message) => json!({ "error": message }),
                }
            }
            other => json!({ "error": format!("неизвестная команда `{other}`") }),
        }
    }

    fn render(&mut self, request: &Value, text: &str) -> Value {
        let (result, mut warnings) = build(&self.project, text, request["dark"].as_bool());
        let mut preview = match result {
            Ok(preview) => preview,
            Err(errors) => {
                let errors: Vec<Value> = errors
                    .iter()
                    .map(|e| {
                        let own = *e.file == *self.project.file;
                        let start = e.error.pos.offset;
                        json!({
                            "message": if own { e.error.message.clone() } else { e.to_string() },
                            "line": e.error.pos.line, "column": e.error.pos.column, "own": own,
                            "start": if own { to_utf16(text, start) } else { 0 },
                            "end": if own { to_utf16(text, (start + e.error.len.max(1)).min(text.len())) } else { 0 },
                        })
                    })
                    .collect();
                // Прошлая картинка остаётся на экране, пока разметку не допишут.
                return json!({ "errors": errors, "warnings": warnings });
            }
        };
        let own = preview.size();
        let side = |key: &str, own: f32| {
            request[key].as_f64().map_or(own, |v| v as f32).clamp(16.0, 4096.0)
        };
        let (width, height) = (side("width", own.0), side("height", own.1));
        let scale = request["scale"].as_f64().map_or(1.0, |v| v as f32).clamp(0.25, 4.0);
        preview.host.resize(width, height, scale);
        // Переходы и появление уже закончены.
        preview.host.tick(1.0);
        let image = STANDARD.encode(preview.host.render(Backend::Cpu).to_png());
        warnings.extend(preview.host.warnings());
        if text.contains("<ResourceDictionary") && !text.contains("<Window") && !text.contains("<UserControl") {
            warnings.push("Это словарь ресурсов: своей картинки у него нет, ошибки проверяются".into());
        }
        self.preview = Some(preview);
        self.text = text.to_owned();
        json!({
            "image": image, "width": width, "height": height,
            "ownWidth": own.0, "ownHeight": own.1, "errors": [], "warnings": warnings,
        })
    }

    fn found(&self, f: impl FnOnce(&Preview) -> Option<rustxaml::preview::Found>) -> Value {
        match self.preview.as_ref().and_then(f) {
            Some(e) => json!({
                "start": to_utf16(&self.text, e.start), "end": to_utf16(&self.text, e.end),
                "bounds": e.bounds, "type": e.type_name,
            }),
            None => json!({ "none": true }),
        }
    }
}

pub fn run(path: &Path) -> Result<(), String> {
    let mut server = Server::open(path)?;
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        // .NET может начать поток с метки порядка байтов.
        let reply = match serde_json::from_str::<Value>(line.trim_start_matches('\u{feff}')) {
            Ok(request) => server.handle(&request),
            Err(error) => json!({ "error": error.to_string() }),
        };
        // Плагин закрыл канал — работать больше не для кого.
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const XAML: &str = r#"<Window x:Class="MainWindow" x:DataType="Model" Width="200" Height="100">
  <StackPanel>
    <!-- Комментарий по-русски, чтобы байты и знаки разошлись -->
    <TextBlock x:Name="Hello" Text="{Binding Greeting}"/>
    <Button Content="Ок"/>
  </StackPanel>
</Window>"#;

    fn project(name: &str) -> (std::path::PathBuf, Server) {
        let dir = std::env::temp_dir().join(format!("rustxaml-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("Cargo.toml"), "").unwrap();
        fs::write(dir.join("src/main_window.xaml"), XAML).unwrap();
        fs::write(dir.join("src/main_window.design.json"), r#"{"greeting":"Привет"}"#).unwrap();
        let code = "#[derive(Default, ViewModel)]\nstruct Model {\n    greeting: String,\n}\n\n#[commands]\nimpl Model {\n    fn save(&mut self) {}\n}\n\n#[xaml(\"main_window.xaml\")]\nstruct MainWindow {\n    vm: Model,\n}\n";
        fs::write(dir.join("src/main_window.rs"), code).unwrap();
        let server = Server::open(&dir.join("src/main_window.xaml")).unwrap();
        (dir, server)
    }

    #[test]
    fn renders_unsaved_text_and_keeps_going_after_mistakes() {
        let (dir, mut s) = project("render");
        let reply = s.handle(&json!({ "op": "render", "text": XAML, "dark": false }));
        assert!(reply["image"].as_str().unwrap().len() > 100, "{reply}");
        assert_eq!((reply["width"].as_f64(), reply["warnings"].clone()), (Some(200.0), json!([])));

        let bad = XAML.replace("Content=", "Contant=");
        let reply = s.handle(&json!({ "op": "render", "text": bad }));
        let e = &reply["errors"][0];
        let units: Vec<u16> = bad.encode_utf16().collect();
        let (from, to) = (e["start"].as_u64().unwrap() as usize, e["end"].as_u64().unwrap() as usize);
        assert_eq!(String::from_utf16(&units[from..to]).unwrap(), "Contant");

        // Кнопка под мышью — это её тег в тексте.
        let found = s.handle(&json!({ "op": "find", "x": 10, "y": 30 }));
        let units: Vec<u16> = XAML.encode_utf16().collect();
        let (from, to) = (found["start"].as_u64().unwrap() as usize, found["end"].as_u64().unwrap() as usize);
        assert_eq!(String::from_utf16(&units[from..to]).unwrap(), "Button Content=\"Ок\"/>");
        let at = s.handle(&json!({ "op": "at", "offset": from + 3 }));
        assert_eq!(at["type"], "Button");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn completes_from_the_project_and_creates_handlers() {
        let (dir, mut s) = project("complete");
        let labels = |s: &mut Server, text: &str| -> Vec<String> {
            let offset = text[..text.find('^').unwrap()].encode_utf16().count();
            let reply = s.handle(&json!({ "op": "complete", "text": text.replace('^', ""), "offset": offset }));
            reply["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_owned()).collect()
        };
        assert_eq!(labels(&mut s, &XAML.replace("{Binding Greeting}\"/>", "{Binding G^")), ["Greeting"]);
        assert_eq!(labels(&mut s, &XAML.replace("Content=\"Ок\"/>", "Command=\"{Binding ^")), ["Save"]);
        assert!(labels(&mut s, &XAML.replace("Content=\"Ок\"/>", "Style=\"{StaticResource Accent^")).contains(&"AccentButtonStyle".to_owned()));

        let button = XAML.find("Button").unwrap();
        let offset = XAML[..button].encode_utf16().count();
        let reply = s.handle(&json!({ "op": "handler", "text": XAML, "offset": offset }));
        assert_eq!(reply["insert"]["text"], " Click=\"button_click\"", "{reply}");
        let at = to_byte(XAML, reply["insert"]["offset"].as_u64().unwrap() as usize);
        assert!(XAML[..at].ends_with("Content=\"Ок\""));
        let code = fs::read_to_string(dir.join("src/main_window.rs")).unwrap();
        assert!(code.contains("impl MainWindow {\n    fn button_click(&mut self, e: &RoutedArgs) {"), "{code}");
        assert_eq!(code.lines().nth(reply["line"].as_u64().unwrap() as usize - 1).unwrap().trim(), "let _ = e;");
        // Второй раз — тот же метод, без новых.
        let text = format!("{}{}{}", &XAML[..at], " Click=\"button_click\"", &XAML[at..]);
        let again = s.handle(&json!({ "op": "handler", "text": text, "offset": offset }));
        assert!(again["insert"].is_null() && again["line"] == reply["line"]);
        fs::remove_dir_all(dir).unwrap();
    }
}
