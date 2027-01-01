use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::dmn::{self, Decision};
use crate::error::Result;
use crate::evidence::sha256_hex;
use crate::kinds::{canonical_number, ComparatorKind, OverrideKind};
use crate::location::BBox;
use crate::second_reading::Comparison;
use crate::MANIFEST_SCHEMA;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassageKind {
    Section,
    Clause,
    Paragraph,
    Heading,
    ListItem,
    Table,
    TableCell,
    Formula,
    Code,
    Caption,
    Picture,
    Footnote,
    PageHeader,
    PageFooter,
    Key,
    Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberRole {
    Quantity,
    Structural,
    CrossRef,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedNumber {
    pub raw: String,
    pub canonical: String,
    pub role: NumberRole,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedComparator {
    pub kind: ComparatorKind,
    pub raw: String,
    pub value: Option<String>,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedOverride {
    pub kind: OverrideKind,
    pub raw: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossRef {
    pub raw: String,
    pub target: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    pub id: String,
    pub parent: Option<String>,
    pub heading: Option<String>,
    pub kind: PassageKind,
    pub level: u32,
    pub text: String,
    pub content_hash: String,
    pub start_line: u32,
    pub end_line: u32,
    pub numbers: Vec<ExtractedNumber>,
    pub comparators: Vec<ExtractedComparator>,
    pub overrides: Vec<ExtractedOverride>,
    pub cross_refs: Vec<CrossRef>,
    pub normative: bool,
    /// Heading titles from the document root down to this passage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub section_path: Vec<String>,
    /// 1-based pages. Empty for Markdown, which has no page model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<BBox>,
    /// 0-based table row for `table_cell` passages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
    /// 0-based table column for `table_cell` passages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_span: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_span: Option<u32>,
    /// Raw formula text (DocLang body or Docling `orig`) when `kind` is `formula`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: String,
    pub source: String,
    pub source_hash: String,
    pub title: Option<String>,
    pub passages: Vec<Passage>,
    /// `doclang` or `docling_document`. Absent for Markdown, plain text, and DMN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Set when a Docling CLI or docling-serve conversion produced this manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversion: Option<ConversionRecord>,
    /// Pages of pictures that carry no text, one entry per picture. What they show was not read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub silent_pictures: Vec<u32>,
    /// OMG DMN 1.6 decisions. Empty unless the source is a `.dmn` file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<Decision>,
}

/// How an external Docling conversion was obtained. Absent on native ingests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversionRecord {
    pub tool: String,
    pub backend: String,
    /// `hit` when the SHA-256 cache supplied the artifact, otherwise `miss`.
    pub cache: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    /// SHA-256 of the converter's output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_hash: Option<String>,
    /// Copy of that output beside the manifest, so `gate` can parse it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<String>,
    /// Docling version, when the CLI made the conversion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The original read again without the converter, and what the manifest lacks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_reading: Option<Comparison>,
}

struct Frame {
    level: u32,
    id: String,
    next_child: u32,
    next_para: u32,
}

struct Phrase {
    text: &'static str,
    kind: ComparatorKind,
}

const PHRASES: &[Phrase] = &[
    Phrase {
        text: "does not exceed",
        kind: ComparatorKind::Le,
    },
    Phrase {
        text: "do not exceed",
        kind: ComparatorKind::Le,
    },
    Phrase {
        text: "not exceeding",
        kind: ComparatorKind::Le,
    },
    Phrase {
        text: "not exceed",
        kind: ComparatorKind::Le,
    },
    Phrase {
        text: "no more than",
        kind: ComparatorKind::Le,
    },
    Phrase {
        text: "not less than",
        kind: ComparatorKind::Ge,
    },
    Phrase {
        text: "no less than",
        kind: ComparatorKind::Ge,
    },
    Phrase {
        text: "greater than",
        kind: ComparatorKind::Gt,
    },
    Phrase {
        text: "more than",
        kind: ComparatorKind::Gt,
    },
    Phrase {
        text: "fewer than",
        kind: ComparatorKind::Lt,
    },
    Phrase {
        text: "less than",
        kind: ComparatorKind::Lt,
    },
    Phrase {
        text: "equal to",
        kind: ComparatorKind::Eq,
    },
    Phrase {
        text: "at least",
        kind: ComparatorKind::Ge,
    },
    Phrase {
        text: "at most",
        kind: ComparatorKind::Le,
    },
    Phrase {
        text: "exceeding",
        kind: ComparatorKind::Gt,
    },
    Phrase {
        text: "exceeds",
        kind: ComparatorKind::Gt,
    },
    Phrase {
        text: "exactly",
        kind: ComparatorKind::Eq,
    },
    Phrase {
        text: "within",
        kind: ComparatorKind::Le,
    },
    Phrase {
        text: "limit is",
        kind: ComparatorKind::Le,
    },
    Phrase {
        text: "cap is",
        kind: ComparatorKind::Le,
    },
];

struct OverridePhrase {
    text: &'static str,
    kind: OverrideKind,
}

const OVERRIDE_PHRASES: &[OverridePhrase] = &[
    OverridePhrase {
        text: "notwithstanding",
        kind: OverrideKind::Notwithstanding,
    },
    OverridePhrase {
        text: "subject to",
        kind: OverrideKind::SubjectTo,
    },
    OverridePhrase {
        text: "supersedes",
        kind: OverrideKind::Supersedes,
    },
    OverridePhrase {
        text: "supersede",
        kind: OverrideKind::Supersedes,
    },
    OverridePhrase {
        text: "deeming",
        kind: OverrideKind::Deeming,
    },
    OverridePhrase {
        text: "deemed",
        kind: OverrideKind::Deeming,
    },
    OverridePhrase {
        text: "exception",
        kind: OverrideKind::Exception,
    },
    OverridePhrase {
        text: "unless",
        kind: OverrideKind::Exception,
    },
    OverridePhrase {
        text: "except",
        kind: OverrideKind::Exception,
    },
];

static NUMBER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$?\d{1,3}(?:,\d{3})+(?:\.\d+)?|\$?\d+(?:\.\d+)?").expect("number regex")
});
static UNIT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(dollars?|cents?|hours?|minutes?|miles?|percent|%)\b").expect("unit regex")
});
static IS_DEF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\bis\s+(\$?\d{1,3}(?:,\d{3})+(?:\.\d+)?|\$?\d+(?:\.\d+)?)\s+(dollars?|cents?|hours?|minutes?|miles?|percent|%)\b",
    )
    .expect("definition regex")
});
static XREF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:clause|section)\s+(\d+(?:\.\d+)*)|§\s*(\d+(?:\.\d+)*)").expect("xref")
});
static NORMATIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(must|shall|requires?|required|prohibited?|prohibitions?|permitted|may|exempt|deduction|applies|threshold|cap|rate|reimbursed|waive|supersedes?|deemed|notwithstanding|except|limits|discrepancy)\b",
    )
    .expect("normative regex")
});
static CLAUSE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+(?:\.\d+)*)\s+(\S.*)$").expect("clause regex"));
static HEADING_INDEX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d+(?:\.\d+)*[.)]?\s+[A-Za-z]").expect("heading index regex"));

pub fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn ingest_source(source_name: &str, original: &str) -> Result<Manifest> {
    if dmn::is_dmn_source(source_name, original) {
        let text = normalize_newlines(original);
        let parsed = dmn::parse_dmn(&text)?;
        return Ok(manifest_from_dmn(source_name, &text, parsed));
    }
    Ok(ingest_text(source_name, original))
}

fn manifest_from_dmn(source_name: &str, text: &str, parsed: dmn::ParsedDmn) -> Manifest {
    let source_hash = format!("sha256:{}", sha256_hex(text.as_bytes()));
    let passages = dmn::drafts(&parsed.decisions)
        .into_iter()
        .map(|draft| {
            let mut numbers = Vec::new();
            let mut comparators = Vec::new();
            for fact in draft.facts {
                numbers.push(ExtractedNumber {
                    raw: fact.canonical.clone(),
                    canonical: fact.canonical.clone(),
                    role: NumberRole::Quantity,
                    line: fact.line,
                });
                if let Some(kind) = fact.comparator {
                    comparators.push(ExtractedComparator {
                        kind,
                        raw: fact.canonical.clone(),
                        value: Some(fact.canonical),
                        line: fact.line,
                    });
                }
            }
            Passage {
                content_hash: format!("sha256:{}", sha256_hex(draft.text.as_bytes())),
                id: draft.id,
                parent: draft.parent,
                heading: draft.heading,
                kind: if draft.level <= 1 {
                    PassageKind::Section
                } else {
                    PassageKind::Clause
                },
                level: draft.level,
                text: draft.text,
                start_line: draft.start_line,
                end_line: draft.end_line,
                numbers,
                comparators,
                overrides: Vec::new(),
                cross_refs: Vec::new(),
                normative: true,
                section_path: Vec::new(),
                pages: Vec::new(),
                bbox: None,
                row: None,
                col: None,
                row_span: None,
                col_span: None,
                formula: None,
            }
        })
        .collect();
    Manifest {
        schema: MANIFEST_SCHEMA.to_string(),
        source: source_name.to_string(),
        source_hash,
        title: parsed.title,
        passages,
        format: None,
        conversion: None,
        silent_pictures: Vec::new(),
        decisions: parsed.decisions,
    }
}

pub fn ingest_text(source_name: &str, original: &str) -> Manifest {
    let text = normalize_newlines(original);
    let source_hash = format!("sha256:{}", sha256_hex(text.as_bytes()));
    let lines: Vec<&str> = text.split('\n').collect();
    let has_h1 = lines.iter().any(|line| heading_level(line) == Some(1));
    let has_h2 = lines.iter().any(|line| heading_level(line) == Some(2));
    let skip_first_h1 = has_h1 && has_h2;
    let mut skipped_h1 = false;
    let mut frames = vec![Frame {
        level: 0,
        id: "doc".to_string(),
        next_child: 1,
        next_para: 1,
    }];
    let mut title = None;
    let mut passages = Vec::new();
    let mut paragraph: Vec<(u32, String)> = Vec::new();

    let flush_paragraph = |frames: &mut Vec<Frame>,
                           paragraph: &mut Vec<(u32, String)>,
                           passages: &mut Vec<Passage>| {
        if paragraph.is_empty() {
            return;
        }
        let start_line = paragraph[0].0;
        let end_line = paragraph.last().map(|item| item.0).unwrap_or(start_line);
        let body = paragraph
            .iter()
            .map(|(_, line)| line.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let (index, parent, level) = {
            let frame = frames.last_mut().expect("root frame");
            let index = frame.next_para;
            frame.next_para += 1;
            (index, frame.id.clone(), frame.level)
        };
        let id = unique_id(&format!("{parent}/p-{index}"), passages);
        passages.push(make_passage(
            id,
            Some(parent),
            None,
            PassageKind::Paragraph,
            level,
            body,
            start_line,
            end_line,
            None,
        ));
        paragraph.clear();
    };

    for (index, line) in lines.iter().enumerate() {
        let line_no = u32::try_from(index + 1).unwrap_or(u32::MAX);
        if line.trim().is_empty() {
            flush_paragraph(&mut frames, &mut paragraph, &mut passages);
            continue;
        }
        if let Some(level) = heading_level(line) {
            flush_paragraph(&mut frames, &mut paragraph, &mut passages);
            let heading = strip_heading(line);
            if skip_first_h1 && level == 1 && !skipped_h1 {
                title = Some(heading);
                skipped_h1 = true;
                continue;
            }
            while frames.last().is_some_and(|frame| frame.level >= level) {
                frames.pop();
            }
            let (child, parent) = {
                let parent_frame = frames.last_mut().expect("root frame");
                let child = parent_frame.next_child;
                parent_frame.next_child += 1;
                (child, parent_frame.id.clone())
            };
            let id = unique_id(&format!("{parent}/sec-{child}"), &passages);
            passages.push(make_passage(
                id.clone(),
                Some(parent),
                Some(heading.clone()),
                PassageKind::Section,
                level,
                heading,
                line_no,
                line_no,
                None,
            ));
            frames.push(Frame {
                level,
                id,
                next_child: 1,
                next_para: 1,
            });
            continue;
        }
        if let Some((label, body)) = clause_parts(line) {
            flush_paragraph(&mut frames, &mut paragraph, &mut passages);
            let parent = frames.last().expect("root frame").id.clone();
            let level = frames.last().expect("root frame").level;
            let id = unique_id(&format!("{parent}/cl-{label}"), &passages);
            passages.push(make_passage(
                id,
                Some(parent),
                None,
                PassageKind::Clause,
                level,
                body,
                line_no,
                line_no,
                Some(label),
            ));
            continue;
        }
        paragraph.push((line_no, (*line).trim().to_string()));
    }
    flush_paragraph(&mut frames, &mut paragraph, &mut passages);

    Manifest {
        schema: MANIFEST_SCHEMA.to_string(),
        source: source_name.to_string(),
        source_hash,
        title,
        passages,
        format: None,
        conversion: None,
        silent_pictures: Vec::new(),
        decisions: Vec::new(),
    }
}

pub(crate) fn unique_id(base: &str, passages: &[Passage]) -> String {
    if passages.iter().all(|passage| passage.id != base) {
        return base.to_string();
    }
    let mut suffix = 2u32;
    loop {
        let candidate = format!("{base}-{suffix}");
        if passages.iter().all(|passage| passage.id != candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn make_passage(
    id: String,
    parent: Option<String>,
    heading: Option<String>,
    kind: PassageKind,
    level: u32,
    text: String,
    start_line: u32,
    end_line: u32,
    clause_label: Option<String>,
) -> Passage {
    let mut numbers = Vec::new();
    let mut comparators = Vec::new();
    let mut overrides = Vec::new();
    let mut cross_refs = Vec::new();
    if let Some(label) = clause_label {
        numbers.push(ExtractedNumber {
            canonical: canonical_number(&label),
            raw: label,
            role: NumberRole::Structural,
            line: start_line,
        });
    }
    for (offset, line) in text.split('\n').enumerate() {
        let line_no = start_line + u32::try_from(offset).unwrap_or(0);
        let heading_line = counts_heading_numbers(kind);
        numbers.extend(extract_numbers(line, line_no, heading_line));
        comparators.extend(extract_comparators(line, line_no));
        overrides.extend(extract_overrides(line, line_no));
        cross_refs.extend(extract_cross_refs(line, line_no));
    }
    let normative = normative_kind(kind)
        && (is_normative(&text)
            || numbers
                .iter()
                .any(|number| number.role == NumberRole::Quantity));
    let content_hash = format!("sha256:{}", sha256_hex(text.as_bytes()));
    Passage {
        id,
        parent,
        heading,
        kind,
        level,
        text,
        content_hash,
        start_line,
        end_line,
        numbers,
        comparators,
        overrides,
        cross_refs,
        normative,
        section_path: Vec::new(),
        pages: Vec::new(),
        bbox: None,
        row: None,
        col: None,
        row_span: None,
        col_span: None,
        formula: None,
    }
}

pub(crate) struct PassageDraft {
    pub id: String,
    pub parent: Option<String>,
    pub heading: Option<String>,
    pub kind: PassageKind,
    pub level: u32,
    pub text: String,
    pub start_line: u32,
    pub end_line: u32,
    pub section_path: Vec<String>,
    pub pages: Vec<u32>,
    pub bbox: Option<BBox>,
    pub row: Option<u32>,
    pub col: Option<u32>,
    pub row_span: Option<u32>,
    pub col_span: Option<u32>,
    pub formula: Option<String>,
    /// When set, accounting scans this string instead of `text`.
    pub account_text: Option<String>,
}

pub(crate) fn build_passage(draft: PassageDraft) -> Passage {
    let mut account = draft
        .account_text
        .clone()
        .unwrap_or_else(|| draft.text.clone());
    if let Some(formula) = &draft.formula {
        if !formula.is_empty() && !account.contains(formula.as_str()) {
            if !account.is_empty() {
                account.push('\n');
            }
            account.push_str(formula);
        }
    }
    let mut passage = make_passage(
        draft.id,
        draft.parent,
        draft.heading,
        draft.kind,
        draft.level,
        account,
        draft.start_line,
        draft.end_line,
        None,
    );
    let content_hash = format!("sha256:{}", sha256_hex(draft.text.as_bytes()));
    passage.text = draft.text;
    passage.content_hash = content_hash;
    passage.section_path = draft.section_path;
    passage.pages = draft.pages;
    passage.bbox = draft.bbox;
    passage.row = draft.row;
    passage.col = draft.col;
    passage.row_span = draft.row_span;
    passage.col_span = draft.col_span;
    passage.formula = draft.formula;
    if passage.numbers.is_empty() && !normative_kind(passage.kind) {
        passage.normative = false;
    }
    passage
}

fn counts_heading_numbers(kind: PassageKind) -> bool {
    match kind {
        PassageKind::Section | PassageKind::Heading => true,
        PassageKind::Clause
        | PassageKind::Paragraph
        | PassageKind::ListItem
        | PassageKind::Table
        | PassageKind::TableCell
        | PassageKind::Formula
        | PassageKind::Code
        | PassageKind::Caption
        | PassageKind::Picture
        | PassageKind::Footnote
        | PassageKind::PageHeader
        | PassageKind::PageFooter
        | PassageKind::Key
        | PassageKind::Value => false,
    }
}

fn normative_kind(kind: PassageKind) -> bool {
    match kind {
        PassageKind::Section
        | PassageKind::Heading
        | PassageKind::Table
        | PassageKind::Picture
        | PassageKind::PageHeader
        | PassageKind::PageFooter => false,
        PassageKind::Clause
        | PassageKind::Paragraph
        | PassageKind::ListItem
        | PassageKind::TableCell
        | PassageKind::Formula
        | PassageKind::Code
        | PassageKind::Caption
        | PassageKind::Footnote
        | PassageKind::Key
        | PassageKind::Value => true,
    }
}

struct IdFrame {
    level: u32,
    id: String,
    path: Vec<String>,
    seq: BTreeMap<String, u32>,
}

pub(crate) struct IdStack {
    frames: Vec<IdFrame>,
}

impl IdStack {
    pub(crate) fn new() -> Self {
        Self {
            frames: vec![IdFrame {
                level: 0,
                id: "doc".to_string(),
                path: Vec::new(),
                seq: BTreeMap::new(),
            }],
        }
    }

    pub(crate) fn path(&self) -> Vec<String> {
        self.frames
            .last()
            .map(|frame| frame.path.clone())
            .unwrap_or_default()
    }

    pub(crate) fn alloc(&mut self, prefix: &str, passages: &[Passage]) -> (String, String) {
        let frame = self.frames.last_mut().expect("root frame");
        let next = frame.seq.entry(prefix.to_string()).or_insert(1);
        let index = *next;
        *next += 1;
        let parent = frame.id.clone();
        let id = unique_id(&format!("{parent}/{prefix}-{index}"), passages);
        (id, parent)
    }

    /// Pop peer headings, allocate `h-N` under the parent, and push this heading.
    pub(crate) fn open_heading(
        &mut self,
        level: u32,
        title: &str,
        passages: &[Passage],
    ) -> (String, String, Vec<String>) {
        let level = level.max(1);
        while self.frames.len() > 1 && self.frames.last().is_some_and(|frame| frame.level >= level)
        {
            self.frames.pop();
        }
        let (id, parent) = self.alloc("h", passages);
        let mut path = self.path();
        path.push(title.to_string());
        self.frames.push(IdFrame {
            level,
            id: id.clone(),
            path,
            seq: BTreeMap::new(),
        });
        (id, parent, self.path())
    }
}

fn heading_level(line: &str) -> Option<u32> {
    let trimmed = line.trim_start();
    let level = trimmed.chars().take_while(|ch| *ch == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &trimmed[level..];
    if rest.is_empty() || rest.starts_with(' ') {
        u32::try_from(level).ok()
    } else {
        None
    }
}

fn strip_heading(line: &str) -> String {
    let trimmed = line.trim_start();
    let level = trimmed.chars().take_while(|ch| *ch == '#').count();
    trimmed[level..].trim().to_string()
}

fn clause_parts(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    let caps = CLAUSE_RE.captures(trimmed)?;
    Some((caps[1].to_string(), caps[2].trim().to_string()))
}

fn extract_numbers(line: &str, line_no: u32, heading: bool) -> Vec<ExtractedNumber> {
    let mut numbers = Vec::new();
    for found in NUMBER_RE.find_iter(line) {
        let raw = found.as_str().to_string();
        let role = classify_number(line, found.start(), found.end(), heading);
        numbers.push(ExtractedNumber {
            canonical: canonical_number(&raw),
            raw,
            role,
            line: line_no,
        });
    }
    numbers
}

fn classify_number(line: &str, start: usize, end: usize, heading: bool) -> NumberRole {
    if heading && start == 0 && HEADING_INDEX_RE.is_match(line) {
        return NumberRole::Structural;
    }
    let before = &line[..start];
    let before_l = before.to_ascii_lowercase();
    let trimmed = before_l.trim_end();
    if trimmed.ends_with("clause") || trimmed.ends_with("section") || trimmed.ends_with('§') {
        return NumberRole::CrossRef;
    }
    let after = &line[end..];
    if raw_has_currency(&line[start..end]) || UNIT_RE.is_match(after) {
        return NumberRole::Quantity;
    }
    NumberRole::Other
}

fn raw_has_currency(raw: &str) -> bool {
    raw.starts_with('$')
}

fn extract_comparators(line: &str, line_no: u32) -> Vec<ExtractedComparator> {
    let mut found = Vec::new();
    let lower = ascii_lower_copy(line);
    let mut index = 0usize;
    while index < lower.len() {
        if let Some((kind, len)) = match_phrase(&lower, index, PHRASES) {
            let raw = line[index..index + len].to_string();
            let value = first_quantity(&line[index + len..]);
            found.push(ExtractedComparator {
                kind,
                raw,
                value,
                line: line_no,
            });
            index += len;
        } else {
            index += lower[index..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
        }
    }
    for caps in IS_DEF_RE.captures_iter(line) {
        if let Some(raw) = caps.get(1) {
            found.push(ExtractedComparator {
                kind: ComparatorKind::Eq,
                raw: caps
                    .get(0)
                    .map(|item| item.as_str().to_string())
                    .unwrap_or_default(),
                value: Some(canonical_number(raw.as_str())),
                line: line_no,
            });
        }
    }
    found
}

fn match_phrase(lower: &str, index: usize, phrases: &[Phrase]) -> Option<(ComparatorKind, usize)> {
    for phrase in phrases {
        let end = index + phrase.text.len();
        if end <= lower.len()
            // `get`, because `end` can fall inside a curly quote or another long character.
            && lower.get(index..end) == Some(phrase.text)
            && boundary_before(lower, index)
            && boundary_after(lower, end)
        {
            return Some((phrase.kind, phrase.text.len()));
        }
    }
    None
}

fn boundary_before(text: &str, index: usize) -> bool {
    if index == 0 {
        return true;
    }
    match text[..index].chars().next_back() {
        Some(ch) => !ch.is_alphanumeric(),
        None => true,
    }
}

fn boundary_after(text: &str, index: usize) -> bool {
    if index >= text.len() {
        return true;
    }
    match text[index..].chars().next() {
        Some(ch) => !ch.is_alphanumeric(),
        None => true,
    }
}

/// The first quantity that starts within 40 bytes of a comparator.
fn first_quantity(after: &str) -> Option<String> {
    for found in NUMBER_RE
        .find_iter(after)
        .take_while(|found| found.start() < 40)
    {
        if classify_number(after, found.start(), found.end(), false) == NumberRole::Quantity {
            return Some(canonical_number(found.as_str()));
        }
    }
    None
}

fn extract_overrides(line: &str, line_no: u32) -> Vec<ExtractedOverride> {
    let mut found = Vec::new();
    let lower = ascii_lower_copy(line);
    let mut index = 0usize;
    while index < lower.len() {
        let mut matched = None;
        for phrase in OVERRIDE_PHRASES {
            let end = index + phrase.text.len();
            if end <= lower.len()
                && lower.get(index..end) == Some(phrase.text)
                && boundary_before(&lower, index)
                && boundary_after(&lower, end)
            {
                matched = Some((phrase.kind, phrase.text.len(), line[index..end].to_string()));
                break;
            }
        }
        if let Some((kind, len, raw)) = matched {
            found.push(ExtractedOverride {
                kind,
                raw,
                line: line_no,
            });
            index += len;
        } else {
            index += lower[index..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
        }
    }
    found
}

fn extract_cross_refs(line: &str, line_no: u32) -> Vec<CrossRef> {
    XREF_RE
        .captures_iter(line)
        .filter_map(|caps| {
            let target = caps
                .get(1)
                .or_else(|| caps.get(2))
                .map(|item| item.as_str().to_string())?;
            Some(CrossRef {
                raw: caps
                    .get(0)
                    .map(|item| item.as_str().to_string())
                    .unwrap_or_default(),
                target,
                line: line_no,
            })
        })
        .collect()
}

fn is_normative(text: &str) -> bool {
    NORMATIVE_RE.is_match(text)
}

fn ascii_lower_copy(line: &str) -> String {
    line.chars()
        .map(|ch| {
            if ch.is_ascii() {
                ch.to_ascii_lowercase()
            } else {
                ch
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::ingest_text;
    use crate::kinds::{ComparatorKind, OverrideKind};

    #[test]
    fn long_characters_beside_a_phrase_do_not_stop_the_scan() {
        // Each of these made the scan slice a string inside a character and stop.
        for text in [
            "A meal must not exceed \u{201c}75 dollars\u{201d}.",
            "\u{394}T is at least 3 hours\u{2014}unless \u{201c}waived\u{201d}.",
            "No more than \u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}.",
        ] {
            assert_eq!(ingest_text("s.md", text).passages.len(), 1, "{text}");
        }
        let manifest = ingest_text("s.md", "A meal must not exceed \u{201c}75 dollars\u{201d}.");
        assert_eq!(
            manifest.passages[0].comparators[0].value.as_deref(),
            Some("75")
        );
        // The number begins 37 bytes after the phrase, and used to be cut to `$5,0`.
        let manifest = ingest_text(
            "s.md",
            "The total may be at most, in any one complete calendar year, $5,000.",
        );
        assert_eq!(
            manifest.passages[0].comparators[0].value.as_deref(),
            Some("5000")
        );
    }

    #[test]
    fn not_exceeding_is_le_and_does_not_also_emit_gt() {
        let manifest = ingest_text(
            "sample.md",
            "1.1 A guest may not exceed 10 dollars and must not bring 3 items.\n",
        );
        let clause = manifest
            .passages
            .iter()
            .find(|passage| passage.id.ends_with("/cl-1.1"))
            .expect("clause");
        let pairs: Vec<_> = clause
            .comparators
            .iter()
            .filter_map(|item| item.value.clone().map(|value| (item.kind, value)))
            .collect();
        assert!(pairs.contains(&(ComparatorKind::Le, "10".to_string())));
        assert!(!pairs.iter().any(|(kind, _)| *kind == ComparatorKind::Gt));
        assert!(clause.normative);
    }

    #[test]
    fn heading_numbers_are_structural_and_ids_are_hierarchical() {
        let manifest = ingest_text(
            "policy.md",
            "# Policy\n\n## 1. Fees\n\n1.1 The filing fee is 25 dollars.\n",
        );
        assert_eq!(manifest.title.as_deref(), Some("Policy"));
        let clause = manifest
            .passages
            .iter()
            .find(|passage| passage.id == "doc/sec-1/cl-1.1")
            .expect("clause id");
        assert_eq!(clause.text, "The filing fee is 25 dollars.");
        assert!(clause
            .numbers
            .iter()
            .any(|number| number.canonical == "25" && number.role == super::NumberRole::Quantity));
        assert!(clause
            .numbers
            .iter()
            .any(|number| number.role == super::NumberRole::Structural));
        let section = manifest
            .passages
            .iter()
            .find(|passage| passage.id == "doc/sec-1")
            .expect("section");
        assert!(section
            .numbers
            .iter()
            .all(|number| number.role == super::NumberRole::Structural));
    }

    #[test]
    fn markdown_manifest_omits_doclang_fields_and_matches_the_example() {
        let text = "# Policy\n\n## 1. Fees\n\n1.1 The filing fee is 25 dollars.\n";
        let manifest = ingest_text("policy.md", text);
        let json = serde_json::to_value(&manifest).expect("json");
        let encoded = json.to_string();
        assert!(!encoded.contains("section_path"));
        assert!(!encoded.contains("bbox"));
        assert!(!encoded.contains("\"pages\""));
        assert!(json.get("format").is_none());
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let source = std::fs::read_to_string(
            root.join("examples/corporate-travel-expense/sources/policy.md"),
        )
        .expect("policy");
        let committed: super::Manifest = serde_json::from_str(
            &std::fs::read_to_string(
                root.join("examples/corporate-travel-expense/ingest/manifest.json"),
            )
            .expect("manifest"),
        )
        .expect("committed manifest");
        let fresh = ingest_text("sources/policy.md", &source);
        assert_eq!(fresh.source_hash, committed.source_hash);
        assert_eq!(fresh.title, committed.title);
        assert_eq!(fresh.passages, committed.passages);
    }

    #[test]
    fn ingest_is_stable() {
        let text = "1.1 Expenses exceeding 25 dollars require approval, subject to clause 2.\n";
        let left = ingest_text("a.md", text);
        let right = ingest_text("a.md", text);
        assert_eq!(left, right);
        let clause = &left.passages[0];
        assert!(clause
            .overrides
            .iter()
            .any(|item| item.kind == OverrideKind::SubjectTo));
        assert!(clause.cross_refs.iter().any(|item| item.target == "2"));
    }
}
