//! Дерево: выбор веток и клавиши.

use rustforms_platform::input::Key;
use rustxaml_markup::schema::{Event, T, p};

use crate::tree::{NodeId, Tree};

impl Tree {
    /// Дерево, в котором находится ветка.
    pub(crate) fn tree_of(&self, item: NodeId) -> Option<NodeId> {
        self.ancestors(item).find(|&n| self[n].ty == T::TreeView)
    }

    /// Выбрана новая ветка: прежняя отпускается.
    pub(crate) fn branch_selected(&mut self, item: NodeId) {
        let Some(view) = self.tree_of(item) else { return };
        for other in self.subtree(view) {
            if other != item && self[other].ty == T::TreeViewItem && self.flag(other, p::IsSelected) {
                self.set(other, p::IsSelected, false);
            }
        }
        self.notify(Event::SelectionChanged, view);
    }

    pub(crate) fn selected_branch(&self, view: NodeId) -> Option<NodeId> {
        self.subtree(view)
            .into_iter()
            .find(|&n| self[n].ty == T::TreeViewItem && self.flag(n, p::IsSelected))
    }

    /// Номера ветки на каждом уровне: `[2, 0]` — первая внутри третьей.
    pub(crate) fn branch_path(&self, item: NodeId) -> Vec<usize> {
        let mut path = Vec::new();
        let mut at = item;
        while let Some((owner, index)) = self.row_of(at) {
            path.push(index);
            if self[owner].ty != T::TreeViewItem {
                break;
            }
            at = owner;
        }
        path.reverse();
        path
    }

    /// Созданные ветки первого уровня внутри дерева или ветки.
    fn branches(&self, owner: NodeId) -> Vec<NodeId> {
        let presenter = self.presenter_of(owner);
        let made = presenter.and_then(|q| self.rows(q)).map(|r| r.made.as_slice()).unwrap_or_default();
        made.iter().map(|r| r.1).filter(|&n| self[n].ty == T::TreeViewItem).collect()
    }

    /// Ветка по номерам; закрытые по пути раскрываются.
    pub(crate) fn branch_at(&mut self, view: NodeId, path: &[usize]) -> Option<NodeId> {
        let mut at = view;
        for &index in path {
            if self[at].ty == T::TreeViewItem && !self.flag(at, p::IsExpanded) {
                self.set(at, p::IsExpanded, true);
                self.layout();
            }
            at = *self.branches(at).get(index)?;
        }
        (at != view).then_some(at)
    }

    /// Все видимые ветки сверху вниз.
    fn visible_branches(&self, owner: NodeId, out: &mut Vec<NodeId>) {
        for item in self.branches(owner) {
            if self.option(item, p::Visibility) != 0 {
                continue;
            }
            out.push(item);
            if self.flag(item, p::IsExpanded) {
                self.visible_branches(item, out);
            }
        }
    }

    pub(crate) fn select_branch(&mut self, item: NodeId) {
        self.set(item, p::IsSelected, true);
        let header = self.part(item, "Row").unwrap_or(item);
        self.reveal(header);
    }

    pub(crate) fn toggle_branch(&mut self, item: NodeId) {
        if self.flag(item, p::HasItems) {
            let open = !self.flag(item, p::IsExpanded);
            self.set(item, p::IsExpanded, open);
        }
    }

    pub(crate) fn tree_key(&mut self, view: NodeId, key: Option<Key>, name: &str) {
        let mut all = Vec::new();
        self.visible_branches(view, &mut all);
        let Some(last) = all.len().checked_sub(1) else { return };
        let item = self.selected_branch(view);
        let Some((item, at)) = item.and_then(|i| Some((i, all.iter().position(|&n| n == i)?))) else {
            return self.select_branch(all[0]);
        };
        let open = self.flag(item, p::HasItems) && self.flag(item, p::IsExpanded);
        let to = match (key, name) {
            (Some(Key::Up), _) => at.saturating_sub(1),
            (Some(Key::Down), _) => at + 1,
            (Some(Key::Home), _) => 0,
            (Some(Key::End), _) => last,
            (_, "PageUp") => at.saturating_sub(8),
            (_, "PageDown") => at + 8,
            (Some(Key::Right), _) if open => at + 1,
            (Some(Key::Right), _) | (Some(Key::Enter), _) => return self.toggle_branch(item),
            (Some(Key::Left), _) if open => return self.toggle_branch(item),
            (Some(Key::Left), _) => match self.row_of(item) {
                Some((outer, _)) if self[outer].ty == T::TreeViewItem => {
                    return self.select_branch(outer);
                }
                _ => return,
            },
            _ => return,
        };
        self.select_branch(all[to.min(last)]);
    }
}
