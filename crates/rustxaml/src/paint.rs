//! Запись кадра: дерево превращается в сцену.

use std::rc::Rc;

use rustxaml_markup::schema::{T, p};
use rustxaml_render::{Brush, Color, Path, Point, Rect, Scene, Transform};

use crate::{
    controls::State,
    input::{BAR_THIN, BAR_WIDE, thumb},
    tree::{NodeId, Tree},
    value::{Value, color},
};

impl Tree {
    /// Рисует окно со всем всплывающим.
    pub fn paint(&mut self) -> Scene {
        self.paint_dirty = false;
        let mut scene = Scene::new();
        if let Some(root) = self.root {
            self.paint_node(root, &mut scene);
        }
        for popup in self.popups.clone() {
            if let Some(&child) = self.node(popup).and_then(|n| n.children.first()) {
                self.paint_node(child, &mut scene);
            }
        }
        scene
    }

    /// Цвет темы по имени ресурса.
    pub(crate) fn theme_color(&self, id: NodeId, key: &str, default: Color) -> Color {
        match self.resource(Some(id), key).and_then(|v| v.brush(Rect::default())) {
            Some(Brush::Solid(c)) => c,
            _ => default,
        }
    }

    fn paint_node(&mut self, id: NodeId, scene: &mut Scene) {
        if self.option(id, p::Visibility) != 0 || self[id].ty == T::Popup {
            return;
        }
        let opacity = self.number(id, p::Opacity);
        if opacity <= 0.0 {
            return;
        }
        let rect = self[id].rect;
        let size = (rect.width, rect.height);
        let area = Rect::new(0.0, 0.0, size.0, size.1);
        scene.push();
        scene.transform(Transform::translate(rect.x, rect.y));
        let origin = match self.get(id, p::RenderTransformOrigin) {
            Value::Point(v) => v,
            _ => [0.5, 0.5],
        };
        if let Some(t) = self.get(id, p::RenderTransform).transform(origin, size) {
            scene.transform(t);
        }
        if opacity < 1.0 {
            scene.opacity(opacity);
        }
        if self.is_box(id) {
            self.paint_box(id, area, scene);
        }
        let ty = self[id].ty;
        if self.flag(id, p::ClipToBounds) || ty == T::ScrollViewer {
            let radii = if self.is_box(id) { self.sides(id, p::CornerRadius) } else { [0.0; 4] };
            scene.clip(area, radii);
        }
        match ty {
            T::TextBlock if !self[id].children.is_empty() => self.paint_inlines(id, area, scene),
            T::TextBlock => self.paint_text(id, area, scene),
            T::TextPresenter => self.paint_editor(id, area, scene),
            T::Image => self.paint_image(id, area, scene),
            T::Rectangle | T::Ellipse => self.paint_shape(id, area, scene),
            T::Path => self.paint_path(id, area, scene),
            T::Chart => self.paint_chart(id, area, scene),
            T::ProgressRing => self.paint_ring(id, area, scene),
            T::ColorSpectrum => self.paint_colors(id, area, scene),
            T::Viewbox => {
                let (k, at) = self.viewbox(id);
                scene.transform(Transform::scale(k.0, k.1).then(&Transform::translate(at.0, at.1)));
                for child in self.painted_children(id) {
                    self.paint_node(child, scene);
                }
            }
            T::DataGridCellsPresenter | T::DataGridColumnHeadersPresenter => {
                let children = self.painted_children(id);
                let (count, edge) = self.frozen_edge(id).unwrap_or((0, 0.0));
                let (fixed, rest) = children.split_at(count.min(children.len()));
                scene.push();
                if count > 0 {
                    scene.clip(Rect::new(edge, 0.0, 1e6, area.height), [0.0; 4]);
                }
                for &child in rest {
                    if !scene.is_clipped_out(self[child].rect) {
                        self.paint_node(child, scene);
                    }
                }
                scene.pop();
                for &child in fixed {
                    self.paint_node(child, scene);
                }
                let line = self.theme_color(id, "DividerStrokeColorDefault", Color::rgba(0, 0, 0, 20));
                if count > 0 {
                    scene.rect(Rect::new(edge - 1.0, 0.0, 1.0, area.height), [0.0; 4], line);
                }
                if ty == T::DataGridColumnHeadersPresenter && let Some(x) = self.reorder_mark(id) {
                    let accent = self.theme_color(id, "AccentFillColorDefaultBrush", line);
                    scene.rect(Rect::new(x - 1.5, 2.0, 3.0, area.height - 4.0), [1.5; 4], accent);
                }
            }
            T::Track if self.is_waiting(id) => self.paint_waiting(id, area, scene),
            _ => {
                for child in self.painted_children(id) {
                    // Далеко прокрученное не рисуется совсем.
                    let r = self[child].rect;
                    let near = Rect::new(r.x - 64.0, r.y - 64.0, r.width + 128.0, r.height + 128.0);
                    if !scene.is_clipped_out(near) {
                        self.paint_node(child, scene);
                    }
                }
            }
        }
        if ty == T::ScrollViewer {
            self.paint_bars(id, area, scene);
        }
        // У вкладок рамка стоит вокруг выбранного заголовка, а не вокруг всей страницы.
        let holder = match ty {
            T::TabItem if self.flag(id, p::IsSelected) => self.row_of(id).map(|r| r.0),
            T::TabControl => None,
            _ => Some(id),
        };
        if holder.is_some_and(|h| self.input.focus == Some(h) && self.flag(h, p::IsKeyboardFocused))
            && self.edit(id).is_none()
        {
            self.paint_focus(id, area, scene);
        }
        scene.pop();
    }

    fn paint_box(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let radii = self.sides(id, p::CornerRadius);
        if let Value::Shadow { x, y, blur, color: c } = self.get(id, p::BoxShadow) {
            let shadow = Rect::new(x, y, area.width, area.height);
            scene.shadow(shadow, radii[0], blur, color(c));
        }
        let sides = self.sides(id, p::BorderThickness);
        // Под окном с фоном системы своего фона нет.
        let see_through = self.backdrop && Some(id) == self.root;
        if !see_through && let Some(brush) = self.get(id, p::Background).brush(area) {
            scene.rect(area, radii, brush);
        }
        if let Some(brush) = self.get(id, p::BorderBrush).brush(area) {
            scene.border(area, radii, sides, brush);
        }
    }

    fn paint_text(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let State::Text { layout: Some(layout), .. } = &self[id].state else { return };
        let layout = layout.clone();
        let pad = self.sides(id, p::Padding);
        let width = area.width - pad[0] - pad[2];
        let Some(brush) = self.get(id, p::Foreground).brush(area) else { return };
        let origin = Point::new(pad[0], pad[1]);
        let line = self.option(id, p::TextDecorations);
        if line != 0 {
            let thick = (self.number(id, p::FontSize) / 14.0).max(1.0).round();
            for l in &layout.lines {
                let y = if line == 1 { l.baseline + 1.0 + thick } else { l.top + l.height / 2.0 + 1.0 };
                let x = origin.x + layout.offset(l, width);
                scene.rect(Rect::new(x, origin.y + y.round(), l.width, thick), [0.0; 4], brush.clone());
            }
        }
        // Текст, который не поместился, обрезается, а не налезает на соседей.
        let overflow = layout.width > width + 1.0 || layout.height > area.height - pad[1] - pad[3] + 1.0;
        if overflow {
            scene.push();
            scene.clip(area, [0.0; 4]);
        }
        scene.text(layout, origin, width, brush);
        if overflow {
            scene.pop();
        }
    }

    fn paint_editor(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let Some(owner) = self.editor_owner(id) else { return };
        let Some((layout, _)) = self.editor_text(owner) else { return };
        let scroll = self.edit(owner).expect("поле ввода").scroll;
        let focused = self.input.focus == Some(owner);
        scene.push();
        // Курсор у самого края должен быть виден целиком.
        scene.clip(Rect::new(-1.0, 0.0, area.width + 2.0, area.height), [0.0; 4]);
        scene.transform(Transform::translate(-scroll.0, -scroll.1));
        if focused && let Some(brush) = self.get(owner, p::SelectionBrush).brush(area) {
            for rect in self.selection_rects(owner, &layout, area.width) {
                scene.rect(rect, [0.0; 4], brush.clone());
            }
        }
        if let Some(brush) = self.get(id, p::Foreground).brush(area) {
            if self[owner].ty == T::RichTextBox {
                let text = self.editor_text(owner).map(|t| t.1).unwrap_or_default();
                self.paint_rich(owner, &layout, &text, area.width, &brush, scene);
            } else {
                scene.text(layout.clone(), Point::default(), area.width, brush.clone());
            }
            if focused {
                self.input.caret_painted = self.caret_shown();
            }
            if focused && self.caret_shown() {
                let caret = self.caret_rect(owner, &layout, area.width);
                let x = (caret.x * self.scale).round() / self.scale;
                scene.rect(Rect { x, ..caret }, [0.0; 4], brush);
            }
        }
        scene.pop();
    }

    fn paint_image(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let Some(image) = self.image(id) else { return };
        let own = image.size();
        let size = self.stretched(id, (own.0 as f32, own.1 as f32), (area.width, area.height));
        let target = Rect::new(
            (area.width - size.0) / 2.0,
            (area.height - size.1) / 2.0,
            size.0,
            size.1,
        );
        let radii = self.sides(id, p::CornerRadius);
        if size.0 > area.width + 0.5 || size.1 > area.height + 0.5 {
            scene.push();
            scene.clip(area, radii);
            scene.image(image, target, [0.0; 4]);
            scene.pop();
        } else {
            scene.image(image, target, radii);
        }
    }

    fn paint_shape(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let radius = if self[id].ty == T::Ellipse {
            area.width.max(area.height)
        } else {
            self.number(id, p::RadiusX).max(self.number(id, p::RadiusY))
        };
        // Овал — не круг: рисуется контуром.
        if self[id].ty == T::Ellipse && (area.width - area.height).abs() > 0.5 {
            let thick = self.number(id, p::StrokeThickness);
            let stroke = self.get(id, p::Stroke).brush(area);
            let inner = if stroke.is_some() { area.inset(thick / 2.0) } else { area };
            let Some(path) = Path::ellipse(inner).map(Rc::new) else { return };
            if let Some(brush) = self.get(id, p::Fill).brush(area) {
                scene.fill_path(path.clone(), brush);
            }
            if let Some(brush) = stroke {
                scene.stroke_path(path, thick, brush);
            }
            return;
        }
        if let Some(brush) = self.get(id, p::Fill).brush(area) {
            scene.rect(area, [radius; 4], brush);
        }
        if let Some(brush) = self.get(id, p::Stroke).brush(area) {
            scene.border(area, [radius; 4], [self.number(id, p::StrokeThickness); 4], brush);
        }
    }

    fn paint_path(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let Some(path) = self.path(id) else { return };
        let b = path.bounds();
        scene.push();
        if self.path_stretch(id) != 0 && b.width > 0.0 && b.height > 0.0 {
            let size = self.stretched(id, (b.width, b.height), (area.width, area.height));
            let k = (size.0 / b.width, size.1 / b.height);
            let at = ((area.width - size.0) / 2.0, (area.height - size.1) / 2.0);
            let t = Transform::translate(-b.x, -b.y)
                .then(&Transform::scale(k.0, k.1))
                .then(&Transform::translate(at.0, at.1));
            scene.transform(t);
        }
        if let Some(brush) = self.get(id, p::Fill).brush(b) {
            scene.fill_path(path.clone(), brush);
        }
        if let Some(brush) = self.get(id, p::Stroke).brush(b) {
            scene.stroke_path(path, self.number(id, p::StrokeThickness), brush);
        }
        scene.pop();
    }

    /// Поле цветов и метка на нём.
    fn paint_colors(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        use crate::composite::from_hsva;
        let Some(owner) = self[id].scope.templated.filter(|&o| self.exists(o)) else { return };
        let [h, s, v, a] = self.hsva(owner);
        let across = |stops: Vec<(f32, Color)>| Brush::Linear {
            start: Point::new(0.0, 0.0),
            end: Point::new(area.width, 0.0),
            stops: stops.into(),
        };
        let (radius, mark) = match self.option(id, p::Channel) {
            0 => {
                let down = Brush::Linear {
                    start: Point::new(0.0, 0.0),
                    end: Point::new(0.0, area.height),
                    stops: vec![(0.0, Color::rgba(0, 0, 0, 0)), (1.0, Color::rgb(0, 0, 0))].into(),
                };
                scene.rect(area, [6.0; 4], from_hsva([h, 1.0, 1.0, 1.0]));
                scene.rect(area, [6.0; 4], across(vec![(0.0, Color::WHITE), (1.0, Color::rgba(255, 255, 255, 0))]));
                scene.rect(area, [6.0; 4], down);
                (7.0, Point::new(s * area.width, (1.0 - v) * area.height))
            }
            1 => {
                let stops = (0..=6).map(|i| (i as f32 / 6.0, from_hsva([i as f32 / 6.0, 1.0, 1.0, 1.0]))).collect();
                scene.rect(area, [area.height / 2.0; 4], across(stops));
                (area.height / 2.0 + 2.0, Point::new(h * area.width, area.height / 2.0))
            }
            _ => {
                scene.rect(area, [area.height / 2.0; 4], Color::rgb(200, 200, 200));
                let stops = vec![(0.0, from_hsva([h, s, v, 0.0])), (1.0, from_hsva([h, s, v, 1.0]))];
                scene.rect(area, [area.height / 2.0; 4], across(stops));
                (area.height / 2.0 + 2.0, Point::new(a * area.width, area.height / 2.0))
            }
        };
        let ring = |r: f32| Rect::new(mark.x - r, mark.y - r, r * 2.0, r * 2.0);
        scene.border(ring(radius + 1.0), [radius + 1.0; 4], [1.0; 4], Color::rgba(0, 0, 0, 90));
        scene.border(ring(radius), [radius; 4], [2.0; 4], Color::WHITE);
    }

    fn paint_ring(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        if !self.flag(id, p::IsActive) {
            return;
        }
        let size = area.width.min(area.height);
        let thick = (size / 8.0).clamp(2.0, 6.0);
        let center = (area.width / 2.0, area.height / 2.0);
        let radius = (size - thick) / 2.0;
        let (from, sweep) = if self.flag(id, p::IsIndeterminate) {
            let turn = (self.time / 2.0).fract() as f32;
            // Дуга вырастает и сжимается, пока кольцо крутится.
            let wave = (1.0 - (turn * std::f32::consts::TAU).cos()) / 2.0;
            (turn * 900.0, 10.0 + 170.0 * wave)
        } else {
            (0.0, 359.9 * self.track_part(id))
        };
        if sweep < 0.5 {
            return;
        }
        if let Some(brush) = self.get(id, p::Foreground).brush(area)
            && let Some(path) = Path::arc(center, radius, from, sweep)
        {
            scene.stroke_path(Rc::new(path), thick, brush);
        }
    }

    /// Дорожка полосы ожидания.
    fn is_waiting(&self, id: NodeId) -> bool {
        self[id].scope.templated.is_some_and(|o| {
            self.exists(o) && self[o].ty == T::ProgressBar && self.flag(o, p::IsIndeterminate)
        })
    }

    fn paint_waiting(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let Some(brush) = self.get(id, p::Foreground).brush(area) else { return };
        let turn = (self.time / 2.0).fract() as f32;
        scene.push();
        scene.clip(area, [area.height / 2.0; 4]);
        for (delay, width) in [(0.0, 0.4), (0.35, 0.25)] {
            let t = (turn - delay).rem_euclid(1.0);
            let eased = t * t * (3.0 - 2.0 * t);
            let x = -width + eased * (1.0 + width * 1.5);
            let bar = Rect::new(x * area.width, 0.0, width * area.width, area.height);
            scene.rect(bar, [area.height / 2.0; 4], brush.clone());
        }
        scene.pop();
    }

    fn paint_bars(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let Some(s) = self.scroll(id) else { return };
        let s = s.clone();
        if !s.bars.0 && !s.bars.1 {
            return;
        }
        let fill = self.theme_color(id, "ScrollBarThumbFill", Color::rgba(0, 0, 0, 114));
        let track = self.theme_color(id, "ScrollBarTrackFill", Color::rgba(252, 252, 252, 216));
        let thick = if s.active { BAR_THIN } else { 2.0 };
        let gap = (BAR_WIDE - thick) / 2.0;
        if s.bars.1 {
            let (length, at) = thumb(s.extent.1, s.viewport.1, s.y);
            if s.active {
                let back = Rect::new(area.width - BAR_WIDE, 0.0, BAR_WIDE, area.height);
                scene.rect(back, [BAR_WIDE / 2.0; 4], track);
            }
            let x = area.width - if s.active { gap + thick } else { thick + 2.0 };
            scene.rect(Rect::new(x, at + 2.0, thick, length - 4.0), [thick / 2.0; 4], fill);
        }
        if s.bars.0 {
            let (length, at) = thumb(s.extent.0, s.viewport.0, s.x);
            if s.active {
                let back = Rect::new(0.0, area.height - BAR_WIDE, area.width, BAR_WIDE);
                scene.rect(back, [BAR_WIDE / 2.0; 4], track);
            }
            let y = area.height - if s.active { gap + thick } else { thick + 2.0 };
            scene.rect(Rect::new(at + 2.0, y, length - 4.0, thick), [thick / 2.0; 4], fill);
        }
    }

    /// Рамка фокуса с клавиатуры: тёмная снаружи, светлая внутри, как в WinUI.
    fn paint_focus(&mut self, id: NodeId, area: Rect, scene: &mut Scene) {
        let outer = self.theme_color(id, "FocusStrokeColorOuter", Color::rgba(0, 0, 0, 228));
        let inner = self.theme_color(id, "FocusStrokeColorInner", Color::rgba(255, 255, 255, 179));
        let radii = self.sides(id, p::CornerRadius).map(|r| r + 3.0);
        let grown = |by: f32| Rect::new(-by, -by, area.width + by * 2.0, area.height + by * 2.0);
        scene.border(grown(3.0), radii, [2.0; 4], outer);
        scene.border(grown(1.0), radii.map(|r| r - 2.0), [1.0; 4], inner);
    }
}
