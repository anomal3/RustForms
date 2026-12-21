use rustxaml::prelude::*;

#[derive(Default, ViewModel)]
pub struct Task {
    pub title: String,
}

#[derive(Default, ViewModel)]
pub struct MainViewModel {
    pub greeting: String,
    pub name: String,
    pub age: i32,
    pub agree: bool,
    pub tasks: Vec<Task>,
}

#[commands]
impl MainViewModel {
    pub fn add(&mut self) {
        let title = format!("Новая {}", self.tasks.len() + 1);
        self.tasks.push(Task { title });
    }

    pub fn can_add(&self) -> bool {
        self.agree
    }

    pub fn remove(&mut self, index: usize) {
        self.tasks.remove(index);
    }

    #[computed]
    pub fn total(&self) -> usize {
        self.tasks.len()
    }
}

#[xaml("main_window.xaml")]
pub struct MainWindow {
    pub vm: MainViewModel,
}

impl MainWindow {
    fn save_click(&mut self, _e: &RoutedArgs) {
        self.vm.greeting = format!("Привет, {}!", self.vm.name);
        self.name_box.set_text("");
    }
}
