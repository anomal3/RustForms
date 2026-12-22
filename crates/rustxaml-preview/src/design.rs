//! Дизайнер мышью: перетаскивание и свойства превращаются в маленькие правки текста разметки.
//!
//! Всё, чего правка не касается, — отступы, порядок атрибутов, комментарии — остаётся как было.

use rustxaml::preview::{Layout, Part, Preview};
use rustxaml_markup::{
    schema::{Event, Kind, PROPS, T, find_prop, has_prop, p},
    value::{GridLength, Literal, parse_extension, parse_literal, snake},
    xml::{self, Attribute, Content, Tag},
};

type Rect = [f32; 4];
/// Начало и длина каждой строки или столбца `Grid` в окне.
type Lines = Vec<[f32; 2]>;

/// Замена куска текста; места — в байтах.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Что произойдёт, если отпустить мышь здесь.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub edits: Vec<Edit>,
    /// Место тега, который будет выбран, уже в новом тексте.
    pub select: usize,
    /// Где окажется элемент.
    pub ghost: Rect,
    pub container: Rect,
    /// Черта, на место которой встанет элемент в `StackPanel`.
    pub line: Option<Rect>,
    /// Линии, к которым элемент прилип.
    pub guides: Vec<Rect>,
    pub label: String,
}

pub struct Mouse {
    pub x: f32,
    pub y: f32,
    /// На каком расстоянии прилипать к соседям; 0 — не прилипать.
    pub snap: f32,
}

/// Группы для Toolbox.
pub const TOOLBOX: &[(&str, &[&str])] = &[
    ("Панели", &["Grid", "StackPanel", "DockPanel", "WrapPanel", "Canvas", "UniformGrid", "Border", "ScrollViewer", "Viewbox", "GridSplitter", "GroupBox", "Expander", "SplitView"]),
    ("Навигация", &["TabControl", "TabItem", "NavigationView", "NavigationViewItem", "Menu", "MenuItem", "ToolBar", "StatusBar"]),
    ("Кнопки", &["Button", "ToggleButton", "RepeatButton", "HyperlinkButton", "CheckBox", "RadioButton", "ToggleSwitch"]),
    ("Ввод", &["TextBox", "NumberBox", "PasswordBox", "RichTextBox", "ComboBox", "AutoSuggestBox", "Slider", "DatePicker", "TimePicker", "Calendar", "ColorPicker"]),
    ("Данные", &["ListBox", "TreeView", "DataGrid", "DataGridTextColumn", "DataGridCheckBoxColumn", "ItemsControl"]),
    ("Показ", &["TextBlock", "Image", "ProgressBar", "ProgressRing", "InfoBar", "ContentDialog", "Rectangle", "Ellipse", "Path", "Separator", "WebView", "MediaElement"]),
];

/// Начальная разметка элемента и его примерный размер.
fn snippet(name: &str) -> (String, (f32, f32)) {
    let (text, size) = match name {
        "Grid" => ("<Grid Width=\"200\" Height=\"120\"/>", (200.0, 120.0)),
        "StackPanel" => ("<StackPanel Width=\"200\" Height=\"120\" Spacing=\"8\"/>", (200.0, 120.0)),
        "DockPanel" => ("<DockPanel Width=\"200\" Height=\"120\"/>", (200.0, 120.0)),
        "WrapPanel" => ("<WrapPanel Orientation=\"Horizontal\" Width=\"200\" Height=\"120\" Spacing=\"8\"/>", (200.0, 120.0)),
        "Canvas" => ("<Canvas Width=\"200\" Height=\"120\"/>", (200.0, 120.0)),
        "Border" => ("<Border Width=\"200\" Height=\"120\" CornerRadius=\"8\" BorderThickness=\"1\" BorderBrush=\"{DynamicResource CardStrokeColorDefaultBrush}\" Background=\"{DynamicResource CardBackgroundFillColorDefaultBrush}\"/>", (200.0, 120.0)),
        "ScrollViewer" => ("<ScrollViewer Width=\"200\" Height=\"120\"/>", (200.0, 120.0)),
        "TabControl" => ("<TabControl Width=\"300\" Height=\"200\">\n  <TabItem Header=\"Вкладка 1\">\n    <Grid/>\n  </TabItem>\n  <TabItem Header=\"Вкладка 2\">\n    <Grid/>\n  </TabItem>\n</TabControl>", (300.0, 200.0)),
        "TabItem" => ("<TabItem Header=\"Вкладка\">\n  <Grid/>\n</TabItem>", (80.0, 36.0)),
        "Button" => ("<Button Content=\"Кнопка\"/>", (78.0, 32.0)),
        "ToggleButton" => ("<ToggleButton Content=\"Кнопка\"/>", (78.0, 32.0)),
        "RepeatButton" => ("<RepeatButton Content=\"Кнопка\"/>", (78.0, 32.0)),
        "HyperlinkButton" => ("<HyperlinkButton Content=\"Ссылка\"/>", (78.0, 32.0)),
        "CheckBox" => ("<CheckBox Content=\"Флажок\"/>", (90.0, 32.0)),
        "RadioButton" => ("<RadioButton Content=\"Вариант\"/>", (90.0, 32.0)),
        "ToggleSwitch" => ("<ToggleSwitch/>", (90.0, 32.0)),
        "TextBox" => ("<TextBox Width=\"160\"/>", (160.0, 32.0)),
        "PasswordBox" => ("<PasswordBox Width=\"160\"/>", (160.0, 32.0)),
        "ComboBox" => ("<ComboBox Width=\"160\" SelectedIndex=\"0\">\n  <ComboBoxItem Content=\"Первый\"/>\n  <ComboBoxItem Content=\"Второй\"/>\n</ComboBox>", (160.0, 32.0)),
        "Slider" => ("<Slider Width=\"160\" Value=\"50\"/>", (160.0, 32.0)),
        "ListBox" => ("<ListBox Width=\"200\" Height=\"130\">\n  <ListBoxItem Content=\"Первый\"/>\n  <ListBoxItem Content=\"Второй\"/>\n</ListBox>", (200.0, 130.0)),
        "TreeView" => ("<TreeView Width=\"200\" Height=\"160\">\n  <TreeViewItem Header=\"Ветка\" IsExpanded=\"True\">\n    <TreeViewItem Header=\"Лист\"/>\n  </TreeViewItem>\n</TreeView>", (200.0, 160.0)),
        "DataGrid" => ("<DataGrid Width=\"320\" Height=\"180\">\n  <DataGrid.Columns>\n    <DataGridTextColumn Header=\"Столбец 1\" Width=\"*\"/>\n    <DataGridTextColumn Header=\"Столбец 2\" Width=\"*\"/>\n  </DataGrid.Columns>\n</DataGrid>", (320.0, 180.0)),
        "ItemsControl" => ("<ItemsControl/>", (200.0, 60.0)),
        "TextBlock" => ("<TextBlock Text=\"Текст\"/>", (40.0, 19.0)),
        "Image" => ("<Image Width=\"100\" Height=\"100\"/>", (100.0, 100.0)),
        "ProgressBar" => ("<ProgressBar Width=\"160\" Value=\"40\"/>", (160.0, 3.0)),
        "ProgressRing" => ("<ProgressRing/>", (32.0, 32.0)),
        "Rectangle" => ("<Rectangle Width=\"100\" Height=\"60\" Fill=\"{DynamicResource AccentFillColorDefaultBrush}\"/>", (100.0, 60.0)),
        "Ellipse" => ("<Ellipse Width=\"60\" Height=\"60\" Fill=\"{DynamicResource AccentFillColorDefaultBrush}\"/>", (60.0, 60.0)),
        "Path" => ("<Path Data=\"M0,8 L6,14 L16,0\" Stroke=\"{DynamicResource TextFillColorPrimaryBrush}\" StrokeThickness=\"2\"/>", (16.0, 14.0)),
        "UniformGrid" => ("<UniformGrid Columns=\"3\" Width=\"200\" Height=\"120\"/>", (200.0, 120.0)),
        "Viewbox" => ("<Viewbox Width=\"200\" Height=\"120\"/>", (200.0, 120.0)),
        "GridSplitter" => ("<GridSplitter Width=\"6\"/>", (6.0, 120.0)),
        "GroupBox" => ("<GroupBox Header=\"Группа\" Width=\"200\" Height=\"120\"/>", (200.0, 120.0)),
        "Expander" => ("<Expander Header=\"Ещё\" Width=\"240\" IsExpanded=\"True\"/>", (240.0, 80.0)),
        "SplitView" => ("<SplitView Width=\"320\" Height=\"200\" OpenPaneLength=\"120\">\n  <SplitView.Pane>\n    <StackPanel/>\n  </SplitView.Pane>\n  <Grid/>\n</SplitView>", (320.0, 200.0)),
        "NavigationView" => ("<NavigationView PaneTitle=\"Программа\" SelectedIndex=\"0\" Width=\"400\" Height=\"260\">\n  <NavigationView.MenuItems>\n    <NavigationViewItem Content=\"Главная\"/>\n    <NavigationViewItem Content=\"Настройки\"/>\n  </NavigationView.MenuItems>\n  <Grid/>\n</NavigationView>", (400.0, 260.0)),
        "NavigationViewItem" => ("<NavigationViewItem Content=\"Пункт\"/>", (200.0, 40.0)),
        "ToolBar" => ("<ToolBar>\n  <Button Content=\"Создать\"/>\n  <Separator/>\n  <Button Content=\"Удалить\"/>\n</ToolBar>", (180.0, 40.0)),
        "StatusBar" => ("<StatusBar>\n  <TextBlock Text=\"Готово\"/>\n</StatusBar>", (200.0, 26.0)),
        "NumberBox" => ("<NumberBox Width=\"140\" Value=\"0\"/>", (140.0, 32.0)),
        "RichTextBox" => ("<RichTextBox Width=\"240\" Height=\"100\"/>", (240.0, 100.0)),
        "AutoSuggestBox" => ("<AutoSuggestBox Width=\"200\" PlaceholderText=\"Поиск\"/>", (200.0, 32.0)),
        "DatePicker" => ("<DatePicker PlaceholderText=\"Дата\"/>", (150.0, 32.0)),
        "TimePicker" => ("<TimePicker PlaceholderText=\"Время\"/>", (110.0, 32.0)),
        "Calendar" => ("<Calendar/>", (298.0, 344.0)),
        "ColorPicker" => ("<ColorPicker Color=\"#0078D4\"/>", (260.0, 250.0)),
        "DataGridTextColumn" => ("<DataGridTextColumn Header=\"Столбец\" Width=\"*\"/>", (100.0, 34.0)),
        "DataGridCheckBoxColumn" => ("<DataGridCheckBoxColumn Header=\"Да\"/>", (60.0, 34.0)),
        "InfoBar" => ("<InfoBar IsOpen=\"True\" Title=\"Готово\" Message=\"Изменения сохранены\" Severity=\"Success\"/>", (300.0, 56.0)),
        "ContentDialog" => ("<ContentDialog Title=\"Вопрос\" Content=\"Продолжить?\" PrimaryButtonText=\"Да\" CloseButtonText=\"Нет\"/>", (0.0, 0.0)),
        "WebView" => ("<WebView Width=\"320\" Height=\"200\"/>", (320.0, 200.0)),
        "MediaElement" => ("<MediaElement Width=\"320\" Height=\"180\"/>", (320.0, 180.0)),
        "Separator" => ("<Separator/>", (100.0, 5.0)),
        "Menu" => ("<Menu>\n  <MenuItem Header=\"Файл\">\n    <MenuItem Header=\"Открыть…\" InputGestureText=\"Ctrl+O\"/>\n    <Separator/>\n    <MenuItem Header=\"Выход\"/>\n  </MenuItem>\n</Menu>", (80.0, 40.0)),
        "MenuItem" => ("<MenuItem Header=\"Пункт\"/>", (70.0, 32.0)),
        _ => return (format!("<{name}/>"), (160.0, 80.0)),
    };
    (text.to_owned(), size)
}

// ---- текст ----

pub fn apply(text: &str, edits: &[Edit]) -> String {
    let mut all: Vec<&Edit> = edits.iter().collect();
    all.sort_by_key(|e| (e.start, e.end));
    let mut out = String::with_capacity(text.len() + 64);
    let mut at = 0;
    for e in all {
        out.push_str(&text[at..e.start]);
        out.push_str(&e.text);
        at = e.end;
    }
    out + &text[at..]
}

fn escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

/// Байт сразу после закрывающей кавычки.
fn attribute_end(text: &str, a: &Attribute) -> usize {
    let from = a.value_pos.offset;
    let quote = text[..from].chars().next_back().unwrap_or('"');
    from + text[from..].find(quote).unwrap_or(0) + 1
}

fn attribute<'a>(tag: &'a Tag, name: &str) -> Option<&'a Attribute> {
    let find = |n: &str| tag.attributes.iter().find(|a| a.name == n);
    find(name).or_else(|| if name == "x:Name" { find("Name") } else { None })
}

/// Меняет, добавляет и убирает (`None`) атрибуты одного тега.
fn set_attributes(text: &str, tag: &Tag, changes: &[(String, Option<String>)]) -> Vec<Edit> {
    let mut edits = Vec::new();
    let mut added = String::new();
    for (name, value) in changes {
        match (attribute(tag, name), value) {
            (Some(a), Some(value)) => {
                let edit = Edit {
                    start: a.value_pos.offset,
                    end: attribute_end(text, a) - 1,
                    text: escape(value),
                };
                if text[edit.start..edit.end] != edit.text {
                    edits.push(edit);
                }
            }
            (Some(a), None) => {
                let start = text[..a.pos.offset].trim_end().len();
                edits.push(Edit { start, end: attribute_end(text, a), text: String::new() });
            }
            (None, Some(value)) => added.push_str(&format!(" {name}=\"{}\"", escape(value))),
            (None, None) => {}
        }
    }
    if !added.is_empty() {
        let at = tag.attributes.last().map_or(tag.pos.offset + tag.name.len(), |a| attribute_end(text, a));
        edits.push(Edit { start: at, end: at, text: added });
    }
    edits
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// Отступ, если до этого места в строке одни пробелы.
fn indent(text: &str, at: usize) -> Option<&str> {
    let before = &text[line_start(text, at)..at];
    before.trim().is_empty().then_some(before)
}

fn end_of_line(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// Сдвигает строки, кроме первой, с одного отступа на другой.
fn shift(block: &str, from: &str, to: &str, newline: &str) -> String {
    block
        .lines()
        .enumerate()
        .map(|(i, line)| {
            if i == 0 {
                return line.to_owned();
            }
            match line.strip_prefix(from) {
                _ if line.trim().is_empty() => String::new(),
                Some(rest) => format!("{to}{rest}"),
                None => format!("{to}{}", line.trim_start()),
            }
        })
        .collect::<Vec<_>>()
        .join(newline)
}

/// Тег, внутри которого лежат строки, если они лежат не прямо в элементе:
/// `NavigationView.MenuItems`, `DataGrid.Columns`.
fn holder(tag: &Tag) -> Option<&Tag> {
    let name = match kind_of(tag) {
        _ if tag.name.contains('.') => return None,
        T::NavigationView => "NavigationView.MenuItems",
        T::DataGrid => "DataGrid.Columns",
        _ => return None,
    };
    tag.content.iter().find_map(|c| match c {
        Content::Element(t) if t.name == name => Some(t),
        _ => None,
    })
}

/// Вложенные элементы, без свойств вида `Grid.Resources`.
fn children(tag: &Tag) -> Vec<&Tag> {
    if let Some(inner) = holder(tag) {
        return children(inner);
    }
    tag.content
        .iter()
        .filter_map(|c| match c {
            Content::Element(t) if !t.name.contains('.') => Some(t),
            _ => None,
        })
        .collect()
}

/// Правка, которая ставит готовый кусок `block` перед ребёнком номер `index` или в конец.
/// Второе — где внутри вставленного начинается сам тег.
fn insertion(text: &str, tag: &Tag, index: usize, block: &str, block_indent: &str) -> (Edit, usize) {
    let tag = holder(tag).unwrap_or(tag);
    let newline = end_of_line(text);
    let inner = children(tag);
    let own = text[line_start(text, tag.pos.offset - 1)..tag.pos.offset - 1]
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect::<String>();
    if let Some(next) = inner.get(index) {
        let at = next.pos.offset - 1;
        let edit = match indent(text, at) {
            Some(space) => {
                let block = shift(block, block_indent, space, newline);
                Edit { start: at, end: at, text: format!("{block}{newline}{space}") }
            }
            None => Edit { start: at, end: at, text: shift(block, block_indent, &own, newline) },
        };
        return (edit, 0);
    }
    let last = tag.content.iter().rev().find_map(|c| match c {
        Content::Element(t) => Some(t),
        Content::Text(..) => None,
    });
    if let Some(last) = last {
        return match indent(text, last.pos.offset - 1) {
            Some(space) => {
                let block = shift(block, block_indent, space, newline);
                let text = format!("{newline}{space}{block}");
                (Edit { start: last.end, end: last.end, text }, newline.len() + space.len())
            }
            None => (Edit { start: last.end, end: last.end, text: shift(block, block_indent, &own, newline) }, 0),
        };
    }
    let space = format!("{own}  ");
    let block = shift(block, block_indent, &space, newline);
    let lead = newline.len() + space.len();
    if text[..tag.end].ends_with("/>") {
        let start = text[..tag.end - 2].trim_end().len();
        let text = format!(">{newline}{space}{block}{newline}{own}</{}>", tag.name);
        return (Edit { start, end: tag.end, text }, lead + 1);
    }
    let close = text[..tag.end].rfind("</").unwrap_or(tag.end);
    let open = text[..close].rfind('>').map_or(close, |i| i + 1);
    (Edit { start: open, end: close, text: format!("{newline}{space}{block}{newline}{own}") }, lead)
}

/// Убирает тег вместе со строкой, если больше на ней ничего нет.
fn removal(text: &str, tag: &Tag) -> Edit {
    let (start, end) = (tag.pos.offset - 1, tag.end);
    let line = line_start(text, start);
    let rest = &text[end..];
    let tail = rest.find('\n').map_or(rest.len(), |i| i + 1);
    if text[line..start].trim().is_empty() && rest[..tail].trim().is_empty() {
        return Edit { start: line, end: end + tail, text: String::new() };
    }
    Edit { start, end, text: String::new() }
}

/// Место `at` старого текста после правок; `inside` — сколько отступить внутрь вставленного.
fn moved(edits: &[Edit], inserted: &Edit, inside: usize) -> usize {
    let shift: isize = edits
        .iter()
        .filter(|e| e.start < inserted.start)
        .map(|e| e.text.len() as isize - (e.end - e.start) as isize)
        .sum();
    (inserted.start as isize + shift) as usize + inside + 1
}

/// Путь от корня до тега, имя которого начинается в `offset`.
fn path_to<'a>(tag: &'a Tag, offset: usize, path: &mut Vec<&'a Tag>) -> bool {
    path.push(tag);
    if tag.pos.offset == offset {
        return true;
    }
    for c in &tag.content {
        if let Content::Element(t) = c
            && t.pos.offset <= offset
            && offset < t.end
            && path_to(t, offset, path)
        {
            return true;
        }
    }
    path.pop();
    false
}

fn kind_of(tag: &Tag) -> T {
    T::find(&tag.name).unwrap_or(T::UserControl)
}

// ---- что куда помещается ----

/// Строка списка, вкладка или пункт меню: вне своего списка им не место.
fn is_item(ty: T) -> bool {
    matches!(ty, T::TabItem | T::MenuItem | T::TreeViewItem | T::ListBoxItem | T::ComboBoxItem | T::NavigationViewItem)
        || ty.is(T::DataGridColumn)
}

fn holds(tag: &Tag, is_root: bool, child: T) -> bool {
    let ty = kind_of(tag);
    if tag.name.contains(':') {
        return false; // чужой контрол устроен в своём файле
    }
    match ty {
        T::TabControl => child == T::TabItem,
        T::Menu | T::ContextMenu | T::MenuItem => matches!(child, T::MenuItem | T::Separator),
        T::TreeView | T::TreeViewItem => child == T::TreeViewItem,
        T::ListBox => child == T::ListBoxItem,
        T::ComboBox => child == T::ComboBoxItem,
        T::NavigationView => child == T::NavigationViewItem && holder(tag).is_some(),
        T::DataGrid => child.is(T::DataGridColumn) && (holder(tag).is_some() || children(tag).iter().any(|c| kind_of(c).is(T::DataGridColumn))),
        T::Track => false,
        _ if is_item(child) || child == T::Window => false,
        _ if ty.is(T::Panel) || matches!(ty, T::ToolBar | T::StatusBar) => true,
        T::Border | T::ScrollViewer | T::TabItem | T::Window | T::Viewbox | T::GroupBox | T::Expander | T::SplitView
        | T::InfoBar | T::ContentDialog => is_free(tag),
        T::UserControl => is_root && is_free(tag),
        _ => false,
    }
}

/// Нет ли уже содержимого.
fn is_free(tag: &Tag) -> bool {
    let busy = tag.content.iter().any(|c| match c {
        Content::Element(t) => !t.name.contains('.') || t.name.ends_with(".Content") || t.name.ends_with(".Child"),
        Content::Text(..) => true,
    });
    !busy && attribute(tag, "Content").is_none() && attribute(tag, "Child").is_none()
}

fn number(v: f32) -> String {
    v.round().to_string().replace("-0", "0").to_owned()
}

fn thickness(v: [f32; 4]) -> Option<String> {
    let v = v.map(|x| x.round());
    if v == [0.0; 4] {
        return None;
    }
    if v.iter().all(|x| *x == v[0]) {
        return Some(number(v[0]));
    }
    Some(v.map(|x| (x as i32).to_string()).join(","))
}

const LAYOUT: &[&str] = &[
    "Margin", "HorizontalAlignment", "VerticalAlignment", "Grid.Row", "Grid.Column", "Grid.RowSpan",
    "Grid.ColumnSpan", "Canvas.Left", "Canvas.Top", "Canvas.Right", "Canvas.Bottom", "DockPanel.Dock",
];

type Changes = Vec<(String, Option<String>)>;

fn put(changes: &mut Changes, name: &str, value: Option<String>) {
    changes.retain(|c| c.0 != name);
    changes.push((name.to_owned(), value));
}

/// Элемент, который ставят на место.
struct Item<'a> {
    rect: Rect,
    /// Уже стоящий элемент, а не новый из Toolbox.
    old: Option<(&'a Tag, &'a Part)>,
    ty: T,
}

struct Placed {
    changes: Changes,
    /// Перед каким по счёту ребёнком встать.
    index: usize,
    ghost: Rect,
    line: Option<Rect>,
    guides: Vec<Rect>,
    label: String,
}

pub struct Designer<'a> {
    text: &'a str,
    root: Tag,
    preview: &'a Preview,
}

impl<'a> Designer<'a> {
    pub fn new(text: &'a str, preview: &'a Preview) -> Result<Self, String> {
        Ok(Self { text, root: xml::parse(text).map_err(|e| e.to_string())?, preview })
    }

    /// Тег и все внешние, от корня.
    fn path(&self, offset: usize) -> Result<Vec<&Tag>, String> {
        let mut path = Vec::new();
        if path_to(&self.root, offset, &mut path) { Ok(path) } else { Err("элемент не найден".into()) }
    }

    fn outer<'p>(path: &[&'p Tag]) -> Option<&'p Tag> {
        path[..path.len() - 1].iter().rev().find(|t| !t.name.contains('.')).copied()
    }

    /// Соседи внутри контейнера: место тега и прямоугольник.
    fn neighbours(&self, container: &Tag, skip: Option<usize>) -> Vec<Rect> {
        children(container)
            .into_iter()
            .filter(|t| Some(t.pos.offset) != skip)
            .filter_map(|t| self.preview.part(t.pos.offset))
            .filter(|part| part.bounds[2] > 0.0 && part.bounds[3] > 0.0)
            .map(|part| part.bounds)
            .collect()
    }

    /// Прилипание к краям и серединам соседей и к краям места.
    fn snapped(&self, rect: Rect, around: &[Rect], slot: Rect, mouse: &Mouse, edges: Option<[i8; 2]>) -> (Rect, Vec<Rect>) {
        let mut out = rect;
        let mut guides = Vec::new();
        for axis in 0..2 {
            let (pos, size) = (rect[axis], rect[axis + 2]);
            // Что двигается: весь элемент или один его край.
            let own: Vec<f32> = match edges.map(|e| e[axis]) {
                None => vec![0.0, size / 2.0, size],
                Some(-1) => vec![0.0],
                Some(1) => vec![size],
                Some(_) => continue,
            };
            let mut best: Option<(f32, f32, Rect)> = None;
            for (n, other) in around.iter().chain([&slot]).enumerate() {
                let (a, len) = (other[axis], other[axis + 2]);
                let lines = if n == around.len() { vec![a, a + 12.0, a + len / 2.0, a + len - 12.0, a + len] } else { vec![a, a + len / 2.0, a + len] };
                for (i, line) in lines.iter().enumerate() {
                    for (k, o) in own.iter().enumerate() {
                        // Середина прилипает к середине, край — к краю.
                        let middle = own.len() == 3 && k == 1;
                        if middle != (i == lines.len() / 2) {
                            continue;
                        }
                        let d = line - (pos + o);
                        if d.abs() <= mouse.snap && best.is_none_or(|b| d.abs() < b.0.abs() - 0.01) {
                            best = Some((d, *line, *other));
                        }
                    }
                }
            }
            let shift = match best {
                Some((d, line, other)) => {
                    let cross = 1 - axis;
                    let from = rect[cross].min(other[cross]);
                    let to = (rect[cross] + rect[cross + 2]).max(other[cross] + other[cross + 2]);
                    guides.push(if axis == 0 { [line, from, 0.0, to - from] } else { [from, line, to - from, 0.0] });
                    d
                }
                None => match edges.map(|e| e[axis]) {
                    Some(1) => (pos + size).round() - (pos + size),
                    _ => pos.round() - pos,
                },
            };
            match edges.map(|e| e[axis]) {
                None => out[axis] += shift,
                Some(-1) => {
                    out[axis] += shift;
                    out[axis + 2] -= shift;
                }
                _ => out[axis + 2] += shift,
            }
        }
        (out, guides)
    }

    /// Свойства размещения в ячейке для нового прямоугольника. `resized` — менялся и размер.
    fn in_slot(item: &Item, slot: Rect, rect: Rect, resized: [bool; 2], changes: &mut Changes) {
        let part = item.old.map(|o| o.1);
        let mut margin = part.map_or([0.0; 4], |q| q.margin);
        for axis in 0..2 {
            let (name, size_name, near) =
                [("HorizontalAlignment", "Width", "Left"), ("VerticalAlignment", "Height", "Top")][axis];
            let (align, sized) = part.map_or((0, true), |q| (q.align[axis], q.sized[axis]));
            let before = rect[axis] - slot[axis];
            let after = slot[axis] + slot[axis + 2] - rect[axis] - rect[axis + 2];
            let kept = item.old.is_some_and(|(_, q)| q.bounds[axis] == rect[axis] && q.bounds[axis + 2] == rect[axis + 2]);
            if kept && part.is_some_and(|q| q.slot[axis] == slot[axis] && q.slot[axis + 2] == slot[axis + 2]) {
                continue;
            }
            if part.is_some() && align == 3 && !sized {
                (margin[axis], margin[axis + 2]) = (before, after);
                continue;
            }
            if resized[axis] {
                put(changes, size_name, Some(number(rect[axis + 2])));
            }
            match align {
                2 if part.is_some() => margin[axis + 2] = after,
                // Размер по центру меняется в обе стороны, место при этом то же.
                1 if part.is_some() && resized[axis] => {}
                _ => {
                    (margin[axis], margin[axis + 2]) = (before, 0.0);
                    put(changes, name, Some(near.into()));
                }
            }
        }
        put(changes, "Margin", thickness(margin));
    }

    /// Где и с какими свойствами элемент встанет в контейнер.
    fn place(&self, container: &Tag, item: &Item, mouse: &Mouse, same: bool) -> Result<Placed, String> {
        let part = self.preview.part(container.pos.offset).ok_or("контейнер не показан")?;
        let own = item.old.map(|(t, _)| t.pos.offset);
        let inner = children(container);
        let others: Vec<(usize, Rect)> = inner
            .iter()
            .enumerate()
            .filter(|(_, t)| Some(t.pos.offset) != own)
            .filter_map(|(i, t)| Some((i, self.preview.part(t.pos.offset)?.bounds)))
            .collect();
        let mut out = Placed {
            changes: Vec::new(),
            index: inner.len(),
            ghost: item.rect,
            line: None,
            guides: Vec::new(),
            label: container.name.clone(),
        };
        if !same && item.old.is_some() {
            // Размещение в прежнем контейнере здесь ничего не значит.
            let flow = |l: &Layout| matches!(l, Layout::Stack { .. } | Layout::Wrap { .. });
            let was = item.old.and_then(|(t, _)| self.path(t.pos.offset).ok()).and_then(|q| Self::outer(&q));
            let was = was.and_then(|t| self.preview.part(t.pos.offset));
            if !(flow(&part.layout) && was.is_some_and(|w| flow(&w.layout))) {
                out.changes = LAYOUT.iter().map(|n| ((*n).to_owned(), None)).collect();
            }
        }
        // У растянутого элемента своего размера нет: вне прежнего места он бы сжался.
        let keep_size = |changes: &mut Changes| {
            if let Some((_, q)) = item.old.filter(|_| !same) {
                for (axis, name) in ["Width", "Height"].into_iter().enumerate() {
                    if !q.sized[axis] && q.align[axis] == 3 {
                        put(changes, name, Some(number(q.bounds[axis + 2])));
                    }
                }
            }
        };
        match &part.layout {
            Layout::Grid { rows, columns } => {
                let at = |lines: &[[f32; 2]], v: f32| lines.iter().rposition(|l| l[0] <= v).unwrap_or(0);
                let (row, column) = (at(rows, mouse.y), at(columns, mouse.x));
                let spans = |name: &str| {
                    item.old
                        .filter(|_| same)
                        .and_then(|(t, _)| attribute(t, name)?.value.trim().parse::<usize>().ok())
                        .unwrap_or(1)
                        .max(1)
                };
                let cell = |lines: &[[f32; 2]], i: usize, span: usize| {
                    let last = (i + span - 1).min(lines.len() - 1);
                    [lines[i][0], lines[last][0] + lines[last][1] - lines[i][0]]
                };
                let x = cell(columns, column, spans("Grid.ColumnSpan"));
                let y = cell(rows, row, spans("Grid.RowSpan"));
                let slot = [x[0], y[0], x[1], y[1]];
                let around: Vec<Rect> = others.iter().map(|o| o.1).collect();
                let (mut rect, guides) = self.snapped(item.rect, &around, slot, mouse, None);
                for axis in 0..2 {
                    rect[axis] = rect[axis].min(slot[axis] + slot[axis + 2] - 4.0).max(slot[axis]);
                }
                let fits = Item { rect, ty: item.ty, old: item.old.filter(|_| same) };
                Self::in_slot(&fits, slot, rect, [false; 2], &mut out.changes);
                keep_size(&mut out.changes);
                for (name, i) in [("Grid.Row", row), ("Grid.Column", column)] {
                    put(&mut out.changes, name, (i > 0).then(|| i.to_string()));
                }
                (out.ghost, out.guides) = (rect, guides);
                if rows.len() > 1 || columns.len() > 1 {
                    out.label = format!("Grid: строка {row}, столбец {column}");
                }
            }
            Layout::Canvas => {
                let c = part.content;
                let around: Vec<Rect> = others.iter().map(|o| o.1).collect();
                let (rect, guides) = self.snapped(item.rect, &around, c, mouse, None);
                let has = |n: &str| same && item.old.is_some_and(|(t, _)| attribute(t, n).is_some());
                for (axis, near, far) in [(0, "Canvas.Left", "Canvas.Right"), (1, "Canvas.Top", "Canvas.Bottom")] {
                    if has(far) && !has(near) {
                        let v = c[axis] + c[axis + 2] - rect[axis] - rect[axis + 2];
                        put(&mut out.changes, far, Some(number(v)));
                    } else {
                        put(&mut out.changes, near, Some(number(rect[axis] - c[axis])));
                    }
                }
                keep_size(&mut out.changes);
                (out.ghost, out.guides) = (rect, guides);
                out.label = format!("Canvas: {}, {}", number(rect[0] - c[0]), number(rect[1] - c[1]));
            }
            Layout::Stack { vertical } => {
                let main = usize::from(*vertical);
                let at = if *vertical { mouse.y } else { mouse.x };
                let next = others.iter().position(|(_, r)| at < r[main] + r[main + 2] / 2.0);
                out.index = next.map_or(inner.len(), |i| others[i].0);
                let edge = match (next, others.last()) {
                    (Some(i), _) => others[i].1[main],
                    (None, Some((_, r))) => r[main] + r[main + 2],
                    (None, None) => part.content[main],
                };
                let c = part.content;
                // Вкладки и пункты меню занимают не весь контрол, а свою полосу.
                let cross = others.first().filter(|_| is_item(item.ty)).map_or(c, |o| o.1);
                out.line = Some(if *vertical { [cross[0], edge, cross[2], 0.0] } else { [edge, cross[1], 0.0, cross[3]] });
            }
            Layout::Wrap { vertical } => {
                let (main, cross) = if *vertical { (1, 0) } else { (0, 1) };
                let point = [mouse.x, mouse.y];
                let next = others.iter().position(|(_, r)| {
                    point[cross] < r[cross] || (point[cross] < r[cross] + r[cross + 2] && point[main] < r[main] + r[main + 2] / 2.0)
                });
                out.index = next.map_or(inner.len(), |i| others[i].0);
                let near = next.map(|i| (others[i].1, 0.0)).or_else(|| others.last().map(|o| (o.1, 1.0)));
                let (r, after) = near.unwrap_or((part.content, 0.0));
                let edge = r[main] + r[main + 2] * after;
                out.line = Some(if *vertical { [r[0], edge, r[2], 0.0] } else { [edge, r[1], 0.0, r[3]] });
            }
            Layout::Dock => {
                let c = part.content;
                let (fx, fy) = ((mouse.x - c[0]) / c[2].max(1.0), (mouse.y - c[1]) / c[3].max(1.0));
                let sides = [(fx, "Left"), (fy, "Top"), (1.0 - fx, "Right"), (1.0 - fy, "Bottom")];
                let (distance, side) = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).expect("четыре стороны");
                if distance < 0.25 || !others.is_empty() {
                    put(&mut out.changes, "DockPanel.Dock", Some(side.into()));
                    // Последний занимает остаток, поэтому новый встаёт перед ним.
                    out.index = others.last().map_or(inner.len(), |o| o.0);
                    let (w, h) = (item.rect[2].min(c[2]), item.rect[3].min(c[3]));
                    out.ghost = match side {
                        "Left" => [c[0], c[1], w, c[3]],
                        "Right" => [c[0] + c[2] - w, c[1], w, c[3]],
                        "Top" => [c[0], c[1], c[2], h],
                        _ => [c[0], c[1] + c[3] - h, c[2], h],
                    };
                    out.label = format!("DockPanel: {side}");
                } else {
                    out.ghost = c;
                }
            }
            Layout::Single => out.ghost = part.content,
        }
        Ok(out)
    }

    /// Самый вложенный контейнер под мышью, куда можно положить `child`.
    fn container_at(&self, mouse: &Mouse, child: T, skip: Option<&Tag>) -> Option<&Tag> {
        self.preview.stack_at(mouse.x, mouse.y).into_iter().find_map(|start| {
            if skip.is_some_and(|s| s.pos.offset <= start && start < s.end) {
                return None;
            }
            let path = self.path(start).ok()?;
            let tag = *path.last()?;
            // Элемент уже лежит в этом контейнере: место в нём за ним.
            let own = skip.is_some_and(|s| children(tag).iter().any(|c| c.pos.offset == s.pos.offset));
            (own || holds(tag, path.len() == 1, child)).then_some(tag)
        })
    }

    /// Новый элемент из Toolbox под мышью.
    pub fn insert(&self, name: &str, mouse: &Mouse) -> Result<Plan, String> {
        let ty = found(name)?;
        let container = self.container_at(mouse, ty, None).ok_or_else(|| no_place(ty))?;
        let (block, size) = snippet(name);
        let item = Item { rect: [mouse.x, mouse.y, size.0, size.1], old: None, ty };
        let mut placed = self.place(container, &item, mouse, false)?;
        // Единственное содержимое занимает всё место само.
        let whole = matches!(self.preview.part(container.pos.offset).map(|q| q.layout), Some(Layout::Single));
        if whole && (ty.is(T::Panel) || matches!(ty, T::Border | T::ScrollViewer | T::TabControl | T::DataGrid | T::TreeView | T::ListBox)) {
            placed.changes.extend(["Width", "Height"].map(|n| (n.to_owned(), None)));
        } else if whole {
            placed.ghost = item.rect;
        }
        self.insert_block(container, &block, "", placed)
    }

    /// Новый элемент в конец выбранного.
    pub fn append(&self, name: &str, into: usize) -> Result<Plan, String> {
        let ty = found(name)?;
        let path = self.path(into)?;
        // Если в сам элемент нельзя — рядом с ним, в том же контейнере.
        let found = (0..path.len()).rev().find(|&i| !path[i].name.contains('.') && holds(path[i], i == 0, ty));
        let container = found.map(|i| path[i]).ok_or_else(|| no_place(ty))?;
        let placed = Placed {
            changes: Vec::new(),
            index: usize::MAX,
            ghost: [0.0; 4],
            line: None,
            guides: Vec::new(),
            label: String::new(),
        };
        self.insert_block(container, &snippet(name).0, "", placed)
    }

    fn insert_block(&self, container: &Tag, block: &str, block_indent: &str, placed: Placed) -> Result<Plan, String> {
        let tag = xml::parse(block).map_err(|e| e.to_string())?;
        let block = apply(block, &set_attributes(block, &tag, &placed.changes));
        let (block, import) = self.imported(block);
        let (edit, inside) = insertion(self.text, container, placed.index, &block, block_indent);
        let mut edits = import;
        let select = moved(&edits, &edit, inside);
        edits.push(edit);
        Ok(Plan {
            select,
            edits,
            ghost: placed.ghost,
            container: self.preview.part(container.pos.offset).map(|q| q.bounds).unwrap_or_default(),
            line: placed.line,
            guides: placed.guides,
            label: placed.label,
        })
    }

    /// Элемент перетащили: его левый верхний угол теперь в `(x, y)`.
    pub fn relocate(&self, offset: usize, x: f32, y: f32, mouse: &Mouse) -> Result<Plan, String> {
        let path = self.path(offset)?;
        let tag = path[path.len() - 1];
        let from = Self::outer(&path).ok_or("окно двигать нельзя")?;
        let part = self.preview.part(offset).ok_or("элемент не показан")?;
        let container = self.container_at(mouse, part.ty, Some(tag)).ok_or_else(|| no_place(part.ty))?;
        let same = container.pos.offset == from.pos.offset;
        let item = Item { rect: [x, y, part.bounds[2], part.bounds[3]], old: Some((tag, &part)), ty: part.ty };
        let placed = self.place(container, &item, mouse, same)?;
        let bounds = self.preview.part(container.pos.offset).map(|q| q.bounds).unwrap_or_default();
        let at = children(from).iter().position(|t| t.pos.offset == offset);
        let mut plan = Plan {
            edits: Vec::new(),
            select: offset,
            ghost: placed.ghost,
            container: bounds,
            line: placed.line,
            guides: placed.guides,
            label: placed.label,
        };
        let reordered = same
            && placed.line.is_some()
            && at.is_some_and(|i| placed.index != i && placed.index != i + 1);
        if same && !reordered {
            plan.edits = set_attributes(self.text, tag, &placed.changes);
            return Ok(plan);
        }
        // Кусок текста переезжает целиком, со всем вложенным.
        let start = offset - 1;
        let block = &self.text[start..tag.end];
        let inner: Vec<Edit> = set_attributes(self.text, tag, &placed.changes)
            .into_iter()
            .map(|e| Edit { start: e.start - start, end: e.end - start, text: e.text })
            .collect();
        let block = apply(block, &inner);
        let old_indent = indent(self.text, start).unwrap_or("").to_owned();
        let (insert, inside) = insertion(self.text, container, placed.index, &block, &old_indent);
        let remove = removal(self.text, tag);
        if remove.start < insert.start && insert.start < remove.end {
            return Ok(plan); // на своём же месте
        }
        plan.edits = vec![remove, insert.clone()];
        plan.select = moved(&plan.edits, &insert, inside);
        Ok(plan)
    }

    /// Элемент растянули за край: `edges` — какой край двигается по каждой оси.
    pub fn resize(&self, offset: usize, rect: Rect, edges: [i8; 2], mouse: &Mouse) -> Result<Plan, String> {
        let path = self.path(offset)?;
        let tag = path[path.len() - 1];
        let part = self.preview.part(offset).ok_or("элемент не показан")?;
        let resized = edges.map(|e| e != 0);
        let mut changes = Vec::new();
        let Some(outer) = Self::outer(&path) else {
            for (axis, name) in ["Width", "Height"].into_iter().enumerate() {
                if resized[axis] {
                    put(&mut changes, name, Some(number(rect[axis + 2].max(16.0))));
                }
            }
            let edits = set_attributes(self.text, tag, &changes);
            return Ok(Plan { edits, select: offset, ghost: rect, container: rect, ..Default::default() });
        };
        let container = self.preview.part(outer.pos.offset).ok_or("контейнер не показан")?;
        let around = self.neighbours(outer, Some(offset));
        let (mut rect, guides) = self.snapped(rect, &around, part.slot, mouse, Some(edges));
        for axis in 0..2 {
            if rect[axis + 2] < 4.0 {
                if edges[axis] < 0 {
                    rect[axis] += rect[axis + 2] - 4.0;
                }
                rect[axis + 2] = 4.0;
            }
        }
        let item = Item { rect, old: Some((tag, &part)), ty: part.ty };
        match container.layout {
            Layout::Canvas => {
                let c = container.content;
                for (axis, size, near, far) in [(0, "Width", "Canvas.Left", "Canvas.Right"), (1, "Height", "Canvas.Top", "Canvas.Bottom")] {
                    if !resized[axis] {
                        continue;
                    }
                    put(&mut changes, size, Some(number(rect[axis + 2])));
                    let by_far = attribute(tag, far).is_some() && attribute(tag, near).is_none();
                    if by_far && edges[axis] > 0 {
                        put(&mut changes, far, Some(number(c[axis] + c[axis + 2] - rect[axis] - rect[axis + 2])));
                    } else if !by_far && edges[axis] < 0 {
                        put(&mut changes, near, Some(number(rect[axis] - c[axis])));
                    }
                }
            }
            Layout::Grid { .. } | Layout::Single => Self::in_slot(&item, part.slot, rect, resized, &mut changes),
            Layout::Stack { .. } | Layout::Wrap { .. } | Layout::Dock => {
                for (axis, size, align, near) in
                    [(0, "Width", "HorizontalAlignment", "Left"), (1, "Height", "VerticalAlignment", "Top")]
                {
                    if !resized[axis] {
                        continue;
                    }
                    put(&mut changes, size, Some(number(rect[axis + 2])));
                    let across = matches!(container.layout, Layout::Stack { vertical } if vertical == (axis == 0));
                    // Растянутый с заданной шириной встал бы по центру.
                    if across && part.align[axis] == 3 {
                        put(&mut changes, align, Some(near.into()));
                    }
                }
            }
        }
        Ok(Plan {
            edits: set_attributes(self.text, tag, &changes),
            select: offset,
            ghost: rect,
            container: container.bounds,
            line: None,
            guides,
            label: format!("{} × {}", number(rect[2]), number(rect[3])),
        })
    }

    /// Свой контрол вместе с `xmlns`, если его ещё нет. В Toolbox он назван `crate::card:Card`.
    fn imported(&self, block: String) -> (String, Vec<Edit>) {
        let Some((module, name)) = block.strip_prefix('<').and_then(|b| b.rsplit_once(':')) else {
            return (block, Vec::new());
        };
        let value = format!("using:{module}");
        let known = |a: &&Attribute| a.name.starts_with("xmlns:");
        if let Some(a) = self.root.attributes.iter().filter(known).find(|a| a.value.trim() == value) {
            return (format!("<{}:{name}", &a.name[6..]), Vec::new());
        }
        let taken = |alias: &str| self.root.attributes.iter().any(|a| a.name == format!("xmlns:{alias}"));
        let last = module.rsplit("::").next().unwrap_or("local");
        let alias = if taken("local") { last } else { "local" };
        let import = set_attributes(self.text, &self.root, &[(format!("xmlns:{alias}"), Some(value))]);
        (format!("<{alias}:{name}"), import)
    }

    // ---- несколько элементов ----

    /// Без вложенных в другие выбранные: они меняются вместе с внешним.
    fn outermost(&self, offsets: &[usize]) -> Result<Vec<usize>, String> {
        let mut out = Vec::new();
        for &offset in offsets {
            let path = self.path(offset)?;
            let inside = path[..path.len() - 1].iter().any(|t| offsets.contains(&t.pos.offset));
            if !inside && path.len() > 1 && !out.contains(&offset) {
                out.push(offset);
            }
        }
        if out.is_empty() { Err("окно так менять нельзя".into()) } else { Ok(out) }
    }

    /// Ставит элемент ровно в прямоугольник, не меняя его контейнера и ячейки.
    fn put_exactly(&self, offset: usize, rect: Rect, resized: [bool; 2]) -> Result<Vec<Edit>, String> {
        let path = self.path(offset)?;
        let tag = path[path.len() - 1];
        let part = self.preview.part(offset).ok_or("элемент не показан")?;
        let outer = Self::outer(&path).and_then(|t| self.preview.part(t.pos.offset)).ok_or("контейнер не показан")?;
        let mut changes = Changes::new();
        let item = Item { rect, old: Some((tag, &part)), ty: part.ty };
        match outer.layout {
            Layout::Grid { .. } => Self::in_slot(&item, part.slot, rect, resized, &mut changes),
            Layout::Canvas => {
                let c = outer.content;
                for (axis, size, near, far) in [(0, "Width", "Canvas.Left", "Canvas.Right"), (1, "Height", "Canvas.Top", "Canvas.Bottom")] {
                    if resized[axis] {
                        put(&mut changes, size, Some(number(rect[axis + 2])));
                    }
                    if attribute(tag, far).is_some() && attribute(tag, near).is_none() {
                        put(&mut changes, far, Some(number(c[axis] + c[axis + 2] - rect[axis] - rect[axis + 2])));
                    } else {
                        put(&mut changes, near, Some(number(rect[axis] - c[axis])));
                    }
                }
            }
            _ => {
                for (axis, size) in ["Width", "Height"].into_iter().enumerate() {
                    if resized[axis] {
                        put(&mut changes, size, Some(number(rect[axis + 2])));
                    }
                }
                if resized == [false; 2] {
                    return Err("места здесь раздаёт панель: двигать можно в Grid и Canvas".into());
                }
            }
        }
        Ok(set_attributes(self.text, tag, &changes))
    }

    /// Сдвигает несколько элементов разом.
    pub fn shift_all(&self, offsets: &[usize], dx: f32, dy: f32) -> Result<Plan, String> {
        let mut plan = Plan { select: *offsets.last().ok_or("ничего не выбрано")?, ..Default::default() };
        let mut frame: Option<Rect> = None;
        for offset in self.outermost(offsets)? {
            let b = self.preview.part(offset).ok_or("элемент не показан")?.bounds;
            let to = [(b[0] + dx).round(), (b[1] + dy).round(), b[2], b[3]];
            plan.edits.extend(self.put_exactly(offset, to, [false; 2])?);
            frame = Some(frame.map_or(to, |f| {
                let (x, y) = (f[0].min(to[0]), f[1].min(to[1]));
                [x, y, (f[0] + f[2]).max(to[0] + to[2]) - x, (f[1] + f[3]).max(to[1] + to[3]) - y]
            }));
        }
        plan.ghost = frame.unwrap_or_default();
        plan.container = plan.ghost;
        plan.label = format!("{} эл.: {}, {}", offsets.len(), number(dx), number(dy));
        plan.select = self.after(&plan.edits, plan.select);
        Ok(plan)
    }

    /// Место тега после правок.
    fn after(&self, edits: &[Edit], offset: usize) -> usize {
        let shift: isize = edits
            .iter()
            .filter(|e| e.end <= offset)
            .map(|e| e.text.len() as isize - (e.end - e.start) as isize)
            .sum();
        (offset as isize + shift) as usize
    }

    /// Выравнивает элементы по последнему выбранному.
    pub fn align(&self, offsets: &[usize], how: &str) -> Result<Plan, String> {
        let &main = offsets.last().ok_or("ничего не выбрано")?;
        let m = self.preview.part(main).ok_or("элемент не показан")?.bounds;
        let mut edits = Vec::new();
        for offset in self.outermost(offsets)?.into_iter().filter(|&o| o != main) {
            let b = self.preview.part(offset).ok_or("элемент не показан")?.bounds;
            let (mut to, mut resized) = (b, [false; 2]);
            match how {
                "left" => to[0] = m[0],
                "right" => to[0] = m[0] + m[2] - b[2],
                "center" => to[0] = m[0] + (m[2] - b[2]) / 2.0,
                "top" => to[1] = m[1],
                "bottom" => to[1] = m[1] + m[3] - b[3],
                "middle" => to[1] = m[1] + (m[3] - b[3]) / 2.0,
                "width" => (to[2], resized[0]) = (m[2], true),
                "height" => (to[3], resized[1]) = (m[3], true),
                _ => return Err(format!("неизвестное выравнивание `{how}`")),
            }
            edits.extend(self.put_exactly(offset, to, resized)?);
        }
        Ok(Plan { select: self.after(&edits, main), edits, ..Default::default() })
    }

    pub fn delete_all(&self, offsets: &[usize]) -> Result<Plan, String> {
        let all = self.outermost(offsets)?;
        let path = self.path(all[0])?;
        let outer = Self::outer(&path).ok_or("корень удалить нельзя")?;
        let edits: Vec<Edit> = all
            .iter()
            .map(|&o| Ok(removal(self.text, self.path(o)?.last().expect("путь не пуст"))))
            .collect::<Result<_, String>>()?;
        Ok(Plan { select: self.after(&edits, outer.pos.offset), edits, ..Default::default() })
    }

    /// Одно и то же свойство всем выбранным, у кого оно есть.
    pub fn set_all(&self, offsets: &[usize], name: &str, value: Option<&str>) -> Result<Plan, String> {
        if name == "x:Name" && offsets.len() > 1 {
            return Err("имя у каждого элемента своё".into());
        }
        let mut edits = Vec::new();
        for &offset in offsets {
            let ty = kind_of(self.path(offset)?.last().expect("путь не пуст"));
            let known = name.contains([':', '.']) || find_prop(ty, name).is_some() || Event::find(ty, name).is_some();
            if known || offsets.len() == 1 {
                edits.extend(self.set(offset, name, value)?.edits);
            }
        }
        let main = *offsets.last().ok_or("ничего не выбрано")?;
        Ok(Plan { select: self.after(&edits, main), edits, ..Default::default() })
    }

    // ---- строки и столбцы Grid ----

    /// Описание одной оси таблицы: тег, размеры из разметки и на экране.
    fn grid_axis(&self, offset: usize, columns: bool) -> Result<(&Tag, Vec<GridLength>, Lines), String> {
        let path = self.path(offset)?;
        let tag = *path.last().expect("путь не пуст");
        let part = self.preview.part(offset).ok_or("таблица не показана")?;
        let Layout::Grid { rows, columns: cols } = part.layout else { return Err("это не Grid".into()) };
        let (name, lines) = if columns { ("ColumnDefinitions", cols) } else { ("RowDefinitions", rows) };
        let nested = format!("Grid.{name}");
        if tag.content.iter().any(|c| matches!(c, Content::Element(t) if t.name == nested)) {
            return Err(format!("{name} заданы вложенным тегом: правьте их в тексте"));
        }
        let lengths = match attribute(tag, name).map(|a| parse_literal(Kind::GridLengths, &a.value)) {
            Some(Ok(Literal::GridLengths(l))) => l.to_vec(),
            Some(_) => return Err(format!("{name} не разобраны")),
            None => vec![GridLength::Star(1.0)],
        };
        if lengths.len() != lines.len() { Err("картинка не соответствует тексту".into()) } else { Ok((tag, lengths, lines)) }
    }

    /// Двигает границу после строки или столбца `index`.
    pub fn move_line(&self, offset: usize, columns: bool, index: usize, by: f32) -> Result<Plan, String> {
        let (tag, lengths, lines) = self.grid_axis(offset, columns)?;
        if index + 1 >= lengths.len() {
            return Err("нет такой границы".into());
        }
        let sizes: Vec<f32> = lines.iter().map(|l| l[1]).collect();
        let new = moved_line(&lengths, &sizes, index, by);
        let first = (sizes[index] + by).clamp(8.0, (sizes[index] + sizes[index + 1] - 8.0).max(8.0));
        let b = self.preview.part(offset).map(|q| q.content).unwrap_or_default();
        let at = lines[index][0] + first;
        let name = if columns { "ColumnDefinitions" } else { "RowDefinitions" };
        Ok(Plan {
            edits: set_attributes(self.text, tag, &[(name.into(), Some(write_lengths(&new)))]),
            select: offset,
            ghost: b,
            container: b,
            line: Some(if columns { [at, b[1], 0.0, b[3]] } else { [b[0], at, b[2], 0.0] }),
            guides: Vec::new(),
            label: write_lengths(&new[index..index + 2]).replace(',', " | "),
        })
    }

    /// Добавляет границу в точке окна (`add`) или убирает границу после `index`.
    pub fn change_lines(&self, offset: usize, columns: bool, index: usize, add: Option<f32>) -> Result<Plan, String> {
        let (tag, lengths, lines) = self.grid_axis(offset, columns)?;
        let sizes: Vec<f32> = lines.iter().map(|l| l[1]).collect();
        let (new, at) = match add {
            Some(point) => {
                let i = lines.iter().rposition(|l| l[0] <= point).unwrap_or(0);
                (split_line(&lengths, &sizes, i, point - lines[i][0]), i)
            }
            None if index + 1 < lengths.len() => {
                let mut new = lengths.clone();
                let gone = new.remove(index + 1);
                if let (GridLength::Star(a), GridLength::Star(b)) = (new[index], gone) {
                    new[index] = GridLength::Star(((a + b) * 100.0).round() / 100.0);
                }
                (new, index)
            }
            None => return Err("нет такой границы".into()),
        };
        let (name, place, span) = if columns {
            ("ColumnDefinitions", "Grid.Column", "Grid.ColumnSpan")
        } else {
            ("RowDefinitions", "Grid.Row", "Grid.RowSpan")
        };
        let value = (new.len() > 1 || new[0] != GridLength::Star(1.0)).then(|| write_lengths(&new));
        let mut edits = set_attributes(self.text, tag, &[(name.into(), value)]);
        // Элементы за границей остаются в своих ячейках, растянутые через неё — растянутыми.
        for child in children(tag) {
            let get = |n: &str, d: usize| attribute(child, n).and_then(|a| a.value.trim().parse().ok()).unwrap_or(d);
            let (cell, wide) = (get(place, 0), get(span, 1).max(1));
            let across = cell <= at && at + usize::from(add.is_none()) < cell + wide;
            let (new_cell, new_wide) = match add {
                Some(_) if cell > at => (cell + 1, wide),
                Some(_) if across && wide > 1 => (cell, wide + 1),
                None if cell > at => (cell - 1, wide),
                None if across => (cell, wide - 1),
                _ => continue,
            };
            let text = |v: usize, plain: usize| (v != plain).then(|| v.to_string());
            edits.extend(set_attributes(self.text, child, &[(place.into(), text(new_cell, 0)), (span.into(), text(new_wide, 1))]));
        }
        Ok(Plan { edits, select: offset, ..Default::default() })
    }

    pub fn delete(&self, offset: usize) -> Result<Plan, String> {
        let path = self.path(offset)?;
        let outer = Self::outer(&path).ok_or("корень удалить нельзя")?;
        let edit = removal(self.text, path[path.len() - 1]);
        Ok(Plan { edits: vec![edit], select: outer.pos.offset, ..Default::default() })
    }

    /// Копия рядом, сразу после самого элемента. Имена у копии убираются: они не повторяются.
    pub fn duplicate(&self, offset: usize) -> Result<Plan, String> {
        fn names(text: &str, tag: &Tag, out: &mut Vec<Edit>) {
            out.extend(set_attributes(text, tag, &[("x:Name".into(), None)]));
            for c in &tag.content {
                if let Content::Element(t) = c {
                    names(text, t, out);
                }
            }
        }
        let path = self.path(offset)?;
        let tag = path[path.len() - 1];
        let outer = Self::outer(&path).ok_or("окно не копируется")?;
        if !holds(outer, path.len() == 2, kind_of(tag)) {
            return Err(format!("в {} второй элемент не помещается", outer.name));
        }
        let start = offset - 1;
        let mut edits = Vec::new();
        names(self.text, tag, &mut edits);
        // Копия в точности поверх оригинала незаметна, поэтому она немного сдвинута.
        let part = self.preview.part(offset);
        let layout = self.preview.part(outer.pos.offset).map(|q| q.layout);
        let step = 16.0;
        let changes: Changes = match (layout, &part) {
            (Some(Layout::Canvas), _) => ["Canvas.Left", "Canvas.Top"]
                .into_iter()
                .map(|n| {
                    let now = attribute(tag, n).and_then(|a| a.value.trim().parse::<f32>().ok()).unwrap_or(0.0);
                    (n.to_owned(), Some(number(now + step)))
                })
                .collect(),
            (Some(Layout::Grid { .. }), Some(q)) => {
                let mut m = q.margin;
                for axis in 0..2 {
                    if q.align[axis] == 2 { m[axis + 2] -= step } else { m[axis] += step }
                }
                vec![("Margin".into(), thickness(m))]
            }
            _ => Vec::new(),
        };
        edits.extend(set_attributes(self.text, tag, &changes));
        let inner: Vec<Edit> = edits
            .into_iter()
            .map(|e| Edit { start: e.start - start, end: e.end - start, text: e.text })
            .collect();
        let copy = apply(&self.text[start..tag.end], &inner);
        let lead = match indent(self.text, start) {
            Some(space) => format!("{}{space}", end_of_line(self.text)),
            None => String::new(),
        };
        let edit = Edit { start: tag.end, end: tag.end, text: format!("{lead}{copy}") };
        Ok(Plan { select: tag.end + lead.len() + 1, edits: vec![edit], ..Default::default() })
    }

    /// Меняет атрибут; `None` убирает его.
    pub fn set(&self, offset: usize, name: &str, value: Option<&str>) -> Result<Plan, String> {
        let path = self.path(offset)?;
        let tag = path[path.len() - 1];
        let ty = kind_of(tag);
        let value = value.filter(|v| !v.is_empty() || attribute(tag, name).is_some_and(|a| !a.value.is_empty()));
        let word = |v: &str| {
            v.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && v.chars().all(|c| c.is_alphanumeric() || c == '_')
        };
        if let Some(v) = value {
            if name == "x:Name" {
                if !word(v) {
                    return Err(format!("`{v}` не годится для имени"));
                }
                if self.has_name(&self.root, v, offset) {
                    return Err(format!("имя `{v}` уже занято"));
                }
            } else if Event::find(ty, name).is_some() {
                if !word(v) {
                    return Err("нужно имя метода, например save_click".into());
                }
            } else if let Some(prop) = find_prop(ty, name) {
                match parse_extension(v) {
                    Some(result) => drop(result?),
                    None => drop(parse_literal(PROPS[prop as usize].kind, v)?),
                }
            }
        }
        let nested = format!(".{name}");
        if tag.content.iter().any(|c| matches!(c, Content::Element(t) if t.name.ends_with(&nested))) {
            return Err(format!("`{name}` задано вложенным тегом: правьте его в тексте"));
        }
        // Текст между тегами — это тоже значение.
        let content = ty.def().content.map(|c| PROPS[c as usize].name);
        let only_text = tag.content.iter().all(|c| matches!(c, Content::Text(..))) && !tag.content.is_empty();
        if content == Some(name) && only_text && attribute(tag, name).is_none() {
            let close = self.text[..tag.end].rfind("</").unwrap_or(tag.end);
            let open = tag.attributes.last().map_or(offset + tag.name.len(), |a| attribute_end(self.text, a));
            let open = open + self.text[open..].find('>').map_or(0, |i| i + 1);
            let edit = Edit { start: open, end: close, text: escape(value.unwrap_or("")) };
            return Ok(Plan { edits: vec![edit], select: offset, ..Default::default() });
        }
        let edits = set_attributes(self.text, tag, &[(name.to_owned(), value.map(str::to_owned))]);
        Ok(Plan { edits, select: offset, ..Default::default() })
    }

    fn has_name(&self, tag: &Tag, name: &str, except: usize) -> bool {
        (tag.pos.offset != except && attribute(tag, "x:Name").is_some_and(|a| snake(&a.value) == snake(name)))
            || tag.content.iter().any(|c| matches!(c, Content::Element(t) if self.has_name(t, name, except)))
    }

    /// Всё о выбранном элементе для окна свойств.
    pub fn inspect(&self, offset: usize) -> Result<Inspected, String> {
        let path = self.path(offset)?;
        let tag = path[path.len() - 1];
        let ty = kind_of(tag);
        let outer = Self::outer(&path).map(kind_of);
        let mut rows = vec![Row {
            name: "x:Name".into(),
            group: "Основное",
            value: attribute(tag, "x:Name").map(|a| a.value.clone()),
            shown: String::new(),
            editor: "text",
            options: Vec::new(),
            doc: "Имя: в коде это поле структуры окна.",
            nested: false,
        }];
        for (i, d) in PROPS.iter().enumerate() {
            let prop = i as u16;
            let fits = if d.attached {
                outer.is_some_and(|o| o != T::FrameworkElement && d.owners.iter().any(|&w| o.is(w)))
            } else {
                has_prop(ty, prop)
            };
            let hidden = matches!(d.kind, Kind::Children | Kind::Resources | Kind::Transitions | Kind::ControlTemplate | Kind::DataTemplate)
                || d.doc.contains("Для триггеров")
                || d.doc.contains("Для шаблона");
            if !fits || hidden {
                continue;
            }
            let name = if d.attached { format!("{}.{}", d.owners[0].name(), d.name) } else { d.name.to_owned() };
            let nested = tag.content.iter().any(|c| matches!(c, Content::Element(t) if t.name.split_once('.').is_some_and(|(_, n)| n == d.name) ));
            let inner = (ty.def().content == Some(prop)).then(|| match tag.content.as_slice() {
                [Content::Text(t, _)] => Some(t.clone()),
                _ => None,
            });
            let value = attribute(tag, &name).map(|a| a.value.clone()).or(inner.flatten());
            let filled = ty.def().content == Some(prop) && !children(tag).is_empty();
            let options: Vec<&str> = match d.kind {
                Kind::Enum(names) => names.to_vec(),
                Kind::Bool => vec!["True", "False"],
                Kind::FontWeight => vec!["Normal", "SemiBold", "Bold", "Light"],
                _ => Vec::new(),
            };
            rows.push(Row {
                group: group(prop, d.attached),
                value,
                shown: if ty.is(T::DataGridColumn) { d.default.to_owned() } else { self.preview.effective(offset, prop) },
                editor: match d.kind {
                    Kind::Bool => "bool",
                    Kind::Enum(_) => "enum",
                    Kind::Brush => "brush",
                    _ => "text",
                },
                options,
                doc: d.doc,
                nested: nested || filled,
                name,
            });
        }
        let order = ["Основное", "Размещение", "Вид", "Прочее"];
        rows.sort_by_key(|r| order.iter().position(|g| *g == r.group));
        let events = rustxaml_markup::schema::EVENTS
            .iter()
            .filter(|e| e.owners.iter().any(|&o| ty.is(o)))
            .map(|e| {
                let given = attribute(tag, e.name).or_else(|| attribute(tag, e.alias).filter(|_| !e.alias.is_empty()));
                (e.name, given.map(|a| a.value.clone()), e.doc)
            })
            .collect::<Vec<_>>();
        let mut events = events;
        // Главное событие — первым.
        let main = Event::default_for(ty).def().name;
        events.sort_by_key(|e| e.0 != main);
        let title = |t: &Tag| match attribute(t, "x:Name") {
            Some(a) => format!("{} «{}»", t.name, a.value),
            None => t.name.clone(),
        };
        Ok(Inspected {
            title: title(tag),
            lines: match self.preview.part(offset).map(|q| q.layout) {
                Some(Layout::Grid { rows, columns }) => Some((rows, columns)),
                _ => None,
            },
            path: path.iter().filter(|t| !t.name.contains('.')).map(|t| (t.pos.offset, title(t))).collect(),
            rows,
            events,
            is_root: path.len() == 1,
        })
    }
}

/// Тип по имени из Toolbox: `Button` или свой контрол `crate::card:Card`.
fn found(name: &str) -> Result<T, String> {
    if name.contains(':') { Ok(T::UserControl) } else { T::find(name).ok_or_else(|| "неизвестный элемент".into()) }
}

/// Новые размеры двух соседних строк или столбцов, когда граница между ними сдвинута на `by`.
fn moved_line(lengths: &[GridLength], sizes: &[f32], index: usize, by: f32) -> Vec<GridLength> {
    let mut out = lengths.to_vec();
    let (a, b) = (index, index + 1);
    let all = sizes[a] + sizes[b];
    let least = 8.0f32.min(all / 2.0);
    let first = (sizes[a] + by).clamp(least, all - least);
    let two = |v: f32| (v * 100.0).round() / 100.0;
    match (lengths[a], lengths[b]) {
        (GridLength::Star(x), GridLength::Star(y)) => {
            // Сумма долей остаётся прежней: другие столбцы не меняются.
            let share = two((x + y) * first / all.max(1.0)).clamp(0.01, x + y);
            (out[a], out[b]) = (GridLength::Star(share), GridLength::Star(two(x + y - share)));
        }
        (GridLength::Star(_), _) => out[b] = GridLength::Pixels((all - first).round()),
        (_, GridLength::Star(_)) => out[a] = GridLength::Pixels(first.round()),
        _ => {
            out[a] = GridLength::Pixels(first.round());
            out[b] = GridLength::Pixels((all - first).round());
        }
    }
    out
}

/// Делит строку или столбец в точке `at` от его начала.
fn split_line(lengths: &[GridLength], sizes: &[f32], index: usize, at: f32) -> Vec<GridLength> {
    let mut out = lengths.to_vec();
    let size = sizes[index].max(1.0);
    let part = (at / size).clamp(0.05, 0.95);
    let two = |v: f32| (v * 100.0).round() / 100.0;
    let (first, second) = match lengths[index] {
        GridLength::Star(v) => (GridLength::Star(two(v * part)), GridLength::Star(two(v - two(v * part)))),
        // Auto остаётся собой: его размер всё равно задаёт содержимое.
        GridLength::Auto => (GridLength::Pixels((size * part).round()), GridLength::Auto),
        GridLength::Pixels(_) => {
            let first = (size * part).round();
            (GridLength::Pixels(first), GridLength::Pixels(size.round() - first))
        }
    };
    out[index] = first;
    out.insert(index + 1, second);
    out
}

fn write_lengths(lengths: &[GridLength]) -> String {
    let one = |l: &GridLength| match l {
        GridLength::Auto => "Auto".to_owned(),
        GridLength::Star(v) if *v == 1.0 => "*".into(),
        GridLength::Star(v) => format!("{v}*"),
        GridLength::Pixels(v) => v.to_string(),
    };
    lengths.iter().map(one).collect::<Vec<_>>().join(",")
}

fn no_place(ty: T) -> String {
    match ty {
        T::TabItem => "вкладку кладут в TabControl".into(),
        T::NavigationViewItem => "пункт кладут в NavigationView".into(),
        ty if ty.is(T::DataGridColumn) => "столбец кладут в DataGrid".into(),
        T::MenuItem => "пункт кладут в Menu или в другой пункт".into(),
        _ => "здесь элемент не поместится: нужна панель, например Grid или StackPanel".into(),
    }
}

/// Раздел окна свойств.
fn group(prop: u16, attached: bool) -> &'static str {
    let layout = [
        p::Width, p::Height, p::MinWidth, p::MinHeight, p::MaxWidth, p::MaxHeight, p::Margin, p::Padding,
        p::HorizontalAlignment, p::VerticalAlignment, p::HorizontalContentAlignment, p::VerticalContentAlignment,
    ];
    let look = [
        p::Background, p::Foreground, p::BorderBrush, p::BorderThickness, p::CornerRadius, p::BoxShadow, p::Opacity,
        p::FontSize, p::FontFamily, p::FontWeight, p::FontStyle, p::Style, p::Visibility, p::Fill, p::Stroke,
        p::StrokeThickness, p::TextAlignment, p::TextWrapping, p::TextTrimming, p::TextDecorations, p::LineHeight,
        p::RequestedTheme, p::SystemBackdrop,
    ];
    let other = [
        p::IsHitTestVisible, p::Tag, p::DataContext, p::RenderTransform, p::RenderTransformOrigin, p::Cursor,
        p::ClipToBounds, p::ContextMenu, p::IsTabStop, p::TabIndex, p::ItemContainerStyle,
    ];
    if attached || layout.contains(&prop) {
        "Размещение"
    } else if look.contains(&prop) {
        "Вид"
    } else if other.contains(&prop) {
        "Прочее"
    } else {
        "Основное"
    }
}

pub struct Row {
    pub name: String,
    pub group: &'static str,
    /// Как записано в разметке.
    pub value: Option<String>,
    /// Что действует, если не записано ничего.
    pub shown: String,
    pub editor: &'static str,
    pub options: Vec<&'static str>,
    pub doc: &'static str,
    /// Задано вложенным тегом: в таблице не правится.
    pub nested: bool,
}

pub struct Inspected {
    pub title: String,
    /// От корня к самому элементу: место тега и подпись.
    pub path: Vec<(usize, String)>,
    pub rows: Vec<Row>,
    /// Имя, метод и пояснение.
    pub events: Vec<(&'static str, Option<String>, &'static str)>,
    pub is_root: bool,
    /// У таблицы — начало и длина строк и столбцов в окне.
    pub lines: Option<(Lines, Lines)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustxaml::preview::{PreviewOptions, preview};

    fn show(text: &str) -> Preview {
        let own = text.to_owned();
        let options = PreviewOptions { dark: Some(false), ..Default::default() };
        preview("w.xaml", move |p| (p == "w.xaml").then(|| own.clone()), options)
            .unwrap_or_else(|e| panic!("{text}\n{}", e[0]))
    }

    fn at(text: &str, tag: &str) -> usize {
        text.find(&format!("<{tag}")).unwrap_or_else(|| panic!("нет {tag}")) + 1
    }

    const FREE: f32 = 0.0;

    fn mouse(x: f32, y: f32) -> Mouse {
        Mouse { x, y, snap: FREE }
    }

    /// Новый текст; заодно проверяет, что он разбирается и выбран нужный тег.
    fn done(text: &str, plan: &Plan, selected: &str) -> String {
        let new = apply(text, &plan.edits);
        show(&new);
        assert!(new[plan.select..].starts_with(selected), "выбрано {:?}\n{new}", new[plan.select..].chars().take(20).collect::<String>());
        new
    }

    const GRID: &str = r#"<Window Width="400" Height="300">
  <!-- комментарий -->
  <Grid ColumnDefinitions="200,*">
    <Button   Content="Ок"
              Margin="10,20,0,0" HorizontalAlignment="Left" VerticalAlignment="Top"/>
    <Border Grid.Column="1" Margin="10"/>
  </Grid>
</Window>
"#;

    #[test]
    fn dragging_in_a_grid_changes_only_margins_and_cells() {
        let p = show(GRID);
        let d = Designer::new(GRID, &p).unwrap();
        let plan = d.relocate(at(GRID, "Button"), 33.4, 50.0, &mouse(40.0, 55.0)).unwrap();
        let new = done(GRID, &plan, "Button");
        assert_eq!(new, GRID.replace("10,20,0,0", "33,50,0,0"));
        // Другой столбец и растянутый сосед.
        let plan = d.relocate(at(GRID, "Button"), 230.0, 50.0, &mouse(204.0, 55.0)).unwrap();
        let new = done(GRID, &plan, "Button");
        assert!(new.contains(r#"Margin="30,50,0,0" HorizontalAlignment="Left" VerticalAlignment="Top" Grid.Column="1"/>"#), "{new}");
        let plan = d.resize(at(GRID, "Border"), [210.0, 10.0, 150.0, 280.0], [1, 0], &mouse(360.0, 100.0)).unwrap();
        assert!(done(GRID, &plan, "Border").contains(r#"<Border Grid.Column="1" Margin="10,10,40,10"/>"#));
        let plan = d.resize(at(GRID, "Button"), [10.0, 20.0, 120.0, 40.0], [1, 1], &mouse(130.0, 60.0)).unwrap();
        let new = done(GRID, &plan, "Button");
        assert!(new.contains(r#"VerticalAlignment="Top" Width="120" Height="40"/>"#) && new.contains("10,20,0,0"), "{new}");
        assert!(new.contains("<!-- комментарий -->"));
    }

    #[test]
    fn neighbours_attract() {
        let p = show(GRID);
        let d = Designer::new(GRID, &p).unwrap();
        // Левый край в четырёх точках от отступа 12.
        let plan = d.relocate(at(GRID, "Button"), 15.0, 60.0, &Mouse { x: 20.0, y: 62.0, snap: 5.0 }).unwrap();
        assert_eq!(plan.ghost[0], 12.0);
        assert_eq!(plan.guides.len(), 1);
    }

    const STACK: &str = r#"<Window Width="400" Height="300">
  <Grid>
    <StackPanel Width="200" HorizontalAlignment="Left">
      <TextBlock Text="один" Height="20"/>
      <TextBlock Text="два" Height="20"/>
      <Border Height="20">
        <TextBlock Text="три"/>
      </Border>
    </StackPanel>
    <Canvas Width="100" Height="100" HorizontalAlignment="Right" VerticalAlignment="Top"/>
  </Grid>
</Window>
"#;

    #[test]
    fn stack_items_change_places_and_leave() {
        let p = show(STACK);
        let d = Designer::new(STACK, &p).unwrap();
        let border = STACK.find("<Border").unwrap() + 1;
        // Рамка со всем вложенным встаёт первой.
        let plan = d.relocate(border, 0.0, 0.0, &mouse(50.0, 3.0)).unwrap();
        assert_eq!(plan.line, Some([0.0, 0.0, 200.0, 0.0]));
        let new = done(STACK, &plan, "Border");
        let lines: Vec<&str> = new.lines().skip(3).take(5).collect();
        assert_eq!(lines, [
            r#"      <Border Height="20">"#,
            r#"        <TextBlock Text="три"/>"#,
            r#"      </Border>"#,
            r#"      <TextBlock Text="один" Height="20"/>"#,
            r#"      <TextBlock Text="два" Height="20"/>"#,
        ]);
        assert_eq!(new.lines().count(), STACK.lines().count());
        // На своём месте — никаких правок.
        assert!(d.relocate(border, 0.0, 41.0, &mouse(50.0, 55.0)).unwrap().edits.is_empty());
        // В пустой Canvas: он раскрывается, отступы пересчитаны.
        let plan = d.relocate(border, 320.0, 30.0, &mouse(330.0, 35.0)).unwrap();
        let new = done(STACK, &plan, "Border");
        assert!(new.contains("VerticalAlignment=\"Top\">\n      <Border Height=\"20\" Canvas.Left=\"20\" Canvas.Top=\"30\" Width=\"200\">\n        <TextBlock Text=\"три\"/>\n      </Border>\n    </Canvas>"), "{new}");
    }

    #[test]
    fn toolbox_elements_find_their_container() {
        let p = show(STACK);
        let d = Designer::new(STACK, &p).unwrap();
        let new = done(STACK, &d.insert("Button", &mouse(50.0, 25.0)).unwrap(), "Button");
        assert!(new.contains("один\" Height=\"20\"/>\n      <Button Content=\"Кнопка\"/>\n      <TextBlock Text=\"два\""), "{new}");
        let new = done(STACK, &d.insert("TextBox", &mouse(250.0, 200.0)).unwrap(), "TextBox");
        assert!(new.contains(r#"<TextBox Width="160" HorizontalAlignment="Left" VerticalAlignment="Top" Margin="250,200,0,0"/>"#), "{new}");
        let new = done(STACK, &d.insert("ComboBox", &mouse(305.0, 10.0)).unwrap(), "ComboBox");
        assert!(new.contains("      <ComboBox Width=\"160\" SelectedIndex=\"0\" Canvas.Left=\"5\" Canvas.Top=\"10\">\n        <ComboBoxItem"), "{new}");
        assert!(d.insert("TabItem", &mouse(50.0, 25.0)).is_err());

        // Каждый элемент из Toolbox встаёт в пустое окно и показывается.
        let empty = "<Window Width=\"400\" Height=\"300\"/>";
        let p = show(empty);
        for name in TOOLBOX.iter().flat_map(|g| g.1).filter(|n| !matches!(**n, "TabItem" | "MenuItem" | "NavigationViewItem") && !n.ends_with("Column")) {
            done(empty, &Designer::new(empty, &p).unwrap().insert(name, &mouse(50.0, 50.0)).unwrap(), name);
        }
        // Вкладка — в TabControl, кнопка — в пустую вкладку.
        let tabs = "<Window Width=\"400\" Height=\"300\">\n  <TabControl>\n    <TabItem Header=\"А\"/>\n  </TabControl>\n</Window>";
        let p = show(tabs);
        let d = Designer::new(tabs, &p).unwrap();
        let new = done(tabs, &d.insert("TabItem", &mouse(200.0, 150.0)).unwrap(), "TabItem");
        assert_eq!(new.matches("<TabItem").count(), 2);
        let new = done(tabs, &d.insert("Grid", &mouse(200.0, 150.0)).unwrap(), "Grid");
        assert!(new.contains("<TabItem Header=\"А\">\n      <Grid/>\n    </TabItem>"), "{new}");
        let new = done(tabs, &d.append("TabItem", at(tabs, "TabItem")).unwrap(), "TabItem Header=\"Вкладка\"");
        assert!(new.contains("\"А\"/>\n    <TabItem Header=\"Вкладка\">\n      <Grid/>"), "{new}");
    }

    #[test]
    fn several_elements_change_together() {
        let text = r#"<Window Width="400" Height="300">
  <Grid>
    <Button x:Name="A" HorizontalAlignment="Left" VerticalAlignment="Top" Margin="10,20,0,0"/>
    <Button x:Name="B" HorizontalAlignment="Left" VerticalAlignment="Top" Margin="50,90,0,0" Width="100"/>
    <TextBlock x:Name="C" Text="x" HorizontalAlignment="Left" VerticalAlignment="Top" Margin="5,200,0,0"/>
  </Grid>
</Window>
"#;
        let p = show(text);
        let d = Designer::new(text, &p).unwrap();
        let (a, b) = (at(text, "Button x:Name=\"A\""), at(text, "Button x:Name=\"B\""));
        let new = done(text, &d.shift_all(&[a, b], 7.0, -5.0).unwrap(), "Button x:Name=\"B\"");
        assert!(new.contains("17,15,0,0") && new.contains("57,85,0,0") && new.contains("5,200,0,0"), "{new}");
        let new = done(text, &d.align(&[a, b], "left").unwrap(), "Button x:Name=\"B\"");
        assert!(new.contains("Margin=\"50,20,0,0\"/>"), "{new}");
        let new = done(text, &d.align(&[a, b], "width").unwrap(), "Button x:Name=\"B\"");
        assert!(new.contains("Margin=\"10,20,0,0\" Width=\"100\"/>"), "{new}");
        let c = at(text, "TextBlock");
        let new = done(text, &d.set_all(&[a, b, c], "Content", Some("Да")).unwrap(), "TextBlock");
        assert_eq!(new.matches("Content=\"Да\"").count(), 2);
        let new = done(text, &d.delete_all(&[a, c]).unwrap(), "Grid");
        assert!(!new.contains("\"A\"") && !new.contains("\"C\"") && new.contains("\"B\""));
        assert_eq!(new.lines().count(), text.lines().count() - 2);
        // Сетку и вложенное в неё двигать вместе не нужно: вложенное едет само.
        assert!(d.shift_all(&[at(text, "Window")], 1.0, 1.0).is_err());
    }

    #[test]
    fn grid_lines_move_split_and_merge() {
        let p = show(GRID);
        let d = Designer::new(GRID, &p).unwrap();
        let grid = at(GRID, "Grid");
        let new = done(GRID, &d.move_line(grid, true, 0, 30.0).unwrap(), "Grid");
        assert!(new.contains("ColumnDefinitions=\"230,*\""), "{new}");
        // Новая граница в первом столбце: рамка из второго уезжает в третий.
        let new = done(GRID, &d.change_lines(grid, true, 0, Some(50.0)).unwrap(), "Grid");
        assert!(new.contains("ColumnDefinitions=\"50,150,*\"") && new.contains("Grid.Column=\"2\""), "{new}");
        let new = done(GRID, &d.change_lines(grid, false, 0, Some(75.0)).unwrap(), "Grid");
        assert!(new.contains("RowDefinitions=\"0.25*,0.75*\""), "{new}");
        let new = done(GRID, &d.change_lines(grid, true, 0, None).unwrap(), "Grid");
        assert!(new.contains("ColumnDefinitions=\"200\"") && new.contains("<Border Margin"), "{new}");
        assert_eq!(write_lengths(&moved_line(&[GridLength::Star(1.0), GridLength::Star(3.0)], &[100.0, 300.0], 0, 100.0)), "2*,2*");
        let spans = GRID.replace("Grid.Column=\"1\"", "Grid.ColumnSpan=\"2\"");
        let p = show(&spans);
        let d = Designer::new(&spans, &p).unwrap();
        let new = done(&spans, &d.change_lines(grid, true, 0, Some(300.0)).unwrap(), "Grid");
        assert!(new.contains("ColumnSpan=\"3\"") && new.contains("\"200,0.5*,0.5*\""), "{new}");
    }

    #[test]
    fn own_controls_bring_their_namespace() {
        let p = show(STACK);
        let d = Designer::new(STACK, &p).unwrap();
        let plan = d.insert("crate::ui::card:Card", &mouse(50.0, 25.0)).unwrap();
        let new = apply(STACK, &plan.edits);
        assert!(new.starts_with("<Window Width=\"400\" Height=\"300\" xmlns:local=\"using:crate::ui::card\">"), "{new}");
        assert!(new[plan.select..].starts_with("local:Card/>"), "{new}");
        let known = STACK.replace("<Window ", "<Window xmlns:local=\"using:crate::other\" xmlns:my=\"using:crate::ui::card\" ");
        let p = show(&known);
        let plan = Designer::new(&known, &p).unwrap().insert("crate::ui::card:Card", &mouse(50.0, 25.0)).unwrap();
        assert_eq!((plan.edits.len(), apply(&known, &plan.edits)[plan.select..].starts_with("my:Card/>")), (1, true));
        // Пункт меню и столбец встают в свой список, а не в содержимое.
        let nav = apply(STACK, &d.insert("NavigationView", &mouse(250.0, 150.0)).unwrap().edits);
        let p = show(&nav);
        let d = Designer::new(&nav, &p).unwrap();
        let new = done(&nav, &d.append("NavigationViewItem", at(&nav, "NavigationView ")).unwrap(), "NavigationViewItem Content=\"Пункт\"");
        assert!(new.contains("Настройки\"/>\n        <NavigationViewItem Content=\"Пункт\"/>\n      </NavigationView.MenuItems>"), "{new}");
    }

    #[test]
    fn properties_are_written_and_checked() {
        let p = show(GRID);
        let d = Designer::new(GRID, &p).unwrap();
        let button = at(GRID, "Button");
        let new = done(GRID, &d.set(button, "Content", Some("А & \"Б\"")).unwrap(), "Button");
        assert!(new.contains("Content=\"А &amp; &quot;Б&quot;\""));
        let new = done(GRID, &d.set(button, "Margin", None).unwrap(), "Button");
        assert!(new.contains("Content=\"Ок\" HorizontalAlignment"), "{new}");
        assert!(d.set(button, "Width", Some("широко")).is_err());
        assert!(d.set(button, "Background", Some("{DynamicResource X}")).is_ok());
        assert!(d.set(button, "x:Name", Some("1a")).is_err());
        done(GRID, &d.set(button, "x:Name", Some("Ok")).unwrap(), "Button");

        let seen = d.inspect(button).unwrap();
        let row = |n: &str| seen.rows.iter().find(|r| r.name == n).unwrap_or_else(|| panic!("нет {n}"));
        assert_eq!(row("Content").value.as_deref(), Some("Ок"));
        assert_eq!((row("Width").value.as_deref(), row("Width").shown.as_str()), (None, "Auto"));
        assert_eq!(row("HorizontalAlignment").options.len(), 4);
        assert_eq!(row("Grid.Column").group, "Размещение");
        assert_eq!(seen.events[0].0, "Click");
        assert_eq!(seen.path.len(), 3);
        assert!(!seen.rows.iter().any(|r| r.name == "IsPointerOver" || r.name == "Canvas.Left"));

        let new = done(GRID, &d.delete(button).unwrap(), "Grid");
        assert!(new.contains("ColumnDefinitions=\"200,*\">\n    <Border"), "{new}");
        let named = GRID.replace("<Button ", "<Button x:Name=\"B\"");
        let p = show(&named);
        let d = Designer::new(&named, &p).unwrap();
        let new = done(&named, &d.duplicate(at(&named, "Button")).unwrap(), "Button");
        assert_eq!((new.matches("<Button").count(), new.matches("x:Name").count()), (2, 1));
        assert!(new.contains("26,36,0,0"), "{new}");
        assert!(d.delete(at(&named, "Window")).is_err());
        // Текст между тегами правится на месте.
        let inline = "<Window Width=\"400\" Height=\"300\"><Button>Старый</Button></Window>";
        let p = show(inline);
        let d = Designer::new(inline, &p).unwrap();
        assert!(done(inline, &d.set(at(inline, "Button"), "Content", Some("Новый")).unwrap(), "Button").contains("<Button>Новый</Button>"));
        let new = done(inline, &d.resize(at(inline, "Window"), [0.0, 0.0, 500.0, 300.0], [1, 0], &mouse(500.0, 0.0)).unwrap(), "Window");
        assert!(new.starts_with("<Window Width=\"500\" Height=\"300\">"));
    }
}
