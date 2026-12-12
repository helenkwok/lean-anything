use std::process::Command;

use assert_cmd::cargo::CommandCargoExt;

#[test]
fn ingest_json_is_stable_evidence() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("policy.md");
    std::fs::write(
        &source,
        "# Policy\n\n## 1. Fees\n\n1.1 The filing fee is 25 dollars.\n",
    )
    .unwrap();
    let manifest = dir.path().join("manifest.json");
    let output = Command::cargo_bin("lean-anything")
        .unwrap()
        .args([
            "--json",
            "ingest",
            source.to_str().unwrap(),
            "--out",
            manifest.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("\"tool\": \"ingest\""));
    assert!(stdout.contains("\"status\": \"pass\""));
    assert!(stdout.contains("\"authority\": \"ExecutableCheck\""));
    assert!(stdout.contains("sha256:"));
    assert!(manifest.is_file());
    let again = Command::cargo_bin("lean-anything")
        .unwrap()
        .args(["--json", "ingest", source.to_str().unwrap()])
        .output()
        .unwrap();
    let second = String::from_utf8(again.stdout).unwrap();
    let id = |text: &str| {
        text.lines()
            .find(|line| line.contains("\"id\""))
            .unwrap()
            .to_string()
    };
    assert_eq!(id(&stdout), id(&second));
}
