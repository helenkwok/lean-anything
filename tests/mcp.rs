use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

use assert_cmd::cargo::CommandCargoExt;

#[test]
fn mcp_lists_tools_and_ingests() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("note.md");
    std::fs::write(
        &source,
        "1.1 Expenses exceeding 25 dollars require approval.\n",
    )
    .unwrap();
    let mut child = Command::cargo_bin("lean-anything")
        .unwrap()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        BufReader::new(stdout)
            .lines()
            .map(|line| line.expect("stdout line"))
            .take(3)
            .collect::<Vec<_>>()
    });
    let errors = std::thread::spawn(move || {
        let mut stderr = stderr;
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let source_json = json_string(&source.display().to_string());
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2024-11-05","capabilities":{{}},"clientInfo":{{"name":"test","version":"0"}}}}}}"#
    )
    .unwrap();
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
    )
    .unwrap();
    writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#).unwrap();
    let call = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"ingest","arguments":{{"source":{source_json}}}}}}}"#
    );
    writeln!(stdin, "{call}").unwrap();
    stdin.flush().unwrap();
    drop(stdin);
    let lines = reader.join().unwrap();
    let status = child.wait().unwrap();
    let stderr = errors.join().unwrap();
    assert!(
        status.success(),
        "mcp exited {status:?}\n{stderr}\n{lines:?}"
    );
    assert_eq!(lines.len(), 3, "{lines:?}\n{stderr}");
    assert!(lines[0].contains("lean-anything"), "{}", lines[0]);
    assert!(lines[1].contains("gate"), "{}", lines[1]);
    assert!(lines[1].contains("goals"));
    assert!(
        lines[2].contains("isError\":false") || lines[2].contains("isError\": false"),
        "{}",
        lines[2]
    );
    assert!(lines[2].contains("ingest"), "{}", lines[2]);
    assert!(lines[2].contains("exceeding"), "{}", lines[2]);
}

fn json_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}
