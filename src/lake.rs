use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocatedMessage {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildReport {
    pub ok: bool,
    pub exit_code: i32,
    pub errors: Vec<LocatedMessage>,
    pub warnings: Vec<LocatedMessage>,
}

static LOCATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:(?P<prefix>error|warning|info):\s+)?(?P<file>[^\s:]+\.lean):(?P<line>\d+):(?P<col>\d+):\s*(?P<rest>.*)$",
    )
    .expect("lake diagnostic regex")
});

pub fn lean_command(program: &str) -> Command {
    let mut command = Command::new(program);
    if let Some(path) = augmented_path() {
        command.env("PATH", path);
    }
    command
}

pub fn augmented_path() -> Option<String> {
    let mut parts = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        let elan = PathBuf::from(home).join(".elan/bin");
        if elan.is_dir() {
            parts.push(elan.display().to_string());
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        parts.push(path);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(":"))
    }
}

pub fn find_project(start: &Path) -> Option<PathBuf> {
    let mut current = if start.is_dir() {
        start.to_path_buf()
    } else {
        start.parent()?.to_path_buf()
    };
    loop {
        if current.join("lakefile.toml").is_file() || current.join("lakefile.lean").is_file() {
            return Some(current);
        }
        if !current.pop() {
            return None;
        }
    }
}

pub fn read_toolchain(project: &Path) -> Result<String> {
    let text = fs::read_to_string(project.join("lean-toolchain"))?;
    Ok(text.trim().to_string())
}

pub fn project_lean_files(project: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    walk_lean(project, &mut files)?;
    files.sort();
    Ok(files)
}

fn walk_lean(dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == ".lake" || name == ".git" || name == ".lean-anything" || name == "target" {
            continue;
        }
        if path.is_dir() {
            walk_lean(&path, files)?;
        } else if name.ends_with(".lean") && name != "lakefile.lean" {
            files.push(path);
        }
    }
    Ok(())
}

pub fn profile_is_mathlib(project: &Path) -> bool {
    fs::read_to_string(project.join("formalization.yaml"))
        .map(|text| {
            text.lines().any(|line| {
                let trimmed = line.split('#').next().unwrap_or("").trim();
                trimmed == "profile: mathlib"
            })
        })
        .unwrap_or(false)
}

pub fn lake_cache_get(project: &Path) -> Result<Output> {
    lean_command("lake")
        .args(["exe", "cache", "get"])
        .current_dir(project)
        .output()
        .map_err(|err| {
            Error::message(format!(
                "failed to run `lake exe cache get` in {}: {err}",
                project.display()
            ))
        })
}

pub fn ensure_mathlib_cache(project: &Path) -> Result<()> {
    if !profile_is_mathlib(project) {
        return Ok(());
    }
    let output = lake_cache_get(project)?;
    if output.status.success() {
        return Ok(());
    }
    let mut detail = String::from_utf8_lossy(&output.stderr).into_owned();
    if detail.trim().is_empty() {
        detail = String::from_utf8_lossy(&output.stdout).into_owned();
    }
    let detail: String = detail.chars().take(1500).collect();
    Err(Error::message(format!(
        "`lake exe cache get` failed in {}: {detail}",
        project.display()
    )))
}

pub fn lake_build(project: &Path) -> Result<BuildReport> {
    if let Err(err) = ensure_mathlib_cache(project) {
        return Ok(BuildReport {
            ok: false,
            exit_code: 1,
            errors: vec![LocatedMessage {
                file: "lakefile.toml".to_string(),
                line: 1,
                column: 1,
                severity: "error".to_string(),
                message: err.to_string(),
            }],
            warnings: Vec::new(),
        });
    }
    let output = lean_command("lake")
        .arg("build")
        .arg("--wfail")
        .current_dir(project)
        .output()
        .map_err(|err| {
            Error::message(format!(
                "failed to run `lake build` in {}: {err}",
                project.display()
            ))
        })?;
    Ok(report_from_output(&output))
}

pub fn lake_env_lean(project: &Path, file: &Path) -> Result<Output> {
    lean_command("lake")
        .args(["env", "lean"])
        .arg(file)
        .current_dir(project)
        .output()
        .map_err(|err| Error::message(format!("failed to run `lake env lean`: {err}")))
}

pub fn report_from_output(output: &Output) -> BuildReport {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for line in text.lines() {
        let Some(caps) = LOCATED.captures(line) else {
            continue;
        };
        let rest = caps
            .name("rest")
            .map(|item| item.as_str())
            .unwrap_or("")
            .trim();
        let prefix = caps.name("prefix").map(|item| item.as_str());
        let severity = severity_of(prefix, rest);
        let message = rest
            .trim_start_matches("error:")
            .trim_start_matches("warning:")
            .trim_start_matches("info:")
            .trim()
            .trim_start_matches("error(")
            .to_string();
        let cleaned = if let Some(stripped) = strip_error_code(rest) {
            stripped
        } else {
            message
        };
        let located = LocatedMessage {
            file: caps
                .name("file")
                .map(|item| item.as_str().to_string())
                .unwrap_or_default(),
            line: caps
                .name("line")
                .and_then(|item| item.as_str().parse().ok())
                .unwrap_or(0),
            column: caps
                .name("col")
                .and_then(|item| item.as_str().parse().ok())
                .unwrap_or(0),
            severity: severity.to_string(),
            message: cleaned,
        };
        match severity {
            "error" => errors.push(located),
            "warning" => warnings.push(located),
            _ => {}
        }
    }
    let exit_code = output.status.code().unwrap_or(1);
    if !output.status.success() && errors.is_empty() {
        errors.push(LocatedMessage {
            file: "lake".to_string(),
            line: 0,
            column: 0,
            severity: "error".to_string(),
            message: format!(
                "lake build --wfail exited {exit_code}: {}",
                output_tail(&text)
            ),
        });
    }
    BuildReport {
        ok: output.status.success() && errors.is_empty(),
        exit_code,
        errors,
        warnings,
    }
}

/// Last non-empty lines of a Lake log that did not match `file:line:col`.
fn output_tail(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(20);
    let joined = lines[start..].join("\n");
    const MAX_CHARS: usize = 1500;
    let count = joined.chars().count();
    if joined.is_empty() {
        "lake produced no output".to_string()
    } else if count > MAX_CHARS {
        joined.chars().skip(count - MAX_CHARS).collect()
    } else {
        joined
    }
}

fn strip_error_code(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let rest = rest.strip_prefix("error")?;
    let rest = rest.trim_start();
    if let Some(stripped) = rest.strip_prefix('(') {
        let (_, after) = stripped.split_once("):")?;
        return Some(after.trim().to_string());
    }
    Some(rest.trim_start_matches(':').trim().to_string())
}

fn severity_of(prefix: Option<&str>, rest: &str) -> &'static str {
    if prefix == Some("warning") || rest.starts_with("warning") {
        "warning"
    } else if prefix == Some("info") || rest.starts_with("info") {
        "info"
    } else if prefix == Some("error") || rest.starts_with("error") || prefix.is_none() {
        "error"
    } else {
        "info"
    }
}

pub fn relative_path(from_dir: &Path, to: &Path) -> String {
    let from = fs::canonicalize(from_dir).unwrap_or_else(|_| from_dir.to_path_buf());
    let to = fs::canonicalize(to).unwrap_or_else(|_| to.to_path_buf());
    let from_comps: Vec<_> = from.components().collect();
    let to_comps: Vec<_> = to.components().collect();
    let mut shared = 0usize;
    while shared < from_comps.len()
        && shared < to_comps.len()
        && from_comps[shared] == to_comps[shared]
    {
        shared += 1;
    }
    let mut out = PathBuf::new();
    for _ in shared..from_comps.len() {
        out.push("..");
    }
    for component in &to_comps[shared..] {
        out.push(component);
    }
    if out.as_os_str().is_empty() {
        ".".to_string()
    } else {
        out.display().to_string().replace('\\', "/")
    }
}

#[cfg(test)]
mod tests {
    use super::report_from_output;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Output;

    fn output(stdout: &str, code: i32) -> Output {
        Output {
            status: ExitStatusExt::from_raw(code << 8),
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        }
    }

    #[test]
    fn parses_lake_and_lean_error_lines() {
        let report = report_from_output(&output(
            "error: Probe.lean:10:8: declaration uses `sorry`\nAx.lean:2:14: error(lean.unknownIdentifier): Unknown constant `Probe.t`\ninfo: Probe.lean:3:0: elaborated\n",
            1,
        ));
        assert_eq!(report.errors.len(), 2);
        assert_eq!(report.errors[0].line, 10);
        assert!(report.errors[0].message.contains("sorry"));
        assert!(report.errors[1].message.contains("Unknown constant"));
        assert!(!report.ok);
        assert!(report
            .errors
            .iter()
            .all(|error| !error.message.contains("exited 1")));
    }

    #[test]
    fn nonzero_exit_without_diagnostics_keeps_the_output_tail() {
        let report = report_from_output(&Output {
            status: ExitStatusExt::from_raw(1 << 8),
            stdout: b"info: Building LeanAnything\n".to_vec(),
            stderr: b"error: build failed\n".to_vec(),
        });
        assert!(!report.ok);
        assert_eq!(report.exit_code, 1);
        assert_eq!(report.errors.len(), 1);
        assert!(report.errors[0].message.contains("exited 1"));
        assert!(report.errors[0].message.contains("error: build failed"));
        assert!(report.errors[0].message.contains("Building LeanAnything"));
    }
}
