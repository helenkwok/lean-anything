use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::accounting::{account, source_facts};
use crate::conversion_check;
use crate::error::{Error, Result};
use crate::evidence::{sha256_hex, Authority, Coverage, Evidence, ProvenanceSpan, Status};
use crate::formalization::{load_formalization, load_manifest, Formalization};
use crate::lake::{lake_env_lean, project_lean_files};
use crate::scan::{scan_sources, ProjectScan};
use crate::second_reading::Comparison;
use crate::STANDARD_AXIOMS;

const AUDIT_LIMITATIONS: &[&str] = &[
    "The text scanner recognizes `--` comments, nested `/- -/` comments, and ordinary string literals. It does not expand macros. `lake build` with `warn.sorry` and `warningAsError` is the backstop for an elaborated sorry.",
    "Axiom dependencies are read by importing cached .olean files in one `lake env lean` process. The specification is not re-elaborated once per claim.",
    "A formula variable with no assignment does not hold. Witnesses must supply every variable they mention.",
    "Comparator accounting pairs a constructor or operator with numeric literals on the same Lean line, outside comments and strings. Quantities inside quotation marks do not count as modeled.",
];

#[derive(Debug, Clone, Serialize)]
pub struct AxiomUse {
    pub constant: String,
    pub axioms: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct AuditReport {
    pub failures: Vec<String>,
    pub unknowns: Vec<String>,
    pub sorry: Vec<crate::scan::Located>,
    pub admit: Vec<crate::scan::Located>,
    pub custom_axioms: Vec<crate::scan::Located>,
    pub axiom_dependencies: Vec<AxiomUse>,
    pub nonstandard_axioms: Vec<String>,
    pub traceability_failures: Vec<String>,
    pub unaccounted_quantities: Vec<String>,
    pub unaccounted_comparators: Vec<String>,
    pub unaccounted_overrides: Vec<String>,
    pub model_only_quantities: Vec<String>,
    pub dismissed: Vec<String>,
    pub missing_witnesses: Vec<String>,
    pub vacuous: Vec<String>,
    pub uncited_passages: Vec<String>,
    pub rules: Vec<String>,
    pub witnesses: Vec<String>,
    pub boundary_suites: Vec<String>,
    pub conflicts: Vec<String>,
    pub gaps: Vec<String>,
    pub counterexamples: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cross_ref_faults: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub circular_definitions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub completeness_checks: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub in_force_traces: Vec<String>,
    pub expectation_failures: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conversion_failures: Vec<String>,
    /// Text missing from the conversion that `unread` in formalization.yaml accounts for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acknowledged_unread: Vec<String>,
    /// The second reading of a converted source, with every item that is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_reading: Option<Comparison>,
    pub contestable: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unaccounted_dmn_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unaccounted_dmn_hit_policies: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unaccounted_dmn_literals: Vec<String>,
}

pub struct PreparedAudit {
    pub evidence: Evidence,
    pub report: AuditReport,
    pub authority: Authority,
}

pub fn audit_project(project: &Path) -> Result<PreparedAudit> {
    let form = load_formalization(project).ok();
    let manifest = form
        .as_ref()
        .and_then(|item| load_manifest(project, item).ok());
    let files = read_lean_files(project)?;
    let scan = scan_sources(&files);
    let mut failures = Vec::new();
    let mut unknowns = Vec::new();

    for item in &scan.sorry {
        failures.push(format!(
            "{}:{}: sorry ({})",
            item.file, item.line, item.excerpt
        ));
    }
    for item in &scan.admit {
        failures.push(format!(
            "{}:{}: admit ({})",
            item.file, item.line, item.excerpt
        ));
    }
    for item in &scan.axioms {
        failures.push(format!(
            "{}:{}: custom axiom ({})",
            item.file, item.line, item.excerpt
        ));
    }
    if scan.rules.is_empty() {
        failures.push("no Rule declarations found".to_string());
    }

    let allowed = form
        .as_ref()
        .map(Formalization::allowed_axioms)
        .unwrap_or_else(|| {
            STANDARD_AXIOMS
                .iter()
                .map(|item| (*item).to_string())
                .collect()
        });
    let (axiom_dependencies, nonstandard, axiom_notes) = match print_axioms(project, &form, &scan) {
        Ok(parsed) => {
            let nonstandard = nonstandard_axioms(&parsed, &allowed);
            for axiom in &nonstandard {
                failures.push(format!("nonstandard axiom `{axiom}`"));
            }
            (parsed, nonstandard, Vec::new())
        }
        Err(err) => {
            if scan.sorry.is_empty() && scan.axioms.is_empty() && scan.admit.is_empty() {
                failures.push(format!("axiom dependency check failed: {err}"));
            }
            unknowns.push(format!(
                "axiom print did not complete ({err}); cached imports are unavailable when the module does not elaborate"
            ));
            (Vec::new(), Vec::new(), vec![err.to_string()])
        }
    };
    let _ = axiom_notes;

    let mut traceability_failures = Vec::new();
    let mut cited = BTreeSet::new();
    if let Some(manifest) = &manifest {
        for rule in &scan.rules {
            trace_decl(
                &rule.id,
                rule.passage_id.as_deref(),
                &rule.quotes,
                rule.content_hash.as_deref(),
                true,
                manifest,
                &mut traceability_failures,
                &mut cited,
            );
        }
        for item in scan.gaps.iter().chain(scan.counterexamples.iter()) {
            trace_decl(
                &item.name,
                item.passage_id.as_deref(),
                &item.quotes,
                item.content_hash.as_deref(),
                item.content_hash.is_some(),
                manifest,
                &mut traceability_failures,
                &mut cited,
            );
        }
    } else {
        unknowns.push("no ingest manifest was loaded, so traceability was not checked".to_string());
        failures.push("ingest manifest is required for traceability".to_string());
    }
    failures.extend(traceability_failures.iter().cloned());

    let conversion = match (&form, &manifest) {
        (Some(form), Some(manifest)) => conversion_check::check(project, form, manifest, &cited),
        _ => conversion_check::Findings::default(),
    };
    failures.extend(conversion.failures.iter().cloned());
    unknowns.extend(conversion.unknowns.iter().cloned());

    let dismissals = form
        .as_ref()
        .map(|item| item.dismissals.clone())
        .unwrap_or_default();
    let accounting = if let Some(manifest) = &manifest {
        account(&source_facts(manifest), &scan.model, &dismissals)
    } else {
        crate::accounting::AccountingReport {
            unaccounted_quantities: Vec::new(),
            unaccounted_comparators: Vec::new(),
            unaccounted_overrides: Vec::new(),
            model_only_quantities: Vec::new(),
            dismissed: Vec::new(),
        }
    };
    for quantity in &accounting.unaccounted_quantities {
        failures.push(format!("unaccounted quantity {quantity}"));
    }
    for pair in &accounting.unaccounted_comparators {
        failures.push(format!("unaccounted comparator {pair}"));
    }
    for item in &accounting.unaccounted_overrides {
        failures.push(format!("unaccounted override {item}"));
    }
    if accounting
        .dismissed
        .iter()
        .any(|item| item.starts_with("unused dismissal"))
    {
        failures.push("a dismissal does not match an unaccounted source item".to_string());
    }

    let dmn_gaps =
        if let Some(manifest) = manifest.as_ref().filter(|item| !item.decisions.is_empty()) {
            let mut literals = BTreeSet::new();
            let mut masked = String::new();
            for (_, source) in &files {
                literals.extend(crate::scan::string_literals(source));
                masked.push_str(&crate::scan::mask_comments_and_strings(source));
                masked.push('\n');
            }
            let gaps = crate::dmn::dmn_gaps(
                &manifest.decisions,
                &literals,
                &masked,
                &scan.model.quantities,
                &scan.model.pairs,
            );
            for id in &gaps.missing_ids {
                failures.push(format!("unaccounted dmn id {id}"));
            }
            for policy in &gaps.missing_hit_policies {
                failures.push(format!("unaccounted dmn hit policy {policy}"));
            }
            for literal in &gaps.missing_literals {
                failures.push(format!("unaccounted dmn literal {literal}"));
            }
            gaps
        } else {
            crate::dmn::DmnGaps {
                missing_ids: Vec::new(),
                missing_hit_policies: Vec::new(),
                missing_literals: Vec::new(),
            }
        };

    let witness_ids: HashSet<&str> = scan
        .witnesses
        .iter()
        .map(|item| item.rule_id.as_str())
        .collect();
    let mut missing_witnesses = Vec::new();
    for rule in &scan.rules {
        if rule.id.is_empty() {
            failures.push(format!(
                "{}:{}: rule `{}` has an empty id",
                rule.file, rule.line, rule.name
            ));
            continue;
        }
        if !witness_ids.contains(rule.id.as_str()) {
            missing_witnesses.push(rule.id.clone());
            failures.push(format!("rule `{}` has no NonVacuousWitness", rule.id));
        }
    }
    let mut vacuous = Vec::new();
    for witness in &scan.witnesses {
        if witness.vacuous {
            vacuous.push(witness.qualified.clone());
            failures.push(format!("vacuous witness `{}`", witness.qualified));
        }
    }
    for theorem in &scan.theorems {
        if theorem.vacuous {
            vacuous.push(theorem.qualified.clone());
            failures.push(format!("vacuous theorem `{}`", theorem.qualified));
        }
    }

    let out_of_scope: BTreeSet<String> = form
        .as_ref()
        .map(|item| {
            item.out_of_scope
                .iter()
                .map(|entry| entry.passage_id.clone())
                .collect()
        })
        .unwrap_or_default();
    let normative = manifest
        .as_ref()
        .map(|item| source_facts(item).normative_ids)
        .unwrap_or_default();
    let mut uncited_passages = Vec::new();
    for id in &normative {
        if out_of_scope.contains(id) || cited.contains(id) {
            continue;
        }
        uncited_passages.push(id.clone());
    }
    let expectations = form.as_ref().map(|item| item.expectations.clone());
    let mut expectation_failures = Vec::new();
    if let Some(expectations) = &expectations {
        if expectations.require_full_coverage && !uncited_passages.is_empty() {
            expectation_failures.push(format!(
                "normative passages not cited: {}",
                uncited_passages.join(", ")
            ));
        }
        if expectations.require_boundary_suite && scan.boundary_suites.is_empty() {
            expectation_failures.push("expected a BoundarySuite".to_string());
        }
        if expectations.require_conflict_check && scan.conflicts.is_empty() {
            expectation_failures.push("expected a ConflictFinding".to_string());
        }
        if expectations.require_gap_check && scan.gaps.is_empty() {
            expectation_failures.push("expected a GapFinding".to_string());
        }
        if expectations.require_counterexample && scan.counterexamples.is_empty() {
            expectation_failures.push("expected a Counterexample".to_string());
        }
        if expectations.require_cross_ref_fault && scan.cross_ref_faults.is_empty() {
            expectation_failures.push("expected a cross-reference FaultWitness".to_string());
        }
        if expectations.require_circular_definition && scan.circular_definitions.is_empty() {
            expectation_failures.push("expected a CircularWitness".to_string());
        }
        if expectations.require_completeness_check && scan.completeness_checks.is_empty() {
            expectation_failures.push("expected a CompletenessCheck".to_string());
        }
        if expectations.require_in_force_trace && scan.in_force_traces.is_empty() {
            expectation_failures.push("expected an InForceTrace".to_string());
        }
    }
    failures.extend(expectation_failures.iter().cloned());

    let contestable = form
        .as_ref()
        .map(|item| {
            item.contestable
                .iter()
                .map(|point| format!("{} ({})", point.id, point.passage_id))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if let Some(form) = &form {
        for point in &form.contestable {
            let cited_by_counterexample = scan
                .counterexamples
                .iter()
                .any(|item| item.passage_id.as_deref() == Some(point.passage_id.as_str()))
                || scan.rules.iter().any(|rule| {
                    rule.passage_id.as_deref() == Some(point.passage_id.as_str())
                        && rule.fidelity.as_deref() == Some("counterexample")
                });
            if !cited_by_counterexample {
                failures.push(format!(
                    "contestable point `{}` is not tied to a Counterexample or counterexample-fidelity rule for {}",
                    point.id, point.passage_id
                ));
            }
        }
    }

    let covered = normative
        .iter()
        .filter(|id| cited.contains(*id) || out_of_scope.contains(*id))
        .count() as u64;
    let coverage = Coverage::new(covered, normative.len() as u64);
    let has_contestable = !contestable.is_empty()
        || !accounting.dismissed.is_empty()
        || !out_of_scope.is_empty()
        || !conversion.acknowledged.is_empty()
        || scan.rules.iter().any(|rule| {
            matches!(
                rule.fidelity.as_deref(),
                Some("counterexample" | "contestable" | "partial")
            )
        });
    let authority = if has_contestable {
        Authority::Contestable
    } else if nonstandard.is_empty()
        && axiom_dependencies.len() == scan.axiom_constants.len()
        && !scan.axiom_constants.is_empty()
    {
        Authority::KernelProved
    } else if scan.axiom_constants.is_empty() && failures.iter().any(|item| item.contains("axiom"))
    {
        Authority::ExecutableCheck
    } else if !axiom_dependencies.is_empty() {
        Authority::KernelProved
    } else {
        Authority::ExecutableCheck
    };
    let status = if failures.is_empty() {
        Status::Pass
    } else {
        Status::Fail
    };
    let report = AuditReport {
        failures: failures.clone(),
        unknowns: unknowns.clone(),
        sorry: scan.sorry.clone(),
        admit: scan.admit.clone(),
        custom_axioms: scan.axioms.clone(),
        axiom_dependencies,
        nonstandard_axioms: nonstandard,
        traceability_failures,
        unaccounted_quantities: accounting.unaccounted_quantities,
        unaccounted_comparators: accounting.unaccounted_comparators,
        unaccounted_overrides: accounting.unaccounted_overrides,
        model_only_quantities: accounting.model_only_quantities,
        dismissed: accounting.dismissed,
        missing_witnesses,
        vacuous,
        uncited_passages,
        rules: scan.rules.iter().map(|rule| rule.id.clone()).collect(),
        witnesses: scan
            .witnesses
            .iter()
            .map(|item| item.rule_id.clone())
            .collect(),
        boundary_suites: names(&scan.boundary_suites),
        conflicts: names(&scan.conflicts),
        gaps: names(&scan.gaps),
        counterexamples: names(&scan.counterexamples),
        cross_ref_faults: names(&scan.cross_ref_faults),
        circular_definitions: names(&scan.circular_definitions),
        completeness_checks: names(&scan.completeness_checks),
        in_force_traces: names(&scan.in_force_traces),
        expectation_failures,
        conversion_failures: conversion.failures,
        acknowledged_unread: conversion.acknowledged,
        second_reading: conversion.comparison,
        contestable,
        unaccounted_dmn_ids: dmn_gaps.missing_ids,
        unaccounted_dmn_hit_policies: dmn_gaps.missing_hit_policies,
        unaccounted_dmn_literals: dmn_gaps.missing_literals,
    };
    let provenance = provenance_for(project, manifest.as_ref());
    let limitations = AUDIT_LIMITATIONS
        .iter()
        .map(|item| (*item).to_string())
        .collect();
    let evidence = Evidence::draft(
        "audit",
        &project.display().to_string(),
        status,
        authority,
        serde_json::to_value(&report).expect("audit report"),
        provenance,
        coverage,
        limitations,
        unknowns,
    );
    Ok(PreparedAudit {
        evidence,
        report,
        authority,
    })
}

fn names(items: &[crate::scan::NamedDecl]) -> Vec<String> {
    items.iter().map(|item| item.qualified.clone()).collect()
}

#[allow(clippy::too_many_arguments)]
fn trace_decl(
    label: &str,
    passage_id: Option<&str>,
    quotes: &[String],
    content_hash: Option<&str>,
    require_hash: bool,
    manifest: &crate::ingest::Manifest,
    failures: &mut Vec<String>,
    cited: &mut BTreeSet<String>,
) {
    let Some(passage_id) = passage_id else {
        failures.push(format!("`{label}` has no passageId"));
        return;
    };
    let Some(passage) = manifest.passages.iter().find(|item| item.id == passage_id) else {
        failures.push(format!("`{label}` cites unknown passage `{passage_id}`"));
        return;
    };
    cited.insert(passage_id.to_string());
    if quotes.is_empty() {
        failures.push(format!("`{label}` has no verbatim quote"));
        return;
    }
    for quote in quotes {
        if !passage.text.contains(quote.as_str()) {
            failures.push(format!(
                "`{label}` quote is not a substring of passage `{passage_id}`: {quote}"
            ));
        }
    }
    if require_hash {
        match content_hash {
            Some(hash) => {
                let digest = sha256_hex(quotes[0].as_bytes());
                if hash != digest {
                    failures.push(format!(
                        "`{label}` contentHash `{hash}` does not match sha256 of the quote `{digest}`"
                    ));
                }
            }
            None => failures.push(format!("`{label}` is missing contentHash")),
        }
    }
}

fn print_axioms(
    project: &Path,
    form: &Option<Formalization>,
    scan: &ProjectScan,
) -> Result<Vec<AxiomUse>> {
    if scan.axiom_constants.is_empty() {
        return Ok(Vec::new());
    }
    let Some(form) = form else {
        return Err(Error::message(
            "formalization.yaml is required to import modules for #print axioms",
        ));
    };
    let dir = project.join(".lean-anything");
    fs::create_dir_all(&dir)?;
    let path = dir.join("AxiomAudit.lean");
    let mut text = String::new();
    for module in &form.modules {
        text.push_str(&format!("import {module}\n"));
    }
    text.push('\n');
    for constant in &scan.axiom_constants {
        text.push_str(&format!("#print axioms {constant}\n"));
    }
    fs::write(&path, text)?;
    let output = lake_env_lean(project, &fs::canonicalize(&path)?)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}");
    let (uses, errors) = parse_axiom_output(&combined);
    if !output.status.success() || !errors.is_empty() {
        let detail = if errors.is_empty() {
            combined.chars().take(1200).collect::<String>()
        } else {
            errors.join("\n")
        };
        return Err(Error::message(detail));
    }
    Ok(uses)
}

static DEP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"'([^']+)' depends on axioms:\s*\[([^\]]*)\]").expect("axiom dep")
});
static NONE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"'([^']+)' does not depend on any axioms").expect("axiom none"));

pub fn parse_axiom_output(text: &str) -> (Vec<AxiomUse>, Vec<String>) {
    let mut uses = Vec::new();
    for caps in NONE_RE.captures_iter(text) {
        uses.push(AxiomUse {
            constant: caps[1].to_string(),
            axioms: Vec::new(),
        });
    }
    for caps in DEP_RE.captures_iter(text) {
        let axioms = caps[2]
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect();
        uses.push(AxiomUse {
            constant: caps[1].to_string(),
            axioms,
        });
    }
    uses.sort_by(|left, right| left.constant.cmp(&right.constant));
    let errors = text
        .lines()
        .filter(|line| line.contains("error:") || line.contains("error("))
        .map(str::to_string)
        .collect();
    (uses, errors)
}

fn nonstandard_axioms(uses: &[AxiomUse], allowed: &[String]) -> Vec<String> {
    let mut found = BTreeSet::new();
    for item in uses {
        for axiom in &item.axioms {
            if !allowed.iter().any(|ok| ok == axiom) {
                found.insert(axiom.clone());
            }
        }
    }
    found.into_iter().collect()
}

fn read_lean_files(project: &Path) -> Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    for path in project_lean_files(project)? {
        let text = fs::read_to_string(&path)?;
        let display = path
            .strip_prefix(project)
            .unwrap_or(&path)
            .display()
            .to_string();
        files.push((display, text));
    }
    Ok(files)
}

fn provenance_for(
    project: &Path,
    manifest: Option<&crate::ingest::Manifest>,
) -> Vec<ProvenanceSpan> {
    let mut spans = Vec::new();
    if let Some(manifest) = manifest {
        spans.push(ProvenanceSpan::new(
            project.join(&manifest.source).display().to_string(),
            None,
            None,
            None,
            manifest.source_hash.clone(),
            None,
        ));
        for passage in &manifest.passages {
            if passage.normative {
                let mut span = ProvenanceSpan::new(
                    manifest.source.clone(),
                    Some(passage.id.clone()),
                    Some(passage.start_line),
                    Some(passage.end_line),
                    passage.content_hash.clone(),
                    None,
                );
                span.pages.clone_from(&passage.pages);
                span.bbox.clone_from(&passage.bbox);
                span.row = passage.row;
                span.col = passage.col;
                spans.push(span);
            }
        }
    }
    spans
}
