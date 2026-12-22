/// Системный буфер обмена; без него (тесты, нет доступа) — внутренний.
#[derive(Default)]
pub struct Clipboard {
    #[cfg(not(target_os = "freeos"))]
    system: Option<arboard::Clipboard>,
    /// FossAi: буфер системы подключён (вызов `SYS_CLIPBOARD`).
    #[cfg(target_os = "freeos")]
    system: bool,
    local: String,
}

impl Clipboard {
    /// Подключает буфер системы; до этого вызова текст хранится внутри программы.
    pub fn connect(&mut self) {
        #[cfg(not(target_os = "freeos"))]
        {
            self.system = arboard::Clipboard::new().ok();
        }
        #[cfg(target_os = "freeos")]
        {
            self.system = true;
        }
    }

    #[cfg(not(target_os = "freeos"))]
    pub fn get(&mut self) -> Option<String> {
        match &mut self.system {
            Some(system) => system.get_text().ok(),
            None => Some(self.local.clone()),
        }
    }

    #[cfg(not(target_os = "freeos"))]
    pub fn set(&mut self, text: &str) {
        match &mut self.system {
            Some(system) => {
                // Занятый другим приложением буфер не должен ронять программу.
                let _ = system.set_text(text);
            }
            None => self.local = text.to_owned(),
        }
    }

    #[cfg(target_os = "freeos")]
    pub fn get(&mut self) -> Option<String> {
        if self.system { crate::fossai::clipboard_get() } else { Some(self.local.clone()) }
    }

    #[cfg(target_os = "freeos")]
    pub fn set(&mut self, text: &str) {
        if self.system {
            crate::fossai::clipboard_set(text);
        } else {
            self.local = text.to_owned();
        }
    }
}
