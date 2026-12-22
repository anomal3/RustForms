//! Текст с оформлением: части `TextBlock` и правка в `RichTextBox`.

use std::{ops::Range, rc::Rc};

use rustxaml_markup::{
    schema::{T, p},
    value::parse_color,
};
use rustxaml_render::{Brush, Point, Rect, Scene, TextLayout, TextSpan, TextStyle};

use crate::{
    controls::State,
    tree::{NodeId, Tree},
    value::{Value, color},
};

/// Оформление куска текста в `RichTextBox`. Незаданное — как у всего поля.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextFormat {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub size: Option<f32>,
    /// `0xAARRGGBB`.
    pub color: Option<u32>,
}

/// Куски подряд: длина в байтах и оформление.
pub(crate) type Runs = Vec<(usize, TextFormat)>;

/// Склеивает одинаковых соседей и убирает пустые.
fn tidy(runs: &mut Runs) {
    runs.retain(|r| r.0 > 0);
    runs.dedup_by(|b, a| {
        let same = a.1 == b.1;
        if same {
            a.0 += b.0;
        }
        same
    });
}

/// Оформление знака перед местом `at`: его получает набираемый текст.
pub(crate) fn format_before(runs: &Runs, at: usize) -> TextFormat {
    let mut end = 0;
    for (len, format) in runs {
        end += len;
        if at <= end {
            return *format;
        }
    }
    runs.last().map(|r| r.1).unwrap_or_default()
}

/// Заменяет часть текста: вставленное получает `format`.
pub(crate) fn splice(runs: &mut Runs, range: Range<usize>, with: usize, format: TextFormat) {
    let mut out = Runs::new();
    let mut at = 0;
    let mut placed = false;
    for &(len, own) in runs.iter() {
        let (from, to) = (at, at + len);
        at = to;
        out.push((range.start.clamp(from, to) - from, own));
        if !placed && to >= range.start {
            out.push((with, format));
            placed = true;
        }
        out.push((to - range.end.clamp(from, to), own));
    }
    if !placed {
        out.push((with, format));
    }
    tidy(&mut out);
    *runs = out;
}

/// Меняет оформление части текста.
fn restyle(runs: &mut Runs, range: &Range<usize>, change: impl Fn(&mut TextFormat)) {
    let mut out = Runs::new();
    let mut at = 0;
    for &(len, own) in runs.iter() {
        let (from, to) = (at, at + len);
        at = to;
        let (a, b) = (range.start.clamp(from, to), range.end.clamp(from, to));
        let mut new = own;
        change(&mut new);
        out.extend([(a - from, own), (b - a, new), (to - b, own)]);
    }
    tidy(&mut out);
    *runs = out;
}

/// Записывает текст с оформлением в вид `<b>…</b>`.
pub(crate) fn write_markup(text: &str, runs: &Runs) -> String {
    let mut out = String::new();
    let mut at = 0;
    for (len, f) in runs {
        let end = (at + len).min(text.len());
        let part = text[at..end].replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        at = end;
        let mut close = Vec::new();
        for (on, tag) in [(f.bold, "b"), (f.italic, "i"), (f.underline, "u"), (f.strikethrough, "s")] {
            if on {
                out.push_str(&format!("<{tag}>"));
                close.push(tag);
            }
        }
        if f.size.is_some() || f.color.is_some() {
            out.push_str("<font");
            if let Some(size) = f.size {
                out.push_str(&format!(" size={size}"));
            }
            if let Some(c) = f.color {
                let c = if c >> 24 == 255 { format!("{:06X}", c & 0x00ff_ffff) } else { format!("{c:08X}") };
                out.push_str(&format!(" color=#{c}"));
            }
            out.push('>');
            close.push("font");
        }
        out.push_str(&part);
        for tag in close.iter().rev() {
            out.push_str(&format!("</{tag}>"));
        }
    }
    out
}

/// Разбирает `<b>…</b>`; незнакомое в угловых скобках остаётся текстом.
pub(crate) fn read_markup(source: &str) -> (String, Runs) {
    let mut text = String::new();
    let mut runs = Runs::new();
    let mut stack: Vec<(String, TextFormat)> = Vec::new();
    let mut now = TextFormat::default();
    let mut rest = source;
    let put = |text: &mut String, runs: &mut Runs, part: &str, f: TextFormat| {
        let part = part.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        text.push_str(&part);
        runs.push((part.len(), f));
    };
    while let Some(i) = rest.find('<') {
        put(&mut text, &mut runs, &rest[..i], now);
        rest = &rest[i..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[1..end];
        if let Some(name) = tag.strip_prefix('/')
            && let Some(at) = stack.iter().rposition(|s| s.0 == name.trim())
        {
            now = stack[at].1;
            stack.truncate(at);
        } else {
            // «a < b» — это не тег: имя идёт сразу после скобки.
            let mut words = tag.split(char::is_whitespace);
            let name = words.next().unwrap_or("");
            let mut new = now;
            match name {
                "b" | "strong" => new.bold = true,
                "i" | "em" => new.italic = true,
                "u" => new.underline = true,
                "s" | "strike" => new.strikethrough = true,
                "font" => {
                    for (key, value) in words.filter_map(|w| w.split_once('=')) {
                        let value = value.trim_matches(['"', '\'']);
                        match key {
                            "size" => new.size = value.parse().ok().filter(|v: &f32| (1.0..=400.0).contains(v)),
                            "color" => new.color = parse_color(value),
                            _ => {}
                        }
                    }
                }
                "br" | "br/" => put(&mut text, &mut runs, "\n", now),
                _ => {
                    put(&mut text, &mut runs, "<", now);
                    rest = &rest[1..];
                    continue;
                }
            }
            if !name.starts_with("br") {
                stack.push((name.to_owned(), now));
                now = new;
            }
        }
        rest = &rest[end + 1..];
    }
    put(&mut text, &mut runs, rest, now);
    tidy(&mut runs);
    (text, runs)
}

/// Черта под куском текста или поперёк него.
fn decorate(
    scene: &mut Scene,
    layout: &TextLayout,
    text: &str,
    range: Range<usize>,
    (under, strike): (bool, bool),
    (origin, width): (Point, f32),
    brush: &Brush,
) {
    for (n, from, to) in layout.stretches(range, text) {
        let line = &layout.lines[n];
        let thick = (line.height / 20.0).max(1.0).round();
        let x = origin.x + layout.offset(line, width) + from;
        let mut rule = |y: f32| scene.rect(Rect::new(x, origin.y + y.round(), to - from, thick), [0.0; 4], brush.clone());
        if under {
            rule(line.baseline + 1.0 + thick);
        }
        if strike {
            rule(line.baseline - line.height * 0.2);
        }
    }
}

impl Tree {
    // ---- части TextBlock ----

    fn collect_inlines(&self, id: NodeId, out: &mut Vec<(NodeId, String)>) {
        for &child in &self[id].children {
            match self[child].ty {
                T::Run => out.push((child, self.text(child, p::Text).to_string())),
                T::LineBreak => out.push((child, "\n".into())),
                _ => self.collect_inlines(child, out),
            }
        }
    }

    /// Текст элемента `TextBlock` вместе с вложенными частями.
    pub(crate) fn block_text(&self, id: NodeId) -> Rc<str> {
        if self[id].children.is_empty() {
            return self.text(id, p::Text);
        }
        let mut parts = Vec::new();
        self.collect_inlines(id, &mut parts);
        parts.into_iter().map(|q| q.1).collect::<String>().into()
    }

    /// Текст, начертания кусков и элементы, которым они принадлежат.
    pub(crate) fn inline_spans(&self, id: NodeId) -> (Rc<str>, Vec<TextSpan>, Vec<NodeId>) {
        let mut parts = Vec::new();
        self.collect_inlines(id, &mut parts);
        parts.retain(|q| !q.1.is_empty());
        let spans = parts
            .iter()
            .map(|(node, text)| TextSpan {
                len: text.len(),
                family: self.text(*node, p::FontFamily).to_string(),
                size: self.number(*node, p::FontSize),
                weight: self.number(*node, p::FontWeight) as u16,
                italic: self.option(*node, p::FontStyle) == 1,
            })
            .collect();
        let nodes = parts.iter().map(|q| q.0).collect();
        (parts.into_iter().map(|q| q.1).collect::<String>().into(), spans, nodes)
    }

    /// Подчёркнут и зачёркнут ли кусок сам или вместе с внешними.
    fn inline_lines(&self, node: NodeId, block: NodeId) -> (bool, bool) {
        let kinds: Vec<u8> = self
            .ancestors(node)
            .take_while(|&n| n != block)
            .chain([block])
            .map(|n| self.option(n, p::TextDecorations))
            .collect();
        (kinds.contains(&1), kinds.contains(&2))
    }

    pub(crate) fn paint_inlines(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let State::Text { layout: Some(layout), key: Some(key), pieces } = &self[id].state else { return };
        let (layout, text, spans, pieces) = (layout.clone(), key.0.clone(), key.3.clone(), pieces.clone());
        let pad = self.sides(id, p::Padding);
        let (origin, width) = (Point::new(pad[0], pad[1]), area.width - pad[0] - pad[2]);
        let clear = Brush::Solid(color(0));
        let brushes: Vec<Brush> = pieces
            .iter()
            .map(|&n| if self.exists(n) { self.get(n, p::Foreground).brush(area) } else { None }.unwrap_or(clear.clone()))
            .collect();
        let mut at = 0;
        for ((span, &node), brush) in spans.iter().zip(&pieces).zip(&brushes) {
            let range = at..at + span.len;
            at = range.end;
            let lines = if self.exists(node) { self.inline_lines(node, id) } else { (false, false) };
            if lines != (false, false) {
                decorate(scene, &layout, &text, range, lines, (origin, width), brush);
            }
        }
        scene.rich_text(layout, origin, width, brushes);
    }

    /// Ссылка под точкой внутри `TextBlock`.
    pub(crate) fn link_at(&self, id: NodeId, at: Point) -> Option<NodeId> {
        let State::Text { layout: Some(layout), key: Some(key), pieces } = &self[id].state else { return None };
        if pieces.is_empty() {
            return None;
        }
        let pad = self.sides(id, p::Padding);
        let width = self[id].rect.width - pad[0] - pad[2];
        let (x, y) = (at.x - pad[0], at.y - pad[1]);
        let mut start = 0;
        for (span, &node) in key.3.iter().zip(pieces) {
            let range = start..start + span.len;
            start = range.end;
            let link = self.ancestors(node).take_while(|&n| n != id).find(|&n| self[n].ty == T::Hyperlink);
            let Some(link) = link else { continue };
            let inside = layout.stretches(range, &key.0).into_iter().any(|(n, from, to)| {
                let line = &layout.lines[n];
                let shift = layout.offset(line, width);
                (line.top..line.top + line.height).contains(&y) && (from + shift..to + shift).contains(&x)
            });
            if inside {
                return Some(link);
            }
        }
        None
    }

    // ---- RichTextBox ----

    /// Начертания для раскладки поля; место недописанного слова уже учтено.
    pub(crate) fn rich_spans(&self, owner: NodeId, style: &TextStyle) -> Vec<TextSpan> {
        let Some(edit) = self.edit(owner).filter(|_| self[owner].ty == T::RichTextBox) else { return Vec::new() };
        let mut runs = edit.runs.clone();
        if !edit.preedit.is_empty() {
            let format = format_before(&runs, edit.cursor);
            splice(&mut runs, edit.cursor..edit.cursor, edit.preedit.len(), format);
        }
        runs.iter()
            .map(|(len, f)| TextSpan {
                len: *len,
                family: String::new(),
                size: f.size.unwrap_or(style.size),
                weight: if f.bold { 700 } else { style.weight },
                italic: f.italic || style.italic,
            })
            .collect()
    }

    /// Рисует текст поля с цветами и чертами.
    pub(crate) fn paint_rich(&self, owner: NodeId, layout: &Rc<TextLayout>, text: &str, width: f32, main: &Brush, scene: &mut Scene) {
        let edit = self.edit(owner).expect("поле ввода");
        let brush = |f: &TextFormat| f.color.map_or_else(|| main.clone(), |c| Brush::Solid(color(c)));
        let mut at = 0;
        for (len, f) in &edit.runs {
            let range = at..at + len;
            at = range.end;
            if f.underline || f.strikethrough {
                decorate(scene, layout, text, range, (f.underline, f.strikethrough), (Point::default(), width), &brush(f));
            }
        }
        let brushes = edit.runs.iter().map(|r| brush(&r.1)).collect();
        scene.rich_text(layout.clone(), Point::default(), width, brushes);
    }

    /// Разметка поля задана снаружи.
    pub(crate) fn document_set(&mut self, id: NodeId) {
        if self.edit(id).is_none_or(|e| e.is_editing()) {
            return;
        }
        let (text, runs) = read_markup(&self.text(id, p::Document));
        self.edit_mut(id).expect("поле ввода").runs = runs;
        self.store_plain(id, text);
        self.text_replaced(id);
    }

    /// Обычный текст задан снаружи: оформление пропадает.
    pub(crate) fn plain_set(&mut self, id: NodeId) {
        let len = self.text(id, p::Text).len();
        let Some(edit) = self.edit_mut(id) else { return };
        let known: usize = edit.runs.iter().map(|r| r.0).sum();
        if !edit.is_editing() || known != len {
            edit.runs = vec![(len, TextFormat::default())];
            tidy(&mut edit.runs);
        }
    }

    /// Обновляет `Document` после правки.
    pub(crate) fn document_changed(&mut self, id: NodeId) {
        if self[id].ty != T::RichTextBox {
            return;
        }
        let markup = write_markup(&self.text(id, p::Text), &self.edit(id).expect("поле ввода").runs);
        self.set(id, p::Document, Value::from(markup));
    }

    /// Оформление выделенного, а без выделения — того, что будет набрано.
    pub(crate) fn current_format(&self, id: NodeId) -> TextFormat {
        let Some(edit) = self.edit(id) else { return TextFormat::default() };
        let range = edit.selection();
        if range.is_empty() {
            return edit.pending.unwrap_or_else(|| format_before(&edit.runs, edit.cursor));
        }
        format_before(&edit.runs, range.start + 1)
    }

    /// Меняет оформление выделенного или следующего набранного.
    pub(crate) fn change_format(&mut self, id: NodeId, change: impl Fn(&mut TextFormat)) {
        if self[id].ty != T::RichTextBox || self.flag(id, p::IsReadOnly) {
            return;
        }
        let mut now = self.current_format(id);
        let text = self.edited_text(id);
        let time = self.time;
        let edit = self.edit_mut(id).expect("поле ввода");
        edit.active_at = time;
        let range = edit.selection();
        if range.is_empty() {
            change(&mut now);
            edit.pending = Some(now);
            return;
        }
        edit.remember(text);
        restyle(&mut edit.runs, &range, change);
        edit.set_editing(true);
        self.document_changed(id);
        self.edit_mut(id).expect("поле ввода").set_editing(false);
        self.layout_dirty = true;
        self.paint_dirty = true;
    }

    /// Ctrl+B, Ctrl+I, Ctrl+U; `true` — клавиша использована.
    pub(crate) fn format_shortcut(&mut self, id: NodeId, name: &str) -> bool {
        if self[id].ty != T::RichTextBox {
            return false;
        }
        let now = self.current_format(id);
        match name {
            "B" => self.change_format(id, |f| f.bold = !now.bold),
            "I" => self.change_format(id, |f| f.italic = !now.italic),
            "U" => self.change_format(id, |f| f.underline = !now.underline),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOLD: TextFormat =
        TextFormat { bold: true, italic: false, underline: false, strikethrough: false, size: None, color: None };

    #[test]
    fn markup_survives_the_round_trip() {
        let source = "раз <b>два <i>три</i></b> &lt;x&gt; <font size=20 color=#C00000>да</font>";
        let (text, runs) = read_markup(source);
        assert_eq!(text, "раз два три <x> да");
        assert_eq!(runs.iter().map(|r| r.0).sum::<usize>(), text.len());
        assert_eq!(runs[1].1, BOLD);
        assert_eq!((runs.last().unwrap().1.size, runs.last().unwrap().1.color), (Some(20.0), Some(0xffc0_0000)));
        let (again, same) = read_markup(&write_markup(&text, &runs));
        assert_eq!((again, same), (text, runs));
        assert_eq!(read_markup("a < b <unknown> c").0, "a < b <unknown> c");
        assert_eq!(read_markup(""), (String::new(), Vec::new()));
    }

    #[test]
    fn runs_follow_edits() {
        let plain = TextFormat::default();
        let mut runs = vec![(3, plain), (3, BOLD)];
        splice(&mut runs, 3..3, 2, plain);
        assert_eq!(runs, [(5, plain), (3, BOLD)]);
        splice(&mut runs, 4..7, 0, plain);
        assert_eq!(runs, [(4, plain), (1, BOLD)]);
        restyle(&mut runs, &(1..5), |f| f.bold = true);
        assert_eq!(runs, [(1, plain), (4, BOLD)]);
        splice(&mut runs, 0..5, 0, plain);
        assert!(runs.is_empty());
        splice(&mut runs, 0..0, 4, BOLD);
        assert_eq!((runs.clone(), format_before(&runs, 4)), (vec![(4, BOLD)], BOLD));
    }
}
