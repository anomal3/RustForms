//! Меню: строка меню, подменю, меню правой кнопки, горячие клавиши.

use rustforms_platform::input::{Key, Modifiers};
use rustxaml_markup::schema::{Event, T, p};
use rustxaml_render::Point;

use crate::{
    events::Details,
    tree::{Level, NodeId, Scope, Tree},
    value::Value,
};

/// Через сколько подменю раскрывается под мышью.
const SUBMENU_DELAY: f64 = 0.25;

/// Сочетание из `InputGestureText`: `Ctrl+Shift+S`.
fn gesture(text: &str) -> Option<(Modifiers, String)> {
    let mut mods = Modifiers::default();
    let mut key = None;
    for part in text.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" => mods.command = true,
            "shift" => mods.shift = true,
            "" | "alt" | "win" => return None,
            _ if key.is_some() => return None,
            "del" => key = Some("delete".to_owned()),
            "ins" => key = Some("insert".to_owned()),
            "esc" => key = Some("escape".to_owned()),
            "pgup" => key = Some("pageup".to_owned()),
            "pgdn" | "pgdown" => key = Some("pagedown".to_owned()),
            "left" | "right" | "up" | "down" => key = Some(format!("arrow{}", part.to_ascii_lowercase())),
            other => key = Some(other.to_owned()),
        }
    }
    Some((mods, key?))
}

impl Tree {
    /// Меню правой кнопки внутри этого `Popup`.
    fn context_in(&self, popup: NodeId) -> Option<NodeId> {
        let child = *self.node(popup)?.children.first()?;
        (self.node(child)?.ty == T::ContextMenu).then_some(child)
    }

    /// Чьи пункты показывает `Popup`: пункта с подменю или меню правой кнопки.
    fn menu_in(&self, popup: NodeId) -> Option<NodeId> {
        let owner = self.node(popup)?.scope.templated.filter(|&o| self.exists(o) && self[o].ty == T::MenuItem);
        owner.or_else(|| self.context_in(popup))
    }

    /// Самое верхнее открытое меню.
    fn top_menu(&self) -> Option<NodeId> {
        self.popups.iter().rev().find_map(|&q| self.menu_in(q))
    }

    pub(crate) fn has_menu(&self) -> bool {
        self.top_menu().is_some()
    }

    /// Граница, за которую события меню правой кнопки не выходят.
    pub(crate) fn is_menu_edge(&self, id: NodeId) -> bool {
        self[id].ty == T::ContextMenu
    }

    fn menu_items(&self, owner: NodeId) -> Vec<NodeId> {
        let presenter = self.presenter_of(owner);
        let made = presenter.and_then(|q| self.rows(q)).map(|r| r.made.as_slice()).unwrap_or_default();
        made.iter()
            .map(|r| r.1)
            .filter(|&n| {
                self[n].ty == T::MenuItem && self.is_enabled(n) && self.option(n, p::Visibility) == 0
            })
            .collect()
    }

    /// Закрывает любое всплывающее тем способом, которым оно открыто.
    pub(crate) fn close_popup(&mut self, popup: NodeId) {
        if !self.exists(popup) {
            return;
        }
        if self.context_in(popup).is_some() {
            // Само меню остаётся у своего элемента.
            self.destroy(popup);
            self.highlight(None);
            self.paint_dirty = true;
            return;
        }
        match self[popup].scope.templated.filter(|&o| self.exists(o)) {
            Some(combo) if self.drops_down(combo) => self.open_combo(combo, false),
            Some(item) if self[item].ty == T::MenuItem => self.set(item, p::IsSubmenuOpen, false),
            _ => self.set(popup, p::IsOpen, false),
        }
    }

    pub(crate) fn close_menus(&mut self) {
        for popup in self.popups.clone().into_iter().rev() {
            if self.menu_in(popup).is_some() {
                self.close_popup(popup);
            }
        }
        self.highlight(None);
    }

    pub(crate) fn highlight(&mut self, item: Option<NodeId>) {
        let old = std::mem::replace(&mut self.input.menu_item, item);
        self.input.menu_wait = None;
        if old == item {
            return;
        }
        for (node, on) in [(old, false), (item, true)] {
            if let Some(node) = node.filter(|&n| self.exists(n)) {
                self.put(node, p::IsHighlighted, Level::Local, Value::Bool(on), None);
            }
        }
    }

    /// Закрывает соседние подменю и раскрывает своё.
    pub(crate) fn open_submenu(&mut self, item: NodeId) {
        for popup in self.popups.clone().into_iter().rev() {
            if self.menu_in(popup).is_some_and(|o| o != item) && !self.is_inside(item, popup) {
                self.close_popup(popup);
            }
        }
        if self.flag(item, p::HasItems) && self.is_enabled(item) && !self.flag(item, p::IsSubmenuOpen) {
            self.hide_tooltip();
            self.set(item, p::IsSubmenuOpen, true);
            self.layout_dirty = true;
        }
    }

    /// Мышь перешла на другой пункт или ушла с меню.
    pub(crate) fn menu_hover(&mut self, item: Option<NodeId>) {
        if item == self.input.menu_item {
            return;
        }
        let Some(item) = item else {
            if self.top_menu().is_none() {
                self.highlight(None);
            }
            return;
        };
        if !self.is_enabled(item) {
            return;
        }
        self.highlight(Some(item));
        if !self.flag(item, p::IsTopLevel) {
            self.input.menu_wait = Some((item, self.time + SUBMENU_DELAY));
        } else if let Some((menu, _)) = self.row_of(item)
            && self.menu_items(menu).iter().any(|&n| self.flag(n, p::IsSubmenuOpen))
        {
            // Меню уже раскрыто: соседнее раскрывается без щелчка.
            self.open_submenu(item);
        }
    }

    pub(crate) fn menu_tick(&mut self, time: f64) {
        if let Some((item, at)) = self.input.menu_wait
            && time >= at
        {
            self.input.menu_wait = None;
            if self.exists(item) {
                self.open_submenu(item);
            }
        }
    }

    /// Показывает меню элемента в точке окна.
    fn open_context(&mut self, element: NodeId, menu: NodeId, at: Point) {
        self.close_menus();
        self.hide_tooltip();
        self.input.menu_at = at;
        let scope = Scope { component: self[element].scope.component, templated: None, level: Level::Local };
        self.loading += 1;
        let popup = self.create(T::Popup, Some(element), scope);
        self.put(popup, p::Placement, Level::Local, Value::Enum(5), None);
        self[popup].children.push(menu);
        self[menu].parent = Some(popup);
        self.finish(popup);
        self.loading -= 1;
        self.popups.push(popup);
        self.layout_dirty = true;
        self.emit(Event::Opened, menu, Details::default());
    }

    /// Ближайшее меню правой кнопки у элемента или внешних к нему.
    fn context_of(&self, id: NodeId) -> Option<(NodeId, NodeId)> {
        self.ancestors(id).find_map(|n| match self.get(n, p::ContextMenu) {
            Value::Node(menu) if self.exists(menu) && self[menu].ty == T::ContextMenu && self.is_enabled(n) => {
                Some((n, menu))
            }
            _ => None,
        })
    }

    pub fn right_up(&mut self) {
        let at = self.input.mouse;
        let found = self.hit(at);
        self.hide_tooltip();
        if self.top_menu().is_some() {
            let inside = found.is_some_and(|f| self.popups.iter().any(|&q| self.is_inside(f, q)));
            if inside {
                return;
            }
            self.close_menus();
        }
        let Some(id) = found else { return };
        // Меню относится к строке под мышью, поэтому она выбирается.
        let row = self.ancestors(id).find(|&n| self[n].ty.is(T::ListBoxItem) || self[n].ty == T::TreeViewItem);
        if let Some(row) = row.filter(|&r| self.is_enabled(r)) {
            match self[row].ty {
                T::TreeViewItem => self.set(row, p::IsSelected, true),
                T::ComboBoxItem | T::TabItem => {}
                _ => {
                    if let Some((owner, index)) = self.row_of(row)
                        && !self.is_chosen(owner, index)
                    {
                        self.choose_rows(owner, vec![index], Some(index));
                    }
                }
            }
        }
        self.emit(Event::RightTapped, id, Details { position: at, modifiers: self.input.modifiers, ..Details::default() });
        if let Some((element, menu)) = self.context_of(id) {
            self.open_context(element, menu, at);
        }
    }

    /// Клавиша при открытом меню; `true` — меню её забрало.
    pub(crate) fn menu_key(&mut self, key: Option<Key>, name: &str) -> bool {
        let mods = self.input.modifiers;
        let Some(menu) = self.top_menu() else {
            if name == "ContextMenu" || (name == "F10" && mods.shift) {
                let Some(focus) = self.input.focus.or(self.root) else { return false };
                let Some((element, menu)) = self.context_of(focus) else { return false };
                let rect = self.window_rect(focus);
                self.open_context(element, menu, Point::new(rect.x + 8.0, rect.y + rect.height.min(32.0)));
                self.layout();
                let first = self.menu_items(menu).first().copied();
                self.highlight(first);
                return true;
            }
            if name == "F10" {
                let bar = self.root.and_then(|r| self.subtree(r).into_iter().find(|&n| self[n].ty == T::Menu));
                let first = bar.and_then(|b| self.menu_items(b).first().copied());
                if let Some(first) = first {
                    self.enter_submenu(first);
                    return true;
                }
            }
            return false;
        };
        let items = self.menu_items(menu);
        let at = self.input.menu_item.and_then(|m| items.iter().position(|&n| n == m));
        let nested = self[menu].ty == T::MenuItem && !self.flag(menu, p::IsTopLevel);
        match key {
            Some(Key::Down | Key::Up) if !items.is_empty() => {
                let count = items.len();
                let next = match (at, key == Some(Key::Down)) {
                    (None, true) => 0,
                    (None, false) => count - 1,
                    (Some(i), true) => (i + 1) % count,
                    (Some(i), false) => (i + count - 1) % count,
                };
                self.highlight(Some(items[next]));
                self.reveal(items[next]);
            }
            Some(Key::Enter | Key::Space) => {
                if let Some(i) = at {
                    if self.flag(items[i], p::HasItems) {
                        self.enter_submenu(items[i]);
                    } else {
                        self.click(items[i]);
                    }
                }
            }
            Some(Key::Right) if at.is_some_and(|i| self.flag(items[i], p::HasItems)) => {
                self.enter_submenu(items[at.expect("проверено выше")]);
            }
            Some(Key::Left | Key::Escape) if nested => {
                self.set(menu, p::IsSubmenuOpen, false);
                self.highlight(Some(menu));
            }
            Some(Key::Left | Key::Right) => self.next_menu(key == Some(Key::Right)),
            Some(Key::Escape) => self.close_menus(),
            Some(Key::Tab) => self.close_menus(),
            _ => {}
        }
        true
    }

    fn enter_submenu(&mut self, item: NodeId) {
        self.open_submenu(item);
        self.layout();
        let first = self.menu_items(item).first().copied();
        self.highlight(first.or(Some(item)));
    }

    /// Соседний пункт строки меню.
    fn next_menu(&mut self, forward: bool) {
        let open = self.popups.iter().find_map(|&q| self.menu_in(q));
        let Some(top) = open.filter(|&o| self.flag(o, p::IsTopLevel)) else { return };
        let Some((bar, _)) = self.row_of(top) else { return };
        let items = self.menu_items(bar);
        let Some(at) = items.iter().position(|&n| n == top) else { return };
        let count = items.len();
        self.enter_submenu(items[if forward { at + 1 } else { at + count - 1 } % count]);
    }

    /// Нажимает пункт, у которого в `InputGestureText` это сочетание.
    pub(crate) fn hotkey(&mut self, key: Option<Key>, name: &str) -> bool {
        let mods = self.input.modifiers;
        if name.is_empty() {
            return false;
        }
        let focus = self.input.focus.filter(|&f| self.exists(f));
        // Поле ввода сначала само разбирается со своими клавишами.
        if focus.is_some_and(|f| self.edit(f).is_some()) {
            let letters = !mods.command && name.chars().count() == 1;
            let own = if self[focus.expect("проверено выше")].ty == T::RichTextBox { &["Z", "Y", "B", "I", "U"][..] } else { &["Z", "Y"] };
            let history = mods.command && own.contains(&name);
            if key.is_some() || letters || history {
                return false;
            }
        }
        let name = name.strip_prefix("Numpad").filter(|n| *n == "Enter").unwrap_or(name);
        let found = self.everything().into_iter().find(|&n| {
            if self[n].ty != T::MenuItem {
                return false;
            }
            let text = self.text(n, p::InputGestureText);
            if text.is_empty() || !gesture(&text).is_some_and(|(m, k)| m == mods && k.eq_ignore_ascii_case(name)) {
                return false;
            }
            // Меню правой кнопки действует на то, что в фокусе.
            let context = self.ancestors(n).find(|&a| self[a].ty == T::ContextMenu);
            let near = context.is_none_or(|c| {
                let owner = self[c].parent;
                owner.is_some_and(|o| self.exists(o) && focus.is_some_and(|f| self.is_inside(f, o) || self.selected_inside(f, o)))
            });
            near && self.is_enabled(n)
                && !self.flag(n, p::HasItems)
                && self.ancestors(n).all(|a| self.option(a, p::Visibility) == 0)
                && self.ancestors(n).last() == self.root
        });
        if let Some(item) = found {
            self.click(item);
        }
        found.is_some()
    }

    /// Фокус у списка, а меню — у его выбранной строки.
    fn selected_inside(&self, list: NodeId, element: NodeId) -> bool {
        self.ancestors(element)
            .take_while(|&n| n != list)
            .any(|n| {
                (self[n].ty.is(T::ListBoxItem) || self[n].ty == T::TreeViewItem) && self.flag(n, p::IsSelected)
            })
            && self.is_inside(element, list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gestures_are_read() {
        let ctrl = Modifiers { command: true, shift: false };
        assert_eq!(gesture("Ctrl+S"), Some((ctrl, "s".into())));
        assert_eq!(gesture("Ctrl + Shift + N"), Some((Modifiers { command: true, shift: true }, "n".into())));
        assert_eq!(gesture("Del"), Some((Modifiers::default(), "delete".into())));
        assert_eq!(gesture("F5"), Some((Modifiers::default(), "f5".into())));
        assert_eq!(gesture("Alt+F4"), None);
        assert_eq!(gesture("Ctrl+"), None);
    }
}
