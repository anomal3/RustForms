#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rustxaml::prelude::*;

#[derive(Default, ViewModel)]
pub struct Browser {
    address: String,
    status: String,
}

#[xaml("main_window.xaml")]
pub struct MainWindow {
    vm: Browser,
}

impl MainWindow {
    fn opened(&mut self, _e: &RoutedArgs) {
        // Файл можно передать программе: xaml-web видео.mp4
        if let Some(file) = std::env::args().nth(1) {
            self.video.set_source(file);
        }
        self.page.set_html(
            "<body style='font:16px sans-serif'><h2>Страница внутри окна</h2>\
             <button onclick='window.ipc.postMessage(\"Привет от страницы\")'>Написать программе</button></body>",
        );
    }

    fn go(&mut self, _e: &RoutedArgs) {
        let typed = self.vm.address.trim();
        if !typed.is_empty() {
            let url = if typed.contains("://") { typed.to_owned() } else { format!("https://{typed}") };
            self.page.navigate(url);
        }
    }

    fn page_loaded(&mut self, e: &RoutedArgs) {
        self.vm.status = format!("Открыто: {}", e.text());
    }

    fn page_says(&mut self, e: &RoutedArgs) {
        self.vm.status = e.text().to_owned();
    }

    fn play(&mut self, _e: &RoutedArgs) {
        self.video.play();
    }

    fn pause(&mut self, _e: &RoutedArgs) {
        self.video.pause();
    }

    fn video_state(&mut self, _e: &RoutedArgs) {
        self.vm.status = "Видео готово".into();
    }

    fn video_failed(&mut self, _e: &RoutedArgs) {
        self.vm.status = "Видео не открылось".into();
    }
}

fn main() -> Result<(), rustxaml::RunError> {
    App::new().run(MainWindow::load())
}
