//! `verify` against `fixtures/lake/records`: a project with a separate rule library, tests,
//! seeded mistakes, a comparator pair and quoted sources. Each test works on its own copy.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use assert_cmd::cargo::CommandCargoExt;
use serde_json::Value;
use tempfile::TempDir;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() == ".lake" {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Fixture(TempDir);

impl Fixture {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        copy(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/lake/records"),
            dir.path(),
        );
        Self(dir)
    }

    fn app(&self) -> PathBuf {
        self.0.path().join("app")
    }

    fn edit(&self, file: &str, from: &str, to: &str) -> &Self {
        let path = self.app().join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} no longer contains {from:?}");
        fs::write(path, text.replace(from, to)).unwrap();
        self
    }

    fn verify(&self, extra: &[&str]) -> (bool, Value) {
        let output = Command::cargo_bin("lean-anything")
            .unwrap()
            .args(["--json", "verify"])
            .arg(self.app())
            .arg("--sources")
            .arg(self.app().join("sources/sources.yaml"))
            .args(extra)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let value = serde_json::from_str(&text).unwrap_or_else(|_| panic!("not JSON: {text}"));
        (output.status.success(), value)
    }

    /// The only failing checks, by name.
    fn failing(&self) -> Vec<String> {
        let (ok, value) = self.verify(&[]);
        let failing = states(&value, "fail");
        assert_eq!(ok, failing.is_empty(), "{value:#}");
        failing
    }
}

fn states(value: &Value, state: &str) -> Vec<String> {
    value["result"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|check| check["state"] == state)
        .map(|check| check["name"].as_str().unwrap().to_string())
        .collect()
}

const BASIC: &str = "Demo/Basic.lean";
const AT_LIMIT: &str = "needsReceipt 25 = false := by decide";

#[test]
fn a_sound_project_passes_and_says_what_it_did_not_check() {
    let fixture = Fixture::new();
    let (ok, value) = fixture.verify(&["--clean"]);
    assert!(ok, "{value:#}");
    assert_eq!(value["authority"], "KernelProved");
    assert_eq!(value["result"]["theorems"], 6);
    assert_eq!(states(&value, "skipped"), ["kernels", "comparator"]);
    assert_eq!(states(&value, "warn"), ["reach"]);
    assert!(value.to_string().contains("Demo.Unlisted"));
    assert!(
        !fixture.app().join(".lake").exists(),
        "--clean must not build in the project"
    );
}

#[test]
fn shortcuts_are_caught_in_the_source_and_in_the_proofs() {
    for proof in [
        "needsReceipt 25 = false := sorry",
        "needsReceipt 25 = false := by native_decide",
    ] {
        let fixture = Fixture::new();
        fixture.edit(BASIC, AT_LIMIT, proof);
        assert_eq!(fixture.failing(), ["sources", "axioms"], "{proof}");
    }
    let fixture = Fixture::new();
    fixture.edit(
        BASIC,
        "theorem at_limit",
        "axiom shortcut : needsReceipt 1000 = true\ntheorem uses_it : needsReceipt 1000 = true := shortcut\ntheorem at_limit",
    );
    let (_, value) = fixture.verify(&[]);
    assert_eq!(states(&value, "fail"), ["sources", "axioms"]);
    assert!(value
        .to_string()
        .contains("Demo.uses_it uses Demo.shortcut"));
}

#[test]
fn a_false_theorem_fails_the_build() {
    let fixture = Fixture::new();
    fixture.edit(BASIC, AT_LIMIT, "needsReceipt 25 = true := by decide");
    assert_eq!(fixture.failing(), ["build"]);
}

#[test]
fn quotes_tests_and_seeds_each_fail_on_their_own() {
    let cases = [
        (BASIC, "page := 3", "page := 4", "quotes"),
        ("sources/fees.txt", "over 25", "over 26", "quotes"),
        (
            "tests/Examples.lean",
            "needsReceipt 26",
            "needsReceipt 25",
            "tests",
        ),
        (
            "tests/seeded/limit_is_strict.lean",
            "needsReceipt 25 = true",
            "needsReceipt 25 = false",
            "seeded",
        ),
        (
            "tests/seeded-broken/typo.lean",
            "needsReciept",
            "needsReceipt",
            "seeded-broken",
        ),
    ];
    for (file, from, to, check) in cases {
        let fixture = Fixture::new();
        fixture.edit(file, from, to);
        assert_eq!(fixture.failing(), [check], "{file}: {from} -> {to}");
    }
}

#[test]
fn a_dependency_must_be_at_its_pinned_commit() {
    let fixture = Fixture::new();
    let core = fixture.0.path().join("core");
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(&core)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["init", "-q"]);
    fs::write(core.join(".gitignore"), ".lake\nlake-manifest.json\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "core"]);
    let pin = fixture.app().join("demo-core.rev");
    fs::write(&pin, git(&["rev-parse", "HEAD"])).unwrap();
    assert!(fixture.failing().is_empty());
    fs::write(&pin, "0".repeat(40)).unwrap();
    assert_eq!(fixture.failing(), ["pins"]);
}

/// Slow: exports the project and runs every bundled kernel. CI runs it on Linux.
#[test]
#[ignore = "runs every bundled kernel"]
fn kernels_and_comparator_accept_the_fixture_and_reject_a_weaker_proof() {
    let fixture = Fixture::new();
    let (ok, value) = fixture.verify(&["--kernels"]);
    assert!(ok, "{value:#}");
    assert!(states(&value, "skipped").is_empty());
    fixture.edit(
        "Solution.lean",
        "Demo.needsReceipt 26 = true := Demo.over_limit 26",
        "Demo.needsReceipt 27 = true := Demo.over_limit 27",
    );
    let (_, value) = fixture.verify(&["--kernels"]);
    assert_eq!(states(&value, "fail"), ["comparator"], "{value:#}");
}
