//! Правка текста в `TextBox` и `PasswordBox`.

use std::{ops::Range, rc::Rc};

use rustforms_platform::input::{Key, Modifiers};
use rustxaml_markup::schema::{T, p};
use rustxaml_render::{Point, Rect, TextLayout, TextSpan, TextStyle};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    rich::{Runs, TextFormat, format_before, splice},
    tree::{NodeId, Tree},
};

const UNDO_LIMIT: usize = 200;

/// Показанный текст, для чего он разложен и сама раскладка.
type Shown = (String, TextStyle, Vec<TextSpan>, Option<f32>, Rc<TextLayout>);

#[derive(Debug, Default)]
pub(crate) struct Edit {
    /// Байты текста.
    pub cursor: usize,
    /// Другой конец выделения.
    pub anchor: usize,
    /// Сдвиг текста в поле.
    pub scroll: (f32, f32),
    /// Недописанное слово из редактора ввода (китайский, японский).
    pub preedit: String,
    /// Последнее действие — от него отсчитывается мигание курсора.
    pub active_at: f64,
    /// Видимое место в `TextPresenter`.
    pub view: (f32, f32),
    /// Оформление кусков текста в `RichTextBox`.
    pub runs: Runs,
    /// Оформление, выбранное без выделения: его получит следующий набранный знак.
    pub pending: Option<TextFormat>,
    layout: Option<Shown>,
    undo: Vec<(Rc<str>, usize, Runs)>,
    redo: Vec<(Rc<str>, usize, Runs)>,
    /// Печатают подряд: это одна отмена.
    typing: bool,
    /// Текст меняет сам пользователь, а не программа.
    editing: bool,
}

impl Edit {
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    pub fn set_editing(&mut self, on: bool) {
        self.editing = on;
    }

    /// Запоминает нынешнее состояние для отмены.
    pub fn remember(&mut self, text: Rc<str>) {
        self.undo.push((text, self.cursor, self.runs.clone()));
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.typing = false;
    }

    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Граница слова слева или справа от места.
fn word(text: &str, from: usize, forward: bool) -> usize {
    if forward {
        let rest = &text[from..];
        let end = rest.find(|c: char| !is_word(c)).unwrap_or(rest.len());
        let skip = rest[end..].find(is_word).unwrap_or(rest.len() - end);
        from + end + skip
    } else {
        let head = text[..from].trim_end_matches(|c| !is_word(c));
        head.trim_end_matches(is_word).len()
    }
}

fn step(text: &str, from: usize, forward: bool) -> usize {
    if forward {
        from + text[from..].graphemes(true).next().map_or(0, str::len)
    } else {
        from - text[..from].graphemes(true).next_back().map_or(0, str::len)
    }
}

impl Tree {
    fn edit_prop(&self, id: NodeId) -> u16 {
        if self[id].ty == T::PasswordBox { p::Password } else { p::Text }
    }

    pub fn edited_text(&self, id: NodeId) -> Rc<str> {
        self.text(id, self.edit_prop(id))
    }

    fn is_multiline(&self, id: NodeId) -> bool {
        self[id].ty == T::RichTextBox || (self[id].ty == T::TextBox && self.flag(id, p::AcceptsReturn))
    }

    /// Текст поля сменился: правит курсор и признак `HasText`.
    pub(crate) fn text_replaced(&mut self, id: NodeId) {
        let text = self.edited_text(id);
        if let Some(edit) = self.edit_mut(id)
            && !edit.editing
        {
            let fix = |mut i: usize| {
                i = i.min(text.len());
                while !text.is_char_boundary(i) {
                    i -= 1;
                }
                i
            };
            (edit.cursor, edit.anchor) = (fix(edit.cursor), fix(edit.anchor));
            edit.undo.clear();
            edit.redo.clear();
        }
        self.set(id, p::HasText, !text.is_empty());
        self.layout_dirty = true;
    }

    /// Текст на экране и место байта в нём: у пароля это точки.
    fn shown(&self, id: NodeId) -> String {
        let text = self.edited_text(id);
        let edit = self.edit(id).expect("поле ввода");
        let mut out = if self[id].ty == T::PasswordBox {
            self.text(id, p::PasswordChar).repeat(text.chars().count())
        } else {
            text.to_string()
        };
        if !edit.preedit.is_empty() {
            out.insert_str(self.to_shown(id, edit.cursor), &edit.preedit);
        }
        out
    }

    fn to_shown(&self, id: NodeId, index: usize) -> usize {
        if self[id].ty == T::PasswordBox {
            self.edited_text(id)[..index].chars().count() * self.text(id, p::PasswordChar).len()
        } else {
            index
        }
    }

    fn to_real(&self, id: NodeId, index: usize) -> usize {
        if self[id].ty != T::PasswordBox {
            return index;
        }
        let text = self.edited_text(id);
        let n = index / self.text(id, p::PasswordChar).len().max(1);
        text.char_indices().nth(n).map_or(text.len(), |(i, _)| i)
    }

    fn editor_layout(&mut self, presenter: NodeId, owner: NodeId, width: f32) -> Rc<TextLayout> {
        let mut style = self.text_style(presenter);
        let rich = self[owner].ty == T::RichTextBox;
        style.wrap = rich || (self[owner].ty == T::TextBox && self.option(owner, p::TextWrapping) == 1);
        style.ellipsis = false;
        let limit = (style.wrap && width.is_finite()).then_some(width);
        let shown = self.shown(owner);
        let spans = self.rich_spans(owner, &style);
        if let Some((text, s, own, w, layout)) = &self.edit(owner).expect("поле ввода").layout
            && *text == shown
            && *s == style
            && *own == spans
            && *w == limit
        {
            return layout.clone();
        }
        let layout = Rc::new(self.engine.borrow_mut().layout_spans(&shown, &style, &spans, limit));
        let edit = self.edit_mut(owner).expect("поле ввода");
        edit.layout = Some((shown, style, spans, limit, layout.clone()));
        layout
    }

    /// Поле, которому принадлежит место для текста.
    pub(crate) fn editor_owner(&self, presenter: NodeId) -> Option<NodeId> {
        self[presenter].scope.templated.filter(|&o| self.edit(o).is_some())
    }

    pub(crate) fn measure_editor(&mut self, presenter: NodeId, given: (f32, f32)) -> (f32, f32) {
        let Some(owner) = self.editor_owner(presenter) else { return (0.0, 0.0) };
        let layout = self.editor_layout(presenter, owner, given.0);
        // Точка справа — для курсора в конце строки.
        ((layout.width + 1.0).min(given.0), layout.height.min(given.1))
    }

    pub(crate) fn arrange_editor(&mut self, presenter: NodeId, rect: Rect) {
        let Some(owner) = self.editor_owner(presenter) else { return };
        let layout = self.editor_layout(presenter, owner, rect.width);
        let focused = self.input.focus == Some(owner);
        let caret = self.caret_rect(owner, &layout, rect.width);
        let edit = self.edit_mut(owner).expect("поле ввода");
        edit.view = (rect.width, rect.height);
        let (mut x, mut y) = edit.scroll;
        if focused {
            x = x.min(caret.x).max(caret.x + 1.0 - rect.width);
            y = y.min(caret.y).max(caret.y + caret.height - rect.height);
        }
        edit.scroll = (
            x.min(layout.width + 1.0 - rect.width).max(0.0),
            y.min(layout.height - rect.height).max(0.0),
        );
    }

    /// Готовая раскладка поля — для рисования и мыши.
    pub(crate) fn editor_text(&self, owner: NodeId) -> Option<(Rc<TextLayout>, String)> {
        let (text, _, _, _, layout) = self.edit(owner)?.layout.as_ref()?;
        Some((layout.clone(), text.clone()))
    }

    /// Курсор в координатах текста.
    pub(crate) fn caret_rect(&self, owner: NodeId, layout: &TextLayout, width: f32) -> Rect {
        let edit = self.edit(owner).expect("поле ввода");
        let shown = self.shown(owner);
        let index = self.to_shown(owner, edit.cursor) + edit.preedit.len();
        let (x, line) = layout.caret(index, &shown);
        let line = &layout.lines[line];
        Rect::new(x + layout.offset(line, width), line.top, 1.0, line.height)
    }

    /// Прямоугольники выделения в координатах текста.
    pub(crate) fn selection_rects(&self, owner: NodeId, layout: &TextLayout, width: f32) -> Vec<Rect> {
        let edit = self.edit(owner).expect("поле ввода");
        let range = edit.selection();
        if range.is_empty() || !edit.preedit.is_empty() {
            return Vec::new();
        }
        let shown = self.shown(owner);
        let (from, to) = (self.to_shown(owner, range.start), self.to_shown(owner, range.end));
        let mut out = Vec::new();
        for (i, line) in layout.lines.iter().enumerate() {
            if line.range.end < from || line.range.start > to {
                continue;
            }
            let stops = layout.stops(i, &shown);
            let at = |index: usize| stops.iter().rev().find(|s| s.0 <= index).map_or(0.0, |s| s.1);
            let left = at(from.max(line.range.start));
            let mut right = at(to.min(line.range.end));
            // Захваченный перевод строки виден небольшим хвостом.
            if to > line.range.end && i + 1 < layout.lines.len() {
                right += 4.0;
            }
            let shift = layout.offset(line, width);
            out.push(Rect::new(left + shift, line.top, right - left, line.height));
        }
        out
    }

    /// Ближайшее место курсора к точке внутри `TextPresenter`.
    fn hit_text(&self, owner: NodeId, at: Point) -> usize {
        let Some((layout, shown)) = self.editor_text(owner) else { return 0 };
        let edit = self.edit(owner).expect("поле ввода");
        let y = at.y + edit.scroll.1;
        let line = layout.lines.iter().rposition(|l| l.top <= y).unwrap_or(0);
        let shift = layout.offset(&layout.lines[line], edit.view.0);
        let index = layout.hit(at.x + edit.scroll.0 - shift, y, &shown);
        self.to_real(owner, index)
    }

    fn presenter_at(&self, owner: NodeId, window: Point) -> Point {
        let presenter = self
            .subtree(owner)
            .into_iter()
            .find(|&n| self[n].ty == T::TextPresenter && self[n].scope.templated == Some(owner));
        let rect = presenter.map(|n| self.window_rect(n)).unwrap_or_default();
        Point::new(window.x - rect.x, window.y - rect.y)
    }

    fn move_cursor(&mut self, id: NodeId, to: usize, select: bool) {
        let time = self.time;
        if let Some(edit) = self.edit_mut(id) {
            edit.cursor = to;
            if !select {
                edit.anchor = to;
            }
            edit.typing = false;
            edit.pending = None;
            edit.active_at = time;
        }
        self.layout_dirty = true;
    }

    pub(crate) fn edit_press(&mut self, id: NodeId, window: Point, shift: bool, clicks: u32) {
        let at = self.hit_text(id, self.presenter_at(id, window));
        let text = self.edited_text(id);
        match clicks {
            1 => self.move_cursor(id, at, shift),
            2 if self[id].ty != T::PasswordBox => {
                let start = text[..at].trim_end_matches(is_word).len();
                let end = at + text[at..].find(|c| !is_word(c)).unwrap_or(text.len() - at);
                self.move_cursor(id, start, false);
                self.move_cursor(id, end, true);
            }
            _ => self.select_all(id),
        }
    }

    pub(crate) fn edit_drag(&mut self, id: NodeId, window: Point) {
        let at = self.hit_text(id, self.presenter_at(id, window));
        self.move_cursor(id, at, true);
    }

    pub fn select_all(&mut self, id: NodeId) {
        let len = self.edited_text(id).len();
        self.move_cursor(id, 0, false);
        self.move_cursor(id, len, true);
    }

    /// Заменяет часть текста, как это сделал бы пользователь.
    fn replace(&mut self, id: NodeId, range: Range<usize>, with: &str, typing: bool) {
        let old = self.edited_text(id);
        let mut with = if self.is_multiline(id) {
            with.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            with.split(['\r', '\n']).next().unwrap_or("").to_owned()
        };
        with.retain(|c| c == '\n' || c == '\t' || !c.is_control());
        let limit = self.number(id, p::MaxLength) as usize;
        if limit > 0 {
            let kept = old.chars().count() - old[range.clone()].chars().count();
            with = with.chars().take(limit.saturating_sub(kept)).collect();
        }
        let text = format!("{}{with}{}", &old[..range.start], &old[range.end..]);
        if *text == *old {
            return;
        }
        let time = self.time;
        let edit = self.edit_mut(id).expect("поле ввода");
        if !(typing && edit.typing) {
            edit.remember(old);
        }
        edit.redo.clear();
        let format = edit.pending.take().unwrap_or_else(|| {
            // Замена выделенного наследует его вид, а набор — вид знака слева.
            format_before(&edit.runs, if range.is_empty() { range.start } else { range.start + 1 })
        });
        splice(&mut edit.runs, range.clone(), with.len(), format);
        edit.typing = typing;
        edit.cursor = range.start + with.len();
        edit.anchor = edit.cursor;
        edit.active_at = time;
        self.store(id, text);
    }

    fn store(&mut self, id: NodeId, text: String) {
        self.edit_mut(id).expect("поле ввода").editing = true;
        self.set(id, self.edit_prop(id), text);
        self.document_changed(id);
        self.edit_mut(id).expect("поле ввода").editing = false;
    }

    /// Меняет текст, не трогая уже подготовленное оформление.
    pub(crate) fn store_plain(&mut self, id: NodeId, text: String) {
        self.edit_mut(id).expect("поле ввода").editing = true;
        self.set(id, p::Text, text);
        self.edit_mut(id).expect("поле ввода").editing = false;
    }

    fn history(&mut self, id: NodeId, back: bool) {
        let now = self.edited_text(id);
        let edit = self.edit_mut(id).expect("поле ввода");
        let from = if back { &mut edit.undo } else { &mut edit.redo };
        let Some((text, cursor, runs)) = from.pop() else { return };
        let here = (now, edit.cursor, std::mem::replace(&mut edit.runs, runs));
        if back { edit.redo.push(here) } else { edit.undo.push(here) }
        edit.cursor = cursor.min(text.len());
        edit.anchor = edit.cursor;
        edit.typing = false;
        self.store(id, text.to_string());
    }

    fn can_edit(&self, id: NodeId) -> bool {
        self[id].ty == T::PasswordBox || !self.flag(id, p::IsReadOnly)
    }

    pub(crate) fn edit_input(&mut self, id: NodeId, text: &str) -> bool {
        if !self.can_edit(id) {
            return false;
        }
        let range = self.edit(id).expect("поле ввода").selection();
        self.replace(id, range, text, true);
        true
    }

    pub(crate) fn edit_preedit(&mut self, id: NodeId, text: &str) {
        if self.can_edit(id) {
            let time = self.time;
            let edit = self.edit_mut(id).expect("поле ввода");
            text.clone_into(&mut edit.preedit);
            edit.active_at = time;
            self.layout_dirty = true;
        }
    }

    /// Клавиша в поле ввода; `false` — полю она не нужна.
    pub(crate) fn edit_key(&mut self, id: NodeId, key: Key, name: &str, mods: Modifiers) -> bool {
        let text = self.edited_text(id);
        let edit = self.edit(id).expect("поле ввода");
        let (cursor, selection) = (edit.cursor, edit.selection());
        let shift = mods.shift;
        let password = self[id].ty == T::PasswordBox;
        let jump = |forward: bool| {
            if mods.command && !password {
                word(&text, cursor, forward)
            } else if mods.command {
                if forward { text.len() } else { 0 }
            } else {
                step(&text, cursor, forward)
            }
        };
        match key {
            Key::Left | Key::Right => {
                let forward = key == Key::Right;
                // Стрелка без Shift снимает выделение у нужного края.
                let to = if !shift && !selection.is_empty() && !mods.command {
                    if forward { selection.end } else { selection.start }
                } else {
                    jump(forward)
                };
                self.move_cursor(id, to, shift);
            }
            Key::Up | Key::Down => {
                let Some((layout, shown)) = self.editor_text(id) else { return false };
                let (x, line) = layout.caret(self.to_shown(id, cursor), &shown);
                if layout.lines.len() == 1 {
                    return false;
                }
                let to = if key == Key::Up { line.checked_sub(1) } else { (line + 1 < layout.lines.len()).then_some(line + 1) };
                let to = match to {
                    Some(line) => self.to_real(id, layout.hit(x, layout.lines[line].top, &shown)),
                    None if key == Key::Up => 0,
                    None => text.len(),
                };
                self.move_cursor(id, to, shift);
            }
            Key::Home | Key::End => {
                let start = key == Key::Home;
                let to = if mods.command {
                    if start { 0 } else { text.len() }
                } else if let Some((layout, _)) = self.editor_text(id) {
                    let range = &layout.lines[layout.line_at(self.to_shown(id, cursor))].range;
                    self.to_real(id, if start { range.start } else { range.end })
                } else {
                    0
                };
                self.move_cursor(id, to, shift);
            }
            Key::Backspace | Key::Delete if self.can_edit(id) => {
                let range = if !selection.is_empty() {
                    selection
                } else {
                    let to = jump(key == Key::Delete);
                    cursor.min(to)..cursor.max(to)
                };
                self.replace(id, range, "", false);
            }
            Key::Enter if self.is_multiline(id) && self.can_edit(id) => {
                self.replace(id, selection, "\n", false);
            }
            Key::SelectAll => self.select_all(id),
            Key::Copy | Key::Cut => {
                if password || selection.is_empty() {
                    return true;
                }
                self.input.clipboard.set(&text[selection.clone()]);
                if key == Key::Cut && self.can_edit(id) {
                    self.replace(id, selection, "", false);
                }
            }
            Key::Paste if self.can_edit(id) => {
                if let Some(text) = self.input.clipboard.get() {
                    self.replace(id, selection, &text, false);
                }
            }
            // Пробел придёт отдельно как набранный текст.
            Key::Space => {}
            _ => return self.edit_shortcut(id, name, mods),
        }
        true
    }

    /// Отмена и возврат: Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z.
    pub(crate) fn edit_shortcut(&mut self, id: NodeId, name: &str, mods: Modifiers) -> bool {
        if !mods.command || !self.can_edit(id) {
            return false;
        }
        match name {
            "Z" => self.history(id, !mods.shift),
            "Y" => self.history(id, false),
            _ => return self.format_shortcut(id, name),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_steps() {
        let text = "раз, два";
        assert_eq!(word(text, 0, true), "раз, ".len());
        assert_eq!(word(text, text.len(), false), "раз, ".len());
        assert_eq!(word(text, "раз, ".len(), false), 0);
        // Флаг — два знака Юникода, но один шаг.
        assert_eq!(step("🇷🇺а", 0, true), "🇷🇺".len());
    }
}
