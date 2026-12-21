//! Окно целиком: разметка, привязки, события, команды, списки, свои контролы.

#[path = "ui/card.rs"]
mod card;
#[path = "ui/main_window.rs"]
mod main_window;

use main_window::{MainWindow, Task};
use rustxaml::{Backend, Element, Host, Key, Modifiers};

fn center(e: &Element) -> (f32, f32) {
    let at = e.window_position();
    (at.x + e.width() / 2.0, at.y + e.height() / 2.0)
}

fn click(host: &mut Host, name: &str) {
    let (x, y) = center(&host.element(name));
    assert!(host.element(name).width() > 0.0, "{name} не виден");
    host.click(x, y);
}

fn host() -> Host {
    let mut window = MainWindow::load();
    window.vm.name = "Мир".into();
    window.vm.age = 7;
    window.vm.tasks = vec![Task { title: "Первая".into() }, Task { title: "Вторая".into() }];
    Host::new(window)
}

fn text(host: &Host, name: &str) -> String {
    host.element(name).get("Text").shown()
}

fn snapshot(host: &mut Host, name: &str) {
    if let Ok(dir) = std::env::var("RUSTXAML_SNAPSHOT") {
        host.resize(host.element("hello").window_position().x.max(480.0), 420.0, 1.5);
        std::fs::write(format!("{dir}/{name}.png"), host.render(Backend::Cpu).to_png()).unwrap();
    }
}

#[test]
fn model_reaches_the_screen_and_back() {
    let mut host = host();
    assert_eq!(host.warnings(), Vec::<String>::new());
    assert_eq!(text(&host, "name_box"), "Мир");
    assert_eq!(text(&host, "total"), "Всего: 2");

    // Печать в поле меняет модель.
    click(&mut host, "name_box");
    host.key_down(Some(Key::End), "End");
    host.text_input("!");
    assert_eq!(host.window::<MainWindow>().vm.name, "Мир!");

    // Обработчик меняет модель, экран обновляется сам.
    click(&mut host, "save");
    assert_eq!(text(&host, "hello"), "Привет, Мир!!");
    assert_eq!(text(&host, "name_box"), "");
    assert_eq!(host.window::<MainWindow>().vm.name, "");
    snapshot(&mut host, "window");
}

#[test]
fn wrong_input_is_marked_and_does_not_reach_the_model() {
    let mut host = host();
    click(&mut host, "age_box");
    host.set_modifiers(Modifiers { shift: false, command: true });
    host.key_down(Some(Key::SelectAll), "A");
    host.set_modifiers(Modifiers::default());
    host.text_input("1");
    host.text_input("x");
    assert_eq!(host.window::<MainWindow>().vm.age, 1);
    assert_eq!(text(&host, "age_box"), "1x");
    assert!(host.element("age_box").get("HasError").is_on());
    host.key_down(Some(Key::Backspace), "Backspace");
    host.text_input("2");
    assert_eq!(host.window::<MainWindow>().vm.age, 12);
    assert!(!host.element("age_box").get("HasError").is_on());
}

#[test]
fn commands_lists_and_enabled_state() {
    let mut host = host();
    assert_eq!(host.made_rows("tasks"), 2);
    // Без согласия команда недоступна.
    assert!(!host.element("add").is_enabled());
    click(&mut host, "add");
    assert_eq!(host.window::<MainWindow>().vm.tasks.len(), 2);
    click(&mut host, "agree");
    assert!(host.window::<MainWindow>().vm.agree && host.element("add").is_enabled());
    click(&mut host, "add");
    assert_eq!(text(&host, "total"), "Всего: 3");
    assert_eq!(host.made_rows("tasks"), 3);

    // Кнопка внутри строки удаляет именно эту строку.
    let list = host.element("tasks");
    let (at, width) = (list.window_position(), list.width());
    host.click(at.x + width - 35.0, at.y + 22.0);
    let left: Vec<String> =
        host.window::<MainWindow>().vm.tasks.iter().map(|t| t.title.clone()).collect();
    assert_eq!(left, ["Вторая", "Новая 3"]);
    assert_eq!(host.made_rows("tasks"), 2);
}

#[test]
fn own_control_has_its_own_code_and_properties() {
    let mut host = host();
    let (x, y) = center(&host.element("first"));
    host.click(x, y);
    host.click(x, y);
    let shot = host.element("first");
    assert_eq!(shot.get("Title").shown(), "Мир");
    assert_eq!(shot.shown_text(), "Мир 2");
}

#[test]
fn keyboard_moves_focus_and_presses() {
    let mut host = host();
    host.key_down(Some(Key::Tab), "Tab");
    assert!(host.element("name_box").is_focused());
    host.key_down(Some(Key::Tab), "Tab");
    host.key_down(Some(Key::Tab), "Tab");
    assert!(host.element("save").is_focused());
    host.key_down(Some(Key::Space), "Space");
    assert_eq!(text(&host, "hello"), "Привет, Мир!");
    // Недоступная кнопка пропускается.
    host.key_down(Some(Key::Tab), "Tab");
    assert!(host.element("agree").is_focused());
}

#[test]
fn long_list_creates_only_visible_rows() {
    let mut host = host();
    host.window::<MainWindow>().vm.tasks =
        (0..100_000).map(|i| Task { title: format!("Задача {i}") }).collect();
    host.tick(0.1);
    assert!(host.made_rows("tasks") < 20, "{}", host.made_rows("tasks"));
    let (x, y) = center(&host.element("tasks"));
    host.mouse_move(x, y);
    host.wheel(-3000.0);
    assert!(host.made_rows("tasks") < 20);
    assert!(host.element("tasks").shown_text().contains("Задача 1"));
    host.element("tasks").set("SelectedIndex", 99_999);
    host.tick(0.2);
}
