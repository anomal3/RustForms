//! Список задач: всё через привязки и команды, без обращения к элементам.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rustxaml::prelude::*;

#[derive(Default, ViewModel)]
struct Task {
    title: String,
    done: bool,
}

#[derive(Default, ViewModel)]
struct TodoModel {
    new_title: String,
    tasks: Vec<Task>,
}

#[commands]
impl TodoModel {
    fn add(&mut self) {
        let title = std::mem::take(&mut self.new_title).trim().to_owned();
        self.tasks.push(Task { title, done: false });
    }

    fn can_add(&self) -> bool {
        !self.new_title.trim().is_empty()
    }

    fn remove(&mut self, index: usize) {
        self.tasks.remove(index);
    }

    fn clear_done(&mut self) {
        self.tasks.retain(|t| !t.done);
    }

    fn can_clear_done(&self) -> bool {
        self.tasks.iter().any(|t| t.done)
    }

    #[computed]
    fn left(&self) -> String {
        match self.tasks.iter().filter(|t| !t.done).count() {
            0 if self.tasks.is_empty() => "Задач пока нет".into(),
            0 => "Всё сделано!".into(),
            n => format!("Осталось: {n}"),
        }
    }
}

#[xaml("todo_window.xaml")]
struct TodoWindow {
    vm: TodoModel,
}

impl TodoWindow {
    /// Enter в поле добавляет задачу.
    fn title_key(&mut self, e: &RoutedArgs) {
        if e.key() == Some(Key::Enter) && self.vm.can_add() {
            self.vm.add();
        }
    }
}

fn main() -> Result<(), rustxaml::RunError> {
    App::new().run(TodoWindow::load())
}
