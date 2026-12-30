use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use assert_cmd::cargo::CommandCargoExt;

fn bin() -> Command {
    Command::cargo_bin("lean-anything").expect("binary")
}

/// `examples/clinic-routing-sla`, `examples/corporate-travel-expense`, and
/// `fixtures/negative/unfaithful` all require `../../lean/LeanAnything` by path.
/// Lake writes that package's build into `lean/LeanAnything/.lake`. Two `lake
/// build` processes at once race there, one exits 1 with no `file:line:col`
/// diagnostic, and the loser then cannot import its own module.
static LAKE_BUILD: Mutex<()> = Mutex::new(());

fn run(args: &[&str]) -> std::process::Output {
    let _guard = LAKE_BUILD.lock().unwrap_or_else(|err| err.into_inner());
    bin().args(args).output().expect("run lean-anything")
}

#[test]
fn example_gate_passes_and_negative_gate_fails() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let example = Path::new("examples/corporate-travel-expense");
    let negative = Path::new("fixtures/negative/unfaithful");
    let lean_lib = root.join("lean/LeanAnything");

    let gate = run(&["--json", "gate", example.to_str().unwrap()]);
    let stdout = String::from_utf8(gate.stdout).unwrap();
    assert!(
        gate.status.success(),
        "example gate failed\n{}\n{}",
        stdout,
        String::from_utf8_lossy(&gate.stderr)
    );
    assert!(stdout.contains("\"status\": \"pass\""), "{stdout}");
    assert!(
        stdout.contains("\"authority\": \"Contestable\""),
        "{stdout}"
    );
    assert!(stdout.contains("\"failures\": []"), "{stdout}");
    assert!(example.join("formalization.report.json").is_file());

    let bad = run(&["--json", "gate", negative.to_str().unwrap()]);
    let bad_out = String::from_utf8(bad.stdout).unwrap();
    assert!(
        !bad.status.success(),
        "negative fixture must fail gate\n{bad_out}"
    );
    assert!(bad_out.contains("sorry"), "{bad_out}");
    assert!(
        bad_out.contains("custom axiom") || bad_out.contains("filingFeeWaived"),
        "{bad_out}"
    );
    assert!(bad_out.contains("999"), "{bad_out}");

    let proofs = fs::read_to_string(example.join("CorporateTravelExpense/Proofs.lean")).unwrap();
    let marker = proofs
        .lines()
        .position(|line| line.contains("lean-anything-goal"))
        .expect("goal marker") as u32
        + 2;
    let goals = run(&[
        "--json",
        "goals",
        example
            .join("CorporateTravelExpense/Proofs.lean")
            .to_str()
            .unwrap(),
        "--line",
        &marker.to_string(),
        "--column",
        "3",
    ]);
    let goals_out = String::from_utf8(goals.stdout).unwrap();
    assert!(
        goals.status.success(),
        "{goals_out}\n{}",
        String::from_utf8_lossy(&goals.stderr)
    );
    assert!(
        goals_out.contains("mileage") || goals_out.contains("Amount.ratio 67"),
        "{goals_out}"
    );
    assert!(goals_out.contains("\"status\": \"pass\""), "{goals_out}");

    let model = fs::read_to_string(example.join("CorporateTravelExpense/Model.lean")).unwrap();
    let hover_line = model
        .lines()
        .position(|line| line.starts_with("def statedMileage "))
        .expect("statedMileage") as u32
        + 1;
    let hover = run(&[
        "--json",
        "hover",
        example
            .join("CorporateTravelExpense/Model.lean")
            .to_str()
            .unwrap(),
        "--line",
        &hover_line.to_string(),
        "--column",
        "5",
    ]);
    let hover_out = String::from_utf8(hover.stdout).unwrap();
    assert!(
        hover.status.success(),
        "{hover_out}\n{}",
        String::from_utf8_lossy(&hover.stderr)
    );
    assert!(hover_out.contains("statedMileage"), "{hover_out}");

    let scratch = tempfile::tempdir().unwrap();
    let init = run(&[
        "--json",
        "init",
        scratch.path().to_str().unwrap(),
        "--name",
        "Demo",
        "--lean-lib",
        lean_lib.to_str().unwrap(),
    ]);
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );
    fs::write(scratch.path().join("Demo.lean"), "def bad : Nat := true\n").unwrap();
    let check = run(&[
        "--json",
        "check",
        scratch.path().join("Demo.lean").to_str().unwrap(),
    ]);
    let check_out = String::from_utf8(check.stdout).unwrap();
    assert!(
        !check.status.success(),
        "type error must fail check\n{check_out}"
    );
    assert!(
        check_out.contains("\"severity\": \"error\"") || check_out.contains("error"),
        "{check_out}"
    );
}

#[test]
fn policy_amendment_audit_gate_is_kernel_proved() {
    let example = Path::new("examples/policy-amendment-audit");
    let gate = run(&["--json", "gate", example.to_str().unwrap()]);
    let stdout = String::from_utf8(gate.stdout).unwrap();
    assert!(
        gate.status.success(),
        "policy amendment gate failed\n{stdout}\n{}",
        String::from_utf8_lossy(&gate.stderr)
    );
    assert!(stdout.contains("\"status\": \"pass\""), "{stdout}");
    assert!(
        stdout.contains("\"authority\": \"KernelProved\""),
        "{stdout}"
    );
    assert!(stdout.contains("\"failures\": []"), "{stdout}");
    assert!(stdout.contains("danglingRef"), "{stdout}");
    assert!(stdout.contains("definedInCircle"), "{stdout}");
    assert!(stdout.contains("onlyBrokenRefs"), "{stdout}");
    assert!(stdout.contains("regimeTrace"), "{stdout}");
    assert!(stdout.contains("propext"), "{stdout}");
    assert!(stdout.contains("Classical.choice"), "{stdout}");
    assert!(stdout.contains("Quot.sound"), "{stdout}");
}

#[test]
fn dmn_example_gate_passes() {
    let example = Path::new("examples/clinic-routing-sla");
    let gate = run(&["--json", "gate", example.to_str().unwrap()]);
    let stdout = String::from_utf8(gate.stdout).unwrap();
    assert!(
        gate.status.success(),
        "dmn gate failed\n{stdout}\n{}",
        String::from_utf8_lossy(&gate.stderr)
    );
    assert!(stdout.contains("\"status\": \"pass\""), "{stdout}");
    assert!(
        stdout.contains("\"authority\": \"KernelProved\""),
        "{stdout}"
    );
    assert!(stdout.contains("\"failures\": []"), "{stdout}");
    assert!(stdout.contains("r-resus"), "{stdout}");
}

#[test]
#[ignore = "downloads the Mathlib olean cache; CI runs this gate in the mathlib job"]
fn mathlib_profile_example_gate_passes() {
    let example = Path::new("examples/triangular-distribution");
    let gate = run(&["--json", "gate", example.to_str().unwrap()]);
    let stdout = String::from_utf8(gate.stdout).unwrap();
    assert!(
        gate.status.success(),
        "mathlib gate failed\n{stdout}\n{}",
        String::from_utf8_lossy(&gate.stderr)
    );
    assert!(stdout.contains("\"status\": \"pass\""), "{stdout}");
    assert!(
        stdout.contains("\"authority\": \"KernelProved\""),
        "{stdout}"
    );
    assert!(stdout.contains("mean_from_pieces"), "{stdout}");
    assert!(stdout.contains("\"failures\": []"), "{stdout}");
}
