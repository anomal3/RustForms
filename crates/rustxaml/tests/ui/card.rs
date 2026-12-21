use rustxaml::prelude::*;

#[xaml("card.xaml")]
pub struct Card {
    taps: i32,
}

impl Card {
    fn tapped(&mut self, _e: &RoutedArgs) {
        self.taps += 1;
        self.count.set_text(self.taps.to_string());
    }
}
