use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::error::{Error, Result};
use crate::evidence::Authority;
use crate::evidence::{Coverage, Evidence, ProvenanceSpan, Status};
use crate::formalization::{fresh_formalization, write_formalization};
use crate::lake::relative_path;
use crate::PINNED_TOOLCHAIN;

pub struct InitOptions<'a> {
    pub path: &'a Path,
    pub name: &'a str,
    pub lean_lib: Option<&'a Path>,
    pub force: bool,
}

pub fn module_name(package: &str) -> String {
    let mut out = String::new();
    let mut capitalize = true;
    for ch in package.chars() {
        if ch == '-' || ch == '_' || ch == ' ' {
            capitalize = true;
        } else if capitalize {
            out.extend(ch.to_uppercase());
            capitalize = false;
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() {
        "Formalization".to_string()
    } else {
        out
    }
}

pub fn valid_package_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(ch) if ch.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

pub fn discover_lean_lib(start: &Path) -> Option<PathBuf> {
    let mut current = if start.is_dir() {
        start.to_path_buf()
    } else {
        start.parent()?.to_path_buf()
    };
    loop {
        let candidate = current.join("lean/LeanAnything/lakefile.toml");
        if candidate.is_file() {
            return Some(current.join("lean/LeanAnything"));
        }
        if !current.pop() {
            return None;
        }
    }
}

pub fn scaffold(opts: InitOptions<'_>) -> Result<Evidence> {
    if !valid_package_name(opts.name) {
        return Err(Error::message(
            "package name must start with a letter and contain only letters, digits, `_`, or `-`",
        ));
    }
    if opts.path.exists() {
        let mut entries = fs::read_dir(opts.path)?;
        if entries.next().is_some() && !opts.force {
            return Err(Error::message(format!(
                "{} is not empty; pass --force to write into it",
                opts.path.display()
            )));
        }
    }
    fs::create_dir_all(opts.path)?;
    let module = if opts.name.chars().all(|ch| ch.is_ascii_alphanumeric())
        && opts
            .name
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
    {
        opts.name.to_string()
    } else {
        module_name(opts.name)
    };
    let lean_lib = match opts
        .lean_lib
        .map(Path::to_path_buf)
        .or_else(|| discover_lean_lib(opts.path))
        .or_else(|| {
            discover_lean_lib(&std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        }) {
        Some(path) => path,
        None => {
            return Err(Error::message(
                "could not find lean/LeanAnything; pass --lean-lib PATH",
            ));
        }
    };
    if !lean_lib.join("lakefile.toml").is_file() {
        return Err(Error::message(format!(
            "{} is not a LeanAnything Lake package",
            lean_lib.display()
        )));
    }
    let relative = relative_path(opts.path, &lean_lib);
    fs::write(
        opts.path.join("lean-toolchain"),
        format!("{PINNED_TOOLCHAIN}\n"),
    )?;
    fs::write(
        opts.path.join("lakefile.toml"),
        lakefile(opts.name, &module, &relative),
    )?;
    fs::create_dir_all(opts.path.join("sources"))?;
    fs::write(
        opts.path.join("sources/document.md"),
        "# Document\n\n## 1. Scope\n\n1.1 Replace this clause with the source text to formalize.\n",
    )?;
    fs::create_dir_all(opts.path.join("ingest"))?;
    fs::write(
        opts.path.join(format!("{module}.lean")),
        starter_module(&module),
    )?;
    let form = fresh_formalization(opts.name, &module);
    write_formalization(&opts.path.join("formalization.yaml"), &form)?;
    let module_file = format!("{module}.lean");
    let created = [
        "lean-toolchain",
        "lakefile.toml",
        "formalization.yaml",
        "sources/document.md",
        module_file.as_str(),
    ];
    Ok(Evidence::draft(
        "init",
        &opts.path.display().to_string(),
        Status::Pass,
        Authority::ExecutableCheck,
        json!({
            "package": opts.name,
            "module": module,
            "lean_lib": relative,
            "toolchain": PINNED_TOOLCHAIN,
            "created": created,
        }),
        vec![ProvenanceSpan {
            source: opts.path.display().to_string(),
            passage_id: None,
            start_line: None,
            end_line: None,
            content_hash: String::new(),
            quote: None,
        }],
        Coverage::empty(),
        vec![
            "The scaffold does not pass `gate` until a source is ingested and rules with witnesses replace the placeholder module.".to_string(),
            format!("Lake options pin autoImplicit=false, warn.sorry=true, and warningAsError=true on {PINNED_TOOLCHAIN}."),
        ],
        Vec::new(),
    ))
}

fn lakefile(package: &str, module: &str, lean_lib: &str) -> String {
    format!(
        r#"name = "{package}"
version = "0.1.0"
defaultTargets = ["{module}"]

[leanOptions]
autoImplicit = false
warn.sorry = true
warningAsError = true

[[require]]
name = "LeanAnything"
path = "{lean_lib}"

[[lean_lib]]
name = "{module}"
"#
    )
}

fn starter_module(module: &str) -> String {
    format!(
        r#"import LeanAnything

namespace {module}

/-- Replace this scaffold with traced rules. Do not add sorry or custom axioms. -/
def scaffoldNote : String := "formalization scaffold"

end {module}
"#
    )
}
