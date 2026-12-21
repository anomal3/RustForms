//! Видеокарта и процессор должны рисовать одно и то же.

use std::rc::Rc;

use rustxaml_render::{
    Backend, Bitmap, Brush, Color, Image, Path, Point, Rect, Scene, TextAlignment, TextEngine,
    TextStyle, Transform, render_offscreen,
};

const W: f32 = 420.0;
const H: f32 = 300.0;

fn scene(engine: &mut TextEngine) -> Scene {
    let blue = Color::rgb(0, 95, 184);
    let mut s = Scene::new();
    s.shadow(Rect::new(20.0, 24.0, 160.0, 90.0), 8.0, 16.0, Color::rgba(0, 0, 0, 90));
    s.rect(Rect::new(20.0, 20.0, 160.0, 90.0), [8.0, 8.0, 20.0, 0.0], Color::WHITE);
    s.border(Rect::new(20.0, 20.0, 160.0, 90.0), [8.0, 8.0, 20.0, 0.0], [1.0, 1.0, 1.0, 2.0], blue);
    let stops: Rc<[(f32, Color)]> =
        Rc::new([(0.0, Color::rgb(255, 80, 120)), (0.5, Color::rgb(120, 80, 255)), (1.0, Color::rgba(0, 200, 255, 60))]);
    s.rect(
        Rect::new(200.0, 20.0, 90.0, 90.0),
        [45.0; 4],
        Brush::Linear { start: Point::new(200.0, 20.0), end: Point::new(290.0, 110.0), stops: stops.clone() },
    );
    s.rect(
        Rect::new(310.0, 20.0, 90.0, 90.0),
        [0.0; 4],
        Brush::Radial { center: Point::new(355.0, 65.0), radius: (45.0, 30.0), stops },
    );
    let title = TextStyle { size: 28.0, weight: 600, ..TextStyle::default() };
    let text = Rc::new(engine.layout("Привет, RustXaml", &title, None));
    s.text(text, Point::new(20.0, 122.0), 300.0, Color::BLACK);
    let body = TextStyle { wrap: true, align: TextAlignment::Center, ..TextStyle::default() };
    let text = Rc::new(engine.layout("Перенос длинной строки по словам, по центру", &body, Some(150.0)));
    s.text(text, Point::new(20.0, 170.0), 150.0, blue);
    s.stroke_path(Rc::new(Path::parse("M200 190 l12 12 l24 -26").unwrap()), 3.0, blue);
    s.fill_path(Rc::new(Path::parse("M260 170a20 20 0 1 1 0 40a20 20 0 1 1 0-40z").unwrap()), Color::rgba(200, 40, 40, 160));

    let data = (0..64 * 64).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 4) as u8, 90, 255]).collect();
    let image = Rc::new(Image::from_rgba(64, 64, data));
    s.image(image.clone(), Rect::new(310.0, 130.0, 90.0, 60.0), [12.0; 4]);

    s.push();
    s.transform(Transform::translate(-340.0, -250.0).then(&Transform::rotate(20.0)).then(&Transform::translate(340.0, 250.0)));
    s.opacity(0.6);
    s.rect(Rect::new(300.0, 225.0, 80.0, 50.0), [6.0; 4], blue);
    let text = Rc::new(engine.layout("Поворот", &TextStyle::default(), None));
    s.text(text, Point::new(312.0, 240.0), 80.0, Color::WHITE);
    s.pop();

    s.push();
    s.clip(Rect::new(20.0, 240.0, 120.0, 40.0), [20.0; 4]);
    s.image(image, Rect::new(10.0, 200.0, 140.0, 140.0), [0.0; 4]);
    s.pop();
    s
}

fn shot(backend: Backend, scale: f32) -> Option<Bitmap> {
    let mut engine = TextEngine::new();
    let scene = scene(&mut engine);
    let size = ((W * scale) as u32, (H * scale) as u32);
    let result = render_offscreen(&scene, size, scale, Color::rgb(243, 243, 243), &mut engine, backend);
    match result {
        Ok(bitmap) => {
            if let Ok(dir) = std::env::var("RUSTXAML_SNAPSHOT") {
                std::fs::write(format!("{dir}/render-{backend:?}-{scale}.png"), bitmap.to_png()).unwrap();
            }
            Some(bitmap)
        }
        Err(e) if backend == Backend::Gpu => {
            eprintln!("видеокарта недоступна, сравнение пропущено: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn both_backends_draw_the_same_picture() {
    for scale in [1.0, 1.5, 2.0] {
        let cpu = shot(Backend::Cpu, scale).unwrap();
        let Some(gpu) = shot(Backend::Gpu, scale) else { return };
        let differs = cpu.data.iter().zip(&gpu.data).filter(|(a, b)| a.abs_diff(**b) > 3).count();
        let part = differs as f32 / cpu.data.len() as f32;
        assert!(part < 0.001, "масштаб {scale}: отличается {:.3} % значений", part * 100.0);
    }
}

#[test]
fn edges_and_clips_are_exact() {
    let mut engine = TextEngine::new();
    let mut s = Scene::new();
    s.rect(Rect::new(2.0, 2.0, 4.0, 4.0), [0.0; 4], Color::BLACK);
    s.push();
    s.clip(Rect::new(8.0, 0.0, 2.0, 10.0), [0.0; 4]);
    s.rect(Rect::new(0.0, 0.0, 20.0, 20.0), [0.0; 4], Color::rgb(255, 0, 0));
    s.pop();
    // Полпикселя закрашивается наполовину.
    s.rect(Rect::new(12.0, 0.0, 0.5, 10.0), [0.0; 4], Color::BLACK);
    let b = render_offscreen(&s, (16, 10), 1.0, Color::WHITE, &mut engine, Backend::Cpu).unwrap();
    assert_eq!(b.pixel(1, 3), [255; 4]);
    assert_eq!(b.pixel(2, 2), [0, 0, 0, 255]);
    assert_eq!(b.pixel(5, 5), [0, 0, 0, 255]);
    assert_eq!(b.pixel(6, 5), [255; 4]);
    assert_eq!(b.pixel(7, 5), [255; 4]);
    assert_eq!(b.pixel(8, 5), [255, 0, 0, 255]);
    assert_eq!(b.pixel(10, 5), [255; 4]);
    assert_eq!(b.pixel(12, 5), [128, 128, 128, 255]);
}

#[test]
fn text_wraps_measures_and_finds_the_caret() {
    let mut engine = TextEngine::new();
    let text = "раз два\nтри";
    let style = TextStyle { wrap: true, ..TextStyle::default() };
    let wide = engine.layout(text, &style, None);
    assert_eq!((wide.lines.len(), wide.height), (2, 40.0));
    let narrow = engine.layout(text, &style, Some(wide.lines[0].width * 0.7));
    assert_eq!(narrow.lines.len(), 3);
    assert_eq!(&text[narrow.lines[2].range.clone()], "три");
    // Измеренной ширины хватает, чтобы не переносить.
    assert_eq!(engine.layout(text, &style, Some(wide.width)).lines.len(), 2);
    let (x, line) = wide.caret("раз два\nтр".len(), text);
    assert!(x > 5.0 && line == 1);
    assert_eq!(wide.hit(x, 25.0, text), "раз два\nтр".len());
    assert_eq!(wide.hit(1000.0, 0.0, text), "раз два".len());
    let cut = engine.layout("очень длинная строка", &TextStyle { ellipsis: true, ..TextStyle::default() }, Some(60.0));
    assert!(cut.lines.len() == 1 && cut.width <= 61.0, "{}", cut.width);
    assert_eq!(engine.layout("", &style, None).height, 20.0);
}
