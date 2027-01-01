use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::audit::audit_project;
use crate::docling_bridge::{self, BridgeError, IngestOptions};
use crate::error::{Error, Result};
use crate::evidence::{file_provenance, Authority, Coverage, Evidence, ProvenanceSpan, Status};
use crate::formalization::{load_formalization, validate_formalization};
use crate::ingest::Manifest;
use crate::init::{self, InitOptions};
use crate::lake::{find_project, lake_build, lake_env_lean, report_from_output, BuildReport};
use crate::lean_lsp::{Diagnostic, GoalState, HoverState, LeanSessions};

pub struct ToolOutput {
    pub evidence: Evidence,
    pub exit_code: i32,
}

pub struct App {
    pub sessions: LeanSessions,
}

impl App {
    pub fn new() -> Self {
        Self {
            sessions: LeanSessions::default(),
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

pub fn ingest(source: &Path, out: Option<&Path>, options: &IngestOptions) -> Result<ToolOutput> {
    let mut prepared = match docling_bridge::prepare(source, options) {
        Ok(prepared) => prepared,
        Err(BridgeError::Unavailable(message)) => {
            let bytes = fs::read(source).unwrap_or_default();
            return Ok(finish(Evidence::draft(
                "ingest",
                &source.display().to_string(),
                Status::Unknown,
                Authority::ExecutableCheck,
                json!({"error": message, "format": "needs_docling"}),
                vec![file_provenance(source, &bytes)],
                Coverage::empty(),
                vec![
                    message.clone(),
                    "Docling is optional. The lean-anything binary does not embed Python, PDF, or OCR parsers.".to_string(),
                ],
                vec![message],
            )));
        }
        Err(BridgeError::Message(message)) => return Err(Error::message(message)),
    };
    if let Some(path) = out {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if let (Some(artifact), Some(record)) =
            (&prepared.artifact, prepared.manifest.conversion.as_mut())
        {
            let stem = path.file_stem().and_then(|stem| stem.to_str());
            let name = format!(
                "{}.converted.{}",
                stem.unwrap_or("manifest"),
                artifact.extension
            );
            fs::write(path.with_file_name(&name), &artifact.bytes)?;
            record.saved = Some(name);
        }
        fs::write(
            path,
            serde_json::to_string_pretty(&prepared.manifest)? + "\n",
        )?;
    }
    let bytes = fs::read(source).unwrap_or_default();
    let normative = prepared
        .manifest
        .passages
        .iter()
        .filter(|passage| passage.normative)
        .count();
    let evidence = Evidence::draft(
        "ingest",
        &source.display().to_string(),
        Status::Pass,
        Authority::ExecutableCheck,
        serde_json::to_value(&prepared.manifest)?,
        provenance_spans(source, &bytes, &prepared.manifest),
        Coverage::new(normative as u64, prepared.manifest.passages.len() as u64),
        prepared.limitations,
        prepared.unknowns,
    );
    Ok(finish(evidence))
}

fn provenance_spans(source: &Path, bytes: &[u8], manifest: &Manifest) -> Vec<ProvenanceSpan> {
    let mut spans = vec![file_provenance(source, bytes)];
    for passage in &manifest.passages {
        if passage.bbox.is_none() && passage.pages.is_empty() && passage.row.is_none() {
            continue;
        }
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
    spans
}

pub fn init_project(
    path: &Path,
    name: &str,
    lean_lib: Option<&Path>,
    force: bool,
    profile: &str,
) -> Result<ToolOutput> {
    let evidence = init::scaffold(InitOptions {
        path,
        name,
        lean_lib,
        force,
        profile,
    })?;
    Ok(finish(evidence))
}

pub fn check(app: &mut App, path: &Path, project: Option<&Path>) -> Result<ToolOutput> {
    let project = resolve_project(path, project)?;
    if path.is_dir() {
        let report = lake_build(&project)?;
        return Ok(finish(build_evidence(
            "check",
            &project,
            &report,
            "lake-build",
            None,
        )));
    }
    match app.sessions.check_file(&project, path) {
        Ok(diagnostics) => Ok(finish(diagnostic_evidence(
            &project,
            path,
            &diagnostics,
            "lsp",
            None,
        ))),
        Err(err) => {
            let output = lake_env_lean(&project, path)?;
            let report = report_from_output(&output);
            Ok(finish(build_evidence(
                "check",
                path,
                &report,
                "lake-env-lean",
                Some(format!(
                    "Lean LSP was unavailable ({err}); diagnostics came from `lake env lean`."
                )),
            )))
        }
    }
}

pub fn goals(
    app: &mut App,
    file: &Path,
    line: u32,
    column: u32,
    project: Option<&Path>,
) -> Result<ToolOutput> {
    let project = resolve_project(file, project)?;
    match app.sessions.goals(&project, file, line, column) {
        Ok(state) => Ok(finish(goal_evidence(file, line, column, &state))),
        Err(err) => Ok(unknown_tool(
            "goals",
            &file.display().to_string(),
            format!("goal state requires the Lean language server: {err}"),
        )),
    }
}

pub fn hover(
    app: &mut App,
    file: &Path,
    line: u32,
    column: u32,
    project: Option<&Path>,
) -> Result<ToolOutput> {
    let project = resolve_project(file, project)?;
    match app.sessions.hover(&project, file, line, column) {
        Ok(state) => Ok(finish(hover_evidence(file, line, column, &state))),
        Err(err) => Ok(unknown_tool(
            "hover",
            &file.display().to_string(),
            format!("hover requires the Lean language server: {err}"),
        )),
    }
}

pub fn audit(project: &Path) -> Result<ToolOutput> {
    let prepared = audit_project(project)?;
    Ok(finish(prepared.evidence))
}

pub fn gate(project: &Path) -> Result<ToolOutput> {
    let yaml_errors = match load_formalization(project) {
        Ok(form) => validate_formalization(project, &form),
        Err(err) => vec![err.to_string()],
    };
    let build = match lake_build(project) {
        Ok(report) => report,
        Err(err) => {
            return Ok(unknown_tool(
                "gate",
                &project.display().to_string(),
                format!("lake build could not be started: {err}"),
            ));
        }
    };
    let prepared = audit_project(project)?;
    let mut failures = yaml_errors.clone();
    if !build.ok {
        if build.errors.is_empty() {
            failures.push(format!("lake build --wfail exited {}", build.exit_code));
        }
        for error in &build.errors {
            failures.push(format!(
                "{}:{}:{}: {}",
                error.file, error.line, error.column, error.message
            ));
        }
    }
    for failure in &prepared.report.failures {
        if !failures.contains(failure) {
            failures.push(failure.clone());
        }
    }
    let status = if failures.is_empty() {
        Status::Pass
    } else {
        Status::Fail
    };
    let mut authority = if build.ok {
        Authority::KernelProved
    } else {
        Authority::ExecutableCheck
    };
    authority = authority.weaken(prepared.authority);
    let mut limitations = prepared.evidence.limitations.clone();
    limitations.push(
        "gate combines strict `lake build --wfail`, formalization.yaml validation, and audit. A passing gate with authority Contestable has kernel-checked proofs and an explicit disagreement or dismissal."
            .to_string(),
    );
    let evidence = Evidence::draft(
        "gate",
        &project.display().to_string(),
        status,
        authority,
        json!({
            "failures": failures,
            "yaml_errors": yaml_errors,
            "build": {
                "ok": build.ok,
                "exit_code": build.exit_code,
                "errors": build.errors,
                "warnings": build.warnings,
            },
            "audit": prepared.report,
        }),
        prepared.evidence.provenance.clone(),
        prepared.evidence.coverage.clone(),
        limitations,
        prepared.evidence.unknowns.clone(),
    );
    let report_path = project.join("formalization.report.json");
    fs::write(
        &report_path,
        serde_json::to_string_pretty(&evidence)? + "\n",
    )?;
    Ok(finish(evidence))
}

pub fn emit(evidence: &Evidence, json: bool) {
    if json {
        println!("{}", serde_json::to_string_pretty(evidence).expect("json"));
    } else {
        println!("{}", format_human(evidence));
    }
}

pub fn error_evidence(err: &Error) -> Evidence {
    Evidence::draft(
        "lean-anything",
        "",
        Status::Unknown,
        Authority::ExecutableCheck,
        json!({"error": err.to_string()}),
        Vec::new(),
        Coverage::empty(),
        Vec::new(),
        vec![err.to_string()],
    )
}

pub(crate) fn finish(evidence: Evidence) -> ToolOutput {
    let exit_code = match evidence.status {
        Status::Pass => 0,
        Status::Fail => 1,
        Status::Unknown => 2,
    };
    ToolOutput {
        evidence,
        exit_code,
    }
}

fn unknown_tool(tool: &str, subject: &str, message: String) -> ToolOutput {
    finish(Evidence::draft(
        tool,
        subject,
        Status::Unknown,
        Authority::ExecutableCheck,
        json!({"error": message}),
        Vec::new(),
        Coverage::empty(),
        vec![message.clone()],
        vec![message],
    ))
}

fn resolve_project(path: &Path, project: Option<&Path>) -> Result<PathBuf> {
    if let Some(project) = project {
        if project.join("lakefile.toml").is_file() || project.join("lakefile.lean").is_file() {
            return Ok(project.to_path_buf());
        }
        return Err(Error::message(format!(
            "{} has no lakefile",
            project.display()
        )));
    }
    find_project(path).ok_or_else(|| {
        Error::message(format!(
            "no Lake project found from {}; pass --project",
            path.display()
        ))
    })
}

fn diagnostic_evidence(
    project: &Path,
    file: &Path,
    diagnostics: &[Diagnostic],
    mode: &str,
    extra_limitation: Option<String>,
) -> Evidence {
    let errors = diagnostics
        .iter()
        .filter(|item| item.severity == "error")
        .count();
    let warnings = diagnostics
        .iter()
        .filter(|item| item.severity == "warning")
        .count();
    let status = if errors == 0 {
        Status::Pass
    } else {
        Status::Fail
    };
    let mut limitations = vec![
        "Diagnostics come from a persistent `lake serve` session so the project elaborates once and later queries reuse .olean files.".to_string(),
    ];
    if let Some(extra) = extra_limitation {
        limitations.push(extra);
    }
    let bytes = fs::read(file).unwrap_or_default();
    Evidence::draft(
        "check",
        &file.display().to_string(),
        status,
        Authority::KernelProved,
        json!({
            "mode": mode,
            "project": project.display().to_string(),
            "diagnostics": diagnostics,
            "error_count": errors,
            "warning_count": warnings,
        }),
        vec![file_provenance(file, &bytes)],
        Coverage::new(
            diagnostics.len().saturating_sub(errors) as u64,
            diagnostics.len().max(1) as u64,
        ),
        limitations,
        Vec::new(),
    )
}

fn build_evidence(
    tool: &str,
    subject: &Path,
    report: &BuildReport,
    mode: &str,
    extra: Option<String>,
) -> Evidence {
    let status = if report.ok {
        Status::Pass
    } else {
        Status::Fail
    };
    let mut limitations =
        vec!["This result came from Lake rather than an interactive LSP session.".to_string()];
    if let Some(extra) = extra {
        limitations.push(extra);
    }
    Evidence::draft(
        tool,
        &subject.display().to_string(),
        status,
        if report.ok {
            Authority::KernelProved
        } else {
            Authority::ExecutableCheck
        },
        json!({
            "mode": mode,
            "ok": report.ok,
            "exit_code": report.exit_code,
            "errors": report.errors,
            "warnings": report.warnings,
        }),
        Vec::new(),
        Coverage::empty(),
        limitations,
        Vec::new(),
    )
}

fn goal_evidence(file: &Path, line: u32, column: u32, state: &GoalState) -> Evidence {
    let no_goal = state.plain_goal.is_null();
    let mut limitations = vec![
        "Goal positions are 1-based Unicode scalar columns, translated to LSP UTF-16 positions."
            .to_string(),
    ];
    if no_goal {
        limitations.push("The Lean server returned no tactic goal at this position.".to_string());
    }
    Evidence::draft(
        "goals",
        &file.display().to_string(),
        Status::Pass,
        Authority::KernelProved,
        json!({
            "mode": "lsp",
            "file": file.display().to_string(),
            "line": line,
            "column": column,
            "plain_goal": state.plain_goal,
            "plain_term_goal": state.plain_term_goal,
        }),
        Vec::new(),
        Coverage::empty(),
        limitations,
        Vec::new(),
    )
}

fn hover_evidence(file: &Path, line: u32, column: u32, state: &HoverState) -> Evidence {
    Evidence::draft(
        "hover",
        &file.display().to_string(),
        Status::Pass,
        Authority::KernelProved,
        json!({
            "mode": "lsp",
            "file": file.display().to_string(),
            "line": line,
            "column": column,
            "hover": state.hover,
        }),
        Vec::new(),
        Coverage::empty(),
        vec!["Hover text is the elaborator's type pretty-printer, queried from the persistent Lean server.".to_string()],
        Vec::new(),
    )
}

pub fn format_human(evidence: &Evidence) -> String {
    let status = match evidence.status {
        Status::Pass => "pass",
        Status::Fail => "fail",
        Status::Unknown => "unknown",
    };
    let authority = match evidence.authority {
        Authority::KernelProved => "KernelProved",
        Authority::ExecutableCheck => "ExecutableCheck",
        Authority::AgentReviewed => "AgentReviewed",
        Authority::Contestable => "Contestable",
    };
    let mut lines = vec![
        format!("{status}  {authority}  {}", evidence.tool),
        format!("subject: {}", evidence.subject),
        format!("id: {}", evidence.id),
    ];
    append_checks(&mut lines, &evidence.result);
    append_projects(&mut lines, &evidence.result);
    append_strings(&mut lines, &evidence.result, "failures");
    append_strings(&mut lines, &evidence.result, "yaml_errors");
    if let Some(errors) = evidence.result.get("errors").and_then(Value::as_array) {
        for error in errors {
            if let Some(message) = error.get("message").and_then(Value::as_str) {
                let line = error.get("line").and_then(Value::as_u64).unwrap_or(0);
                let file = error.get("file").and_then(Value::as_str).unwrap_or("");
                lines.push(format!("- {file}:{line}: {message}"));
            }
        }
    }
    if let Some(diagnostics) = evidence.result.get("diagnostics").and_then(Value::as_array) {
        for diagnostic in diagnostics {
            let severity = diagnostic
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("");
            let message = diagnostic
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("");
            let line = diagnostic.get("line").and_then(Value::as_u64).unwrap_or(0);
            lines.push(format!("- {severity} :{line}: {message}"));
        }
    }
    if let Some(rendered) = evidence
        .result
        .pointer("/plain_goal/rendered")
        .and_then(Value::as_str)
    {
        lines.push(rendered.to_string());
    }
    if matches!(evidence.tool.as_str(), "verify" | "projects") && !evidence.unknowns.is_empty() {
        lines.push("not checked:".to_string());
        lines.extend(evidence.unknowns.iter().map(|item| format!("- {item}")));
    }
    if !evidence.limitations.is_empty() {
        lines.push("limitations:".to_string());
        for item in &evidence.limitations {
            lines.push(format!("- {item}"));
        }
    }
    lines.join("\n")
}

fn append_checks(lines: &mut Vec<String>, value: &Value) {
    let Some(checks) = value.get("checks").and_then(Value::as_array) else {
        return;
    };
    for check in checks {
        let text = |key: &str| check.get(key).and_then(Value::as_str).unwrap_or("");
        lines.push(format!(
            "{:<8} {:<14} {}",
            text("state").to_uppercase(),
            text("name"),
            text("summary")
        ));
        for detail in check
            .get("details")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            lines.push(format!("           {}", detail.as_str().unwrap_or("")));
        }
    }
}

fn append_projects(lines: &mut Vec<String>, value: &Value) {
    let Some(projects) = value.get("projects").and_then(Value::as_array) else {
        return;
    };
    for project in projects {
        let text = |key: &str| project.get(key).and_then(Value::as_str).unwrap_or("-");
        lines.push(format!(
            "{:<7} {:<10} {}",
            text("command"),
            text("toolchain").rsplit(':').next().unwrap_or("-"),
            text("path")
        ));
    }
    if let Some(drift) = value.get("drift").and_then(Value::as_array) {
        for item in drift.iter().filter_map(Value::as_str) {
            lines.push(format!("DRIFT   {item}"));
        }
    }
}

fn append_strings(lines: &mut Vec<String>, value: &Value, key: &str) {
    let Some(items) = value.get(key).and_then(Value::as_array) else {
        return;
    };
    for item in items {
        if let Some(text) = item.as_str() {
            lines.push(format!("- {text}"));
        }
    }
}
