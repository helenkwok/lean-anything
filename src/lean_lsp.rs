use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::lake::{ensure_mathlib_cache, lean_command};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GoalState {
    pub plain_goal: Value,
    pub plain_term_goal: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct HoverState {
    pub hover: Value,
}

struct Shared {
    pending: Mutex<HashMap<i64, mpsc::Sender<Value>>>,
    diagnostics: Mutex<HashMap<String, Vec<Diagnostic>>>,
    stderr_tail: Mutex<String>,
}

pub struct LeanSession {
    project: PathBuf,
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    next_id: i64,
    shared: Arc<Shared>,
    versions: HashMap<String, i64>,
    initialized: bool,
    reader: Option<JoinHandle<()>>,
    stderr_task: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub struct LeanSessions {
    inner: HashMap<PathBuf, LeanSession>,
}

impl LeanSessions {
    pub fn session(&mut self, project: &Path) -> Result<&mut LeanSession> {
        let key = fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
        if !self.inner.contains_key(&key) {
            ensure_mathlib_cache(&key)?;
            self.inner.insert(key.clone(), LeanSession::start(&key)?);
        }
        self.inner
            .get_mut(&key)
            .ok_or_else(|| Error::message("lean session disappeared"))
    }

    pub fn check_file(&mut self, project: &Path, file: &Path) -> Result<Vec<Diagnostic>> {
        self.session(project)?.check_file(file)
    }

    pub fn goals(
        &mut self,
        project: &Path,
        file: &Path,
        line: u32,
        column: u32,
    ) -> Result<GoalState> {
        self.session(project)?.goals(file, line, column)
    }

    pub fn hover(
        &mut self,
        project: &Path,
        file: &Path,
        line: u32,
        column: u32,
    ) -> Result<HoverState> {
        self.session(project)?.hover(file, line, column)
    }
}

impl LeanSession {
    pub fn start(project: &Path) -> Result<Self> {
        let mut command = lean_command("lake");
        command
            .arg("serve")
            // Its own group, so Ctrl-C in the terminal does not reach the server half-way.
            .process_group(0)
            .current_dir(project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            Error::message(format!(
                "failed to start `lake serve` in {}: {err}. Install elan and the pinned Lean toolchain.",
                project.display()
            ))
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::message("lake serve did not provide stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::message("lake serve did not provide stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| Error::message("lake serve did not provide stderr"))?;
        let shared = Arc::new(Shared {
            pending: Mutex::new(HashMap::new()),
            diagnostics: Mutex::new(HashMap::new()),
            stderr_tail: Mutex::new(String::new()),
        });
        let stdin = Arc::new(Mutex::new(stdin));
        let reader_shared = Arc::clone(&shared);
        let reader_stdin = Arc::clone(&stdin);
        let reader = std::thread::spawn(move || reader_loop(stdout, reader_shared, reader_stdin));
        let stderr_shared = Arc::clone(&shared);
        let stderr_task = std::thread::spawn(move || {
            let mut stderr = stderr;
            let mut buf = [0u8; 2048];
            loop {
                match stderr.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        let chunk = String::from_utf8_lossy(&buf[..count]);
                        let mut tail = stderr_shared.stderr_tail.lock().expect("stderr tail");
                        tail.push_str(&chunk);
                        if tail.len() > 8000 {
                            let drain = tail.len() - 8000;
                            tail.drain(..drain);
                        }
                    }
                }
            }
        });
        Ok(Self {
            project: project.to_path_buf(),
            child,
            stdin,
            next_id: 1,
            shared,
            versions: HashMap::new(),
            initialized: false,
            reader: Some(reader),
            stderr_task: Some(stderr_task),
        })
    }

    pub fn check_file(&mut self, file: &Path) -> Result<Vec<Diagnostic>> {
        let uri = self.open_and_wait(file)?;
        let diagnostics = self
            .shared
            .diagnostics
            .lock()
            .expect("diagnostics")
            .get(&uri)
            .cloned()
            .unwrap_or_default();
        Ok(diagnostics)
    }

    pub fn goals(&mut self, file: &Path, line: u32, column: u32) -> Result<GoalState> {
        let uri = self.open_and_wait(file)?;
        let position = position_params(file, &uri, line, column)?;
        let plain_goal = self.request("$/lean/plainGoal", position.clone())?;
        let plain_term_goal = self.request("$/lean/plainTermGoal", position)?;
        Ok(GoalState {
            plain_goal,
            plain_term_goal,
        })
    }

    pub fn hover(&mut self, file: &Path, line: u32, column: u32) -> Result<HoverState> {
        let uri = self.open_and_wait(file)?;
        let position = position_params(file, &uri, line, column)?;
        let hover = self.request("textDocument/hover", position)?;
        Ok(HoverState { hover })
    }

    fn open_and_wait(&mut self, file: &Path) -> Result<String> {
        self.ensure_initialized()?;
        let text = fs::read_to_string(file)
            .map_err(|err| Error::message(format!("cannot read {}: {err}", file.display())))?;
        let uri = file_uri(file);
        let version = self.versions.entry(uri.clone()).or_insert(0);
        *version += 1;
        let current = *version;
        if current == 1 {
            self.notify(
                "textDocument/didOpen",
                json!({
                    "textDocument": {
                        "uri": uri,
                        "languageId": "lean4",
                        "version": current,
                        "text": text,
                    }
                }),
            )?;
        } else {
            self.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": {"uri": uri, "version": current},
                    "contentChanges": [{"text": text}],
                }),
            )?;
        }
        self.request(
            "textDocument/waitForDiagnostics",
            json!({"uri": uri, "version": current}),
        )?;
        Ok(uri)
    }

    fn ensure_initialized(&mut self) -> Result<()> {
        if self.initialized {
            return Ok(());
        }
        let root = file_uri(&self.project);
        self.request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root,
                "capabilities": {
                    "textDocument": {
                        "hover": {"contentFormat": ["plaintext", "markdown"]},
                        "publishDiagnostics": {"relatedInformation": true}
                    }
                },
                "initializationOptions": {"editDelay": 0, "hasWidgets": false}
            }),
        )?;
        self.notify("initialized", json!({}))?;
        self.initialized = true;
        Ok(())
    }

    fn notify(&self, method: &str, params: Value) -> Result<()> {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        let mut stdin = self.stdin.lock().expect("lsp stdin");
        write_lsp(&mut stdin, &message)
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let (tx, rx) = mpsc::channel();
        self.shared.pending.lock().expect("pending").insert(id, tx);
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Err(err) = {
            let mut stdin = self.stdin.lock().expect("lsp stdin");
            write_lsp(&mut stdin, &message)
        } {
            self.shared.pending.lock().expect("pending").remove(&id);
            return Err(err);
        }
        match rx.recv_timeout(lsp_timeout()) {
            Ok(message) => {
                if let Some(error) = message.get("error") {
                    Err(Error::message(format!("Lean LSP {method} failed: {error}")))
                } else {
                    Ok(message.get("result").cloned().unwrap_or(Value::Null))
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let tail = self.shared.stderr_tail.lock().expect("stderr").clone();
                Err(Error::message(format!(
                    "timed out waiting for Lean LSP {method}. Server stderr tail: {tail}"
                )))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(Error::message("Lean language server exited"))
            }
        }
    }
}

impl Drop for LeanSession {
    fn drop(&mut self) {
        let pid = self.child.id();
        kill_tree(pid);
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Detach the reader threads. Joining them deadlocks if the server is
        // still holding the stdio pipes; process exit reaps detached threads,
        // and a killed session closes those pipes so the threads finish.
        drop(self.reader.take());
        drop(self.stderr_task.take());
    }
}

/// Kills `root` and everything it started. `lake serve` starts `lean --server`, which starts one
/// worker per open file; killing only the first leaves the others running.
pub(crate) fn kill_tree(root: u32) {
    // Read the tree first: a child is given a new parent as soon as its own dies.
    let mut pids = descendants(root, &process_parents());
    pids.insert(0, root);
    let _ = Command::new("kill")
        .arg("-KILL")
        .args(pids.iter().map(u32::to_string))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn descendants(root: u32, parents: &[(u32, u32)]) -> Vec<u32> {
    let mut found = Vec::new();
    let mut todo = vec![root];
    while let Some(parent) = todo.pop() {
        for (pid, _) in parents.iter().filter(|(_, ppid)| *ppid == parent) {
            if *pid != root && !found.contains(pid) {
                found.push(*pid);
                todo.push(*pid);
            }
        }
    }
    found
}

/// Every process and its parent, from `/proc` where there is one and `ps` elsewhere (macOS).
fn process_parents() -> Vec<(u32, u32)> {
    if let Ok(entries) = fs::read_dir("/proc") {
        return entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_string_lossy().parse().ok())
            .filter_map(|pid: u32| {
                let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
                let ppid = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?;
                Some((pid, ppid.parse().ok()?))
            })
            .collect();
    }
    let Ok(output) = Command::new("ps").args(["-axo", "pid=,ppid="]).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
        })
        .collect()
}

fn reader_loop(mut stdout: ChildStdout, shared: Arc<Shared>, stdin: Arc<Mutex<ChildStdin>>) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stdout.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                buffer.extend_from_slice(&chunk[..count]);
                while let Some(frame) = pop_frame(&mut buffer) {
                    let Ok(message) = serde_json::from_slice::<Value>(&frame) else {
                        continue;
                    };
                    dispatch(message, &shared, &stdin);
                }
            }
        }
    }
}

fn dispatch(message: Value, shared: &Shared, stdin: &Arc<Mutex<ChildStdin>>) {
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    if method == "textDocument/publishDiagnostics" {
        if let Some(params) = message.get("params") {
            let uri = params
                .get("uri")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let file = uri_to_path(&uri);
            let diags = params
                .get("diagnostics")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|item| parse_diagnostic(&file, item))
                        .collect()
                })
                .unwrap_or_default();
            shared
                .diagnostics
                .lock()
                .expect("diagnostics")
                .insert(uri, diags);
        }
        return;
    }
    let Some(id) = message.get("id").cloned() else {
        return;
    };
    if !method.is_empty() {
        let result = if method == "workspace/configuration" {
            json!([{}])
        } else {
            Value::Null
        };
        let response = json!({"jsonrpc": "2.0", "id": id, "result": result});
        if let Ok(mut stdin) = stdin.lock() {
            let _ = write_lsp(&mut stdin, &response);
        }
        return;
    }
    let Some(id_num) = id.as_i64() else {
        return;
    };
    if let Some(tx) = shared.pending.lock().expect("pending").remove(&id_num) {
        let _ = tx.send(message);
    }
}

fn parse_diagnostic(file: &str, value: &Value) -> Diagnostic {
    let start = &value["range"]["start"];
    let end = &value["range"]["end"];
    let severity_no = value.get("severity").and_then(Value::as_u64).unwrap_or(1);
    let severity = match severity_no {
        1 => "error",
        2 => "warning",
        3 => "info",
        4 => "hint",
        _ => "error",
    };
    Diagnostic {
        file: file.to_string(),
        line: start.get("line").and_then(Value::as_u64).unwrap_or(0) as u32 + 1,
        column: start.get("character").and_then(Value::as_u64).unwrap_or(0) as u32 + 1,
        end_line: end.get("line").and_then(Value::as_u64).unwrap_or(0) as u32 + 1,
        end_column: end.get("character").and_then(Value::as_u64).unwrap_or(0) as u32 + 1,
        severity: severity.to_string(),
        message: value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    }
}

pub fn pop_frame(buffer: &mut Vec<u8>) -> Option<Vec<u8>> {
    let header_end = buffer.windows(4).position(|window| window == b"\r\n\r\n")?;
    let header = std::str::from_utf8(&buffer[..header_end]).ok()?;
    let mut length = None;
    for line in header.split("\r\n") {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<usize>().ok();
            }
        }
    }
    let length = length?;
    let start = header_end + 4;
    if buffer.len() < start + length {
        return None;
    }
    let body = buffer[start..start + length].to_vec();
    buffer.drain(..start + length);
    Some(body)
}

fn write_lsp(stdin: &mut ChildStdin, message: &Value) -> Result<()> {
    let payload = serde_json::to_vec(message)?;
    write!(stdin, "Content-Length: {}\r\n\r\n", payload.len())?;
    stdin.write_all(&payload)?;
    stdin.flush()?;
    Ok(())
}

fn file_uri(path: &Path) -> String {
    let absolute = fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(path)
        }
    });
    let mut encoded = String::from("file://");
    for byte in absolute.to_string_lossy().bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn uri_to_path(uri: &str) -> String {
    let rest = uri.strip_prefix("file://").unwrap_or(uri);
    percent_decode(rest)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""),
                16,
            ) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn position_params(file: &Path, uri: &str, line: u32, column: u32) -> Result<Value> {
    if line == 0 || column == 0 {
        return Err(Error::message("line and column are 1-based"));
    }
    let text = fs::read_to_string(file)?;
    let source_line = text.lines().nth((line - 1) as usize).unwrap_or("");
    let character = utf16_column(source_line, column);
    Ok(json!({
        "textDocument": {"uri": uri},
        "position": {"line": line - 1, "character": character}
    }))
}

fn utf16_column(line: &str, scalar_column: u32) -> u32 {
    let target = scalar_column.saturating_sub(1) as usize;
    let mut units = 0u32;
    for (index, ch) in line.chars().enumerate() {
        if index == target {
            return units;
        }
        units += u32::try_from(ch.len_utf16()).unwrap_or(1);
    }
    units
}

fn lsp_timeout() -> Duration {
    let seconds = std::env::var("LEAN_ANYTHING_LSP_TIMEOUT_SECS")
        .ok()
        .and_then(|text| text.parse::<u64>().ok())
        .unwrap_or(180);
    Duration::from_secs(seconds)
}

#[cfg(test)]
mod tests {
    use super::pop_frame;

    #[test]
    fn content_length_frames_split_a_buffer() {
        let payload = br#"{"jsonrpc":"2.0","id":1,"result":null}"#;
        let mut buffer = format!("Content-Length: {}\r\n\r\n", payload.len()).into_bytes();
        buffer.extend_from_slice(payload);
        buffer.extend_from_slice(b"Content-Length: 1\r\n\r\n");
        let frame = pop_frame(&mut buffer).expect("frame");
        assert_eq!(frame, payload);
        assert!(pop_frame(&mut buffer).is_none());
    }

    #[test]
    fn descendants_are_followed_through_every_level() {
        let parents = [(2, 1), (10, 2), (11, 10), (12, 11), (20, 1), (2, 2)];
        let mut found = super::descendants(2, &parents);
        found.sort_unstable();
        assert_eq!(found, [10, 11, 12]);
    }

    #[test]
    fn the_process_list_includes_this_process() {
        let own = std::process::id();
        assert!(super::process_parents().iter().any(|(pid, _)| *pid == own));
    }
}
