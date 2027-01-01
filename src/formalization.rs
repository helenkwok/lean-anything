use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::formats::{self, Freshness};
use crate::ingest::{normalize_newlines, Manifest};
use crate::kinds::OverrideKind;
use crate::{
    FORMALIZATION_SCHEMA, MATHLIB_REV, PINNED_TOOLCHAIN, PROFILE_CORE, PROFILE_MATHLIB,
    STANDARD_AXIOMS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DismissalClass {
    Quantity,
    Comparator,
    Override,
}

impl DismissalClass {
    pub fn class_name(self) -> &'static str {
        match self {
            Self::Quantity => "quantity",
            Self::Comparator => "comparator",
            Self::Override => "override",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dismissal {
    pub class: DismissalClass,
    pub key: String,
    #[serde(default)]
    pub passage_id: Option<String>,
    pub reason: String,
}

impl Dismissal {
    pub fn class_name(&self) -> &'static str {
        self.class.class_name()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContestablePoint {
    pub id: String,
    pub passage_id: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutOfScope {
    pub passage_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unread {
    /// As the gate names it: `page 3`, or a part such as `word/footnotes.xml`.
    pub location: String,
    /// Every missing number and rule word this entry accounts for. Anything else that is missing
    /// there still fails, so one entry cannot cover a later loss.
    pub items: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expectations {
    #[serde(default = "yes")]
    pub require_full_coverage: bool,
    #[serde(default)]
    pub require_boundary_suite: bool,
    #[serde(default)]
    pub require_conflict_check: bool,
    #[serde(default)]
    pub require_gap_check: bool,
    #[serde(default)]
    pub require_counterexample: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_cross_ref_fault: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_circular_definition: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_completeness_check: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_in_force_trace: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn yes() -> bool {
    true
}

impl Default for Expectations {
    fn default() -> Self {
        Self {
            require_full_coverage: true,
            require_boundary_suite: false,
            require_conflict_check: false,
            require_gap_check: false,
            require_counterexample: false,
            require_cross_ref_fault: false,
            require_circular_definition: false,
            require_completeness_check: false,
            require_in_force_trace: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Formalization {
    pub schema: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub source: String,
    pub manifest: String,
    #[serde(default = "default_profile")]
    pub profile: String,
    pub toolchain: String,
    pub modules: Vec<String>,
    #[serde(default)]
    pub expectations: Expectations,
    #[serde(default)]
    pub standard_axioms: Vec<String>,
    #[serde(default)]
    pub dismissals: Vec<Dismissal>,
    #[serde(default)]
    pub contestable: Vec<ContestablePoint>,
    #[serde(default)]
    pub out_of_scope: Vec<OutOfScope>,
    /// Text that the original has and its conversion does not, read by a person instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<Unread>,
}

fn default_profile() -> String {
    PROFILE_CORE.to_string()
}

impl Formalization {
    pub fn allowed_axioms(&self) -> Vec<String> {
        if self.standard_axioms.is_empty() {
            STANDARD_AXIOMS
                .iter()
                .map(|item| (*item).to_string())
                .collect()
        } else {
            self.standard_axioms.clone()
        }
    }
}

pub fn formalization_path(project: &Path) -> PathBuf {
    project.join("formalization.yaml")
}

pub fn load_formalization(project: &Path) -> Result<Formalization> {
    let path = formalization_path(project);
    let text = fs::read_to_string(&path)
        .map_err(|err| Error::message(format!("cannot read {}: {err}", path.display())))?;
    Ok(serde_yaml::from_str(&text)?)
}

pub fn load_manifest(project: &Path, form: &Formalization) -> Result<Manifest> {
    let path = project.join(&form.manifest);
    let text = fs::read_to_string(&path)
        .map_err(|err| Error::message(format!("cannot read manifest {}: {err}", path.display())))?;
    Ok(serde_json::from_str(&text)?)
}

pub fn read_project_source(project: &Path, form: &Formalization) -> Result<String> {
    let path = project.join(&form.source);
    let text = fs::read_to_string(&path)
        .map_err(|err| Error::message(format!("cannot read source {}: {err}", path.display())))?;
    Ok(normalize_newlines(&text))
}

pub fn validate_formalization(project: &Path, form: &Formalization) -> Vec<String> {
    let mut errors = Vec::new();
    if form.schema != FORMALIZATION_SCHEMA {
        errors.push(format!(
            "formalization.yaml schema is `{}`; expected `{FORMALIZATION_SCHEMA}`",
            form.schema
        ));
    }
    if form.name.trim().is_empty() {
        errors.push("formalization.yaml `name` is empty".to_string());
    }
    if form.modules.is_empty() {
        errors.push("formalization.yaml `modules` must list at least one Lean module".to_string());
    }
    let toolchain_path = project.join("lean-toolchain");
    match fs::read_to_string(&toolchain_path) {
        Ok(text) => {
            let pinned = text.trim();
            if form.toolchain.trim() != pinned {
                errors.push(format!(
                    "formalization.yaml toolchain `{}` does not match lean-toolchain `{pinned}`",
                    form.toolchain.trim()
                ));
            }
        }
        Err(err) => errors.push(format!("cannot read lean-toolchain: {err}")),
    }
    if form.toolchain.trim() != PINNED_TOOLCHAIN {
        errors.push(format!(
            "toolchain `{}` is not the v0.1 pin `{PINNED_TOOLCHAIN}`",
            form.toolchain.trim()
        ));
    }
    match form.profile.as_str() {
        PROFILE_CORE | PROFILE_MATHLIB => {}
        other => errors.push(format!(
            "profile `{other}` is not `{PROFILE_CORE}` or `{PROFILE_MATHLIB}`"
        )),
    }
    match fs::read_to_string(project.join("lakefile.toml")) {
        Ok(lakefile) => {
            let requires = lakefile_requires_mathlib(&lakefile);
            let pins_rev = uncommented_contains(&lakefile, &format!("rev = \"{MATHLIB_REV}\""));
            if form.profile == PROFILE_MATHLIB {
                if !requires {
                    errors.push(
                        "mathlib profile requires a lakefile.toml `mathlib` requirement"
                            .to_string(),
                    );
                }
                if !pins_rev {
                    errors.push(format!(
                        "mathlib profile must pin `rev = \"{MATHLIB_REV}\"` in lakefile.toml"
                    ));
                }
            } else if form.profile == PROFILE_CORE && requires {
                errors.push(
                    "core profile must not require mathlib; pass --profile mathlib".to_string(),
                );
            }
        }
        Err(err) => errors.push(format!("cannot read lakefile.toml: {err}")),
    }
    for module in &form.modules {
        let file = project.join(format!("{module}.lean"));
        if !file.is_file() {
            errors.push(format!(
                "module `{module}` has no root file {}",
                file.display()
            ));
        }
    }
    let source_path = project.join(&form.source);
    if !source_path.is_file() {
        errors.push(format!("source `{}` does not exist", form.source));
        return errors;
    }
    let manifest_path = project.join(&form.manifest);
    if !manifest_path.is_file() {
        errors.push(format!(
            "manifest `{}` does not exist; run `lean-anything ingest {} --out {}`",
            form.manifest, form.source, form.manifest
        ));
        return errors;
    }
    match (fs::read(&source_path), fs::read_to_string(&manifest_path)) {
        (Ok(source), Ok(manifest_text)) => match serde_json::from_str::<Manifest>(&manifest_text) {
            Ok(manifest) => match formats::fresh_manifest(&form.source, &source) {
                Freshness::Parsed(fresh) => {
                    if manifest.source_hash != fresh.source_hash {
                        errors.push(format!(
                            "manifest source_hash {} is stale for {} (now {}); re-run ingest",
                            manifest.source_hash, form.source, fresh.source_hash
                        ));
                    }
                    if fresh.passages != manifest.passages || fresh.decisions != manifest.decisions
                    {
                        errors.push(
                            "manifest passages do not match a fresh ingest of the source; re-run ingest"
                                .to_string(),
                        );
                    }
                }
                Freshness::Binary { source_hash } => {
                    if manifest.source_hash != source_hash {
                        errors.push(format!(
                            "manifest source_hash {} is stale for {} (now {source_hash}); re-run ingest",
                            manifest.source_hash, form.source
                        ));
                    }
                }
                Freshness::Invalid(err) => errors.push(err),
            },
            Err(err) => errors.push(format!("manifest is not valid JSON: {err}")),
        },
        (Err(err), _) => errors.push(format!("cannot read source: {err}")),
        (_, Err(err)) => errors.push(format!("cannot read manifest: {err}")),
    }
    for dismissal in &form.dismissals {
        if dismissal.reason.trim().is_empty() {
            errors.push(format!("dismissal `{}` needs a reason", dismissal.key));
        }
        if dismissal.class == DismissalClass::Override
            && OverrideKind::from_name(&dismissal.key).is_none()
        {
            errors.push(format!(
                "override dismissal key `{}` is not one of subjectTo, notwithstanding, exception, deeming, supersedes",
                dismissal.key
            ));
        }
    }
    errors
}

pub fn write_formalization(path: &Path, form: &Formalization) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_yaml::to_string(form)?;
    fs::write(path, text)?;
    Ok(())
}

pub fn lakefile_requires_mathlib(text: &str) -> bool {
    let mut in_require = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "[[require]]" {
            in_require = true;
            continue;
        }
        if trimmed.starts_with('[') {
            in_require = false;
        }
        if in_require && trimmed.replace(' ', "") == "name=\"mathlib\"" {
            return true;
        }
    }
    false
}

fn uncommented_contains(text: &str, needle: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.starts_with('#') && trimmed.contains(needle)
    })
}

pub fn fresh_formalization(name: &str, module: &str, profile: &str) -> Formalization {
    Formalization {
        schema: FORMALIZATION_SCHEMA.to_string(),
        name: name.to_string(),
        description: Some(format!(
            "Scaffold created by lean-anything init with the {profile} profile. Replace sources/document.md and the Lean module before gating."
        )),
        source: "sources/document.md".to_string(),
        manifest: "ingest/manifest.json".to_string(),
        profile: profile.to_string(),
        toolchain: PINNED_TOOLCHAIN.to_string(),
        modules: vec![module.to_string()],
        expectations: Expectations::default(),
        standard_axioms: STANDARD_AXIOMS.iter().map(|item| (*item).to_string()).collect(),
        dismissals: Vec::new(),
        contestable: Vec::new(),
        out_of_scope: Vec::new(),
        unread: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::Formalization;

    #[test]
    fn omitted_cross_ref_expectations_stay_off() {
        let yaml = r#"
schema: lean-anything/v0.1
name: sample
source: sources/document.md
manifest: ingest/manifest.json
toolchain: leanprover/lean4:v4.37.0
modules: [Sample]
"#;
        let form: Formalization = serde_yaml::from_str(yaml).expect("parse");
        assert!(form.expectations.require_full_coverage);
        assert!(!form.expectations.require_cross_ref_fault);
        assert!(!form.expectations.require_circular_definition);
        assert!(!form.expectations.require_completeness_check);
        assert!(!form.expectations.require_in_force_trace);
        let written = serde_yaml::to_string(&form.expectations).expect("write");
        assert!(!written.contains("require_cross_ref_fault"));
    }
}
