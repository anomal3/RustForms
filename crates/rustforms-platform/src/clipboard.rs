/// Системный буфер обмена; без него (тесты, нет доступа) — внутренний.
#[derive(Default)]
pub struct Clipboard {
    system: Option<arboard::Clipboard>,
    local: String,
}

impl Clipboard {
    /// Подключает буфер системы; до этого вызова текст хранится внутри программы.
    pub fn connect(&mut self) {
        self.system = arboard::Clipboard::new().ok();
    }

    pub fn get(&mut self) -> Option<String> {
        match &mut self.system {
            Some(system) => system.get_text().ok(),
            None => Some(self.local.clone()),
        }
    }

    pub fn set(&mut self, text: &str) {
        match &mut self.system {
            Some(system) => {
                // Занятый другим приложением буфер не должен ронять программу.
                let _ = system.set_text(text);
            }
            None => self.local = text.to_owned(),
        }
    }
}
