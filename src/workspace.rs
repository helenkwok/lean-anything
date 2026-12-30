//! Lake projects as they are on disk: what they build, what they depend on,
//! and how to take a throwaway copy. Nothing here writes to a project.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::error::{Error, Result};
use crate::lake::lean_command;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Library {
    pub name: String,
    pub roots: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Requirement {
    pub name: String,
    pub path: Option<String>,
    pub rev: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Lakefile {
    pub name: String,
    pub default_targets: Vec<String>,
    pub libraries: Vec<Library>,
    pub executables: Vec<Library>,
    pub requires: Vec<Requirement>,
}

impl Lakefile {
    /// Module roots a plain `lake build` compiles as libraries.
    pub fn default_roots(&self) -> Vec<String> {
        self.libraries
            .iter()
            .filter(|lib| {
                self.default_targets.is_empty() || self.default_targets.contains(&lib.name)
            })
            .flat_map(|lib| lib.roots.clone())
            .collect()
    }
}

pub fn is_lake_project(dir: &Path) -> bool {
    dir.join("lakefile.toml").is_file() || dir.join("lakefile.lean").is_file()
}

/// Reads `lakefile.toml`, or asks Lake to translate a `lakefile.lean`.
pub fn read_lakefile(project: &Path) -> Result<Lakefile> {
    let toml = project.join("lakefile.toml");
    if toml.is_file() {
        return Ok(parse_lakefile(&fs::read_to_string(toml)?));
    }
    let scratch = scratch_dir("lakefile")?;
    let out = scratch.path().join("lakefile.toml");
    let run = lean_command("lake")
        .args(["translate-config", "toml"])
        .arg(&out)
        .current_dir(project)
        .output()?;
    if !run.status.success() {
        return Err(Error::message(format!(
            "could not read {}: {}",
            project.join("lakefile.lean").display(),
            String::from_utf8_lossy(&run.stderr).trim()
        )));
    }
    Ok(parse_lakefile(&fs::read_to_string(out)?))
}

/// The subset of TOML that Lake configurations use: tables, strings, and string arrays.
pub fn parse_lakefile(text: &str) -> Lakefile {
    let mut file = Lakefile::default();
    let mut section = String::new();
    let mut lines = text.lines();
    while let Some(raw) = lines.next() {
        let mut line = strip_comment(raw).trim().to_string();
        if line.starts_with('[') && !line.contains('=') {
            section = line.trim_matches(['[', ']']).trim().to_string();
            match section.as_str() {
                "lean_lib" => file.libraries.push(Library::default()),
                "lean_exe" => file.executables.push(Library::default()),
                "require" => file.requires.push(Requirement::default()),
                _ => {}
            }
            continue;
        }
        while line.matches('[').count() > line.matches(']').count() {
            let Some(next) = lines.next() else { break };
            line.push(' ');
            line.push_str(strip_comment(next).trim());
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let strings = quoted(value);
        let first = strings.first().cloned();
        match (section.as_str(), key.trim()) {
            ("", "name") => file.name = first.unwrap_or_default(),
            ("", "defaultTargets") => file.default_targets = strings,
            ("lean_lib", key) => set_library(file.libraries.last_mut(), key, strings),
            ("lean_exe", key) => set_library(file.executables.last_mut(), key, strings),
            ("require", key) => {
                if let Some(item) = file.requires.last_mut() {
                    match key {
                        "name" => item.name = first.unwrap_or_default(),
                        "path" => item.path = first,
                        "rev" => item.rev = first,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    for item in file.libraries.iter_mut().chain(&mut file.executables) {
        if item.roots.is_empty() {
            item.roots = vec![item.name.clone()];
        }
    }
    file
}

fn set_library(item: Option<&mut Library>, key: &str, strings: Vec<String>) {
    let Some(item) = item else { return };
    match key {
        "name" => item.name = strings.first().cloned().unwrap_or_default(),
        "roots" | "root" => item.roots = strings,
        _ => {}
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    for (index, ch) in line.char_indices() {
        match ch {
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..index],
            _ => {}
        }
    }
    line
}

fn quoted(value: &str) -> Vec<String> {
    value
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

pub fn toolchain(project: &Path) -> Option<String> {
    fs::read_to_string(project.join("lean-toolchain"))
        .ok()
        .map(|text| text.trim().to_string())
}

/// Path dependencies of `project`, transitively, by package name.
pub fn path_dependencies(project: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut found = BTreeMap::new();
    let mut todo = vec![project.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for item in read_lakefile(&dir)?.requires {
            let Some(path) = item.path else { continue };
            let target = normalize(&dir.join(path));
            if !is_lake_project(&target) {
                return Err(Error::message(format!(
                    "{} requires `{}` at {}, which is not a Lake project",
                    dir.display(),
                    item.name,
                    target.display()
                )));
            }
            if found.insert(item.name, target.clone()).is_none() {
                todo.push(target);
            }
        }
    }
    Ok(found)
}

/// Resolves `.` and `..` without touching the disk, so symlinked folders keep their own names.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

pub fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let run = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    run.status
        .success()
        .then(|| String::from_utf8_lossy(&run.stdout).trim().to_string())
}

/// True when `dir` is itself the top of a Git checkout, not just a folder inside one.
pub fn is_git_root(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// A temporary directory removed on drop.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn scratch_dir(label: &str) -> Result<Scratch> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "lean-anything-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir)?;
    Ok(Scratch(fs::canonicalize(dir)?))
}

/// Copies `project` and its path dependencies into a scratch folder, keeping their relative
/// layout so `path = "../core"` still resolves. A Git checkout is cloned at HEAD, so uncommitted
/// work is left out; any other folder is copied without its build output.
pub fn snapshot(project: &Path) -> Result<(Scratch, PathBuf)> {
    let project = normalize(&std::path::absolute(project)?);
    let mut dirs = vec![project.clone()];
    dirs.extend(path_dependencies(&project)?.into_values());
    dirs.sort();
    dirs.dedup();
    let mut base = project.parent().unwrap_or(&project).to_path_buf();
    while !dirs.iter().all(|dir| dir.starts_with(&base)) {
        if !base.pop() {
            return Err(Error::message("the path dependencies share no folder"));
        }
    }
    let scratch = scratch_dir("copy")?;
    for dir in &dirs {
        let target = scratch
            .path()
            .join(dir.strip_prefix(&base).expect("base is a prefix"));
        fs::create_dir_all(target.parent().expect("inside the scratch folder"))?;
        if is_git_root(dir) {
            let run = Command::new("git")
                .args(["clone", "--quiet", "--no-hardlinks"])
                .arg(dir)
                .arg(&target)
                .output()?;
            if !run.status.success() {
                return Err(Error::message(format!(
                    "could not clone {}: {}",
                    dir.display(),
                    String::from_utf8_lossy(&run.stderr).trim()
                )));
            }
        } else {
            copy_tree(dir, &target)?;
        }
    }
    let copy = scratch
        .path()
        .join(project.strip_prefix(&base).expect("base is a prefix"));
    Ok((scratch, copy))
}

const SKIPPED_DIRS: &[&str] = &[".lake", ".git", ".lean-anything", "target", "node_modules"];

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if SKIPPED_DIRS.contains(&name.to_string_lossy().as_ref()) {
            continue;
        }
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &to.join(&name))?;
        } else {
            fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// Lake projects at or below `root`, not descending into a project once found.
pub fn find_projects(root: &Path, depth: usize) -> Vec<PathBuf> {
    if is_lake_project(root) {
        return vec![root.to_path_buf()];
    }
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    if depth == 0 {
        return Vec::new();
    }
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIPPED_DIRS.contains(&name.as_ref())
        })
        .flat_map(|entry| find_projects(&entry.path(), depth - 1))
        .collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_lakefile_shapes_projects_use() {
        let file = parse_lakefile(
            "name = \"app\" # trailing\ndefaultTargets = [\n  \"Demo\", # why\n  \"tool\",\n]\n\n[leanOptions]\nautoImplicit = false\n\n[[require]]\nname = \"core\"\npath = \"../core\"\n\n[[require]]\nname = \"mathlib\"\nrev = \"v4.37.0\"\n\n[[lean_lib]]\nname = \"Demo\"\n\n[[lean_lib]]\nname = \"Extra\"\nroots = [\"Extra.A\", \"Extra.B\"]\n\n[[lean_exe]]\nname = \"tool\"\nroot = \"Tool\"\n",
        );
        assert_eq!(file.name, "app");
        assert_eq!(file.default_targets, ["Demo", "tool"]);
        assert_eq!(file.default_roots(), ["Demo"]);
        assert_eq!(file.libraries[1].roots, ["Extra.A", "Extra.B"]);
        assert_eq!(file.executables[0].roots, ["Tool"]);
        assert_eq!(file.requires[0].path.as_deref(), Some("../core"));
        assert_eq!(file.requires[1].rev.as_deref(), Some("v4.37.0"));
    }

    #[test]
    fn a_snapshot_keeps_relative_dependencies_and_goes_away() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/lake/records/app");
        let (scratch, copy) = snapshot(&root).unwrap();
        let base = scratch.path().to_path_buf();
        assert!(copy.join("../core/RuleCore/Rules.lean").is_file());
        assert!(!copy.join(".lake").exists());
        assert_eq!(path_dependencies(&copy).unwrap().len(), 1);
        drop(scratch);
        assert!(!base.exists());
    }
}
