use std::time::Duration;

use rustxaml::{TimerId, prelude::*};

#[derive(Default, ViewModel)]
pub struct Person {
    name: String,
    role: String,
    initials: String,
    online: bool,
}

#[derive(Default, ViewModel)]
pub struct GalleryModel {
    page: i32,
    clicks: i32,
    volume: f32,
    progress: f32,
    running: bool,
    name: String,
    email: String,
    notify: bool,
    people: Vec<Person>,
    person: i32,
    numbers: Vec<String>,
}

#[commands]
impl GalleryModel {
    fn count(&mut self) {
        self.clicks += 1;
    }

    #[computed]
    fn greeting(&self) -> String {
        if self.name.is_empty() { "Как вас зовут?".into() } else { format!("Здравствуйте, {}!", self.name) }
    }

    #[computed]
    fn email_ok(&self) -> bool {
        self.email.is_empty() || self.email.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.'))
    }
}

#[xaml("main_window.xaml")]
pub struct MainWindow {
    vm: GalleryModel,
    timer: Option<TimerId>,
}

impl MainWindow {
    fn window_loaded(&mut self, _e: &RoutedArgs) {
        let person = |name: &str, role: &str, online| Person {
            name: name.into(),
            role: role.into(),
            initials: name.split(' ').filter_map(|w| w.chars().next()).collect(),
            online,
        };
        self.vm.people = vec![
            person("Анна Смирнова", "Дизайнер", true),
            person("Иван Петров", "Разработчик", false),
            person("Мария Кузнецова", "Тестирование", true),
            person("Олег Васильев", "Поддержка", false),
        ];
        self.vm.numbers = (1..=100_000).map(|i| format!("Строка {i}")).collect();
        self.vm.volume = 40.0;
        self.vm.notify = true;
        // Переключатель показывает тему, с которой окно открылось.
        self.dark_switch.set_on(self.window.is_dark());
    }

    fn theme_toggled(&mut self, _e: &RoutedArgs) {
        let theme = if self.dark_switch.is_on() { Theme::Dark } else { Theme::Light };
        self.window.set_theme(theme);
    }

    fn start_click(&mut self, _e: &RoutedArgs) {
        if let Some(timer) = self.timer.take() {
            self.window.stop(timer);
        }
        self.vm.progress = 0.0;
        self.vm.running = true;
        self.timer = Some(self.window.every(Duration::from_millis(30), |me: &mut MainWindow| {
            me.vm.progress += 1.0;
            if me.vm.progress >= 100.0 {
                me.vm.running = false;
                if let Some(timer) = me.timer.take() {
                    me.window.stop(timer);
                }
            }
        }));
    }
}
