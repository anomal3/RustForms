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

use crate::{
    design::{Designer, Mouse, Plan, TOOLBOX, apply},
    json::Json,
    project::Project,
};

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
            "toolbox" => {
                let groups: Vec<Value> = TOOLBOX
                    .iter()
                    .map(|(name, items)| {
                        let items: Vec<Value> = items
                            .iter()
                            .map(|n| json!({ "type": n, "doc": rustxaml_markup::schema::T::find(n).map_or("", |t| t.def().doc) }))
                            .collect();
                        json!({ "name": name, "items": items })
                    })
                    .collect();
                let mut groups: Vec<Value> = groups;
                let own: Vec<Value> = self
                    .project
                    .own_controls()
                    .into_iter()
                    .map(|(module, name)| json!({ "type": format!("{module}:{name}"), "title": name, "doc": format!("Свой контрол из {module}") }))
                    .collect();
                if !own.is_empty() {
                    groups.insert(0, json!({ "name": "Свои", "items": own }));
                }
                json!({ "groups": groups })
            }
            "inspect" => self.inspect(request).unwrap_or_else(|e| json!({ "error": e })),
            // `track` только показывает, что будет, `apply` отдаёт и правки.
            "track" | "apply" => self.plan(request).unwrap_or_else(|e| json!({ "error": e })),
            "handler" => {
                let offset = to_byte(&text, number("offset").unwrap_or(0.0) as usize);
                match self.project.handler(&text, offset, request["event"].as_str()) {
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

    fn designer(&self) -> Result<Designer<'_>, String> {
        let preview = self.preview.as_ref().ok_or("просмотр ещё не построен")?;
        Designer::new(&self.text, preview)
    }

    fn inspect(&self, request: &Value) -> Result<Value, String> {
        let offset = to_byte(&self.text, request["offset"].as_f64().unwrap_or(0.0) as usize);
        let seen = self.designer()?.inspect(offset)?;
        let rows: Vec<Value> = seen
            .rows
            .iter()
            .map(|r| {
                json!({
                    "name": r.name, "group": r.group, "value": r.value, "shown": r.shown, "editor": r.editor,
                    "options": r.options, "doc": r.doc, "nested": r.nested,
                })
            })
            .collect();
        let events: Vec<Value> =
            seen.events.iter().map(|(name, value, doc)| json!({ "name": name, "value": value, "doc": doc })).collect();
        let path: Vec<Value> =
            seen.path.iter().map(|(at, title)| json!({ "offset": to_utf16(&self.text, *at), "title": title })).collect();
        Ok(json!({ "title": seen.title, "root": seen.is_root, "path": path, "rows": rows, "events": events,
            "lines": seen.lines.map(|(rows, columns)| json!({ "rows": rows, "columns": columns })) }))
    }

    fn plan(&self, request: &Value) -> Result<Value, String> {
        if request["text"].as_str().is_some_and(|t| t != self.text) {
            return Err("текст уже изменился".into());
        }
        let number = |key: &str| request[key].as_f64().unwrap_or(0.0) as f32;
        let name = |key: &str| request[key].as_str().unwrap_or("");
        let offset = |key: &str| to_byte(&self.text, request[key].as_f64().unwrap_or(0.0) as usize);
        let mouse = Mouse { x: number("px"), y: number("py"), snap: number("snap") };
        let d = self.designer()?;
        let many: Vec<usize> = request["offsets"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_f64).map(|v| to_byte(&self.text, v as usize)).collect())
            .unwrap_or_default();
        let (columns, index) = (request["columns"].as_bool().unwrap_or(true), number("index").max(0.0) as usize);
        let plan: Plan = match name("mode") {
            "move" if many.len() > 1 => d.shift_all(&many, number("dx"), number("dy")),
            "delete" if many.len() > 1 => d.delete_all(&many),
            "set" if many.len() > 1 => d.set_all(&many, name("name"), request["value"].as_str()),
            "align" => d.align(&many, name("how")),
            "line" => d.move_line(offset("offset"), columns, index, number("by")),
            "addline" => d.change_lines(offset("offset"), columns, 0, Some(number("at"))),
            "dropline" => d.change_lines(offset("offset"), columns, index, None),
            "insert" if request["into"].is_number() => d.append(name("type"), offset("into")),
            "insert" => d.insert(name("type"), &mouse),
            "move" => d.relocate(offset("offset"), number("x"), number("y"), &mouse),
            "resize" => {
                let rect = [number("x"), number("y"), number("w"), number("h")];
                d.resize(offset("offset"), rect, [number("ex") as i8, number("ey") as i8], &mouse)
            }
            "delete" => d.delete(offset("offset")),
            "duplicate" => d.duplicate(offset("offset")),
            "set" => d.set(offset("offset"), name("name"), request["value"].as_str()),
            other => Err(format!("неизвестное действие `{other}`")),
        }?;
        let mut reply = json!({
            "ghost": plan.ghost, "container": plan.container, "line": plan.line, "guides": plan.guides, "label": plan.label,
        });
        if request["op"] == "apply" {
            let edits: Vec<Value> = plan
                .edits
                .iter()
                .map(|e| json!({ "start": to_utf16(&self.text, e.start), "end": to_utf16(&self.text, e.end), "text": e.text }))
                .collect();
            reply["edits"] = edits.into();
            reply["select"] = to_utf16(&apply(&self.text, &plan.edits), plan.select).into();
        }
        Ok(reply)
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
    fn design_edits_are_in_utf16() {
        let (dir, mut s) = project("design");
        s.handle(&json!({ "op": "render", "text": XAML, "dark": false }));
        let units: Vec<u16> = XAML.encode_utf16().collect();
        let button = XAML[..XAML.find("Button").unwrap()].encode_utf16().count();
        let r = s.handle(&json!({ "op": "apply", "mode": "set", "offset": button, "name": "Content", "value": "Да", "text": XAML }));
        let e = &r["edits"][0];
        let (from, to) = (e["start"].as_u64().unwrap() as usize, e["end"].as_u64().unwrap() as usize);
        assert_eq!(String::from_utf16(&units[from..to]).unwrap(), "Ок", "{r}");
        assert_eq!(r["select"].as_u64(), Some(button as u64));
        let r = s.handle(&json!({ "op": "track", "mode": "insert", "type": "CheckBox", "px": 10, "py": 90, "snap": 4 }));
        assert!(r["edits"].is_null() && r["line"].is_array() && r["label"] == "StackPanel", "{r}");
        let r = s.handle(&json!({ "op": "inspect", "offset": button }));
        assert_eq!((r["title"].as_str(), r["events"][0]["name"].as_str()), (Some("Button"), Some("Click")));
        assert!(s.handle(&json!({ "op": "apply", "mode": "delete", "offset": button, "text": "<Window/>" }))["error"].is_string());
        assert!(s.handle(&json!({ "op": "toolbox" }))["groups"].as_array().unwrap().len() > 4);
        let r = s.handle(&json!({ "op": "handler", "text": XAML, "offset": button, "event": "DoubleTapped" }));
        assert_eq!(r["insert"]["text"], " DoubleTapped=\"button_double_tapped\"", "{r}");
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
