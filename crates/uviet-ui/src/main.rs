//! The UViet app: settings and input-method installation. `--install` and
//! `--uninstall` are headless modes so xtask can drive the same code.

mod app;
mod installer;

use uviet_i18n as i18n;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--install") => report(installer::install()),
        Some("--uninstall") => report(installer::uninstall()),
        _ => run_window(),
    }
}

fn report(result: Result<String, String>) {
    match result {
        Ok(message) => println!("{message}"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

const SIZE: (f32, f32) = (500.0, 600.0);

fn run_window() {
    // Register before the window opens so the first frame shapes hint chips
    // in the bundled mono instead of waiting for a system face.
    let font = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");
    let _ = rune::text::add_font(font.as_slice());
    let (settings, invalid) = match uviet_core::Settings::read() {
        Ok(settings) => (settings, false),
        Err(_) => (uviet_core::Settings::default(), true),
    };
    i18n::set_language(&settings.language);
    let scheme = app::color_scheme(settings.theme);
    app::set_startup(settings, invalid);
    let spec = rune::AppSpec::<app::App> {
        scenes: &[
            ("default", |s| {
                s.status = up_to_date();
            }),
            ("dark", |s| {
                s.status = up_to_date();
                s.settings.theme = uviet_core::Theme::Dark;
            }),
            ("installed", |s| {
                s.status = up_to_date();
                s.settings.modern_orthography = false;
                s.settings.quick_telex = true;
            }),
            ("update", |s| {
                s.status = installer::Status::Update("0.2.0".into());
            }),
            ("unbundled", |s| {
                s.status = installer::Status::Unbundled;
            }),
            ("just-installed", |s| {
                s.status = up_to_date();
                s.notice = Some(app::Notice::Installed {
                    fresh_install: true,
                });
            }),
            ("failed", |s| s.notice = Some(failed(false))),
            ("failed-details", |s| s.notice = Some(failed(true))),
        ],
        min_size: Some(SIZE),
        families: ("Inter", "JetBrains Mono"),
        setup: Some(app::setup),
        poll: Some(app::poll),
        ..rune::AppSpec::new(i18n::tr(i18n::TITLE), SIZE, app::App::initial, app::view)
    };
    rune::App::new(spec).color_scheme(scheme).run();
}

fn up_to_date() -> installer::Status {
    installer::Status::UpToDate(env!("CARGO_PKG_VERSION").into())
}

/// A sample install failure for the error scenes.
fn failed(open: bool) -> app::Notice {
    app::Notice::Failed {
        title: i18n::tr(i18n::ERROR_INSTALL),
        details: "copying the input method: Permission denied (os error 13)".into(),
        open,
    }
}
