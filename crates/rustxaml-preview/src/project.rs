//! Проект вокруг файла разметки: ресурсы программы, модель, методы окна.

use std::{
    fs,
    path::{Path, PathBuf},
};

use rustforms_model::ensure_method;
use rustxaml_markup::{
    complete::Project as Known,
    schema::{Event, T},
    value::snake,
    xml::{self, Content, Tag},
};
use syn::{Fields, FnArg, ImplItem, Item, Type};

pub struct Project {
    /// Папка с `Cargo.toml`.
    pub root: PathBuf,
    /// Файл разметки от корня, через `/`.
    pub file: String,
}

/// Больше файлов в проекте не просматриваем: подсказки не должны тормозить набор.
const MAX_FILES: usize = 2000;

fn walk(dir: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if name != "target" && !name.starts_with('.') {
                walk(&path, extension, out);
            }
        } else if path.extension().is_some_and(|e| e == extension) && out.len() < MAX_FILES {
            out.push(path);
        }
    }
}

fn type_is(ty: &Type, name: &str) -> bool {
    matches!(ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == name))
}

impl Project {
    pub fn open(xaml: &Path) -> Result<Self, String> {
        let full = std::path::absolute(xaml).map_err(|e| e.to_string())?;
        let folder = full.parent().ok_or("у файла нет папки")?;
        let root =
            folder.ancestors().find(|d| d.join("Cargo.toml").is_file()).unwrap_or(folder).to_owned();
        let file = full
            .strip_prefix(&root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        Ok(Self { root, file })
    }

    pub fn folder(&self) -> PathBuf {
        self.root.join(&self.file).parent().map(Path::to_owned).unwrap_or_default()
    }

    fn relative(&self, path: &Path) -> Option<String> {
        Some(path.strip_prefix(&self.root).ok()?.to_string_lossy().replace('\\', "/"))
    }

    fn rust_files(&self) -> Vec<PathBuf> {
        let mut all = Vec::new();
        walk(&self.root.join("src"), "rs", &mut all);
        if !self.folder().starts_with(self.root.join("src")) {
            walk(&self.folder(), "rs", &mut all);
        }
        all
    }

    /// Словари из `resources!("app.xaml")`.
    pub fn resources(&self) -> Vec<String> {
        let mut out = Vec::new();
        for path in self.rust_files() {
            let Ok(text) = fs::read_to_string(&path) else { continue };
            for (i, _) in text.match_indices("resources!(") {
                let rest = text[i + 11..].trim_start();
                let Some(name) = rest.strip_prefix('"').and_then(|r| r.split('"').next()) else { continue };
                let beside = path.parent().map(|d| d.join(name));
                let found = [beside, Some(self.root.join("src").join(name)), Some(self.root.join(name))]
                    .into_iter()
                    .flatten()
                    .find(|p| p.is_file());
                out.extend(found.and_then(|p| self.relative(&p)));
            }
        }
        out
    }

    /// Файл Rust со структурой этого окна.
    pub fn code(&self) -> Option<PathBuf> {
        let name = self.file.rsplit('/').next()?;
        let mut all = Vec::new();
        let same = self.root.join(&self.file).with_extension("rs");
        if same.is_file() {
            all.push(same);
        }
        all.extend(self.rust_files());
        all.into_iter().find(|p| {
            fs::read_to_string(p).is_ok_and(|t| {
                t.match_indices("xaml(\"").any(|(i, _)| {
                    let path = t[i + 6..].split('"').next().unwrap_or("");
                    path.rsplit('/').next() == Some(name) && p.parent().is_some_and(|d| d.join(path).is_file())
                })
            })
        })
    }

    /// Всё, что нужно подсказкам. Текст разметки может быть недописан.
    pub fn known(&self, text: &str) -> Known {
        let attribute = |name: &str| {
            let at = text.find(&format!("{name}=\""))? + name.len() + 2;
            text[at..].split('"').next().map(str::to_owned)
        };
        let class = attribute("x:Class").unwrap_or_default();
        let class = class.rsplit(['.', ':']).next().unwrap_or("").to_owned();
        // Ближайший тип данных выше курсора точнее, но и типа окна обычно хватает.
        let types: Vec<String> = text
            .match_indices("x:DataType=\"")
            .filter_map(|(i, _)| text[i + 12..].split('"').next())
            .map(|t| t.rsplit(':').next().unwrap_or(t).to_owned())
            .collect();
        let mut known = Known::default();
        for path in self.rust_files() {
            let Ok(source) = fs::read_to_string(&path) else { continue };
            if !source.contains(&class) && !types.iter().any(|t| source.contains(t.as_str())) {
                continue;
            }
            // Недописанный код Rust не разбирается: подсказки по нему просто не появятся.
            let Ok(file) = syn::parse_file(&source) else { continue };
            for item in &file.items {
                describe(item, &class, &types, &mut known);
            }
        }
        known.names = values(text, "x:Name");
        known.resources = values(text, "x:Key");
        for file in self.resources() {
            if let Ok(text) = fs::read_to_string(self.root.join(file)) {
                known.resources.extend(values(&text, "x:Key"));
            }
        }
        known.resources.extend(rustxaml::preview::theme_keys());
        for list in [&mut known.resources, &mut known.fields, &mut known.commands, &mut known.methods] {
            list.sort();
            list.dedup();
        }
        known
    }

    /// Свои контролы из папки этого файла: модуль и имя. Дальше разметка их не ищет.
    pub fn own_controls(&self) -> Vec<(String, String)> {
        let path = self.root.join(&self.file);
        let Some(folder) = path.parent() else { return Vec::new() };
        let inside = folder.strip_prefix(self.root.join("src")).ok();
        let base: String =
            inside.into_iter().flat_map(|q| q.iter()).map(|q| format!("::{}", q.to_string_lossy())).collect();
        let mut out: Vec<(String, String)> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|q| q.extension().is_some_and(|e| e == "xaml") && *q != path)
            .filter_map(|q| {
                let root = xml::parse(&fs::read_to_string(&q).ok()?).ok()?;
                let class = root.attributes.iter().find(|a| a.name == "x:Class")?.value.rsplit(['.', ':']).next()?.to_owned();
                let stem = q.file_stem()?.to_str()?.to_owned();
                (root.name == "UserControl" && stem == snake(&class)).then(|| (format!("crate{base}::{stem}"), class))
            })
            .collect();
        out.sort_by(|a, b| a.1.cmp(&b.1));
        out
    }

    /// Создаёт обработчик события для тега в этом месте; без имени — главного события элемента.
    pub fn handler(&self, text: &str, offset: usize, event: Option<&str>) -> Result<Handler, String> {
        let root = xml::parse(text).map_err(|e| e.to_string())?;
        let tag = tag_at(&root, offset).ok_or("здесь нет элемента")?;
        let ty = T::find(&tag.name).unwrap_or(T::UserControl);
        let event = match event {
            Some(name) => Event::find(ty, name).ok_or_else(|| format!("нет события `{name}`"))?,
            None => Event::default_for(ty),
        };
        let event = event.def().name;
        let class = root
            .attributes
            .iter()
            .find(|a| a.name == "x:Class")
            .map(|a| a.value.rsplit(['.', ':']).next().unwrap_or("").to_owned())
            .ok_or("у корневого тега нет x:Class")?;
        let path = self.code().ok_or_else(|| {
            format!("не найдена структура с #[xaml(\"{}\")]", self.file.rsplit('/').next().unwrap_or(""))
        })?;
        let source = fs::read_to_string(&path).map_err(|e| e.to_string())?;

        let existing = tag.attributes.iter().find(|a| a.name == event).map(|a| snake(&a.value));
        let (method, insert) = match existing {
            Some(method) => (method, None),
            None => {
                let name = tag.attributes.iter().find(|a| matches!(a.name.as_str(), "x:Name" | "Name"));
                let base = format!("{}_{}", snake(name.map_or(tag.name.as_str(), |a| &a.value)), snake(event));
                let base = base.replace([':', '.'], "_");
                // Имя без x:Name может быть занято соседней такой же кнопкой.
                let taken = |m: &str| source.contains(&format!("fn {m}(")) || text.contains(&format!("\"{m}\""));
                let method = (1..)
                    .map(|n| if n == 1 { base.clone() } else { format!("{base}{n}") })
                    .find(|m| !taken(m))
                    .expect("свободный номер найдётся");
                let last = tag.attributes.last();
                let at = last.map_or(tag.pos.offset + tag.name.len(), |a| {
                    // После закрывающей кавычки последнего атрибута.
                    let from = a.value_pos.offset;
                    let quote = text[..from].chars().next_back().unwrap_or('"');
                    from + text[from..].find(quote).unwrap_or(0) + 1
                });
                let attribute = format!(" {event}=\"{method}\"");
                (method, Some((at, attribute)))
            }
        };
        let signature = format!("fn {method}(&mut self, e: &RoutedArgs)");
        let done = ensure_method(&source, &class, &method, &signature, "let _ = e;").map_err(|e| e.0)?;
        if let Some(source) = done.source {
            fs::write(&path, source).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(Handler { insert, file: path, line: done.line })
    }
}

pub struct Handler {
    /// Что и куда дописать в разметку.
    pub insert: Option<(usize, String)>,
    pub file: PathBuf,
    pub line: usize,
}

fn tag_at(tag: &Tag, offset: usize) -> Option<&Tag> {
    if offset + 1 < tag.pos.offset || offset > tag.end {
        return None;
    }
    tag.content
        .iter()
        .find_map(|c| match c {
            Content::Element(t) => tag_at(t, offset),
            Content::Text(..) => None,
        })
        // Свойство отдельным тегом — это всё ещё внешний элемент.
        .filter(|t| !t.name.contains('.'))
        .or(Some(tag))
}

fn values(text: &str, attribute: &str) -> Vec<String> {
    let start = format!("{attribute}=\"");
    text.match_indices(&start)
        .filter_map(|(i, _)| text[i + start.len()..].split('"').next())
        .filter(|v| !v.is_empty() && !matches!(*v, "Light" | "Dark"))
        .map(str::to_owned)
        .collect()
}

fn describe(item: &Item, class: &str, types: &[String], known: &mut Known) {
    match item {
        Item::Struct(s) if types.iter().any(|t| s.ident == t) => {
            if let Fields::Named(fields) = &s.fields {
                known.fields.extend(fields.named.iter().filter_map(|f| f.ident.as_ref()).map(ToString::to_string));
            }
        }
        Item::Impl(block) if block.trait_.is_none() => {
            let model = types.iter().any(|t| type_is(&block.self_ty, t));
            let window = type_is(&block.self_ty, class);
            for member in &block.items {
                let ImplItem::Fn(f) = member else { continue };
                let name = f.sig.ident.to_string();
                let Some(FnArg::Receiver(me)) = f.sig.inputs.first() else { continue };
                if window && me.mutability.is_some() && f.sig.inputs.len() == 2 {
                    known.methods.push(name);
                } else if model && f.attrs.iter().any(|a| a.path().is_ident("computed")) {
                    known.fields.push(name);
                } else if model && me.mutability.is_some() && f.sig.inputs.len() <= 2 {
                    known.commands.push(name);
                }
            }
        }
        Item::Mod(m) => {
            for item in m.content.iter().flat_map(|c| &c.1) {
                describe(item, class, types, known);
            }
        }
        _ => {}
    }
}
