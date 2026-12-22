//! Дата без времени: для `Calendar` и `DatePicker`.

use std::fmt;

use crate::data::{Bindable, Data, FromData, Seg};

/// День по григорианскому календарю. В разметке и в модели — `2026-12-31`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

pub(crate) const MONTHS: [&str; 12] = [
    "Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь",
    "Ноябрь", "Декабрь",
];

fn days_in(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Date {
    /// `None` — такого дня нет.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        let valid = (1..=9999).contains(&year) && (1..=12).contains(&month) && day >= 1 && day <= days_in(year, month);
        valid.then_some(Self { year, month, day })
    }

    /// Сегодня по часам этого компьютера.
    pub fn today() -> Self {
        let (year, month, day) = local_day();
        Self::new(year, month, day).unwrap_or(Self { year: 2000, month: 1, day: 1 })
    }

    pub fn year(&self) -> i32 {
        self.year
    }

    pub fn month(&self) -> u8 {
        self.month
    }

    pub fn day(&self) -> u8 {
        self.day
    }

    /// Дней от 1 января 1970 года.
    fn number(&self) -> i64 {
        // Год начинается с марта: високосный день оказывается последним.
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let m = (i64::from(self.month) + 9) % 12;
        let era = y.div_euclid(400);
        let of_era = y - era * 400;
        let of_year = (153 * m + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }

    fn from_number(days: i64) -> Self {
        let days = days + 719_468;
        let era = days.div_euclid(146_097);
        let of_era = days - era * 146_097;
        let y = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * y + y / 4 - y / 100);
        let m = (5 * of_year + 2) / 153;
        let day = (of_year - (153 * m + 2) / 5 + 1) as u8;
        let month = if m < 10 { m + 3 } else { m - 9 } as u8;
        Self { year: (y + era * 400 + i64::from(month <= 2)) as i32, month, day }
    }

    /// Через столько дней; меньше нуля — раньше.
    pub fn add_days(&self, days: i64) -> Self {
        Self::from_number(self.number() + days)
    }

    /// Через столько месяцев; лишние дни отбрасываются: 31 января + 1 = 28 февраля.
    pub fn add_months(&self, months: i32) -> Self {
        let all = self.year * 12 + i32::from(self.month) - 1 + months;
        let (year, month) = (all.div_euclid(12).clamp(1, 9999), all.rem_euclid(12) as u8 + 1);
        Self { year, month, day: self.day.min(days_in(year, month)) }
    }

    /// Дней от `other` до этого.
    pub fn days_since(&self, other: Date) -> i64 {
        self.number() - other.number()
    }

    /// День недели: 0 — понедельник, 6 — воскресенье.
    pub fn weekday(&self) -> u8 {
        (self.number() + 3).rem_euclid(7) as u8
    }

    /// `2026-12-31` или `31.12.2026`.
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.trim().split(['-', '.', '/']).collect();
        let [a, b, c] = parts[..] else { return None };
        let (y, m, d) = if a.len() == 4 { (a, b, c) } else { (c, b, a) };
        Self::new(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)
    }

    /// Как дату пишут на экране: `31.12.2026`.
    pub fn shown(&self) -> String {
        format!("{:02}.{:02}.{:04}", self.day, self.month, self.year)
    }
}

impl Default for Date {
    /// Сегодня.
    fn default() -> Self {
        Self::today()
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl From<Date> for Data {
    fn from(date: Date) -> Self {
        Data::Text(date.to_string().into())
    }
}

impl FromData for Date {
    fn from_data(data: &Data) -> Option<Self> {
        match data {
            Data::Text(text) => Date::parse(text),
            _ => None,
        }
    }
}

impl Bindable for Date {
    fn get(&self, path: &[Seg]) -> Option<Data> {
        path.is_empty().then(|| (*self).into())
    }

    fn set(&mut self, path: &[Seg], value: Data) -> bool {
        match Date::from_data(&value) {
            Some(date) if path.is_empty() => {
                *self = date;
                true
            }
            _ => false,
        }
    }
}

#[cfg(windows)]
fn local_day() -> (i32, u8, u8) {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut now = SYSTEMTIME::default();
    // SAFETY: функция только заполняет переданную структуру.
    unsafe { GetLocalTime(&mut now) };
    (i32::from(now.wYear), now.wMonth as u8, now.wDay as u8)
}

/// FossAi: часы системы и часовой пояс из «Параметров».
#[cfg(target_os = "freeos")]
fn local_day() -> (i32, u8, u8) {
    let utc = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let local = utc + i64::from(rustforms_platform::fossai::tz_offset_minutes()) * 60;
    // Дни от 1970-01-01 в григорианскую дату (Howard Hinnant, `civil_from_days`).
    let z = local.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

#[cfg(all(unix, not(target_os = "freeos")))]
fn local_day() -> (i32, u8, u8) {
    // SAFETY: обе структуры свои, указатели живут до конца вызова; нулевая tm допустима.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return (2000, 1, 1);
        }
        (tm.tm_year + 1900, tm.tm_mon as u8 + 1, tm.tm_mday as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_count_correctly() {
        let d = |y, m, day| Date::new(y, m, day).unwrap();
        assert_eq!(d(2026, 12, 22).weekday(), 1);
        assert_eq!(d(2024, 2, 28).add_days(2), d(2024, 3, 1));
        assert_eq!(d(2026, 1, 1).add_days(-1), d(2025, 12, 31));
        assert_eq!(d(2026, 1, 31).add_months(1), d(2026, 2, 28));
        assert_eq!(d(2026, 1, 31).add_months(-2), d(2025, 11, 30));
        assert_eq!(d(2026, 12, 31).days_since(d(2026, 1, 1)), 364);
        assert_eq!(Date::parse("31.12.2026"), Date::parse("2026-12-31"));
        assert!(Date::new(2026, 2, 29).is_none() && Date::parse("сегодня").is_none());
        for n in (-800_000..800_000).step_by(997) {
            assert_eq!(Date::from_number(n).number(), n);
        }
        let mut maybe = Some(d(2026, 5, 9));
        assert!(maybe.set(&[], "".into()) && maybe.is_none());
        assert!(Date::today().year() >= 2026);
    }
}
