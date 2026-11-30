//! The UViet app: settings and input-method installation. `--install` and
//! `--uninstall` are headless modes so xtask can drive the same code.

mod app;
mod i18n;
mod installer;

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

fn run_window() {
    let spec = rune::AppSpec::<app::App> {
        scenes: &[
            ("default", |_| {}),
            ("installed", |s| {
                s.status = installer::Status::UpToDate("0.1.0".into());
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
                s.status = installer::Status::UpToDate("0.1.0".into());
                s.notice = Some(app::Notice::Installed {
                    fresh_install: true,
                });
            }),
            ("failed", |s| s.notice = Some(failed(false))),
            ("failed-details", |s| s.notice = Some(failed(true))),
        ],
        poll: Some(app::poll),
        ..rune::AppSpec::new(
            i18n::tr(i18n::TITLE),
            (500.0, 600.0),
            app::App::initial,
            app::view,
        )
    };
    rune::run(spec);
}

/// A sample install failure for the error scenes.
fn failed(open: bool) -> app::Notice {
    app::Notice::Failed {
        title: i18n::tr(i18n::ERROR_INSTALL),
        details: "copying the input method: Permission denied (os error 13)".into(),
        open,
    }
}
