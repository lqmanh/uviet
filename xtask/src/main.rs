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
    /// Assemble UViet.app under target/bundle.
    Bundle {
        #[arg(long)]
        release: bool,
    },
    /// Bundle, then replace and register the input method in ~/Library/Input Methods.
    Install,
    /// Stop the input method and remove the installed bundle.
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

const TEMPLATE: &str = "platform/macos/Info.plist";

fn executable_name(sh: &Shell) -> Result<String> {
    Ok(cmd!(sh, "plutil -extract CFBundleExecutable raw -o - {TEMPLATE}").read()?)
}

fn bundle(sh: &Shell, release: bool) -> Result<PathBuf> {
    // Only the input method, so the UI's dependencies can't unify features into it.
    let profile = if release { "release" } else { "debug" };
    let release_flag = release.then_some("--release");
    cmd!(sh, "cargo build -p uviet-macos --locked {release_flag...}").run()?;

    let executable = executable_name(sh)?;
    let pkgid = cmd!(sh, "cargo pkgid -p uviet-macos").read()?;
    let version = pkgid
        .rsplit(['#', '@'])
        .next()
        .context("parsing cargo pkgid")?;

    let app = root().join(format!("target/bundle/{executable}.app"));
    let contents = app.join("Contents");
    sh.remove_path(&app)?;
    sh.copy_file(
        root().join(format!("target/{profile}/{executable}")),
        sh.create_dir(contents.join("MacOS"))?,
    )?;
    let resources = sh.create_dir(contents.join("Resources"))?;
    for icon in ["AppIcon.icns", "menubar-vi.tiff"] {
        sh.copy_file(root().join("assets/icon").join(icon), &resources)?;
    }

    let plist = contents.join("Info.plist");
    sh.copy_file(TEMPLATE, &plist)?;
    for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
        cmd!(sh, "plutil -replace {key} -string {version} {plist}")
            .quiet()
            .run()?;
    }
    cmd!(sh, "codesign --force --sign - {app}").quiet().run()?;
    println!("bundled {}", app.display());
    Ok(app)
}

fn installed_app(sh: &Shell) -> Result<PathBuf> {
    let home = std::env::home_dir().context("no home directory")?;
    let name = executable_name(sh)?;
    Ok(home
        .join("Library/Input Methods")
        .join(format!("{name}.app")))
}

/// A running instance keeps serving the old bundle until it exits.
fn stop_running_instance(sh: &Shell, installed: &Path) -> Result<()> {
    let binary = installed.join("Contents/MacOS");
    cmd!(sh, "pkill -f {binary}")
        .quiet()
        .ignore_status()
        .run()?;
    Ok(())
}

fn install(sh: &Shell) -> Result<()> {
    let app = bundle(sh, false)?;
    let installed = installed_app(sh)?;
    stop_running_instance(sh, &installed)?;
    sh.remove_path(&installed)?;
    cmd!(sh, "ditto {app} {installed}").run()?;
    register_input_source(&installed)?;
    println!("installed {}", installed.display());
    println!(
        "enable it in System Settings > Keyboard > Input Sources > Edit > + (Vietnamese > UViet), or log out and back in to refresh the list"
    );
    Ok(())
}

fn uninstall(sh: &Shell) -> Result<()> {
    let installed = installed_app(sh)?;
    stop_running_instance(sh, &installed)?;
    sh.remove_path(&installed)?;
    println!("removed {}", installed.display());
    Ok(())
}

/// Registering lists a new or moved bundle in System Settings without
/// logging out. No command-line tool does this; the CFURL is built with a
/// two-function CoreFoundation extern rather than a new dependency.
fn register_input_source(app: &Path) -> Result<()> {
    use std::ffi::c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: *const c_void,
            path: *const u8,
            length: isize,
            is_directory: bool,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }
    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISRegisterInputSource(location: *const c_void) -> i32;
    }

    let bytes = app.as_os_str().as_encoded_bytes();
    // SAFETY: `bytes` outlives the call, and its length is passed alongside it.
    let url = unsafe {
        CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            true,
        )
    };
    anyhow::ensure!(!url.is_null(), "creating a URL for {}", app.display());
    // SAFETY: `url` is a valid CFURL created above.
    let status = unsafe { TISRegisterInputSource(url) };
    // SAFETY: releases the single reference created above.
    unsafe { CFRelease(url) };
    anyhow::ensure!(status == 0, "TISRegisterInputSource failed: {status}");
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
    width: f32,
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
            width: right - left,
            height: bottom - top,
        })
    }

    /// The .icns master: the glyph at 60% of the 824 px tile on Apple's 1024 px grid.
    fn app_icon(&self) -> String {
        let place = place(512.0, 512.0, 0.6 * 824.0 / self.height, self.center);
        svg(
            1024,
            "App icon",
            &format!(
                r##"  <rect x="100" y="100" width="824" height="824" rx="185.4" fill="{CREAM}"/>
  <g transform="{place}">
    <path d="{}" fill="{}"/>
    <path d="{}" fill="{}"/>
  </g>"##,
                self.horn, self.horn_fill, self.letter, self.letter_fill
            ),
        )
    }

    /// A template image filling the 16 pt box. The English icon drops the horn.
    fn menu_icon(&self, horn: bool) -> String {
        let scale = 15.0 / self.width;
        let (center, d) = if horn {
            (self.center, format!("{} {}", self.horn, self.letter))
        } else {
            ((self.letter_center_x, self.center.1), self.letter.clone())
        };
        // A 0.3 pt outline keeps Charm's hairlines above a pixel at 16 pt.
        let stroke = format!("{:.1}", 0.3 / scale);
        svg(
            16,
            "Menu bar template image",
            &format!(
                r##"  <g transform="{}">
    <path d="{d}" fill="#000000" stroke="#000000" stroke-width="{stroke}" stroke-linejoin="round"/>
  </g>"##,
                place(8.0, 8.0, scale, center)
            ),
        )
    }
}

fn place(x: f32, y: f32, scale: f32, (cx, cy): (f32, f32)) -> String {
    let num = |n: f32| {
        let s = format!("{n:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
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

fn svg(size: u32, what: &str, body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">
  <!-- {what}, generated from uviet-mark.svg by `cargo xtask icons`. Don't edit. -->
{body}
</svg>
"#
    )
}

/// The iconset and menu TIFFs need macOS's iconutil, sips and tiffutil.
fn icons(sh: &Shell) -> Result<()> {
    let dir = root().join("assets/icon");
    let mark = Mark::read(&dir.join("uviet-mark.svg"))?;
    let work = sh.create_temp_dir()?;

    let app_svg = mark.app_icon();
    sh.write_file(dir.join("uviet.svg"), &app_svg)?;
    let app = parse_svg(&app_svg)?;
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
    println!("wrote uviet.svg, {}", icns.display());

    for (name, horn) in [("menubar-vi", true), ("menubar-en", false)] {
        let glyph_svg = mark.menu_icon(horn);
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
    Ok(())
}
