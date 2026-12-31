use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::commands::{self, App};
use crate::docling_bridge::IngestOptions;
use crate::error::{Error, Result};
use crate::verify;
use crate::VERSION;

pub fn serve() -> Result<()> {
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let mut app = App::new();
    let mut framed = false;
    while let Some(message) = read_message(&mut reader, &mut framed)? {
        if let Some(response) = handle(&mut app, &message) {
            write_message(&response, framed)?;
        }
    }
    Ok(())
}

fn handle(app: &mut App, message: &Value) -> Option<Value> {
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    let id = message.get("id").cloned()?;
    let result = match method {
        "initialize" => Ok(initialize_result(message)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_specs()})),
        "tools/call" => call_tool(app, message.get("params").unwrap_or(&Value::Null)),
        _ => Err(Error::message(format!("unknown method {method}"))),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(err) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": if method.is_empty() { -32600 } else { -32601 }, "message": err.to_string()}
        }),
    })
}

fn initialize_result(message: &Value) -> Value {
    let requested = message
        .pointer("/params/protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or("2024-11-05");
    let version = if matches!(requested, "2024-11-05" | "2025-03-26" | "2025-06-18") {
        requested
    } else {
        "2024-11-05"
    };
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "lean-anything", "version": VERSION}
    })
}

fn call_tool(app: &mut App, params: &Value) -> Result<Value> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let output = match name {
        "init" => {
            let path = required_path(&args, "path")?;
            let package = required_str(&args, "name")?;
            let lean_lib = optional_path(&args, "lean_lib")?;
            let profile = args
                .get("profile")
                .and_then(Value::as_str)
                .unwrap_or("core");
            commands::init_project(
                &path,
                &package,
                lean_lib.as_deref(),
                args_bool(&args, "force"),
                profile,
            )?
        }
        "ingest" => {
            let source = required_path(&args, "source")?;
            let out = optional_path(&args, "out")?;
            commands::ingest(
                &source,
                out.as_deref(),
                &IngestOptions {
                    converter: optional_string(&args, "converter"),
                    docling_url: optional_string(&args, "docling_url"),
                    docling_bin: optional_string(&args, "docling_bin"),
                    docling_to: optional_string(&args, "docling_to"),
                    cache_dir: optional_path(&args, "cache_dir")?,
                    refresh: args.get("refresh").and_then(Value::as_bool) == Some(true),
                    timeout: args.get("convert_timeout").and_then(Value::as_u64),
                },
            )?
        }
        "check" => {
            let path = required_path(&args, "path")?;
            let project = optional_path(&args, "project")?;
            commands::check(app, &path, project.as_deref())?
        }
        "goals" => position_tool(app, &args, true)?,
        "hover" => position_tool(app, &args, false)?,
        "audit" => {
            let project = required_path(&args, "project")?;
            commands::audit(&project)?
        }
        "gate" => {
            let project = required_path(&args, "project")?;
            commands::gate(&project)?
        }
        "verify" => {
            let project = required_path(&args, "project")?;
            verify::verify(
                &project,
                &verify::Options {
                    clean: args_bool(&args, "clean"),
                    strict: args_bool(&args, "strict"),
                    kernels: args_bool(&args, "kernels"),
                    sources: optional_path(&args, "sources")?,
                    scripts: Vec::new(),
                },
            )?
        }
        "projects" => verify::projects(&[required_path(&args, "root")?], 3)?,
        _ => return Err(Error::message(format!("unknown tool {name}"))),
    };
    let text = serde_json::to_string_pretty(&output.evidence)?;
    Ok(json!({
        "content": [{"type": "text", "text": text}],
        "isError": output.evidence.status != crate::evidence::Status::Pass
    }))
}

fn position_tool(app: &mut App, args: &Value, goals: bool) -> Result<commands::ToolOutput> {
    let path = required_path(args, "path")?;
    let line = required_u32(args, "line")?;
    let column = required_u32(args, "column")?;
    let project = optional_path(args, "project")?;
    if goals {
        commands::goals(app, &path, line, column, project.as_deref())
    } else {
        commands::hover(app, &path, line, column, project.as_deref())
    }
}

fn tool_specs() -> Vec<Value> {
    vec![
        tool("init", "Scaffold a Lean 4 formalization workspace that depends on LeanAnything. profile is core or mathlib.", json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "name": {"type": "string"},
                "lean_lib": {"type": "string"},
                "force": {"type": "boolean"},
                "profile": {"type": "string", "enum": ["core", "mathlib"]}
            },
            "required": ["path", "name"]
        })),
        tool("ingest", "Parse Markdown, OMG DMN 1.6 .dmn, DocLang (.dclg), DoclingDocument JSON, or a raw file via the optional Docling bridge, into a content-addressed manifest.", json!({
            "type": "object",
            "properties": {
                "source": {"type": "string"},
                "out": {"type": "string"},
                "converter": {"type": "string", "description": "docling to force conversion, or auto"},
                "docling_url": {"type": "string", "description": "docling-serve base URL"},
                "docling_bin": {"type": "string", "description": "path to the docling executable"},
                "docling_to": {"type": "string", "description": "doclang or json"},
                "cache_dir": {"type": "string", "description": "SHA-256 Docling cache directory"},
                "refresh": {"type": "boolean", "description": "convert again even when the file is cached"},
                "convert_timeout": {"type": "integer", "description": "seconds before a conversion is stopped"}
            },
            "required": ["source"]
        })),
        tool("check", "Elaborate a Lean file through the persistent language server, or a project through lake build.", json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "project": {"type": "string"}
            },
            "required": ["path"]
        })),
        tool("goals", "Return plainGoal and plainTermGoal at a 1-based line and column.", json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "line": {"type": "integer"},
                "column": {"type": "integer"},
                "project": {"type": "string"}
            },
            "required": ["path", "line", "column"]
        })),
        tool("hover", "Return the elaborator hover type at a 1-based line and column.", json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "line": {"type": "integer"},
                "column": {"type": "integer"},
                "project": {"type": "string"}
            },
            "required": ["path", "line", "column"]
        })),
        tool("audit", "Run sorry, axiom, traceability, faithfulness, witness, and coverage checks.", json!({
            "type": "object",
            "properties": {"project": {"type": "string"}},
            "required": ["project"]
        })),
        tool("gate", "Strict lake build, audit, and formalization.yaml validation. Nonzero when the contract fails.", json!({
            "type": "object",
            "properties": {"project": {"type": "string"}},
            "required": ["project"]
        })),
        tool("verify", "Check any Lake project, whatever library it uses: toolchain drift, forbidden shortcuts, build, axioms of every theorem, tests, seeded mistakes, and quotes when sources are given. clean checks a throwaway copy of HEAD.", json!({
            "type": "object",
            "properties": {
                "project": {"type": "string"},
                "clean": {"type": "boolean"},
                "strict": {"type": "boolean", "description": "fail on build warnings"},
                "kernels": {"type": "boolean", "description": "also run every kernel bundled with Lean 4.35+, and comparator.json"},
                "sources": {"type": "string", "description": "YAML list of quoted documents"}
            },
            "required": ["project"]
        })),
        tool("projects", "List the Lake projects under a folder and where their Lean versions disagree.", json!({
            "type": "object",
            "properties": {"root": {"type": "string"}},
            "required": ["root"]
        })),
    ]
}

fn tool(name: &str, description: &str, schema: Value) -> Value {
    json!({"name": name, "description": description, "inputSchema": schema})
}

fn required_str(args: &Value, key: &str) -> Result<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| Error::message(format!("missing string argument `{key}`")))
}

fn required_path(args: &Value, key: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(required_str(args, key)?))
}

fn optional_string(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn optional_path(args: &Value, key: &str) -> Result<Option<PathBuf>> {
    match args.get(key).and_then(Value::as_str) {
        Some(text) if !text.is_empty() => Ok(Some(PathBuf::from(text))),
        _ => Ok(None),
    }
}

fn required_u32(args: &Value, key: &str) -> Result<u32> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| Error::message(format!("missing integer argument `{key}`")))
}

fn args_bool(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn read_message(reader: &mut impl BufRead, framed: &mut bool) -> Result<Option<Value>> {
    loop {
        let mut line = String::new();
        let count = reader.read_line(&mut line)?;
        if count == 0 {
            return Ok(None);
        }
        if line.trim().is_empty() {
            continue;
        }
        if line.to_ascii_lowercase().starts_with("content-length:") {
            *framed = true;
            let length: usize = line
                .split_once(':')
                .and_then(|(_, value)| value.trim().parse().ok())
                .ok_or_else(|| Error::message("invalid Content-Length header"))?;
            loop {
                line.clear();
                reader.read_line(&mut line)?;
                if line == "\r\n" || line == "\n" || line.is_empty() {
                    break;
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body)?;
            return Ok(Some(serde_json::from_slice(&body)?));
        }
        return Ok(Some(serde_json::from_str(line.trim())?));
    }
}

fn write_message(message: &Value, framed: bool) -> Result<()> {
    let payload = serde_json::to_vec(message)?;
    let mut stdout = std::io::stdout().lock();
    if framed {
        write!(stdout, "Content-Length: {}\r\n\r\n", payload.len())?;
        stdout.write_all(&payload)?;
    } else {
        stdout.write_all(&payload)?;
        stdout.write_all(b"\n")?;
    }
    stdout.flush()?;
    Ok(())
}
