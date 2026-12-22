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
pub struct Good {
    name: String,
    count: u32,
    price: f64,
    ordered: bool,
}

#[derive(Default, ViewModel)]
pub struct Folder {
    title: String,
    open: bool,
    inner: Vec<Folder>,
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
    goods: Vec<Good>,
    folders: Vec<Folder>,
    chosen: String,
    day: Date,
    time: String,
    city: String,
    cities: Vec<String>,
    color: String,
    note: String,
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
    fn total(&self) -> f64 {
        self.goods.iter().map(|g| f64::from(g.count) * g.price).sum()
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
        let goods = ["Клавиатура", "Мышь", "Монитор", "Наушники", "Камера", "Коврик", "Кабель", "Колонка"];
        self.vm.goods = (0..500u32)
            .map(|i| Good {
                name: format!("{} {}", goods[i as usize % goods.len()], i + 1),
                count: i * 37 % 101,
                price: 190.0 + f64::from(i * 7919 % 9000),
                ordered: i % 3 == 0,
            })
            .collect();
        let folder = |title: &str, inner: Vec<Folder>| Folder { title: title.into(), open: !inner.is_empty(), inner };
        self.vm.folders = vec![
            folder("src", vec![folder("main.rs", vec![]), folder("theme", vec![folder("colors.xaml", vec![]), folder("controls.xaml", vec![])])]),
            folder("Cargo.toml", vec![]),
            folder("README.md", vec![]),
        ];
        self.vm.chosen = "пока ничего".into();
        self.vm.time = "09:30".into();
        self.vm.city = "Москва".into();
        self.vm.cities = ["Москва", "Минск", "Мурманск", "Казань", "Самара"].map(String::from).to_vec();
        self.vm.color = "#FF6B4FD8".into();
        self.vm.note = "Выделите слово и нажмите <b>Ж</b> или Ctrl+B. <i>Оформление</i> хранится <u>прямо в строке</u> модели.".into();
        self.vm.volume = 40.0;
        self.vm.notify = true;
        // Переключатель показывает тему, с которой окно открылось.
        self.dark_switch.set_on(self.window.is_dark());
    }

    /// Сумма пересчитается сама: она вычисляемая.
    fn goods_changed(&mut self, _e: &RoutedArgs) {}

    fn delete_good(&mut self, _e: &RoutedArgs) {
        // Номер — в данных модели, как бы таблица ни была отсортирована.
        for index in self.goods.selected_indices().into_iter().rev() {
            self.vm.goods.remove(index);
        }
    }

    fn bold_click(&mut self, _e: &RoutedArgs) {
        self.note.toggle_bold();
    }

    fn italic_click(&mut self, _e: &RoutedArgs) {
        self.note.toggle_italic();
    }

    fn underline_click(&mut self, _e: &RoutedArgs) {
        self.note.toggle_underline();
    }

    fn bigger_click(&mut self, _e: &RoutedArgs) {
        self.note.format(|f| f.size = Some((f.size.unwrap_or(14.0) + 4.0).min(48.0)));
    }

    fn red_click(&mut self, _e: &RoutedArgs) {
        self.note.format(|f| f.color = Some(0xFFD1_3438));
    }

    fn ask_click(&mut self, _e: &RoutedArgs) {
        self.ask.show();
    }

    fn saved(&mut self, _e: &RoutedArgs) {
        self.info.set("Message", "Изменения сохранены.");
        self.info.set("IsOpen", true);
    }

    fn pane_click(&mut self, _e: &RoutedArgs) {
        let open = self.side.get("IsPaneOpen").is_on();
        self.side.set("IsPaneOpen", !open);
    }

    fn menu_click(&mut self, e: &RoutedArgs) {
        self.vm.chosen = e.sender().get("Header").shown();
    }

    fn folder_chosen(&mut self, _e: &RoutedArgs) {
        self.vm.chosen = self.tree.selected_text();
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
