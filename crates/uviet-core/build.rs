//! Reads the workspace lock so the recording header can name the exact uvie
//! build: the crate exposes no version constant, and the git commit is what
//! tells builds apart.

use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let lock = manifest_dir.join("../../Cargo.lock");
    println!("cargo:rerun-if-changed={}", lock.display());

    let raw = std::fs::read_to_string(&lock).unwrap_or_default();
    let (version, source) =
        uvie(&raw).unwrap_or_else(|| ("unknown".to_owned(), "unknown".to_owned()));

    println!("cargo:rustc-env=UVIE_VERSION={version}");
    println!("cargo:rustc-env=UVIE_SOURCE={source}");
}

/// The `uvie` package's version and a short source label in a lockfile.
fn uvie(raw: &str) -> Option<(String, String)> {
    let mut block = false;
    let mut version = None;
    let mut source = None;
    for line in raw.lines() {
        let line = line.trim();
        if line == "[[package]]" {
            if block && version.is_some() {
                break;
            }
            block = true;
            continue;
        }
        if !block {
            continue;
        }
        if let Some(name) = value(line, "name") {
            block = name == "uvie";
            continue;
        }
        if let Some(found) = value(line, "version") {
            version = Some(found.to_owned());
        }
        if let Some(found) = value(line, "source") {
            source = Some(found.to_owned());
        }
    }
    let version = version?;
    let source = source.map_or_else(|| "path".to_owned(), |source| source_label(&source));
    Some((version, source))
}

fn value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?.strip_prefix(" = ")?;
    rest.strip_prefix('"')?.strip_suffix('"')
}

fn source_label(source: &str) -> String {
    if let Some((_, rev)) = source.rsplit_once('#') {
        rev.to_owned()
    } else if source.starts_with("registry+") {
        "registry".to_owned()
    } else {
        source.to_owned()
    }
}
