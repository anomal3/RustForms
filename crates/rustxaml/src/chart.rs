//! Живой график `Chart`: значения из модели, плавный сдвиг, картинка для кадра.

use std::rc::Rc;

use rustxaml_markup::schema::{T, p};
use rustxaml_render::{Chart, ChartStyle, Color, Image, Rect, Scene};

use crate::{
    controls::State,
    tree::{NodeId, Tree},
};

/// Чаще картинку не сдвигать: глазу хватает, а процессору это главная цена графика.
const STEP: f64 = 0.12;

pub(crate) struct Live {
    chart: Chart,
    /// Что уже показано: значения, их число и верх шкалы.
    fed: (Rc<str>, f32, f32),
    /// Когда пришло последнее значение.
    came: f64,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Chart({:?})", self.chart.size())
    }
}

/// Картинка, которая встала на место прежней (её номер).
pub(crate) type Moved = (u64, Rc<Image>);

impl Tree {
    fn chart_style(&self, id: NodeId) -> ChartStyle {
        let color = |prop| match self.get(id, prop).brush(Rect::default()) {
            Some(rustxaml_render::Brush::Solid(c)) => c,
            _ => Color::rgba(0, 0, 0, 0),
        };
        ChartStyle {
            back: color(p::Background),
            fill: color(p::Fill),
            line: color(p::Stroke),
            thickness: self.number(id, p::StrokeThickness) * self.scale,
            grid: color(p::ChartGridBrush),
            rows: self.number(id, p::ChartGridRows).max(0.0) as u32,
            every: self.number(id, p::ChartGridEvery).max(0.0) as u32,
        }
    }

    /// Приводит график к значениям модели и времени. `true` - картинка сменилась.
    fn live_chart(&mut self, id: NodeId, restyle: bool) -> bool {
        let r = self[id].rect;
        let size = ((r.width * self.scale).round().max(1.0) as u32, (r.height * self.scale).round().max(1.0) as u32);
        let look = (restyle || matches!(self[id].state, State::Chart(None)))
            .then(|| (self.chart_style(id), self.number(id, p::ChartPoints).clamp(2.0, 100_000.0) as u32));
        let given = (self.text(id, p::ChartValues), self.number(id, p::ChartCount), self.number(id, p::ChartTop));
        let period = f64::from(self.number(id, p::ChartPeriod));
        let time = self.time;
        let State::Chart(state) = &mut self[id].state else { return false };
        // Другой размер, цвета темы или число точек - график заново.
        if let Some((style, points)) = look
            && state.as_ref().is_none_or(|l| l.chart.size() != size || l.chart.look() != (style, points))
        {
            // Прежний ряд виден сразу, без разгона от левого края.
            *state = Some(Box::new(Live { chart: Chart::new(size, style, points), fed: ("".into(), f32::NAN, 0.0), came: time - period }));
        }
        let Some(live) = state else { return false };
        if live.fed != given {
            if live.fed.1 < given.1 {
                live.came = time;
            }
            let values = given.0.split_ascii_whitespace().map(|v| v.parse().unwrap_or(0.0)).collect();
            live.chart.feed(values, given.1.max(0.0) as u64, given.2);
            live.fed = given;
        }
        let part = if period > 0.0 { ((time - live.came) / period).clamp(0.0, 1.0) } else { 1.0 };
        live.chart.advance(f64::from(live.fed.1) - 1.0 + part)
    }

    /// Сдвигает видимые графики к времени `time`: только картинки, без привязок, раскладки и
    /// сборки кадра. Ответ - какие картинки кадра чем заменить.
    pub(crate) fn step_charts(&mut self, time: f64) -> Vec<Moved> {
        if self.charts.is_empty() || !self.charts_fed && time < self.next_chart {
            return Vec::new();
        }
        self.time = self.time.max(time);
        self.charts_fed = false;
        self.next_chart = time + STEP;
        let mut charts = std::mem::take(&mut self.charts);
        charts.retain(|&id| self.exists(id));
        let mut moved = Vec::new();
        for &id in &charts {
            let old = match &self[id].state {
                State::Chart(Some(live)) => live.chart.image().id(),
                _ => continue, // ещё не показан: нарисует кадр
            };
            if !self.is_hidden(id)
                && self.live_chart(id, false)
                && let State::Chart(Some(live)) = &self[id].state
            {
                moved.push((old, live.chart.image().clone()));
            }
        }
        self.charts = charts;
        moved
    }

    /// Когда графикам пора сдвинуться.
    pub(crate) fn chart_wakeup(&self) -> Option<f64> {
        let live = self.charts.iter().any(|&id| {
            self.exists(id) && self.number(id, p::ChartPeriod) > 0.0 && !self.is_hidden(id)
        });
        live.then_some(self.next_chart)
    }

    pub(crate) fn paint_chart(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        debug_assert_eq!(self[id].ty, T::Chart);
        if area.is_empty() {
            return;
        }
        self.live_chart(id, true);
        if let State::Chart(Some(live)) = &self[id].state {
            scene.image(live.chart.image().clone(), area, [0.0; 4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Host, ViewModel, data::Seg, preview::{PreviewOptions, preview}};
    use rustxaml_render::Plane;

    #[derive(Default, ViewModel)]
    struct Model {
        values: String,
        count: f64,
        title: String,
    }

    const TEXT: &str = r##"<Window Width="300" Height="200" xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
      <ScrollViewer x:Name="Area"><StackPanel Margin="10">
        <TextBlock Text="{Binding Title}"/>
        <Border Height="90" BorderThickness="1" BorderBrush="Blue">
          <Chart Values="{Binding Values}" Count="{Binding Count}" Points="20" Period="1" Background="White" Fill="#400000FF" Stroke="Blue" GridBrush="Silver" GridRows="4" GridEvery="5"/>
        </Border>
        <Border Height="150"/>
      </StackPanel></ScrollViewer></Window>"##;

    fn put(host: &mut Host, n: u64) {
        let values: Vec<String> = (n.saturating_sub(24)..=n).map(|i| (i * 31 % 90).to_string()).collect();
        host.edit_model(|m| {
            let _ = m.set(&[Seg::Field("values".into())], values.join(" ").into());
            let _ = m.set(&[Seg::Field("count".into())], (n as f64).into());
        });
        host.settle();
    }

    /// Сдвинутый прямо в кадре график - тот же, что в кадре, собранном заново; надписи
    /// при этом не перерисовываются.
    #[test]
    fn moved_charts_equal_a_new_frame() {
        let options = PreviewOptions { model: Some(Box::new(Model::default())), dark: Some(false), ..Default::default() };
        let mut preview = match preview("w.xaml", |p| (p == "w.xaml").then(|| TEXT.to_owned()), options) {
            Ok(p) => p,
            Err(e) => panic!("{e:?}"),
        };
        let host = &mut preview.host;
        let size = (300u32, 200u32);
        let (mut plane, mut shown) = (Plane::new(), vec![[0u8; 4]; 300 * 200]);
        let (mut moved, mut frames) = (0, 0);
        host.move_charts(0.0, &mut plane, &mut shown, true);
        for step in 0..200u64 {
            let time = step as f64 * 0.25;
            if step % 4 == 0 {
                put(host, step / 4 + 1);
            }
            if step == 90 {
                // График частью ушёл за край области прокрутки.
                {
                    let mut tree = host.tree.borrow_mut();
                    let area = tree.everything().into_iter().find(|&n| tree.scroll(n).is_some()).unwrap();
                    assert!(tree.scroll_by(area, 0.0, 40.0));
                }
                host.settle();
            }
            moved += host.move_charts(time, &mut plane, &mut shown, true).len();
            if host.needs_paint() {
                frames += 1;
                host.draw_into(&mut plane, size, &mut shown, true);
            }
            let mut fresh = vec![[0u8; 4]; 300 * 200];
            host.draw_into(&mut Plane::new(), size, &mut fresh, true);
            assert!(shown == fresh, "шаг {step}");
        }
        assert!(moved > 100 && frames < 10, "сдвигов {moved}, кадров {frames}");
    }
}
