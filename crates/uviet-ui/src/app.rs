//! The settings window: engine options, the toggle shortcut, and the
//! input-method section.

use rune::tok::{self, motion, radius, space, type_};
use rune::{Color, Cx, El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, SegmentedControl, Toast, ToastRegion};
use uviet_core::{Method, Settings, ToggleShortcut};

use crate::i18n::{self, format, tr};
use crate::installer::{self, Status};

struct Paint {
    t: tok::Theme,
    accent: Color,
    hair: f32,
}

/// The macOS titlebar band: the traffic lights sit in its top-left when the
/// content view fills the window, so the content starts below it.
const TITLEBAR_BAND: f32 = 32.0;

/// Seconds a toast stays before closing itself.
const TOAST_SECS: f64 = 3.0;

/// A toast over the window, closing itself after [`TOAST_SECS`]. An error's
/// Details button opens the full error in a dialog, which holds the toast
/// until it closes.
pub(super) enum Notice {
    Installed {
        fresh_install: bool,
    },
    Failed {
        title: &'static str,
        details: String,
        open: bool,
    },
}

/// Everything the window shows and does.
pub(super) struct App {
    pub(super) settings: Settings,
    /// The settings file on disk was unparseable, so it was left alone.
    pub(super) invalid: bool,
    pub(super) status: Status,
    pub(super) notice: Option<Notice>,
    /// The clock time the notice closes at, set by the first poll after it
    /// shows.
    notice_until: Option<f64>,
}

impl App {
    pub(super) fn initial() -> Self {
        let (settings, invalid) = match Settings::read() {
            Ok(settings) => (settings, false),
            Err(_) => (Settings::default(), true),
        };
        Self {
            settings,
            invalid,
            status: installer::status(),
            notice: None,
            notice_until: None,
        }
    }

    /// Write the settings atomically; the file is the transport to the
    /// input method, which re-reads it when a client activates.
    /// Success is silent: the control already shows the new value.
    fn save(&mut self) {
        match self.settings.write() {
            Ok(()) => self.invalid = false,
            Err(error) => self.fail(tr(i18n::ERROR_SAVE), error.to_string()),
        }
    }

    fn install(&mut self) {
        let fresh_install = matches!(self.status, Status::NotInstalled);
        match installer::install() {
            Ok(_) => self.notify(Notice::Installed { fresh_install }),
            Err(error) => self.fail(tr(i18n::ERROR_INSTALL), error),
        }
        self.status = installer::status();
    }

    /// Success is silent: the status row already shows it's gone.
    fn uninstall(&mut self) {
        if let Err(error) = installer::uninstall() {
            self.fail(tr(i18n::ERROR_UNINSTALL), error);
        }
        self.status = installer::status();
    }

    fn fail(&mut self, title: &'static str, details: String) {
        self.notify(Notice::Failed {
            title,
            details,
            open: false,
        });
    }

    /// Show a notice, restarting the clock.
    fn notify(&mut self, notice: Notice) {
        self.notice = Some(notice);
        self.notice_until = None;
    }

    fn open_details(&mut self) {
        if let Some(Notice::Failed { open, .. }) = &mut self.notice {
            *open = true;
        }
    }
}

/// Times the toast: starts its clock when it first shows and closes it when
/// the time runs out, unless its details dialog is open.
pub(super) fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    match (&s.notice, s.notice_until) {
        (None, _) | (Some(Notice::Failed { open: true, .. }), _) => false,
        (Some(_), None) => {
            let due = clock + TOAST_SECS;
            s.notice_until = Some(due);
            tx.wake_at(due);
            false
        }
        (Some(_), Some(due)) if clock >= due => {
            s.notice = None;
            true
        }
        (Some(_), Some(_)) => false,
    }
}

/// A button of the input-method section: a label, a style, and what
/// clicking it does.
type Action = (&'static str, ButtonVariant, fn(&mut App));

fn im_actions(status: &Status) -> Vec<Action> {
    let install: Action = (tr(i18n::IM_INSTALL), ButtonVariant::Contrast, App::install);
    let update: Action = (
        tr(i18n::IM_UPDATE_BUTTON),
        ButtonVariant::Contrast,
        App::install,
    );
    let uninstall: Action = (
        tr(i18n::IM_UNINSTALL),
        ButtonVariant::Danger,
        App::uninstall,
    );
    match status {
        Status::NotInstalled => vec![install],
        Status::Unbundled => vec![],
        Status::UpToDate(_) => vec![uninstall],
        Status::Update(_) => vec![update, uninstall],
    }
}

pub(super) fn view(s: &App, cx: &mut Cx<App>) -> El {
    let dark = cx.system_dark();
    let p = Paint {
        t: tok::theme(dark),
        accent: tok::accent(0, dark),
        hair: 1.0 / cx.env().scale,
    };
    let k = rune_kit::Kit::neutral(dark);

    let method_labels = ["Telex", "VNI", "Simple Telex"];
    let method = method_index(s.settings.input_method);
    let typing_rows = vec![
        setting_row(
            &p,
            "method",
            tr(i18n::OPTION_METHOD),
            SegmentedControl::new(&method_labels, Some(method))
                .fit()
                .label(tr(i18n::OPTION_METHOD))
                .on_pick(|s: &mut App, index, _| {
                    s.settings.input_method = match index {
                        0 => Method::Telex,
                        1 => Method::Vni,
                        _ => Method::SimpleTelex,
                    };
                    s.save();
                })
                .build(&k),
        ),
        toggle_row(
            &p,
            "orthography",
            tr(i18n::OPTION_ORTHOGRAPHY),
            s.settings.modern_orthography,
            |s: &mut App| s.settings.modern_orthography ^= true,
        ),
        toggle_row(
            &p,
            "english",
            tr(i18n::OPTION_ENGLISH),
            s.settings.english_override,
            |s: &mut App| s.settings.english_override ^= true,
        ),
        toggle_row(
            &p,
            "quick-start",
            tr(i18n::OPTION_QUICK_START),
            s.settings.quick_start,
            |s: &mut App| s.settings.quick_start ^= true,
        ),
        toggle_row(
            &p,
            "quick-telex",
            tr(i18n::OPTION_QUICK_TELEX),
            s.settings.quick_telex,
            |s: &mut App| s.settings.quick_telex ^= true,
        ),
        toggle_row(
            &p,
            "relaxed-coda",
            tr(i18n::OPTION_RELAXED_CODA),
            s.settings.relaxed_coda,
            |s: &mut App| s.settings.relaxed_coda ^= true,
        ),
        setting_row(
            &p,
            "shortcut",
            tr(i18n::OPTION_SHORTCUT),
            SegmentedControl::new(
                &CHORDS.map(|(label, _)| label),
                Some(shortcut_index(s.settings.toggle_shortcut)),
            )
            .fit()
            .label(tr(i18n::OPTION_SHORTCUT))
            .on_pick(|s: &mut App, index, _| {
                s.settings.toggle_shortcut = CHORDS[index].1;
                s.save();
            })
            .build(&k),
        ),
    ];

    let status_text = match &s.status {
        Status::NotInstalled => tr(i18n::IM_NOT_INSTALLED).to_owned(),
        Status::Unbundled => tr(i18n::IM_UNBUNDLED).to_owned(),
        Status::UpToDate(version) => format(i18n::IM_INSTALLED, &[("version", version)]),
        Status::Update(version) => format(i18n::IM_UPDATE, &[("version", version)]),
    };
    let buttons =
        row()
            .key("im-buttons")
            .gap(space::S2)
            .children(
                im_actions(&s.status)
                    .into_iter()
                    .map(|(label, variant, on_press)| {
                        Button::new(label)
                            .variant(variant)
                            .on_press(on_press)
                            .build(&k)
                    }),
            );
    let mut im_rows = vec![setting_row(&p, "im-status", &status_text, buttons)];
    if s.invalid {
        im_rows.push(setting_row(
            &p,
            "im-invalid",
            tr(i18n::IM_INVALID),
            Button::new(tr(i18n::IM_RESET))
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut App| {
                    s.settings = Settings::default();
                    s.save();
                })
                .build(&k),
        ));
    }

    let window = col()
        .key("window")
        .role("window")
        .fill(p.t.bg)
        .pt(TITLEBAR_BAND)
        .child(
            col()
                .key("content")
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .px(space::S6)
                .pb(space::S6)
                .gap(space::S6)
                .child(section(&p, "typing", tr(i18n::TYPING_SECTION), typing_rows))
                .child(section(&p, "input-method", tr(i18n::IM_SECTION), im_rows)),
        );
    rune_kit::root(window, notice(s, &k))
}

/// The toast for the current notice, and an error's details dialog.
fn notice(s: &App, k: &rune_kit::Kit) -> Vec<El> {
    let mut layer = Vec::new();
    let toast = match &s.notice {
        None => return layer,
        Some(Notice::Installed { fresh_install }) => {
            let toast = Toast::new("installed", tr(i18n::TOAST_INSTALLED))
                .description(tr(i18n::TOAST_INSTALLED_HINT))
                .lead(icon(k.glyph.check, 16.0).color(k.c.success.icon));
            if *fresh_install {
                toast.action(
                    k,
                    tr(i18n::IM_OPEN_SETTINGS),
                    false,
                    |s: &mut App, _: &mut Tx| {
                        installer::open_system_settings();
                        s.notice = None;
                    },
                )
            } else {
                toast
            }
        }
        Some(Notice::Failed {
            title,
            details,
            open,
        }) => {
            Dialog::new("error", *title)
                .open(*open)
                .fit()
                .description(details.clone())
                // Closing the details dismisses the error.
                .on_close(|s: &mut App| s.notice = None)
                .build(k, &mut layer);
            Toast::new("failed", *title)
                .lead(icon(k.glyph.circle_x, 16.0).color(k.c.danger.icon))
                .action(
                    k,
                    tr(i18n::ERROR_DETAILS),
                    false,
                    |s: &mut App, _: &mut Tx| s.open_details(),
                )
        }
    };
    let toast = toast.on_close(|s: &mut App| s.notice = None).build(k);
    layer.insert(0, ToastRegion::new().toast(toast).build(k));
    layer
}

fn method_index(method: Method) -> usize {
    match method {
        Method::Telex => 0,
        Method::Vni => 1,
        Method::SimpleTelex => 2,
    }
}

/// The toggle chords in picker order: macOS modifier glyphs, rendered
/// exactly as the system renders shortcut equivalents — OS-dependent
/// symbols, not prose, so they never go through the catalog.
const CHORDS: [(&str, ToggleShortcut); 4] = [
    ("⌃⇧", ToggleShortcut::ControlShift),
    ("⌥⇧", ToggleShortcut::OptionShift),
    ("⌘⇧", ToggleShortcut::CommandShift),
    ("⌃⌥", ToggleShortcut::ControlOption),
];

fn shortcut_index(shortcut: ToggleShortcut) -> usize {
    CHORDS
        .iter()
        .position(|(_, chord)| *chord == shortcut)
        .unwrap_or(0)
}

fn section(p: &Paint, key: &str, title: &str, rows: Vec<El>) -> El {
    let count = rows.len();
    let mut card = col()
        .key("card")
        .padding(space::S1)
        .fill(p.t.card)
        .radius(radius::LG)
        .border(p.hair, p.t.card_border)
        .shadow(1.0, 2.0, p.t.shadow)
        .shadow(8.0, 24.0, p.t.shadow_soft);
    for (i, row) in rows.into_iter().enumerate() {
        card = card.child(row);
        if i + 1 < count {
            card = card.child(
                el().key(format!("sep{i}"))
                    .h(p.hair)
                    .ml(space::S3)
                    .mr(space::S3)
                    .fill(p.t.separator)
                    .a11y_hidden(),
            );
        }
    }
    col()
        .key(key)
        .gap(space::S2)
        .child(
            text(title)
                .key("header")
                .font(type_::SECTION)
                .color(p.t.text_secondary)
                .ml(space::S3),
        )
        .child(card)
}

fn setting_row(p: &Paint, key: &str, label: &str, control: El) -> El {
    row()
        .key(key)
        .h(44.0)
        .px(space::S3)
        .center_y()
        .justify_between()
        .label(label)
        .child(
            text(label)
                .key("label")
                .font(type_::BODY)
                .color(p.t.text)
                .a11y_hidden(),
        )
        .child(control)
}

fn toggle_row(p: &Paint, key: &str, label: &str, on: bool, flip: fn(&mut App)) -> El {
    setting_row(p, key, label, toggle(p, on).a11y_hidden())
        .role("switch")
        .checked(on)
        .hover(p.t.hover)
        .press(p.t.press)
        .focusable(true)
        .on_press(move |s: &mut App| {
            flip(s);
            s.save();
        })
}

fn toggle(p: &Paint, on: bool) -> El {
    let (w, h, knob) = (38.0, 22.0, 18.0);
    let inset = (h - knob) / 2.0;
    el().key("switch")
        .role("switch")
        .size(w, h)
        .radius(h / 2.0)
        .fill(if on { p.accent } else { p.t.control_off })
        .motion(motion::SNAPPY)
        .child(
            el().key("knob")
                .size(knob, knob)
                .absolute(if on { w - knob - inset } else { inset }, inset)
                .radius(knob / 2.0)
                .fill(p.t.knob)
                .shadow(1.0, 3.0, p.t.knob_shadow)
                .motion(motion::SNAPPY),
        )
}
