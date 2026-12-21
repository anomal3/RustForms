#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod main_window;

use main_window::MainWindow;
use rustxaml::{App, resources};

fn main() -> Result<(), rustxaml::RunError> {
    App::new().resources(resources!("app.xaml")).run(MainWindow::load())
}
