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
    /// Export AppIcon.icns and the menu bar TIFFs from the SVGs in assets/icon.
    Icons,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let sh = Shell::new()?;
    sh.change_dir(root());
    match cli.task {
        Task::Icons => icons(&sh),
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the workspace root")
        .to_path_buf()
}

fn load_svg(path: &Path) -> Result<usvg::Tree> {
    let data = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    usvg::Tree::from_data(&data, &usvg::Options::default())
        .with_context(|| format!("parsing {}", path.display()))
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

/// The iconset and menu TIFFs need macOS's iconutil, sips and tiffutil.
fn icons(sh: &Shell) -> Result<()> {
    let dir = root().join("assets/icon");
    let work = sh.create_temp_dir()?;

    let iconset = work.path().join("AppIcon.iconset");
    sh.create_dir(&iconset)?;
    let master = load_svg(&dir.join("uviet.svg"))?;
    for size in [16, 32, 128, 256, 512] {
        render_png(
            &master,
            size,
            &iconset.join(format!("icon_{size}x{size}.png")),
        )?;
        render_png(
            &master,
            size * 2,
            &iconset.join(format!("icon_{size}x{size}@2x.png")),
        )?;
    }
    let icns = dir.join("AppIcon.icns");
    cmd!(sh, "iconutil -c icns -o {icns} {iconset}")
        .quiet()
        .run()?;
    println!("wrote {}", icns.display());

    let mut glyphs: Vec<PathBuf> = sh
        .read_dir(&dir)?
        .into_iter()
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("menubar-") && name.ends_with(".svg")
        })
        .collect();
    glyphs.sort();
    for path in glyphs {
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .context("menu icon file names are UTF-8")?;
        let glyph = load_svg(&path)?;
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
        println!("wrote {}", out.display());
    }
    Ok(())
}
