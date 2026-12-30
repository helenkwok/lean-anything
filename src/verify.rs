//! `verify`: the checks any Lake project can take, whatever rule library it uses.
//!
//! `gate` holds a project built on `LeanAnything` to its `formalization.yaml` contract. This
//! command asks for no contract: it finds out what the project has and checks that. Anything it
//! finds but does not check is listed under `unknowns`, never passed over.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::commands::{finish, ToolOutput};
use crate::error::{Error, Result};
use crate::evidence::{sha256_hex, Authority, Coverage, Evidence, ProvenanceSpan, Status};
use crate::lake::{lean_command, project_lean_files, report_from_output};
use crate::records::{self, Record};
use crate::scan::{mask_comments_and_strings, scan_sources};
use crate::workspace::{self, Lakefile};

#[derive(Debug, Default)]
pub struct Options {
    /// Check a throwaway copy of the committed HEAD instead of the project folder.
    pub clean: bool,
    /// Treat build warnings as failures.
    pub strict: bool,
    /// Re-check every proof with the kernels bundled with Lean, and judge `comparator.json`.
    pub kernels: bool,
    /// YAML file that says where each cited document is.
    pub sources: Option<PathBuf>,
    /// Project scripts to run as extra checks, relative to the project.
    pub scripts: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pass,
    Warn,
    Fail,
    /// The check started but could not finish, so it says nothing either way.
    Unknown,
    Skipped,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub state: State,
    pub summary: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
}

impl Check {
    fn new(name: &'static str, state: State, summary: impl Into<String>) -> Self {
        Self {
            name,
            state,
            summary: summary.into(),
            details: Vec::new(),
        }
    }

    /// `bad` when there is something to list, otherwise a pass.
    fn listing(
        name: &'static str,
        bad: State,
        details: Vec<String>,
        good_summary: impl Into<String>,
        bad_summary: impl Into<String>,
    ) -> Self {
        let clean = details.is_empty();
        Self {
            name,
            state: if clean { State::Pass } else { bad },
            summary: if clean {
                good_summary.into()
            } else {
                bad_summary.into()
            },
            details,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Comparator {
    challenge_module: String,
    solution_module: String,
    #[serde(default)]
    theorem_names: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Probe {
    theorems: u64,
    declarations: u64,
    axioms: Vec<String>,
    nonstandard: Vec<String>,
    users: Vec<Value>,
    control: Vec<String>,
    /// The project really uses the record type, rather than only depending on its library.
    records: bool,
    modules: Vec<String>,
}

/// Everything the individual checks need to know about the project.
struct Project {
    dir: PathBuf,
    lakefile: Lakefile,
    dependencies: BTreeMap<String, PathBuf>,
    comparator: Option<Comparator>,
}

pub fn verify(project: &Path, options: &Options) -> Result<ToolOutput> {
    if !workspace::is_lake_project(project) {
        return Err(Error::message(format!(
            "{} has no lakefile",
            project.display()
        )));
    }
    let origin = workspace::normalize(&std::path::absolute(project)?);
    let (scratch, dir) = if options.clean {
        let (scratch, copy) = workspace::snapshot(&origin)?;
        (Some(scratch), copy)
    } else {
        (None, origin.clone())
    };
    let project = Project {
        lakefile: workspace::read_lakefile(&dir)?,
        dependencies: workspace::path_dependencies(&dir)?,
        comparator: match fs::read_to_string(dir.join("comparator.json")) {
            Ok(text) => Some(serde_json::from_str(&text)?),
            Err(_) => None,
        },
        dir,
    };

    let mut checks = vec![toolchain_check(&project)];
    checks.extend(pin_check(&project));
    checks.push(source_check(&project)?);
    let build = build_check(&project, options.strict)?;
    let built = matches!(build.state, State::Pass | State::Warn);
    checks.push(build);
    let mut theorems = 0;
    let mut unknowns = Vec::new();
    if built {
        let (axioms, probe, found) = axiom_check(&project)?;
        checks.push(axioms);
        if let Some(probe) = probe {
            theorems = probe.theorems;
            checks.push(reach_check(&project, &probe)?);
        }
        checks.extend(record_checks(
            found,
            options.sources.as_deref(),
            &mut unknowns,
        )?);
        checks.extend(test_check(&project)?);
        checks.extend(seeded_checks(&project)?);
        checks.extend(kernel_checks(&project, options.kernels)?);
    }
    for script in &options.scripts {
        checks.push(script_check(&project, script)?);
    }
    unknowns.extend(unchecked_parts(&project, options)?);
    for check in &checks {
        if matches!(check.state, State::Skipped | State::Unknown) {
            unknowns.push(format!("{}: {}", check.name, check.summary));
        }
    }

    let failures: Vec<String> = checks
        .iter()
        .filter(|check| check.state == State::Fail)
        .map(|check| format!("{}: {}", check.name, check.summary))
        .collect();
    let axioms_ok = checks
        .iter()
        .any(|check| check.name == "axioms" && check.state == State::Pass);
    let ran = checks.iter().filter(|c| c.state != State::Skipped).count() as u64;
    let head = workspace::is_git_root(&origin)
        .then(|| workspace::git(&origin, &["rev-parse", "HEAD"]))
        .flatten();
    let dirty = workspace::is_git_root(&origin)
        .then(|| workspace::git(&origin, &["status", "--porcelain"]))
        .flatten()
        .map(|text| text.lines().count());
    let mut limitations = vec![
        "verify checks proofs, not meaning: it cannot tell whether a theorem or a rule says what its source says.".to_string(),
        "verify builds and runs the project's own code without a sandbox. Use it on projects you trust.".to_string(),
    ];
    if options.clean && dirty.unwrap_or(0) > 0 {
        limitations.push(format!(
            "{} uncommitted change(s) were left out: --clean checks the committed HEAD.",
            dirty.unwrap_or(0)
        ));
    }
    if options.clean && head.is_none() {
        limitations.push(
            "The project is not a Git repository, so --clean copied its files as they are."
                .to_string(),
        );
    }
    let mut result = json!({
        "package": project.lakefile.name,
        "commit": head,
        "uncommitted_changes": dirty,
        "clean_copy": options.clean,
        "theorems": theorems,
        "checks": checks,
        "failures": failures,
    });
    if let Some(scratch) = &scratch {
        hide_path(&mut result, &scratch.path().display().to_string());
    }
    let hash = fs::read(origin.join("lakefile.toml"))
        .or_else(|_| fs::read(origin.join("lakefile.lean")))
        .unwrap_or_default();
    Ok(finish(Evidence::draft(
        "verify",
        &origin.display().to_string(),
        if !failures.is_empty() {
            Status::Fail
        } else if checks.iter().any(|check| check.state == State::Unknown) {
            Status::Unknown
        } else {
            Status::Pass
        },
        if axioms_ok {
            Authority::KernelProved
        } else {
            Authority::ExecutableCheck
        },
        result,
        vec![ProvenanceSpan::new(
            origin.display().to_string(),
            None,
            None,
            None,
            format!("sha256:{}", sha256_hex(&hash)),
            None,
        )],
        Coverage::new(ran, ran + unknowns.len() as u64),
        limitations,
        unknowns,
    )))
}

fn hide_path(value: &mut Value, path: &str) {
    match value {
        Value::String(text) => *text = text.replace(path, "<copy>"),
        Value::Array(items) => items.iter_mut().for_each(|item| hide_path(item, path)),
        Value::Object(map) => map.values_mut().for_each(|item| hide_path(item, path)),
        _ => {}
    }
}

fn toolchain_check(project: &Project) -> Check {
    let Some(own) = workspace::toolchain(&project.dir) else {
        return Check::new("toolchain", State::Fail, "no lean-toolchain file");
    };
    let drift = project
        .dependencies
        .iter()
        .filter_map(|(name, dir)| {
            let theirs = workspace::toolchain(dir)?;
            (theirs != own).then(|| format!("{name} pins {theirs}"))
        })
        .collect();
    Check::listing(
        "toolchain",
        State::Warn,
        drift,
        own.clone(),
        format!("{own}, but a dependency pins another version"),
    )
}

/// A `<dependency>.rev` file names the commit that dependency must be at, with no local changes.
fn pin_check(project: &Project) -> Option<Check> {
    let mut pins = 0;
    let mut bad = Vec::new();
    for (name, dir) in &project.dependencies {
        let Ok(want) = fs::read_to_string(project.dir.join(format!("{name}.rev"))) else {
            continue;
        };
        pins += 1;
        let want = want.trim();
        match workspace::git(dir, &["rev-parse", "HEAD"]) {
            Some(head) if head == want => {
                if workspace::git(dir, &["status", "--porcelain"]).is_some_and(|s| !s.is_empty()) {
                    bad.push(format!("{name} has uncommitted changes"));
                }
            }
            Some(head) => bad.push(format!("{name} is at {head}, pinned to {want}")),
            None => bad.push(format!("{name} is not a Git repository")),
        }
    }
    (pins > 0).then(|| {
        Check::listing(
            "pins",
            State::Fail,
            bad,
            format!("{pins} pinned dependency commit(s) match"),
            "a dependency is not at its pinned commit",
        )
    })
}

/// The project's own Lean files: not nested projects, and not test folders, whose files may be
/// false on purpose.
fn own_files(project: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    for file in project_lean_files(project)? {
        let Ok(relative) = file.strip_prefix(project) else {
            continue;
        };
        let nested = relative
            .ancestors()
            .skip(1)
            .filter(|dir| !dir.as_os_str().is_empty())
            .any(|dir| workspace::is_lake_project(&project.join(dir)));
        let in_test_folder = relative.starts_with("tests") && relative.components().count() > 2;
        if !nested && !in_test_folder {
            out.push((relative.display().to_string(), file));
        }
    }
    Ok(out)
}

fn module_file(module: &str) -> String {
    format!("{}.lean", module.replace('.', "/"))
}

fn source_check(project: &Project) -> Result<Check> {
    static NATIVE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\bnative_decide\b").expect("regex"));
    let challenge = project
        .comparator
        .as_ref()
        .map(|item| module_file(&item.challenge_module));
    let mut files = Vec::new();
    for (name, path) in own_files(&project.dir)? {
        if Some(&name) != challenge.as_ref() {
            files.push((name, fs::read_to_string(path)?));
        }
    }
    let scan = scan_sources(&files);
    let mut found: Vec<String> = [
        ("sorry", &scan.sorry),
        ("admit", &scan.admit),
        ("axiom", &scan.axioms),
    ]
    .into_iter()
    .flat_map(|(word, items)| {
        items
            .iter()
            .map(move |item| format!("{}:{}: {word}", item.file, item.line))
    })
    .collect();
    for (name, text) in &files {
        for (index, line) in mask_comments_and_strings(text).lines().enumerate() {
            if NATIVE.is_match(line) {
                found.push(format!("{name}:{}: native_decide", index + 1));
            }
        }
    }
    let mut good = format!(
        "no sorry, admit, axiom or native_decide in {} files",
        files.len()
    );
    if let Some(challenge) = challenge {
        good.push_str(&format!(" ({challenge} is statements only)"));
    }
    Ok(Check::listing(
        "sources",
        State::Fail,
        found,
        good,
        "a forbidden shortcut is in the source",
    ))
}

fn lake(dir: &Path, args: &[&str]) -> Result<Output> {
    lean_command("lake")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|err| Error::message(format!("failed to run `lake {}`: {err}", args.join(" "))))
}

fn build_check(project: &Project, strict: bool) -> Result<Check> {
    let mut args = vec!["build"];
    if strict {
        args.push("--wfail");
    }
    let mut report = report_from_output(&lake(&project.dir, &args)?);
    if report.ok {
        if let Some(item) = &project.comparator {
            args.push(&item.solution_module);
            let solution = report_from_output(&lake(&project.dir, &args)?);
            report.warnings.extend(solution.warnings);
            report.errors.extend(solution.errors);
            report.ok = solution.ok;
        }
    }
    if !report.ok {
        let killed = report.errors.iter().any(|e| was_killed(&e.message));
        let mut check = if killed {
            Check::new(
                "build",
                State::Unknown,
                "Lean was killed while building, usually for lack of memory; try fewer threads (LEAN_NUM_THREADS) or more memory",
            )
        } else {
            Check::new("build", State::Fail, "lake build failed")
        };
        check.details = report
            .errors
            .iter()
            .take(20)
            .map(|e| format!("{}:{}:{}: {}", e.file, e.line, e.column, e.message))
            .collect();
        return Ok(check);
    }
    let warnings: BTreeSet<String> = report
        .warnings
        .iter()
        .map(|w| format!("{}:{}: {}", w.file, w.line, w.message))
        .collect();
    let total = warnings.len();
    Ok(Check::listing(
        "build",
        State::Warn,
        warnings.into_iter().take(20).collect(),
        "lake build succeeded with no warnings",
        format!("lake build succeeded with {total} warning(s)"),
    ))
}

/// 137 is SIGKILL: the system ended Lean. Lean did not reject anything.
fn was_killed(log: &str) -> bool {
    log.contains("exited with code 137") || log.contains("exited with code 9")
}

const PROBE: &str = include_str!("lean/probe.lean");
const RECORDS: &str = include_str!("lean/records.lean");

fn probe_roots(project: &Project) -> Vec<String> {
    let mut roots = project.lakefile.default_roots();
    if let Some(item) = &project.comparator {
        roots.retain(|root| *root != item.challenge_module);
        if !roots.contains(&item.solution_module) {
            roots.push(item.solution_module.clone());
        }
    }
    roots
}

fn run_probe(project: &Project, roots: &[String], with_records: bool) -> Result<Output> {
    let mut text = String::from("import Lean\n");
    for root in roots {
        text.push_str(&format!("import {root}\n"));
    }
    let names: Vec<String> = roots.iter().map(|root| format!("`{root}")).collect();
    text.push_str(&PROBE.replace("[ROOTS]", &format!("[{}]", names.join(", "))));
    if with_records {
        text.push_str(RECORDS);
    }
    let scratch = workspace::scratch_dir("probe")?;
    let file = scratch.path().join("Probe.lean");
    fs::write(&file, text)?;
    lake(&project.dir, &["env", "lean", &file.display().to_string()])
}

fn marked<T: for<'a> Deserialize<'a>>(text: &str, marker: &str) -> Option<T> {
    let line = text.lines().find_map(|line| line.split_once(marker))?.1;
    serde_json::from_str(line.trim()).ok()
}

fn tail(output: &Output) -> Vec<String> {
    let text = combined(output);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(8)..]
        .iter()
        .map(|line| line.chars().take(300).collect())
        .collect()
}

fn combined(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

type AxiomOutcome = (
    Check,
    Option<Probe>,
    Option<std::result::Result<Vec<Record>, String>>,
);

fn axiom_check(project: &Project) -> Result<AxiomOutcome> {
    let roots = probe_roots(project);
    if roots.is_empty() {
        let check = Check::new("axioms", State::Skipped, "the default build has no library");
        return Ok((check, None, None));
    }
    let uses_records = std::iter::once(&project.dir)
        .chain(project.dependencies.values())
        .any(|dir| dir.join("RuleCore/Rules.lean").is_file());
    let output = run_probe(project, &roots, uses_records)?;
    let text = combined(&output);
    let Some(probe) = marked::<Probe>(&text, "LEAN_ANYTHING_PROBE ") else {
        let mut check = Check::new("axioms", State::Fail, "the axiom probe did not run");
        check.details = tail(&output);
        return Ok((check, None, None));
    };
    let records = (uses_records && probe.records).then(|| {
        marked::<Vec<Record>>(&text, "LEAN_ANYTHING_RECORDS ")
            .ok_or_else(|| tail(&output).join(" "))
    });
    let check = if !probe.control.iter().any(|name| name == "Classical.choice") {
        // `Classical.em` is known to need choice. If the walk misses that, it can miss anything.
        Check::new(
            "axioms",
            State::Fail,
            "the axiom walk failed its own control",
        )
    } else {
        let mut details: Vec<String> = probe
            .users
            .iter()
            .map(|user| {
                format!(
                    "{} uses {}",
                    user["name"].as_str().unwrap_or("?"),
                    user["axioms"]
                        .as_array()
                        .map(|items| items
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", "))
                        .unwrap_or_default()
                )
            })
            .collect();
        if details.is_empty() {
            details.clone_from(&probe.nonstandard);
        }
        let used = if probe.axioms.is_empty() {
            "none".to_string()
        } else {
            let mut names = probe.axioms.clone();
            names.sort();
            names.join(", ")
        };
        Check::listing(
            "axioms",
            State::Fail,
            details,
            format!(
                "{} theorems, {} declarations; axioms used: {used}",
                probe.theorems, probe.declarations
            ),
            format!("nonstandard axioms: {}", probe.nonstandard.join(", ")),
        )
    };
    Ok((check, Some(probe), records))
}

/// Library modules on disk that the build above never compiled, so nothing vouches for them.
fn reach_check(project: &Project, probe: &Probe) -> Result<Check> {
    let covered: BTreeSet<&str> = probe.modules.iter().map(String::as_str).collect();
    let challenge = project
        .comparator
        .as_ref()
        .map(|c| c.challenge_module.as_str());
    let roots: Vec<&String> = project
        .lakefile
        .libraries
        .iter()
        .flat_map(|lib| &lib.roots)
        .collect();
    let mut missed = Vec::new();
    for (name, _) in own_files(&project.dir)? {
        let module = name.trim_end_matches(".lean").replace('/', ".");
        let in_library = roots
            .iter()
            .any(|root| module == **root || module.starts_with(&format!("{root}.")));
        if in_library && !covered.contains(module.as_str()) && Some(module.as_str()) != challenge {
            missed.push(module);
        }
    }
    let count = missed.len();
    Ok(Check::listing(
        "reach",
        State::Warn,
        missed,
        format!("the build covers all {} library modules", covered.len()),
        format!("{count} library module(s) are outside the default build and were not checked"),
    ))
}

fn record_checks(
    found: Option<std::result::Result<Vec<Record>, String>>,
    sources: Option<&Path>,
    unknowns: &mut Vec<String>,
) -> Result<Vec<Check>> {
    let all = match found {
        None => {
            if sources.is_some() {
                return Err(Error::message(
                    "--sources needs a project whose rules are `RuleCore.Rule` records",
                ));
            }
            return Ok(Vec::new());
        }
        Some(Err(message)) => {
            let mut check =
                Check::new("records", State::Fail, "the rule records could not be read");
            check.details = vec![message];
            return Ok(vec![check]);
        }
        Some(Ok(all)) => records::distinct(all),
    };
    if all.is_empty() {
        return Ok(vec![Check::new("records", State::Pass, "no rule records")]);
    }
    let mut checks = vec![Check::listing(
        "records",
        State::Fail,
        records::problems(&all),
        format!(
            "{} rule records, each with a document and a quote",
            all.len()
        ),
        "a rule record is incomplete",
    )];
    let repeated = records::repeated(&all);
    if !repeated.is_empty() {
        let summary = format!("{} rule id(s) have more than one version", repeated.len());
        let mut check = Check::new("record-ids", State::Warn, summary);
        check.details = repeated;
        checks.push(check);
    }
    match sources {
        None => {
            let docs: BTreeSet<&str> = all.iter().map(|record| record.doc.as_str()).collect();
            checks.push(Check::new(
                "quotes",
                State::Skipped,
                format!(
                    "{} quotes from {} document(s) not compared with their sources; pass --sources",
                    all.len(),
                    docs.len()
                ),
            ));
        }
        Some(path) => {
            let outcome = records::check_quotes(&all, path)?;
            for doc in outcome.uncovered {
                unknowns.push(format!("quotes: no source listed for `{doc}`"));
            }
            checks.push(Check::listing(
                "quotes",
                State::Fail,
                outcome.failures,
                format!("{} quotes are on the page they cite", outcome.matched),
                "a quote is not on the page it cites, or a source has changed",
            ));
        }
    }
    Ok(checks)
}

/// Runs `job` over `items` on a few threads, keeping order.
fn in_parallel<T: Sync, R: Send>(items: &[T], job: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let size = items.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let job = &job;
        let handles: Vec<_> = items
            .chunks(size)
            .map(|part| scope.spawn(move || part.iter().map(job).collect::<Vec<R>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("check thread"))
            .collect()
    })
}

fn files_in(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| extensions.contains(&ext))
        })
        .collect();
    files.sort();
    files
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn test_check(project: &Project) -> Result<Option<Check>> {
    let files = files_in(&project.dir.join("tests"), &["lean"]);
    if files.is_empty() {
        return Ok(None);
    }
    let failed = in_parallel(&files, |file| {
        match lake(&project.dir, &["env", "lean", &file.display().to_string()]) {
            Ok(output) if output.status.success() => None,
            Ok(output) => Some(format!("{}: {}", file_name(file), tail(&output).join(" "))),
            Err(err) => Some(format!("{}: {err}", file_name(file))),
        }
    });
    Ok(Some(Check::listing(
        "tests",
        State::Fail,
        failed.into_iter().flatten().collect(),
        format!("{} test file(s) passed", files.len()),
        "a file in tests/ failed",
    )))
}

fn seeded_checks(project: &Project) -> Result<Vec<Check>> {
    let mut checks = Vec::new();
    let seeds = files_in(&project.dir.join("tests/seeded"), &["lean", "py"]);
    if !seeds.is_empty() {
        let failed = in_parallel(&seeds, |seed| run_seed(&project.dir, seed).err());
        checks.push(Check::listing(
            "seeded",
            State::Fail,
            failed.into_iter().flatten().collect(),
            format!("{} seeded mistakes were all rejected", seeds.len()),
            "a seeded mistake was accepted, or the seed itself is broken",
        ));
    }
    let broken = files_in(&project.dir.join("tests/seeded-broken"), &["lean", "py"]);
    if !broken.is_empty() {
        let accepted = in_parallel(&broken, |seed| {
            run_seed(&project.dir, seed).ok().map(|()| file_name(seed))
        });
        checks.push(Check::listing(
            "seeded-broken",
            State::Fail,
            accepted.into_iter().flatten().collect(),
            format!(
                "{} broken seeds were not mistaken for rejections",
                broken.len()
            ),
            "a broken seed was counted as a rejection",
        ));
    }
    Ok(checks)
}

/// Messages that mean the seed has a typo or a missing import, not that its claim was refuted.
const BROKEN_SEED: &[&str] = &[
    "unknown identifier",
    "unknown constant",
    "unexpected token",
    "expected term",
    "failed to synthesize",
    "unknown namespace",
    "unexpected identifier",
    "lean.unknownidentifier",
    "lean.synthinstancefailed",
    "lean.invaliddottedident",
];

/// A Lean seed starts with `-- expect: <name>` and passes when Lean reports errors, all of them
/// inside that declaration and none of them a typo. A Python seed passes when it exits 0.
fn run_seed(project: &Path, seed: &Path) -> std::result::Result<(), String> {
    let name = file_name(seed);
    if seed.extension().is_some_and(|ext| ext == "py") {
        let output = Command::new("python3")
            .arg(seed)
            .current_dir(project)
            .output()
            .map_err(|err| format!("{name}: {err}"))?;
        return if output.status.success() {
            Ok(())
        } else {
            Err(format!("{name}: {}", tail(&output).join(" ")))
        };
    }
    let text = fs::read_to_string(seed).map_err(|err| format!("{name}: {err}"))?;
    let expected = text
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("-- expect:"))
        .map(str::trim)
        .ok_or_else(|| format!("{name}: the first line must be `-- expect: <declaration>`"))?;
    let (start, end) = declaration_lines(&text, expected)
        .ok_or_else(|| format!("{name}: no declaration named {expected}"))?;
    let output = lake(project, &["env", "lean", &seed.display().to_string()])
        .map_err(|err| format!("{name}: {err}"))?;
    judge_seed(
        &combined(&output),
        output.status.success(),
        &name,
        start,
        end,
    )
    .map_err(|why| format!("{name}: {why}"))
}

/// First and one-past-last line (1-based) of the named theorem, lemma or def.
fn declaration_lines(text: &str, name: &str) -> Option<(u32, u32)> {
    static DECL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(theorem|example|def|lemma)(?:\s+(?P<name>[^\s:({\[]+))?").expect("regex")
    });
    let mut start = None;
    for (index, line) in text.lines().enumerate() {
        let Some(found) = DECL.captures(line) else {
            continue;
        };
        let line = index as u32 + 1;
        if let Some(start) = start {
            return Some((start, line));
        }
        if found.name("name").is_some_and(|item| item.as_str() == name) {
            start = Some(line);
        }
    }
    start.map(|start| (start, u32::MAX))
}

fn judge_seed(
    log: &str,
    accepted: bool,
    file: &str,
    start: u32,
    end: u32,
) -> std::result::Result<(), String> {
    let lower = log.to_lowercase();
    if let Some(word) = BROKEN_SEED.iter().find(|word| lower.contains(*word)) {
        return Err(format!("the seed is broken, not refuted ({word})"));
    }
    if accepted {
        return Err("Lean accepted the false statement".to_string());
    }
    let pattern = Regex::new(&format!(r"{}:(\d+):\d+: error", regex::escape(file)))
        .map_err(|err| err.to_string())?;
    let lines: Vec<u32> = pattern
        .captures_iter(log)
        .filter_map(|found| found[1].parse().ok())
        .collect();
    if lines.is_empty() || !lines.iter().all(|line| (start..end).contains(line)) {
        return Err(format!(
            "errors at lines {lines:?}, but the false statement starts at line {start}"
        ));
    }
    Ok(())
}

/// `lake check` and `lake comparator` came with Lean 4.35.
fn has_lake_check(toolchain: &str) -> bool {
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r":v?(\d+)\.(\d+)").expect("regex"));
    VERSION.captures(toolchain).is_some_and(|found| {
        let part = |index: usize| found[index].parse::<u32>().unwrap_or(0);
        (part(1), part(2)) >= (4, 35)
    })
}

fn kernel_checks(project: &Project, run: bool) -> Result<Vec<Check>> {
    let toolchain = workspace::toolchain(&project.dir).unwrap_or_default();
    if !run || !has_lake_check(&toolchain) {
        let why = if run {
            format!("`lake check` needs Lean 4.35 or later, and this project pins {toolchain}")
        } else {
            "independent kernels not run; pass --kernels".to_string()
        };
        let mut checks = vec![Check::new("kernels", State::Skipped, why.clone())];
        if project.comparator.is_some() {
            checks.push(Check::new("comparator", State::Skipped, why));
        }
        return Ok(checks);
    }
    let mut checks = vec![judged(
        "kernels",
        &project.dir,
        &["check", "--paranoid", "--json"],
        "every kernel bundled with Lean accepted the default build",
    )?];
    if let Some(item) = &project.comparator {
        // The comparator must not find an existing build, so it always gets its own copy.
        let (_scratch, copy) = workspace::snapshot(&project.dir)?;
        let mut args = vec!["comparator", "--json"];
        // `lake check` already put the default targets through every kernel.
        if !project
            .lakefile
            .default_roots()
            .contains(&item.solution_module)
        {
            args.push("--paranoid");
        }
        checks.push(judged(
            "comparator",
            &copy,
            &args,
            &format!(
                "{} theorems prove exactly the statements in {}",
                item.theorem_names.len(),
                module_file(&item.challenge_module)
            ),
        )?);
    }
    Ok(checks)
}

fn judged(name: &'static str, dir: &Path, args: &[&str], good: &str) -> Result<Check> {
    let mut args = args.to_vec();
    // Lean's sandbox hides /tmp and /home, and with them a `path = "../core"` dependency. It
    // guards against hostile code, and `verify` has already run this project's code by now.
    args.push("--inadvisably-no-sandbox");
    let output = lake(dir, &args)?;
    let Ok(report) = serde_json::from_slice::<Value>(&output.stdout) else {
        let mut check = Check::new(
            name,
            State::Fail,
            format!("`lake {}` gave no report", args[0]),
        );
        check.details = tail(&output);
        return Ok(check);
    };
    let mut steps = Vec::new();
    judgements(&report, "", &mut steps);
    // Steps say `success`; the report as a whole says `accepted`.
    let bad: Vec<&Step> = steps
        .iter()
        .filter(|step| step.judgement != "success" && step.judgement != "accepted")
        .collect();
    if output.status.success() && bad.is_empty() && !steps.is_empty() {
        return Ok(Check::new(name, State::Pass, good));
    }
    let summary = format!("`lake {}` did not accept the project", args[0]);
    let mut check = Check::new(name, State::Fail, summary);
    // Steps after the first failure are skipped; the failure is what matters.
    check.details = bad
        .iter()
        .filter(|step| step.judgement != "skipped" && !step.path.is_empty())
        .map(|step| format!("{}: {} {}", step.path, step.judgement, step.message))
        .collect();
    if check.details.is_empty() {
        check.details = tail(&output);
    }
    Ok(check)
}

#[derive(Debug, PartialEq, Eq)]
struct Step {
    path: String,
    judgement: String,
    message: String,
}

fn judgements(value: &Value, path: &str, out: &mut Vec<Step>) {
    let Some(map) = value.as_object() else { return };
    if let Some(judgement) = map.get("judgement").and_then(Value::as_str) {
        let message = ["/output/proc/stderr", "/output/str/string"]
            .iter()
            .filter_map(|at| value.pointer(at)?.as_str())
            .find(|text| !text.trim().is_empty())
            .unwrap_or("");
        out.push(Step {
            path: path.to_string(),
            judgement: judgement.to_string(),
            message: message.trim().chars().take(600).collect(),
        });
    }
    for (key, item) in map {
        let next = if path.is_empty() || path == "report" {
            key.clone()
        } else {
            format!("{path}/{key}")
        };
        judgements(item, &next, out);
    }
}

fn script_check(project: &Project, script: &str) -> Result<Check> {
    if !project.dir.join(script).is_file() {
        return Err(Error::message(format!("no script {script} in the project")));
    }
    let output = Command::new("bash")
        .arg(script)
        .current_dir(&project.dir)
        .output()?;
    let mut check = Check::new(
        "script",
        if output.status.success() {
            State::Pass
        } else {
            State::Fail
        },
        format!("{script} exited {}", output.status.code().unwrap_or(-1)),
    );
    if !output.status.success() {
        check.details = tail(&output);
    }
    Ok(check)
}

/// Things in the project that look like checks and that this run did not perform.
fn unchecked_parts(project: &Project, options: &Options) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for script in files_in(&project.dir.join("tools"), &["sh"]) {
        let name = format!("tools/{}", file_name(&script));
        if (name.contains("build-all") || name.contains("check"))
            && !options.scripts.contains(&name)
        {
            out.push(format!(
                "{name} may hold checks of the project's own; pass --script {name} to run it"
            ));
        }
    }
    if let Ok(entries) = fs::read_dir(project.dir.join("tests")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() && !name.starts_with("seeded") && !name.starts_with('_') {
                out.push(format!(
                    "tests/{name} is a folder verify does not know how to run"
                ));
            }
        }
    }
    if project.dir.join("formalization.yaml").is_file() {
        out.push("formalization.yaml is checked by `lean-anything gate`, not here".to_string());
    }
    out.sort();
    Ok(out)
}

/// `projects`: every Lake project below `roots`, and where their Lean versions disagree.
pub fn projects(roots: &[PathBuf], depth: usize) -> Result<ToolOutput> {
    let mut rows = Vec::new();
    let mut unknowns = Vec::new();
    let mut drift = Vec::new();
    let mut versions: BTreeMap<String, u32> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for root in roots {
        let root = workspace::normalize(&std::path::absolute(root)?);
        for dir in workspace::find_projects(&root, depth) {
            if !seen.insert(dir.clone()) {
                continue;
            }
            let shown = dir.display().to_string();
            let (file, dependencies) = match workspace::read_lakefile(&dir).and_then(|file| {
                workspace::path_dependencies(&dir).map(|dependencies| (file, dependencies))
            }) {
                Ok(found) => found,
                Err(err) => {
                    unknowns.push(format!("{shown}: {err}"));
                    continue;
                }
            };
            let own = workspace::toolchain(&dir).unwrap_or_else(|| "none".to_string());
            *versions.entry(own.clone()).or_default() += 1;
            for (name, dependency) in &dependencies {
                let theirs = workspace::toolchain(dependency).unwrap_or_else(|| "none".to_string());
                if theirs != own {
                    drift.push(format!("{shown}: {own}, but {name} is on {theirs}"));
                }
            }
            let git = workspace::is_git_root(&dir);
            rows.push(json!({
                "path": shown,
                "package": file.name,
                "toolchain": own,
                "depends_on": dependencies.keys().collect::<Vec<_>>(),
                "commit": git.then(|| workspace::git(&dir, &["rev-parse", "--short", "HEAD"])).flatten(),
                "uncommitted_changes": git
                    .then(|| workspace::git(&dir, &["status", "--porcelain"]))
                    .flatten()
                    .map(|text| text.lines().count()),
                "command": if dir.join("formalization.yaml").is_file() { "gate" } else { "verify" },
            }));
        }
    }
    let count = rows.len() as u64;
    Ok(finish(Evidence::draft(
        "projects",
        &roots
            .iter()
            .map(|root| root.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
        Status::Pass,
        Authority::ExecutableCheck,
        json!({"projects": rows, "toolchains": versions, "drift": drift}),
        Vec::new(),
        Coverage::new(count, count + unknowns.len() as u64),
        vec!["This lists projects. It does not build or check them.".to_string()],
        unknowns,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: &str = "-- expect: wrong\nimport Demo\ntheorem fine : True := trivial\n/-- False. -/\ntheorem wrong : 1 = 2 := by\n  decide\ntheorem after : True := trivial\n";

    #[test]
    fn a_seed_is_judged_by_where_and_why_it_fails() {
        let (start, end) = declaration_lines(SEED, "wrong").unwrap();
        assert_eq!((start, end), (5, 7));
        let judge = |log: &str, ok| judge_seed(log, ok, "seed.lean", start, end);
        assert!(judge("seed.lean:6:2: error: decide failed", false).is_ok());
        assert!(judge("", true).unwrap_err().contains("accepted"));
        assert!(judge("seed.lean:3:2: error: decide failed", false).is_err());
        assert!(judge("seed.lean:6:2: error: Unknown identifier `x`", false)
            .unwrap_err()
            .contains("broken"));
        assert!(judge("other failure", false).is_err());
    }

    #[test]
    fn a_killed_build_is_not_a_false_theorem() {
        assert!(was_killed("error: Lean exited with code 137"));
        assert!(!was_killed("error: Lean exited with code 1"));
    }

    #[test]
    fn lake_check_is_only_used_where_it_exists() {
        assert!(!has_lake_check("leanprover/lean4:v4.31.0"));
        assert!(has_lake_check("leanprover/lean4:v4.35.0"));
        assert!(has_lake_check("leanprover/lean4:v4.37.0-rc1"));
        assert!(has_lake_check("leanprover/lean4:v5.0.0"));
        assert!(!has_lake_check("leanprover/lean4:nightly"));
    }

    #[test]
    fn every_judgement_in_a_report_is_found() {
        let mut out = Vec::new();
        judgements(
            &json!({"report": {"kernels": {
                "a": {"judgement": "success"},
                "b": {"judgement": "failure", "output": {"proc": {"stderr": "why\n"}}}
            }}}),
            "",
            &mut out,
        );
        let step = |path: &str, judgement: &str, message: &str| Step {
            path: path.into(),
            judgement: judgement.into(),
            message: message.into(),
        };
        assert_eq!(
            out,
            [
                step("kernels/a", "success", ""),
                step("kernels/b", "failure", "why")
            ]
        );
    }

    #[test]
    fn parallel_results_keep_their_order() {
        let items: Vec<u32> = (0..23).collect();
        assert_eq!(in_parallel(&items, |n| n * 2)[22], 44);
        assert!(in_parallel(&[] as &[u32], |n| *n).is_empty());
    }
}
