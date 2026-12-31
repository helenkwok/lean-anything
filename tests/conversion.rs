//! What happens to a rule between the original document and the gate.
//!
//! `fixtures/convert/expense-rules.docx` has three numbered rules. Rule 2 has a bold "must not"
//! and rule 3 an italic "except". The `.dclg` and `.json` beside it are what Docling 2.159.2 made
//! of it, unedited. A small script stands in for Docling and hands one of them back.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use assert_cmd::cargo::CommandCargoExt;
use serde_json::Value;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn fixture(name: &str) -> PathBuf {
    root().join("fixtures/convert").join(name)
}

fn run(args: &[&str]) -> (i32, Value) {
    let output = Command::cargo_bin("lean-anything")
        .expect("binary")
        .env_remove("LEAN_ANYTHING_DOCLING_URL")
        .env_remove("LEAN_ANYTHING_DOCLING_BIN")
        .arg("--json")
        .args(args)
        .output()
        .expect("run lean-anything");
    let text = String::from_utf8(output.stdout).unwrap();
    let value = serde_json::from_str(&text)
        .unwrap_or_else(|err| panic!("{err}\n{text}\n{}", String::from_utf8_lossy(&output.stderr)));
    (output.status.code().unwrap_or(-1), value)
}

fn script(path: &Path, body: &str) {
    // Written by `cp`, not here. A child that another test starts at the same moment would hold
    // this process's open file for a while, and a file open for writing cannot be run.
    let draft = path.with_extension("draft");
    fs::write(&draft, format!("#!/bin/sh\n{body}\n")).unwrap();
    let copied = Command::new("cp").arg(&draft).arg(path).status().unwrap();
    assert!(copied.success());
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A converter that answers `--version`, logs each conversion, and returns `result`.
fn converter(path: &Path, version: &str, result: &Path) {
    let log = path.with_extension("log");
    script(
        path,
        &format!(
            "if [ \"$1\" = --version ]; then echo 'Docling version: {version}'; echo 'Python: 3'; exit 0; fi\n\
             while [ $# -gt 0 ]; do if [ \"$1\" = --output-file ]; then out=\"$2\"; fi; shift; done\n\
             echo run >> '{}'\ncp '{}' \"$out\"",
            log.display(),
            result.display()
        ),
    );
}

fn runs(path: &Path) -> usize {
    fs::read_to_string(path.with_extension("log")).map_or(0, |log| log.lines().count())
}

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

fn passages(value: &Value) -> Vec<&str> {
    value["passages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|passage| passage["text"].as_str().unwrap())
        .collect()
}

#[test]
fn rules_with_bold_or_italic_words_are_read() {
    for name in ["expense-rules.dclg", "expense-rules.json"] {
        let (code, evidence) = run(&["ingest", fixture(name).to_str().unwrap()]);
        assert_eq!(code, 0);
        let found = passages(&evidence["result"]);
        assert!(
            found.contains(&"2. A meal must not exceed 75 dollars."),
            "{name}: {found:?}"
        );
        assert!(
            found
                .iter()
                .any(|text| text.ends_with("up to 5000 dollars, except for alcohol.")),
            "{name}: {found:?}"
        );
        // The row under a merged `Europe` keeps its columns.
        assert!(
            found
                .iter()
                .any(|text| text.ends_with("Europe | Taxi | 40 dollars")),
            "{name}: {found:?}"
        );
    }
}

#[test]
fn a_curly_quote_beside_a_limit_does_not_stop_ingest() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("policy.md");
    fs::write(&source, "1.1 A meal must not exceed “75 dollars”.\n").unwrap();
    let (code, evidence) = run(&["ingest", source.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert_eq!(
        evidence["result"]["passages"][0]["comparators"][0]["value"],
        "75"
    );
}

/// A project whose Lean models rule 1 and nothing else.
struct Project {
    dir: tempfile::TempDir,
}

const RULE_1: &str = "1. Receipts are required above 25 dollars.";
const RULE_1_SHA256: &str = "04ddfd21b92afd157e187adf58cbad980a99c2fa0aceb5f5fd4e1b09f0748405";

impl Project {
    fn new(conversion: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let made = Self { dir };
        let project = made.path("");
        run(&[
            "init",
            &project,
            "--name",
            "Rules",
            "--lean-lib",
            root().join("lean/LeanAnything").to_str().unwrap(),
        ]);
        fs::copy(
            fixture("expense-rules.docx"),
            made.path("sources/rules.docx"),
        )
        .unwrap();
        let yaml = fs::read_to_string(made.path("formalization.yaml")).unwrap();
        fs::write(
            made.path("formalization.yaml"),
            yaml.replace("sources/document.md", "sources/rules.docx"),
        )
        .unwrap();
        fs::write(
            made.path("Rules.lean"),
            format!(
                r#"import LeanAnything
namespace Rules
open LeanAnything
def n (x : Int) : Amount := Amount.ofInt x
def receipts : Rule where
  id := "receipts"
  kind := .duty
  fidelity := .modeled
  ref := {{
    passageId := "doc/h-1/p-1",
    quote := "{RULE_1}",
    contentHash := "{RULE_1_SHA256}"
  }}
  span := none
  overrides := []
  amount := some (n 25)
def receiptsWitness : NonVacuousWitness :=
  witness "receipts"
    "26 dollars is above the threshold."
    (.cmp .gt (.lit (n 26)) (.lit (n 25))) [] (by decide)
end Rules
"#
            ),
        )
        .unwrap();
        fs::write(made.path("converted.dclg"), conversion).unwrap();
        let docling = PathBuf::from(made.path("docling"));
        converter(&docling, "9.8.7", Path::new(&made.path("converted.dclg")));
        let (code, _) = run(&[
            "ingest",
            &made.path("sources/rules.docx"),
            "--docling-bin",
            docling.to_str().unwrap(),
            "--cache-dir",
            &made.path("cache"),
            "--out",
            &made.path("ingest/manifest.json"),
        ]);
        assert_eq!(code, 0);
        made
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).display().to_string()
    }

    fn gate(&self) -> (i32, Value) {
        run(&["gate", self.dir.path().to_str().unwrap()])
    }

    fn edit(&self, name: &str, from: &str, to: &str) {
        let text = fs::read_to_string(self.path(name)).unwrap();
        assert!(text.contains(from), "{name} has no {from}");
        fs::write(self.path(name), text.replace(from, to)).unwrap();
    }
}

/// The converter kept rule 1 and lost the rest, and nothing in its output says so.
const ONLY_RULE_1: &str = "<doclang><heading>Expense rules</heading>\
    <text>1. Receipts are required above 25 dollars.</text></doclang>";

// One test, because every gate builds the shared Lean library, and two at once would race.
#[test]
fn gate_does_not_pass_a_document_that_was_only_partly_read() {
    let converted = fs::read_to_string(fixture("expense-rules.dclg")).unwrap();
    let project = Project::new(&converted);
    let (code, evidence) = project.gate();
    let failures = strings(&evidence["result"]["failures"]);
    assert_eq!(code, 1, "rules 2 and 3 are not modeled: {failures:?}");
    assert!(
        failures.contains(&"unaccounted quantity 75"),
        "{failures:?}"
    );
    assert!(
        failures.iter().any(|item| item.contains("doc/h-1/p-2")),
        "{failures:?}"
    );

    let project = Project::new(ONLY_RULE_1);
    let (code, evidence) = project.gate();
    let failures = strings(&evidence["result"]["failures"]);
    assert_eq!(code, 1, "{failures:?}");
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].starts_with("unread word/document.xml: the original has"),
        "{failures:?}"
    );

    // A person read the rest and says so. That is on the record, and lowers the authority. The
    // items are listed one by one, so an entry does not cover what is lost later.
    let yaml = fs::read_to_string(project.path("formalization.yaml")).unwrap();
    let missing = &evidence["result"]["audit"]["second_reading"]["missing"][0];
    let mut items = strings(&missing["numbers"]);
    items.extend(strings(&missing["words"]));
    items.sort_unstable();
    items.dedup();
    let list = |items: &[&str]| {
        format!(
            "{yaml}unread:\n- location: word/document.xml\n  items: {}\n  reason: Rules 2 and 3 are outside this model.\n",
            serde_json::to_string(items).unwrap()
        )
    };
    let kept: Vec<&str> = items.iter().copied().filter(|item| *item != "75").collect();
    fs::write(project.path("formalization.yaml"), list(&kept)).unwrap();
    let (code, evidence) = project.gate();
    let failures = strings(&evidence["result"]["failures"]);
    assert_eq!((code, failures.len()), (1, 1), "{failures:?}");
    assert!(failures[0].contains("1 number (75)"), "{failures:?}");
    fs::write(project.path("formalization.yaml"), list(&items)).unwrap();
    let (code, evidence) = project.gate();
    assert_eq!(code, 0, "{}", evidence["result"]["failures"]);
    assert_eq!(evidence["authority"], "Contestable");
    let audit = &evidence["result"]["audit"];
    assert_eq!(strings(&audit["acknowledged_unread"]).len(), 1);

    // A manifest that no longer says what the converter wrote.
    project.edit(
        "ingest/manifest.json",
        "above 25 dollars",
        "above 20 dollars",
    );
    let (code, evidence) = project.gate();
    assert_eq!(code, 1);
    let failures = strings(&evidence["result"]["failures"]);
    assert!(
        failures
            .iter()
            .any(|item| item.contains("do not match the kept conversion")),
        "{failures:?}"
    );
    project.edit(
        "ingest/manifest.json",
        "above 20 dollars",
        "above 25 dollars",
    );
    project.edit("ingest/manifest.converted.dclg", "25", "20");
    let (_, evidence) = project.gate();
    let failures = strings(&evidence["result"]["failures"]);
    assert!(
        failures
            .iter()
            .any(|item| item.contains("is not the file ingest wrote")),
        "{failures:?}"
    );
}

#[test]
fn ingest_says_what_the_conversion_lost_and_who_made_it() {
    let dir = tempfile::tempdir().unwrap();
    let kept = dir.path().join("kept.dclg");
    fs::write(&kept, ONLY_RULE_1).unwrap();
    let docling = dir.path().join("docling");
    converter(&docling, "9.8.7", &kept);
    let cache = dir.path().join("cache");
    let source = fixture("expense-rules.docx");
    let (code, evidence) = run(&[
        "ingest",
        source.to_str().unwrap(),
        "--docling-bin",
        docling.to_str().unwrap(),
        "--cache-dir",
        cache.to_str().unwrap(),
    ]);
    assert_eq!(code, 0);
    let unknowns = strings(&evidence["unknowns"]);
    assert!(
        unknowns.len() == 1 && unknowns[0].contains("75") && unknowns[0].contains("not"),
        "{unknowns:?}"
    );
    let conversion = &evidence["result"]["conversion"];
    assert_eq!(conversion["version"], "9.8.7");
    assert_eq!(conversion["second_reading"]["tool"], "docx package text");
}

#[test]
fn a_cached_conversion_belongs_to_the_converter_that_made_it() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let source = fixture("expense-rules.docx");
    let partial = dir.path().join("partial.dclg");
    fs::write(&partial, ONLY_RULE_1).unwrap();
    let old = dir.path().join("old");
    let new = dir.path().join("new");
    converter(&old, "1.0.0", &partial);
    converter(&new, "2.0.0", &fixture("expense-rules.dclg"));
    let ingest = |bin: &Path, extra: &[&str]| {
        let mut args = vec![
            "ingest",
            source.to_str().unwrap(),
            "--cache-dir",
            cache.to_str().unwrap(),
            "--docling-bin",
            bin.to_str().unwrap(),
        ];
        args.extend(extra);
        let (code, evidence) = run(&args);
        assert_eq!(code, 0, "{evidence}");
        evidence["result"].clone()
    };
    assert_eq!(passages(&ingest(&old, &[])).len(), 2);
    let found = ingest(&new, &[]);
    assert!(passages(&found).len() > 2, "the old conversion came back");
    assert_eq!(found["conversion"]["version"], "2.0.0");
    let again = ingest(&new, &[]);
    assert_eq!(again["conversion"]["cache"], "hit");
    assert_eq!(again["conversion"]["version"], "2.0.0");
    assert_eq!(runs(&new), 1);
    assert_eq!(ingest(&new, &["--refresh"])["conversion"]["cache"], "miss");
    assert_eq!(runs(&new), 2);
}

#[test]
fn a_converter_that_hangs_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let docling = dir.path().join("docling");
    let pid = dir.path().join("pid");
    script(
        &docling,
        &format!("sleep 60 &\necho $! >> '{}'\nwait", pid.display()),
    );
    let started = Instant::now();
    let (code, evidence) = run(&[
        "ingest",
        fixture("expense-rules.docx").to_str().unwrap(),
        "--docling-bin",
        docling.to_str().unwrap(),
        "--cache-dir",
        dir.path().join("cache").to_str().unwrap(),
        "--convert-timeout",
        "1",
    ]);
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(code, 2);
    let message = evidence["unknowns"][0].as_str().unwrap();
    assert!(message.contains("within 1 seconds"), "{message}");
    // What the converter started is gone too.
    for id in fs::read_to_string(&pid).unwrap().lines() {
        // A killed process can take a moment to go.
        let gone = (0..100).any(|_| {
            let alive = Command::new("kill")
                .args(["-0", id])
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success();
            let zombie = fs::read_to_string(format!("/proc/{id}/stat"))
                .is_ok_and(|stat| stat.contains(") Z "));
            if alive && !zombie {
                std::thread::sleep(Duration::from_millis(50));
            }
            !alive || zombie
        });
        assert!(gone, "process {id} was left running");
    }
}
