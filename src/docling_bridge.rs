//! Optional Docling conversion.
//!
//! The binary does not link Python. When a source is a raw office, PDF, HTML,
//! LaTeX, XBRL, or image file, ingest looks in a SHA-256 cache and otherwise
//! calls `docling-serve` or the `docling` CLI. Native Markdown, `.dclg`, and
//! DoclingDocument JSON never need that step.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::conversion_check;
use crate::doclang;
use crate::docling_document;
use crate::evidence::sha256_hex;
use crate::formats::{self, SourceClass};
use crate::ingest::{ConversionRecord, Manifest};
use crate::lean_lsp::kill_tree;
use crate::second_reading::{self, Missing};

const BASE_LIMITATION: &str = "Ingest is deterministic and does not interpret normative force beyond keyword, quantity, comparator, and override scans.";
const DOCLANG_LIMITATION: &str = "DocLang page numbers start at 1 and advance at each page_break. Bounding boxes are location values (x0, y0, x1, y1) from the top-left of the page; eight values are a clockwise quadrilateral.";
const DOCLING_LIMITATION: &str = "DoclingDocument provenance supplies page_no and bbox (l, t, r, b) with coord_origin. Table cells use 0-based start_row_offset_idx and start_col_offset_idx.";

#[derive(Debug, Clone, Default)]
pub struct IngestOptions {
    pub converter: Option<String>,
    pub docling_url: Option<String>,
    pub docling_bin: Option<String>,
    pub docling_to: Option<String>,
    pub cache_dir: Option<PathBuf>,
    /// Convert again even when the cache has this file.
    pub refresh: bool,
    /// Seconds before a conversion is stopped.
    pub timeout: Option<u64>,
}

pub struct PreparedIngest {
    pub manifest: Manifest,
    pub limitations: Vec<String>,
    /// What this ingest did not read or could not compare.
    pub unknowns: Vec<String>,
    /// The converter's output, when there was a conversion.
    pub artifact: Option<Artifact>,
}

pub struct Artifact {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
}

/// Long enough for a book on a machine without a GPU.
const CLI_TIMEOUT: u64 = 1800;
const HTTP_TIMEOUT: u64 = 180;

/// Where a conversion comes from. The full path or URL stays in the local cache; the manifest,
/// which people commit, gets only the version.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Converter {
    Serve(String),
    Cli(PathBuf),
}

impl Converter {
    fn id(&self) -> String {
        match self {
            Self::Serve(url) => format!("serve {}", convert_endpoint(url)),
            Self::Cli(bin) => format!("cli {}", bin.display()),
        }
    }

    fn backend(&self) -> &'static str {
        match self {
            Self::Serve(_) => "serve",
            Self::Cli(_) => "cli",
        }
    }
}

/// Kept beside a cached conversion, to say what made it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CacheNote {
    converter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    artifact_hash: String,
}

#[derive(Debug)]
pub enum BridgeError {
    Message(String),
    Unavailable(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportKind {
    Doclang,
    Json,
}

impl ExportKind {
    fn as_format(self) -> &'static str {
        match self {
            Self::Doclang => "doclang",
            Self::Json => "json",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Doclang => "dclg",
            Self::Json => "json",
        }
    }
}

pub fn prepare(source: &Path, options: &IngestOptions) -> Result<PreparedIngest, BridgeError> {
    let bytes = fs::read(source)
        .map_err(|err| BridgeError::Message(format!("cannot read {}: {err}", source.display())))?;
    let force = match options.converter.as_deref() {
        None | Some("auto") => false,
        Some("docling") => true,
        Some(other) => {
            return Err(BridgeError::Message(format!(
                "unknown converter `{other}`; expected `docling` or `auto`"
            )));
        }
    };
    let class = formats::classify(source, &bytes);
    if !force && !matches!(class, SourceClass::NeedsDocling) {
        let manifest = parse_native(&source.display().to_string(), &bytes, class)?;
        return Ok(finish(manifest));
    }
    let export = export_kind(options.docling_to.as_deref())?;
    let cache_dir = options
        .cache_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(".lean-anything/cache/docling"));
    let digest = sha256_hex(&bytes);
    let cached = cache_dir.join(format!("{digest}.{}", export.extension()));
    let note_path = cache_dir.join(format!("{digest}.{}.note", export.extension()));
    let converter = choose_converter(options);
    let hit = if options.refresh {
        None
    } else {
        read_cache(&cached, &note_path, converter.as_ref())?
    };
    let (artifact, note, backend, cache) = if let Some((artifact, note)) = hit {
        (artifact, note, "cache", "hit")
    } else {
        let converter =
            converter.ok_or_else(|| BridgeError::Unavailable(unavailable_message(source)))?;
        let (artifact, version) = convert(source, &converter, export, options.timeout)?;
        let note = CacheNote {
            converter: converter.id(),
            version,
            artifact_hash: formats::raw_hash(&artifact),
        };
        (artifact, Some(note), converter.backend(), "miss")
    };
    let mut manifest = parse_artifact(source, &bytes, class, &artifact, export)?;
    if cache == "miss" {
        fs::create_dir_all(&cache_dir)
            .map_err(|err| BridgeError::Message(format!("cannot create cache directory: {err}")))?;
        let text = serde_json::to_vec_pretty(&note)
            .map_err(|err| BridgeError::Message(err.to_string()))?;
        write_atomic(&cached, &artifact)?;
        write_atomic(&note_path, &text)?;
    }
    let mut unknowns = Vec::new();
    let second_reading = match second_reading::read(source, &bytes) {
        Ok(reading) => Some(second_reading::compare(&manifest, &reading)),
        Err(reason) => {
            unknowns.push(conversion_check::not_compared(
                &source.display().to_string(),
                &reason,
            ));
            None
        }
    };
    if let Some(comparison) = &second_reading {
        unknowns.extend(comparison.missing.iter().map(Missing::describe));
        unknowns.extend(conversion_check::no_text(comparison));
    }
    manifest.conversion = Some(ConversionRecord {
        tool: "docling".to_string(),
        backend: backend.to_string(),
        cache: cache.to_string(),
        artifact: Some(cached.display().to_string()),
        artifact_hash: Some(formats::raw_hash(&artifact)),
        saved: None,
        version: note.and_then(|note| note.version),
        second_reading,
    });
    let mut prepared = finish(manifest);
    prepared.unknowns.extend(unknowns);
    prepared.artifact = Some(Artifact {
        bytes: artifact,
        extension: export.extension(),
    });
    Ok(prepared)
}

/// The converter's output, with a note unless an older version cached it.
type Cached = (Vec<u8>, Option<CacheNote>);

/// A cached conversion made by another converter is not a hit: it would be reported as the work
/// of the one that was asked for. With no converter to ask, whatever is cached is used.
fn read_cache(
    cached: &Path,
    note_path: &Path,
    converter: Option<&Converter>,
) -> Result<Option<Cached>, BridgeError> {
    if !cached.is_file() {
        return Ok(None);
    }
    let artifact = fs::read(cached).map_err(|err| {
        BridgeError::Message(format!("cannot read cache {}: {err}", cached.display()))
    })?;
    let note: Option<CacheNote> = fs::read(note_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let intact = note
        .as_ref()
        .is_some_and(|note| note.artifact_hash == formats::raw_hash(&artifact));
    let wanted = match (converter, &note) {
        (Some(converter), Some(note)) => intact && note.converter == converter.id(),
        (Some(_), None) => false,
        (None, Some(_)) => intact,
        (None, None) => true,
    };
    Ok(wanted.then_some((artifact, note)))
}

pub fn unavailable_message(source: &Path) -> String {
    format!(
        "cannot convert {} without Docling. Install the docling CLI (`pip install docling` or `uv tool install docling`) and ensure `docling` is on PATH, or pass --docling-bin / set LEAN_ANYTHING_DOCLING_BIN. Alternatively run docling-serve and pass --docling-url or set LEAN_ANYTHING_DOCLING_URL (for example http://127.0.0.1:5001). Or convert ahead of time and pass a .dclg DocLang file or a DoclingDocument JSON file; lean-anything parses both natively and does not embed Python.",
        source.display()
    )
}

fn finish(manifest: Manifest) -> PreparedIngest {
    let mut limitations = vec![BASE_LIMITATION.to_string()];
    match manifest.format.as_deref() {
        Some("doclang") => limitations.push(DOCLANG_LIMITATION.to_string()),
        Some("docling_document") => limitations.push(DOCLING_LIMITATION.to_string()),
        _ => {}
    }
    if let Some(conversion) = &manifest.conversion {
        limitations.push(format!(
            "Docling ({}, cache {}) produced the parsed artifact at {}. lean-anything did not interpret the original bytes itself.",
            conversion.backend,
            conversion.cache,
            conversion.artifact.as_deref().unwrap_or("(uncached)")
        ));
    }
    if manifest.conversion.is_none() && manifest.format.is_some() {
        limitations.push("This file is the output of a converter that lean-anything did not run. Nothing here compares it with the document it was made from; ingest that document to do so.".to_string());
    }
    let unknowns = conversion_check::silent_pictures(&manifest)
        .into_iter()
        .collect();
    PreparedIngest {
        manifest,
        limitations,
        unknowns,
        artifact: None,
    }
}

fn parse_native(name: &str, bytes: &[u8], class: SourceClass) -> Result<Manifest, BridgeError> {
    match formats::fresh_manifest(name, bytes) {
        formats::Freshness::Parsed(manifest) => Ok(*manifest),
        formats::Freshness::Invalid(err) => Err(BridgeError::Message(err)),
        formats::Freshness::Binary { .. } => Err(BridgeError::Message(format!(
            "internal error: {name} was classified as {class:?} but still needs Docling"
        ))),
    }
}

fn parse_artifact(
    source: &Path,
    original: &[u8],
    class: SourceClass,
    artifact: &[u8],
    export: ExportKind,
) -> Result<Manifest, BridgeError> {
    let name = source.display().to_string();
    let mut manifest = parse_export(&name, artifact, export)?;
    if matches!(class, SourceClass::NeedsDocling) {
        manifest.source = name;
        manifest.source_hash = formats::raw_hash(original);
    }
    Ok(manifest)
}

/// Parses a kept conversion again, for `gate`.
pub(crate) fn parse_converted(name: &str, artifact: &[u8]) -> Result<Manifest, String> {
    parse_export(name, artifact, ExportKind::Doclang).map_err(|err| match err {
        BridgeError::Message(text) | BridgeError::Unavailable(text) => text,
    })
}

fn parse_export(name: &str, artifact: &[u8], export: ExportKind) -> Result<Manifest, BridgeError> {
    let text = String::from_utf8_lossy(artifact);
    match export {
        ExportKind::Json => docling_document::parse(name, &text).or_else(|json_err| {
            doclang::parse(name, &text).map_err(|xml_err| {
                BridgeError::Message(format!(
                    "Docling output was neither DoclingDocument JSON ({json_err}) nor DocLang ({xml_err})"
                ))
            })
        }),
        ExportKind::Doclang => doclang::parse(name, &text).or_else(|xml_err| {
            docling_document::parse(name, &text).map_err(|json_err| {
                BridgeError::Message(format!(
                    "Docling output was neither DocLang ({xml_err}) nor DoclingDocument JSON ({json_err})"
                ))
            })
        }),
    }
}

fn export_kind(value: Option<&str>) -> Result<ExportKind, BridgeError> {
    match value.map(str::trim).filter(|text| !text.is_empty()) {
        None | Some("doclang") | Some("dclg") => Ok(ExportKind::Doclang),
        Some("json") | Some("docling") => Ok(ExportKind::Json),
        Some(other) => Err(BridgeError::Message(format!(
            "unknown --docling-to `{other}`; expected `doclang` or `json`"
        ))),
    }
}

fn choose_converter(options: &IngestOptions) -> Option<Converter> {
    if let Some(url) = configured_url(options) {
        return Some(Converter::Serve(url));
    }
    configured_bin(options)
        .map(PathBuf::from)
        .or_else(|| find_on_path("docling"))
        .map(Converter::Cli)
}

/// The output, and the converter's version when it can say.
fn convert(
    source: &Path,
    converter: &Converter,
    export: ExportKind,
    timeout: Option<u64>,
) -> Result<(Vec<u8>, Option<String>), BridgeError> {
    match converter {
        Converter::Serve(url) => {
            let limit = Duration::from_secs(timeout.unwrap_or(HTTP_TIMEOUT));
            Ok((convert_http(source, url, export, limit)?, None))
        }
        Converter::Cli(bin) => {
            let limit = Duration::from_secs(timeout.unwrap_or(CLI_TIMEOUT));
            // Starting Python takes seconds, so ask for the version while it converts.
            std::thread::scope(|scope| {
                let version = scope.spawn(|| cli_version(bin, limit));
                let bytes = convert_cli(bin, source, export, limit)?;
                Ok((bytes, version.join().ok().flatten()))
            })
        }
    }
}

fn cli_version(bin: &Path, limit: Duration) -> Option<String> {
    let scratch = scratch_dir().ok()?;
    let run = run_limited(Command::new(bin).arg("--version"), limit, &scratch);
    let _ = fs::remove_dir_all(&scratch);
    let run = run.ok().filter(|run| run.status.success())?;
    // `Docling version: 2.159.2`, followed by the versions of its parts.
    let line = run.stdout.lines().find(|line| !line.trim().is_empty())?;
    line.split_whitespace()
        .last()
        .filter(|word| word.starts_with(|ch: char| ch.is_ascii_digit()))
        .map(str::to_string)
}

struct Finished {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

enum RunError {
    Start(std::io::Error),
    TimedOut,
}

/// Runs a command and stops it, and everything it started, when `limit` passes. The output goes
/// to files, because a full pipe would block the command and look like a hang.
fn run_limited(
    command: &mut Command,
    limit: Duration,
    scratch: &Path,
) -> Result<Finished, RunError> {
    let (out, err) = (scratch.join("stdout.txt"), scratch.join("stderr.txt"));
    let mut child = command
        .stdin(Stdio::null())
        .stdout(fs::File::create(&out).map_err(RunError::Start)?)
        .stderr(fs::File::create(&err).map_err(RunError::Start)?)
        .spawn()
        .map_err(RunError::Start)?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(RunError::Start)? {
            break status;
        }
        if started.elapsed() >= limit {
            kill_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunError::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let read = |path: &Path| {
        fs::read(path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
    };
    Ok(Finished {
        status,
        stdout: read(&out),
        stderr: read(&err),
    })
}

fn configured_url(options: &IngestOptions) -> Option<String> {
    nonempty(options.docling_url.clone())
        .or_else(|| nonempty(std::env::var("LEAN_ANYTHING_DOCLING_URL").ok()))
}

fn configured_bin(options: &IngestOptions) -> Option<String> {
    nonempty(options.docling_bin.clone())
        .or_else(|| nonempty(std::env::var("LEAN_ANYTHING_DOCLING_BIN").ok()))
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

fn find_on_path(bin: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(bin))
        .find(|file| file.is_file())
}

fn convert_cli(
    bin: &Path,
    source: &Path,
    export: ExportKind,
    limit: Duration,
) -> Result<Vec<u8>, BridgeError> {
    let scratch = scratch_dir()?;
    let output = scratch.join(format!("converted.{}", export.extension()));
    let mut command = Command::new(bin);
    command
        .arg("--quiet")
        .arg("--to")
        .arg(export.as_format())
        .arg("--output-file")
        .arg(&output)
        .arg(source);
    let result = match run_limited(&mut command, limit, &scratch) {
        Ok(finished) => finished,
        Err(RunError::TimedOut) => {
            let _ = fs::remove_dir_all(&scratch);
            return Err(BridgeError::Message(format!(
                "`{}` did not finish {} within {} seconds and was stopped; --convert-timeout allows more",
                bin.display(),
                source.display(),
                limit.as_secs()
            )));
        }
        Err(RunError::Start(err)) => {
            let _ = fs::remove_dir_all(&scratch);
            return Err(BridgeError::Message(format!(
                "failed to run `{}`: {err}. {}",
                bin.display(),
                unavailable_message(source)
            )));
        }
    };
    if !result.status.success() {
        let (stderr, stdout) = (&result.stderr, &result.stdout);
        let _ = fs::remove_dir_all(&scratch);
        return Err(BridgeError::Message(format!(
            "`{} --to {}` exited {}\n{stderr}{stdout}",
            bin.display(),
            export.as_format(),
            result.status
        )));
    }
    let produced = if output.is_file() {
        fs::read(&output).map_err(|err| BridgeError::Message(err.to_string()))
    } else if let Some(found) = find_export(&scratch, export) {
        fs::read(&found).map_err(|err| BridgeError::Message(err.to_string()))
    } else {
        Err(BridgeError::Message(format!(
            "`{}` exited 0 but did not write {}",
            bin.display(),
            output.display()
        )))
    };
    let _ = fs::remove_dir_all(&scratch);
    produced
}

fn find_export(dir: &Path, export: ExportKind) -> Option<PathBuf> {
    let mut found = Vec::new();
    let _ = walk_files(dir, &mut found);
    found.into_iter().find(|path| {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        match export {
            ExportKind::Doclang => {
                name.ends_with(".dclg") || name.ends_with(".dclg.xml") || name.ends_with(".xml")
            }
            ExportKind::Json => name.ends_with(".json"),
        }
    })
}

fn walk_files(dir: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, found)?;
        } else if path.is_file() {
            found.push(path);
        }
    }
    Ok(())
}

fn convert_http(
    source: &Path,
    base: &str,
    export: ExportKind,
    limit: Duration,
) -> Result<Vec<u8>, BridgeError> {
    let bytes = fs::read(source).map_err(|err| BridgeError::Message(err.to_string()))?;
    let filename = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("document")
        .replace(['"', '\r', '\n'], "");
    let (content_type, body) = multipart(&filename, &bytes, export.as_format());
    let url = convert_endpoint(base);
    let agent = ureq::AgentBuilder::new().timeout(limit).build();
    let response = agent
        .post(&url)
        .set("Content-Type", &content_type)
        .send_bytes(&body);
    let response = match response {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            let mut text = String::new();
            let _ = response.into_reader().take(4_000).read_to_string(&mut text);
            return Err(BridgeError::Message(format!(
                "docling-serve returned HTTP {code}: {text}"
            )));
        }
        Err(err) => {
            return Err(BridgeError::Message(format!(
                "docling-serve request to {url} failed: {err}"
            )));
        }
    };
    let mut payload = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut payload)
        .map_err(|err| {
            BridgeError::Message(format!("reading docling-serve response failed: {err}"))
        })?;
    payload_from_response(&payload, export)
}

fn convert_endpoint(base: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1/convert/file") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1/convert/file")
    }
}

fn multipart(filename: &str, bytes: &[u8], format: &str) -> (String, Vec<u8>) {
    let boundary = "----lean-anything-docling";
    let mut body = Vec::new();
    let header = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    );
    body.extend_from_slice(header.as_bytes());
    body.extend_from_slice(bytes);
    let tail = format!(
        "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"to_formats\"\r\n\r\n{format}\r\n--{boundary}--\r\n"
    );
    body.extend_from_slice(tail.as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn payload_from_response(bytes: &[u8], export: ExportKind) -> Result<Vec<u8>, BridgeError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|err| BridgeError::Message(format!("docling-serve returned non-JSON: {err}")))?;
    if value.get("status").and_then(Value::as_str) == Some("failure") {
        return Err(BridgeError::Message(format!(
            "docling-serve conversion failed: {}",
            value
                .get("errors")
                .map(|errors| errors.to_string())
                .unwrap_or_else(|| "no error detail".to_string())
        )));
    }
    let document = value.get("document").unwrap_or(&value);
    match export {
        ExportKind::Doclang => {
            if let Some(text) = document.get("doclang_content").and_then(Value::as_str) {
                if !text.trim().is_empty() {
                    return Ok(text.as_bytes().to_vec());
                }
            }
        }
        ExportKind::Json => {
            if let Some(content) = document.get("json_content") {
                if let Some(text) = content.as_str() {
                    if !text.trim().is_empty() {
                        return Ok(text.as_bytes().to_vec());
                    }
                }
                if content.is_object() {
                    return serde_json::to_vec(content)
                        .map_err(|err| BridgeError::Message(err.to_string()));
                }
            }
        }
    }
    Err(BridgeError::Message(
        "docling-serve response had no doclang_content or json_content for the requested format"
            .to_string(),
    ))
}

fn scratch_dir() -> Result<PathBuf, BridgeError> {
    // Two scratch folders can be asked for in the same nanosecond.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "lean-anything-docling-{}-{nanos}-{next}",
        std::process::id()
    ));
    fs::create_dir_all(&dir)
        .map_err(|err| BridgeError::Message(format!("cannot create a temp directory: {err}")))?;
    Ok(dir)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), BridgeError> {
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create(&tmp)
        .map_err(|err| BridgeError::Message(format!("cannot write cache: {err}")))?;
    file.write_all(bytes)
        .map_err(|err| BridgeError::Message(format!("cannot write cache: {err}")))?;
    file.sync_all().ok();
    fs::rename(&tmp, path)
        .map_err(|err| BridgeError::Message(format!("cannot commit cache file: {err}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{prepare, IngestOptions};
    use crate::ingest::PassageKind;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use std::thread;
    use std::time::Duration;

    #[test]
    fn http_conversion_is_cached_by_sha256() {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/doclang/travel-policy.dclg");
        let dclg = fs::read_to_string(&fixture).expect("fixture");
        let body = serde_json::json!({
            "document": {"filename": "policy.pdf", "doclang_content": dclg},
            "status": "success",
            "errors": []
        })
        .to_string();
        let hits = Arc::new(AtomicUsize::new(0));
        let url = spawn_server(body, Arc::clone(&hits));
        let dir = tempfile::tempdir().expect("temp");
        let source = dir.path().join("policy.pdf");
        fs::write(&source, b"%PDF-1.4\ntravel").unwrap();
        let cache = dir.path().join("cache");
        let options = IngestOptions {
            docling_url: Some(url),
            cache_dir: Some(cache.clone()),
            ..IngestOptions::default()
        };
        let first = prepare(&source, &options).expect("convert");
        assert_eq!(
            first
                .manifest
                .conversion
                .as_ref()
                .map(|item| item.cache.as_str()),
            Some("miss")
        );
        assert_eq!(
            first
                .manifest
                .conversion
                .as_ref()
                .map(|item| item.backend.as_str()),
            Some("serve")
        );
        assert!(first
            .manifest
            .passages
            .iter()
            .any(|passage| passage.kind == PassageKind::Formula));
        assert!(first
            .limitations
            .iter()
            .any(|item| item.contains("cache miss")));
        let second = prepare(&source, &options).expect("cache hit");
        assert_eq!(
            second
                .manifest
                .conversion
                .as_ref()
                .map(|item| item.cache.as_str()),
            Some("hit")
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(first.manifest.passages, second.manifest.passages);
        assert!(cache.read_dir().unwrap().any(|entry| entry
            .unwrap()
            .path()
            .extension()
            .and_then(|ext| ext.to_str())
            == Some("dclg")));
    }

    fn spawn_server(body: String, hits: Arc<AtomicUsize>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        thread::spawn(move || {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    match stream.read(&mut tmp) {
                        Ok(0) => break,
                        Ok(count) => {
                            buf.extend_from_slice(&tmp[..count]);
                            if request_complete(&buf) {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                hits.fetch_add(1, Ordering::SeqCst);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body.as_bytes());
            }
        });
        format!("http://{addr}")
    }

    fn request_complete(buf: &[u8]) -> bool {
        let Some(split) = buf.windows(4).position(|window| window == b"\r\n\r\n") else {
            return false;
        };
        let head = String::from_utf8_lossy(&buf[..split]);
        let length = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        });
        match length {
            Some(length) => buf.len() >= split + 4 + length,
            None => true,
        }
    }
}
