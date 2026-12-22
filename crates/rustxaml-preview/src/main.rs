//! Просмотр разметки RustXaml: для IDE и из командной строки.

mod create;
mod design;
mod json;
mod project;
mod serve;

use std::{path::Path, process::ExitCode};

use rustxaml::Backend;

const USAGE: &str = "rustxaml-preview serve <файл.xaml>
rustxaml-preview check <файл.xaml>
rustxaml-preview render <файл.xaml> <снимок.png> [--dark] [--scale 2]
rustxaml-preview new <папка> <ИмяОкна>
rustxaml-preview project <папка>";

fn run(args: &[&str]) -> Result<String, String> {
    match args {
        ["serve", file] => serve::run(Path::new(file)).map(|()| String::new()),
        ["check", file] => shot(file, None, false, 1.0),
        ["render", file, out, options @ ..] => {
            let scale = options
                .iter()
                .position(|o| *o == "--scale")
                .and_then(|i| options.get(i + 1)?.parse().ok())
                .unwrap_or(1.0);
            shot(file, Some(out), options.contains(&"--dark"), scale)
        }
        ["new", dir, name] => create::window(Path::new(dir), name).map(|p| p.display().to_string()),
        ["project", dir] => create::project(Path::new(dir)).map(|p| p.display().to_string()),
        _ => Err(USAGE.to_owned()),
    }
}

/// Проверяет файл и, если просят, сохраняет снимок.
fn shot(file: &str, out: Option<&str>, dark: bool, scale: f32) -> Result<String, String> {
    let project = project::Project::open(Path::new(file))?;
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let (result, mut warnings) = serve::build(&project, &text, Some(dark));
    let mut preview = result.map_err(|errors| {
        errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    })?;
    let (width, height) = preview.size();
    preview.host.resize(width, height, scale.clamp(0.25, 4.0));
    preview.host.tick(1.0);
    if let Some(out) = out {
        std::fs::write(out, preview.host.render(Backend::Cpu).to_png()).map_err(|e| format!("{out}: {e}"))?;
    }
    warnings.extend(preview.host.warnings());
    Ok(warnings.join("\n"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
