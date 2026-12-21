//! Developer tasks (`cargo xtask <task>`).
//!
//! - `codegen` — regenerate `crates/bshb-model/src/generated/` from `crates/bshb-ha/schema.json`.
//! - `codegen --check` — fail if the generated code is out of date.
//! - `translations` — regenerate the translation files of `custom_components/bshb`.
//! - `translations --check` — fail if they are out of date.

mod codegen;
mod translations;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["codegen"] => codegen::run(&workspace_root(), false),
        ["codegen", "--check"] => codegen::run(&workspace_root(), true),
        ["translations"] => translations::run(&workspace_root(), false),
        ["translations", "--check"] => translations::run(&workspace_root(), true),
        _ => Err("usage: cargo xtask codegen|translations [--check]".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// The workspace root (parent of the `xtask` crate).
fn workspace_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap_or(manifest).to_path_buf()
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_code_is_up_to_date() {
        if let Err(message) = super::codegen::run(&super::workspace_root(), true) {
            panic!("{message}");
        }
    }

    #[test]
    fn translations_are_up_to_date() {
        if let Err(message) = super::translations::run(&super::workspace_root(), true) {
            panic!("{message}");
        }
    }
}
