use std::fs;
use std::process::Command;

use assert_cmd::cargo::CommandCargoExt;

fn bin() -> Command {
    Command::cargo_bin("lean-anything").expect("binary")
}

#[test]
fn docling_cli_cache_hits_and_missing_converter_explains_itself() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/doclang/travel-policy.dclg");
    let log = dir.path().join("invocations.log");
    let script = dir.path().join("docling-mock");
    let script_body = format!(
        "#!/bin/sh\nout=\nprev=\nfor arg in \"$@\"; do\n  if [ \"$prev\" = \"--output-file\" ]; then out=\"$arg\"; fi\n  prev=\"$arg\"\ndone\nif [ -z \"$out\" ]; then echo 'missing --output-file' >&2; exit 1; fi\nprintf 'run\\n' >> '{}'\ncp '{}' \"$out\"\n",
        log.display(),
        fixture.display()
    );
    fs::write(&script, script_body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script, permissions).unwrap();
    }
    let source = dir.path().join("policy.pdf");
    fs::write(&source, b"%PDF-1.4\npolicy").unwrap();
    let cache = dir.path().join("cache");
    let manifest = dir.path().join("manifest.json");

    let first = bin()
        .args([
            "--json",
            "ingest",
            source.to_str().unwrap(),
            "--docling-bin",
            script.to_str().unwrap(),
            "--cache-dir",
            cache.to_str().unwrap(),
            "--out",
            manifest.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8(first.stdout).unwrap();
    assert!(
        first.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(stdout.contains("\"cache\": \"miss\""), "{stdout}");
    assert!(stdout.contains("reimbursement"), "{stdout}");
    assert!(stdout.contains("\"pages\""), "{stdout}");
    assert!(manifest.is_file());
    assert_eq!(fs::read_to_string(&log).unwrap().lines().count(), 1);

    let second = bin()
        .args([
            "--json",
            "ingest",
            source.to_str().unwrap(),
            "--docling-bin",
            script.to_str().unwrap(),
            "--cache-dir",
            cache.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let again = String::from_utf8(second.stdout).unwrap();
    assert!(second.status.success(), "{again}");
    assert!(again.contains("\"cache\": \"hit\""), "{again}");
    assert_eq!(
        fs::read_to_string(&log).unwrap().lines().count(),
        1,
        "a cache hit must not run docling again"
    );

    let missing = bin()
        .env("PATH", "/usr/bin:/bin")
        .env_remove("LEAN_ANYTHING_DOCLING_URL")
        .env_remove("LEAN_ANYTHING_DOCLING_BIN")
        .args(["--json", "ingest", source.to_str().unwrap()])
        .output()
        .unwrap();
    let help = String::from_utf8(missing.stdout).unwrap();
    assert!(!missing.status.success(), "{help}");
    assert!(help.contains("\"status\": \"unknown\""), "{help}");
    assert!(help.contains("docling-serve"), "{help}");
    assert!(help.contains(".dclg"), "{help}");
    assert!(help.contains("limitations"), "{help}");
}
