//! `cargo xtask codegen`: generates `crates/bshb-model/src/generated/` from `crates/bshb-ha/schema.json`.
//!
//! The generator reads the schema, plans names (deduplicating enums with identical values),
//! emits Rust source and formats it with `rustfmt`, so `cargo fmt` leaves it unchanged.

mod emit;
mod naming;
mod schema;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Location of the schema, relative to the workspace root.
const SCHEMA: &str = "crates/bshb-ha/schema.json";
/// Location of the generated code, relative to the workspace root.
const OUTPUT: &str = "crates/bshb-model/src/generated";

/// Generates the code and writes it, or with `check` only compares it with the files on disk.
pub(crate) fn run(root: &Path, check: bool) -> Result<(), String> {
    let files = render(root)?;
    let dir = root.join(OUTPUT);
    if check {
        let stale = stale_files(&dir, &files)?;
        if stale.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "generated code is out of date ({}); run `cargo xtask codegen`",
                stale.join(", ")
            ))
        }
    } else {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for name in stale_files(&dir, &files)? {
            let path = dir.join(&name);
            match files.iter().find(|(file, _)| *file == name) {
                Some((_, content)) => std::fs::write(&path, content),
                None => std::fs::remove_file(&path),
            }
            .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(())
    }
}

/// The formatted generated files.
fn render(root: &Path) -> Result<Vec<(&'static str, String)>, String> {
    let path = root.join(SCHEMA);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let schema: schema::Schema =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    emit::generate(&schema)
        .into_iter()
        .map(|(name, source)| {
            Ok((
                name,
                rustfmt(root, &source).map_err(|e| format!("{name}: {e}"))?,
            ))
        })
        .collect()
}

/// Names of files in `dir` that differ from `files`, are missing, or should not exist.
fn stale_files(dir: &Path, files: &[(&'static str, String)]) -> Result<Vec<String>, String> {
    let mut stale = Vec::new();
    for (name, content) in files {
        let current = std::fs::read_to_string(dir.join(name))
            .map(|text| text.replace("\r\n", "\n"))
            .ok();
        if current.as_deref() != Some(content.as_str()) {
            stale.push((*name).to_owned());
        }
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !files.iter().any(|(file, _)| *file == name) {
                stale.push(name);
            }
        }
    }
    Ok(stale)
}

/// Formats Rust source with the toolchain's `rustfmt` (same as `cargo fmt`).
fn rustfmt(root: &Path, source: &str) -> Result<String, String> {
    let rustfmt =
        std::env::var_os("RUSTFMT").map_or_else(|| PathBuf::from("rustfmt"), PathBuf::from);
    let mut child = Command::new(rustfmt)
        .args(["--edition", "2024", "--emit", "stdout"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run rustfmt: {e}"))?;
    child
        .stdin
        .take()
        .ok_or("rustfmt has no stdin")?
        .write_all(source.as_bytes())
        .map_err(|e| format!("cannot write to rustfmt: {e}"))?;
    let output = child
        .wait_with_output()
        .map_err(|e| format!("rustfmt failed: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "rustfmt failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout)
        .map(|text| text.replace("\r\n", "\n"))
        .map_err(|e| format!("rustfmt output is not UTF-8: {e}"))
}
