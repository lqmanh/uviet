use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use resvg::{tiny_skia, usvg};
use xshell::{Shell, cmd};

/// Build and packaging tasks for UViet.
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Assemble UVietIM.app and UViet.app (embedding it) under target/bundle.
    Bundle {
        #[arg(long)]
        release: bool,
    },
    /// Package UViet.app as a DMG under target/bundle.
    Dmg {
        #[arg(long)]
        release: bool,
    },
    /// Copy UViet.app to ~/Applications and run its install mode.
    Install,
    /// Run the app's uninstall mode, then remove it from ~/Applications.
    Uninstall,
    /// Generate the app and menu bar icons from assets/icon/uviet-mark.svg.
    Icons,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let sh = Shell::new()?;
    sh.change_dir(root());
    match cli.task {
        Task::Bundle { release } => bundle(&sh, release).map(drop),
        Task::Dmg { release } => dmg(&sh, release),
        Task::Install => install(&sh),
        Task::Uninstall => uninstall(&sh),
        Task::Icons => icons(&sh),
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the workspace root")
        .to_path_buf()
}

const IM_TEMPLATE: &str = "platform/macos/UVietIM-Info.plist";
const APP_TEMPLATE: &str = "platform/macos/UViet-Info.plist";

fn executable_name(sh: &Shell, template: &str) -> Result<String> {
    Ok(cmd!(sh, "plutil -extract CFBundleExecutable raw -o - {template}").read()?)
}

fn crate_version(sh: &Shell, package: &str) -> Result<String> {
    let pkgid = cmd!(sh, "cargo pkgid -p {package}").read()?;
    pkgid
        .rsplit(['#', '@'])
        .next()
        .context("parsing cargo pkgid")
        .map(str::to_owned)
}

fn bundle_input_method(sh: &Shell, release: bool) -> Result<PathBuf> {
    let profile = if release { "release" } else { "debug" };
    let release_flag = release.then_some("--release");
    cmd!(sh, "cargo build -p uviet-macos --locked {release_flag...}").run()?;

    let executable = executable_name(sh, IM_TEMPLATE)?;
    let version = crate_version(sh, "uviet-macos")?;

    // The bundle directory is UVietIM.app; the executable name comes from
    // the plist.
    let app = root().join("target/bundle/UVietIM.app");
    let contents = app.join("Contents");
    sh.remove_path(&app)?;
    sh.copy_file(
        root().join(format!("target/{profile}/{executable}")),
        sh.create_dir(contents.join("MacOS"))?,
    )?;
    let resources = sh.create_dir(contents.join("Resources"))?;
    for icon in ["AppIcon.icns", "menubar-vi.tiff", "menubar-en.tiff"] {
        sh.copy_file(root().join("assets/icon").join(icon), &resources)?;
    }

    let plist = contents.join("Info.plist");
    sh.copy_file(IM_TEMPLATE, &plist)?;
    for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
        cmd!(sh, "plutil -replace {key} -string {version} {plist}")
            .quiet()
            .run()?;
    }
    cmd!(sh, "codesign --force --sign - {app}").quiet().run()?;
    println!("bundled {}", app.display());
    Ok(app)
}

/// Bundle the input method, then assemble `UViet.app` embedding it under
/// `Contents/InputMethods` — the location the app installs it from.
fn bundle(sh: &Shell, release: bool) -> Result<PathBuf> {
    let input_method = bundle_input_method(sh, release)?;

    let profile = if release { "release" } else { "debug" };
    let release_flag = release.then_some("--release");
    cmd!(sh, "cargo build -p uviet-ui --locked {release_flag...}").run()?;
    let executable = executable_name(sh, APP_TEMPLATE)?;
    let version = crate_version(sh, "uviet-ui")?;

    let app = root().join("target/bundle/UViet.app");
    let contents = app.join("Contents");
    sh.remove_path(&app)?;
    sh.copy_file(
        root().join(format!("target/{profile}/{executable}")),
        sh.create_dir(contents.join("MacOS"))?,
    )?;
    let resources = sh.create_dir(contents.join("Resources"))?;
    sh.copy_file(root().join("assets/icon/AppIcon.icns"), &resources)?;

    let embedded = contents.join("InputMethods/UVietIM.app");
    cmd!(sh, "ditto {input_method} {embedded}").run()?;

    let plist = contents.join("Info.plist");
    sh.copy_file(APP_TEMPLATE, &plist)?;
    for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
        cmd!(sh, "plutil -replace {key} -string {version} {plist}")
            .quiet()
            .run()?;
    }
    acknowledgments(sh, &resources)?;
    cmd!(sh, "codesign --force --sign - {app}").quiet().run()?;
    println!("bundled {}", app.display());
    Ok(app)
}

/// Package `UViet.app` as a disk image.
fn dmg(sh: &Shell, release: bool) -> Result<()> {
    let app = bundle(sh, release)?;
    let version = crate_version(sh, "uviet-ui")?;
    let image = root().join(format!("target/bundle/UViet-{version}.dmg"));
    cmd!(
        sh,
        "hdiutil create -volname UViet -srcfolder {app} -ov -format UDZO {image}"
    )
    .run()?;
    println!("packaged {}", image.display());
    Ok(())
}

fn installed_app(_sh: &Shell) -> Result<PathBuf> {
    let home = std::env::home_dir().context("no home directory")?;
    Ok(home.join("Applications/UViet.app"))
}

fn install(sh: &Shell) -> Result<()> {
    let app = bundle(sh, false)?;
    let installed = installed_app(sh)?;
    let executable = executable_name(sh, APP_TEMPLATE)?;
    sh.remove_path(&installed)?;
    cmd!(sh, "ditto {app} {installed}").run()?;
    // The app owns every install step; this runs its headless mode.
    cmd!(sh, "{installed}/Contents/MacOS/{executable} --install").run()?;
    println!("installed {}", installed.display());
    Ok(())
}

fn uninstall(sh: &Shell) -> Result<()> {
    let installed = installed_app(sh)?;
    if installed.exists() {
        let executable = executable_name(sh, APP_TEMPLATE)?;
        cmd!(sh, "{installed}/Contents/MacOS/{executable} --uninstall").run()?;
        sh.remove_path(&installed)?;
        println!("removed {}", installed.display());
    } else {
        // Still uninstall the input method when only it is present.
        cmd!(sh, "pkill -f UVietIM.app/Contents/MacOS")
            .quiet()
            .ignore_status()
            .run()?;
        let home = std::env::home_dir().context("no home directory")?;
        let input_method = home.join("Library/Input Methods/UVietIM.app");
        sh.remove_path(&input_method)?;
        println!("removed {}", input_method.display());
    }
    Ok(())
}

fn parse_svg(svg: &str) -> Result<usvg::Tree> {
    Ok(usvg::Tree::from_str(svg, &usvg::Options::default())?)
}

fn render_png(tree: &usvg::Tree, size: u32, out: &Path) -> Result<()> {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).context("allocating a pixmap")?;
    let svg = tree.size();
    let scale =
        tiny_skia::Transform::from_scale(size as f32 / svg.width(), size as f32 / svg.height());
    resvg::render(tree, scale, &mut pixmap.as_mut());
    pixmap
        .save_png(out)
        .with_context(|| format!("writing {}", out.display()))
}

const CREAM: &str = "#f4f3ef";

/// The horn and letter from the master, in font units (y up).
struct Mark {
    horn: String,
    letter: String,
    horn_fill: String,
    letter_fill: String,
    /// Centered between the full glyph's bounds and the letter's, so the horn
    /// alone doesn't pull the letter off-center.
    center: (f32, f32),
    letter_center_x: f32,
    height: f32,
}

impl Mark {
    fn read(path: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let doc = usvg::roxmltree::Document::parse(&text)?;
        let attr = |id: &str, name: &str| {
            doc.descendants()
                .find(|node| node.attribute("id") == Some(id))
                .and_then(|node| node.attribute(name))
                .map(str::to_owned)
                .with_context(|| format!("#{id} has no {name} in {}", path.display()))
        };
        let tree = parse_svg(&text)?;
        let bounds = |id: &str| {
            match tree.node_by_id(id) {
                Some(usvg::Node::Path(path)) => path.data().compute_tight_bounds(),
                _ => None,
            }
            .with_context(|| format!("#{id} is not a path in {}", path.display()))
        };

        let (horn, letter) = (bounds("horn")?, bounds("letter")?);
        let (left, right) = (
            horn.left().min(letter.left()),
            horn.right().max(letter.right()),
        );
        let (top, bottom) = (
            horn.top().min(letter.top()),
            horn.bottom().max(letter.bottom()),
        );
        let mid = |a: f32, b: f32| (a + b) / 2.0;
        let letter_center = (
            mid(letter.left(), letter.right()),
            mid(letter.top(), letter.bottom()),
        );
        Ok(Self {
            horn: attr("horn", "d")?,
            letter: attr("letter", "d")?,
            horn_fill: attr("horn", "fill")?,
            letter_fill: attr("letter", "fill")?,
            center: (
                mid(mid(left, right), letter_center.0),
                mid(mid(top, bottom), letter_center.1),
            ),
            letter_center_x: letter_center.0,
            height: bottom - top,
        })
    }

    /// The app icon: the tile filling its 824 px canvas.
    fn app_icon(&self, dark: bool) -> String {
        self.tile_icon(dark, 824, 0.0)
    }

    /// The .icns master: the same tile on Apple's 1024 px grid.
    fn icns_master(&self) -> String {
        self.tile_icon(false, 1024, 100.0)
    }

    fn tile_icon(&self, dark: bool, size: u32, inset: f32) -> String {
        let tile = 824.0;
        let middle = inset + tile / 2.0;
        let place = place(
            middle,
            middle,
            GLYPH_SHARE * tile / self.height,
            self.center,
        );
        let (background, letter) = if dark {
            (self.letter_fill.as_str(), CREAM)
        } else {
            (CREAM, self.letter_fill.as_str())
        };
        svg(
            size,
            &format!(
                r##"  <rect x="{inset}" y="{inset}" width="{tile}" height="{tile}" rx="{}" fill="{background}"/>
  <g transform="{place}">
    <path d="{}" fill="{}"/>
    <path d="{}" fill="{letter}"/>
  </g>"##,
                num(CORNER * tile),
                self.horn,
                self.horn_fill,
                self.letter,
            ),
        )
    }

    /// Vietnamese: the app icon as a template image, the glyph knocked out
    /// of a filled tile. The fill, not the 3 px horn, tells the languages
    /// apart at 16 pt.
    fn menu_vi(&self, color: &str, mask_id: &str) -> String {
        let (tile, inset) = (MENU_TILE, (16.0 - MENU_TILE) / 2.0);
        let scale = GLYPH_SHARE * tile / self.height;
        svg(
            16,
            &format!(
                r##"  <mask id="{mask_id}" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16">
    <rect width="16" height="16" fill="#ffffff"/>
{}
  </mask>
  <rect x="{inset}" y="{inset}" width="{tile}" height="{tile}" rx="{}" fill="{color}" mask="url(#{mask_id})"/>"##,
                hairline_glyph(
                    &format!("{} {}", self.horn, self.letter),
                    scale,
                    self.center,
                    "    ",
                    "#000000"
                ),
                num(CORNER * tile)
            ),
        )
    }

    /// English: the letter without the horn in an outlined tile of the same
    /// outer size, so only the fill changes between the languages.
    fn menu_en(&self, color: &str) -> String {
        let line = 1.0;
        // The outline is centered on the path, so pull it in by half its width.
        let (tile, inset) = (MENU_TILE - line, (16.0 - MENU_TILE + line) / 2.0);
        let scale = GLYPH_SHARE * MENU_TILE / self.height;
        let center = (self.letter_center_x, self.center.1);
        svg(
            16,
            &format!(
                r##"  <rect x="{inset}" y="{inset}" width="{tile}" height="{tile}" rx="{}" fill="none" stroke="{color}" stroke-width="{line}"/>
{}"##,
                num(CORNER * MENU_TILE - line / 2.0),
                hairline_glyph(&self.letter, scale, center, "  ", color)
            ),
        )
    }
}

/// The menu bar tile's side.
const MENU_TILE: f32 = 16.0;

/// The glyph's share of its tile's height, in the app icon and the menu bar.
const GLYPH_SHARE: f32 = 0.55;
/// The tile's corner radius as a share of its side, from Apple's icon grid.
const CORNER: f32 = 185.4 / 824.0;

/// A black glyph at menu bar size. A 0.3 pt outline keeps Charm's hairlines
/// above a pixel at 16 pt.
fn hairline_glyph(d: &str, scale: f32, center: (f32, f32), indent: &str, color: &str) -> String {
    format!(
        r##"{indent}<g transform="{}">
{indent}  <path d="{d}" fill="{color}" stroke="{color}" stroke-width="{:.1}" stroke-linejoin="round"/>
{indent}</g>"##,
        place(8.0, 8.0, scale, center),
        0.3 / scale
    )
}

/// A number with up to four decimals and no trailing zeros.
fn num(n: f32) -> String {
    let s = format!("{n:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn place(x: f32, y: f32, scale: f32, (cx, cy): (f32, f32)) -> String {
    format!(
        "translate({} {}) scale({} {}) translate({} {})",
        num(x),
        num(y),
        num(scale),
        num(-scale),
        num(-cx),
        num(-cy)
    )
}

fn svg(size: u32, body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">
{body}
</svg>
"#
    )
}

/// Generate the bundled acknowledgments from cargo-about's output plus the
/// licenses cargo-about cannot see: UViet itself and the two fonts.
fn acknowledgments(sh: &Shell, resources: &Path) -> Result<()> {
    let root = root();
    let config = root.join("xtask/about.toml");
    let template = root.join("xtask/about.hbs");
    let ui_manifest = root.join("crates/uviet-ui/Cargo.toml");
    let im_manifest = root.join("crates/uviet-macos/Cargo.toml");
    let uviet = cmd!(
        sh,
        "cargo about generate --locked --fail --config {config} --manifest-path {ui_manifest} {template}"
    )
    .read()?;
    let uvietim = cmd!(
        sh,
        "cargo about generate --locked --fail --config {config} --manifest-path {im_manifest} {template}"
    )
    .read()?;

    let parts = [
        ("UViet", fs::read_to_string(root.join("LICENSE"))?),
        ("UViet dependencies", uviet),
        ("UVietIM dependencies", uvietim),
        (
            "JetBrains Mono",
            fs::read_to_string(root.join("assets/fonts/JetBrainsMono-OFL.txt"))?,
        ),
        (
            "Inter",
            fs::read_to_string(root.join("assets/fonts/Inter-OFL.txt"))?,
        ),
        (
            "Lucide",
            fs::read_to_string(root.join("assets/icon/Lucide-LICENSE.txt"))?,
        ),
    ];
    let mut text = String::new();
    for (title, body) in parts {
        text.push_str(&format!("{title}\n\n{}\n\n", body.trim()));
    }
    let path = resources.join("Acknowledgments.txt");
    sh.write_file(&path, text)?;
    println!("wrote {}", path.display());
    Ok(())
}

/// The iconset and menu TIFFs need macOS's iconutil, sips and tiffutil.
fn icons(sh: &Shell) -> Result<()> {
    let dir = root().join("assets/icon");
    let mark = Mark::read(&dir.join("uviet-mark.svg"))?;
    let work = sh.create_temp_dir()?;

    sh.write_file(dir.join("uviet.svg"), mark.app_icon(false))?;
    sh.write_file(dir.join("uviet-dark.svg"), mark.app_icon(true))?;
    let app = parse_svg(&mark.icns_master())?;
    let iconset = work.path().join("AppIcon.iconset");
    sh.create_dir(&iconset)?;
    for size in [16, 32, 128, 256, 512] {
        let name = format!("icon_{size}x{size}");
        render_png(&app, size, &iconset.join(format!("{name}.png")))?;
        render_png(&app, size * 2, &iconset.join(format!("{name}@2x.png")))?;
    }
    let icns = dir.join("AppIcon.icns");
    cmd!(sh, "iconutil -c icns -o {icns} {iconset}")
        .quiet()
        .run()?;
    println!("wrote uviet.svg, uviet-dark.svg, {}", icns.display());

    for (name, glyph_svg) in [
        ("menubar-vi", mark.menu_vi("#000000", "glyph")),
        ("menubar-en", mark.menu_en("#000000")),
    ] {
        sh.write_file(dir.join(format!("{name}.svg")), &glyph_svg)?;
        let glyph = parse_svg(&glyph_svg)?;
        let mut tiffs = Vec::new();
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let png = work.path().join(format!("{name}{suffix}.png"));
            let tiff = work.path().join(format!("{name}{suffix}.tiff"));
            render_png(&glyph, 16 * scale, &png)?;
            cmd!(sh, "sips -s format tiff {png} --out {tiff}")
                .quiet()
                .ignore_stdout()
                .run()?;
            tiffs.push(tiff);
        }
        let out = dir.join(format!("{name}.tiff"));
        cmd!(sh, "tiffutil -cathidpicheck {tiffs...} -out {out}")
            .quiet()
            .ignore_stderr()
            .run()?;
        println!("wrote {name}.svg, {}", out.display());
    }
    ui_icons(sh, &mark)?;
    Ok(())
}

/// The Lucide release the UI icons are generated from.
const LUCIDE_VERSION: &str = "1.88.0";

struct VectorIcon {
    name: String,
    icon_name: String,
    view: f32,
    body: String,
}

fn svg_body(svg: &str) -> Result<&str> {
    let start = svg.find('>').context("SVG root")? + 1;
    let end = svg.rfind("</svg>").context("SVG close")?;
    Ok(svg[start..end].trim())
}

fn lucide_icon(sh: &Shell, file: &'static str) -> Result<VectorIcon> {
    let url = format!(
        "https://raw.githubusercontent.com/lucide-icons/lucide/{LUCIDE_VERSION}/icons/{file}.svg"
    );
    let svg = cmd!(sh, "curl -fsSL {url}").read()?;
    let body = format!(
        r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</g>"#,
        svg_body(&svg)?
    );
    Ok(VectorIcon {
        name: file.to_uppercase(),
        icon_name: format!("lucide-{file}"),
        view: 24.0,
        body,
    })
}

/// Write the icons the Rune settings app draws itself: the menu bar shapes in
/// `currentColor`, and the Lucide plus/remove glyphs.
fn ui_icons(sh: &Shell, mark: &Mark) -> Result<()> {
    let vi = mark.menu_vi("currentColor", "uviet-vi-mask");
    let en = mark.menu_en("currentColor");

    let icons = vec![
        VectorIcon {
            name: "VI".to_owned(),
            icon_name: "uviet-vi".to_owned(),
            view: 16.0,
            body: svg_body(&vi)?.to_owned(),
        },
        VectorIcon {
            name: "EN".to_owned(),
            icon_name: "uviet-en".to_owned(),
            view: 16.0,
            body: svg_body(&en)?.to_owned(),
        },
        lucide_icon(sh, "plus")?,
        lucide_icon(sh, "x")?,
    ];

    let mut out =
        String::from("//! @generated by `cargo xtask icons`; do not edit.\n\nuse rune::Icon;\n\n");
    for icon in icons {
        out.push_str(&format!(
            "pub static {}: Icon = Icon {{\n    name: \"{}\",\n    view: {:.1},\n    body: r##\"{}\"##,\n}};\n\n",
            icon.name, icon.icon_name, icon.view, icon.body
        ));
    }
    let path = root().join("crates/uviet-ui/src/icons.rs");
    sh.write_file(&path, format!("{}\n", out.trim_end()))?;
    println!("wrote {}", path.display());

    let license =
        format!("https://raw.githubusercontent.com/lucide-icons/lucide/{LUCIDE_VERSION}/LICENSE");
    let license_text = cmd!(sh, "curl -fsSL {license}").read()?;
    let license_path = root().join("assets/icon/Lucide-LICENSE.txt");
    sh.write_file(&license_path, license_text)?;
    println!("wrote {}", license_path.display());
    Ok(())
}
