//! OMG DMN 1.6 decision tables.
//!
//! `ingest` reads `.dmn` XML, keeps a source span and SHA-256 for every decision,
//! table, column, and rule, and parses the S-FEEL unary tests used in input
//! cells. Overlap, gaps, and hit-policy results are proved in `LeanAnything.Dmn`;
//! the evaluator here is the same reading, so parser tests can name a witness
//! input before Lake runs.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use quick_xml::events::{BytesStart, Event};
use quick_xml::name::QName;
use quick_xml::Reader;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Result};
use crate::evidence::sha256_hex;
use crate::kinds::{canonical_number, ComparatorKind};

const DMN_NAMESPACE_MARK: &str = "www.omg.org/spec/dmn/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HitPolicy {
    Unique,
    First,
    Priority,
    Any,
    Collect,
    RuleOrder,
    OutputOrder,
}

impl HitPolicy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unique => "UNIQUE",
            Self::First => "FIRST",
            Self::Priority => "PRIORITY",
            Self::Any => "ANY",
            Self::Collect => "COLLECT",
            Self::RuleOrder => "RULE ORDER",
            Self::OutputOrder => "OUTPUT ORDER",
        }
    }

    pub fn lean_ctor(self) -> &'static str {
        match self {
            Self::Unique => "unique",
            Self::First => "first",
            Self::Priority => "priority",
            Self::Any => "any",
            Self::Collect => "collect",
            Self::RuleOrder => "ruleOrder",
            Self::OutputOrder => "outputOrder",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "UNIQUE" => Some(Self::Unique),
            "FIRST" => Some(Self::First),
            "PRIORITY" => Some(Self::Priority),
            "ANY" => Some(Self::Any),
            "COLLECT" => Some(Self::Collect),
            "RULE ORDER" | "RULE_ORDER" | "RULEORDER" => Some(Self::RuleOrder),
            "OUTPUT ORDER" | "OUTPUT_ORDER" | "OUTPUTORDER" => Some(Self::OutputOrder),
            _ => None,
        }
    }
}

impl Serialize for HitPolicy {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.label())
    }
}

impl<'de> Deserialize<'de> for HitPolicy {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown hit policy {raw}")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aggregation {
    Sum,
    Count,
    Min,
    Max,
}

impl Aggregation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sum => "SUM",
            Self::Count => "COUNT",
            Self::Min => "MIN",
            Self::Max => "MAX",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "SUM" => Some(Self::Sum),
            "COUNT" => Some(Self::Count),
            "MIN" => Some(Self::Min),
            "MAX" => Some(Self::Max),
            _ => None,
        }
    }
}

impl Serialize for Aggregation {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.label())
    }
}

impl<'de> Deserialize<'de> for Aggregation {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown aggregation {raw}")))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSpan {
    pub start_line: u32,
    pub end_line: u32,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeelUnary {
    Any,
    Not {
        test: Box<FeelUnary>,
    },
    Bool {
        value: bool,
    },
    Str {
        value: String,
    },
    Num {
        value: String,
    },
    Cmp {
        op: ComparatorKind,
        value: String,
        numeric: bool,
    },
    Interval {
        lo_open: bool,
        lo: Option<String>,
        hi_open: bool,
        hi: Option<String>,
    },
    OneOf {
        tests: Vec<FeelUnary>,
    },
    Raw {
        value: String,
    },
}

impl FeelUnary {
    /// Numeric literals this test must account for.
    ///
    /// `equality` is true for an input cell, where a bare number means `= n`,
    /// and false for an output cell, where a bare number is only a quantity.
    pub fn literals(&self, equality: bool) -> Vec<(Option<ComparatorKind>, String)> {
        match self {
            Self::Any | Self::Bool { .. } | Self::Str { .. } => Vec::new(),
            Self::Num { value } => vec![(equality.then_some(ComparatorKind::Eq), value.clone())],
            Self::Not { test } => test.literals(equality),
            Self::Cmp { op, value, numeric } => {
                if *numeric {
                    vec![(Some(*op), value.clone())]
                } else {
                    Vec::new()
                }
            }
            Self::Interval {
                lo_open,
                lo,
                hi_open,
                hi,
            } => {
                let mut found = Vec::new();
                if let Some(lo) = lo {
                    let op = if *lo_open {
                        ComparatorKind::Gt
                    } else {
                        ComparatorKind::Ge
                    };
                    found.push((Some(op), lo.clone()));
                }
                if let Some(hi) = hi {
                    let op = if *hi_open {
                        ComparatorKind::Lt
                    } else {
                        ComparatorKind::Le
                    };
                    found.push((Some(op), hi.clone()));
                }
                found
            }
            Self::OneOf { tests } => tests.iter().flat_map(|test| test.literals(true)).collect(),
            Self::Raw { value } => signed_numbers(value)
                .into_iter()
                .map(|item| (None, item))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub id: String,
    pub raw: String,
    pub expr: FeelUnary,
    pub span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub id: String,
    pub label: String,
    pub name: String,
    pub type_ref: String,
    pub span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<String>,
    pub inputs: Vec<Cell>,
    pub outputs: Vec<Cell>,
    pub span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionTable {
    pub id: String,
    pub hit_policy: HitPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggregation: Option<Aggregation>,
    pub inputs: Vec<Column>,
    pub outputs: Vec<Column>,
    pub rules: Vec<Rule>,
    pub span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub span: SourceSpan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<DecisionTable>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDmn {
    pub title: Option<String>,
    pub decisions: Vec<Decision>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralFact {
    pub canonical: String,
    pub comparator: Option<ComparatorKind>,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftPassage {
    pub id: String,
    pub parent: Option<String>,
    pub heading: Option<String>,
    pub level: u32,
    pub text: String,
    pub start_line: u32,
    pub end_line: u32,
    pub facts: Vec<LiteralFact>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DmnGaps {
    pub missing_ids: Vec<String>,
    pub missing_hit_policies: Vec<String>,
    pub missing_literals: Vec<String>,
}

pub fn is_dmn_source(name: &str, text: &str) -> bool {
    if name.to_ascii_lowercase().ends_with(".dmn") {
        return true;
    }
    let head: String = text.chars().take(1200).collect();
    let head = head.to_ascii_lowercase();
    head.contains(DMN_NAMESPACE_MARK) && head.contains("<definitions")
}

pub fn parse_unary(raw: &str) -> FeelUnary {
    let text = raw.trim();
    if text.is_empty() || text == "-" {
        return FeelUnary::Any;
    }
    if let Some(inner) = strip_call(text, "not") {
        return FeelUnary::Not {
            test: Box::new(parse_unary(inner)),
        };
    }
    if let Some(interval) = parse_interval(text) {
        return interval;
    }
    if let Some(parts) = split_commas(text) {
        return FeelUnary::OneOf {
            tests: parts.into_iter().map(parse_unary).collect(),
        };
    }
    if let Some(cmp) = parse_comparison(text) {
        return cmp;
    }
    parse_atom(text).unwrap_or(FeelUnary::Raw {
        value: text.to_string(),
    })
}

pub fn parse_dmn(text: &str) -> Result<ParsedDmn> {
    let mut parser = XmlParser::new(text);
    parser.parse()?;
    if parser.decisions.is_empty() {
        return Err(Error::message("DMN file has no decision element"));
    }
    if parser
        .decisions
        .iter()
        .all(|decision| decision.table.is_none())
    {
        return Err(Error::message("DMN file has no decisionTable"));
    }
    Ok(ParsedDmn {
        title: parser.title,
        decisions: parser.decisions,
    })
}

pub fn drafts(decisions: &[Decision]) -> Vec<DraftPassage> {
    let mut passages = Vec::new();
    for decision in decisions {
        passages.push(decision_draft(decision));
        if let Some(table) = &decision.table {
            for rule in &table.rules {
                passages.push(rule_draft(decision, rule));
            }
        }
    }
    passages
}

pub fn dmn_gaps(
    decisions: &[Decision],
    string_literals: &BTreeSet<String>,
    masked_code: &str,
    quantities: &BTreeSet<String>,
    pairs: &BTreeSet<(ComparatorKind, String)>,
) -> DmnGaps {
    let mut missing_ids = Vec::new();
    for id in required_ids(decisions) {
        if !string_literals.contains(&id) {
            missing_ids.push(id);
        }
    }
    let mut needed: BTreeMap<HitPolicy, u32> = BTreeMap::new();
    for decision in decisions {
        if let Some(table) = &decision.table {
            *needed.entry(table.hit_policy).or_insert(0) += 1;
        }
    }
    let mut missing_hit_policies = Vec::new();
    for (policy, count) in needed {
        if count_ctor(masked_code, policy.lean_ctor()) < count {
            missing_hit_policies.push(policy.label().to_string());
        }
    }
    let mut missing_literals = Vec::new();
    let mut seen_numbers = BTreeSet::new();
    let mut seen_pairs = BTreeSet::new();
    for (comparator, value, _line) in all_literals(decisions) {
        if seen_numbers.insert(value.clone()) && !number_accounted(quantities, masked_code, &value)
        {
            missing_literals.push(value.clone());
        }
        if let Some(op) = comparator {
            if seen_pairs.insert((op, value.clone()))
                && !pair_accounted(pairs, masked_code, op, &value)
            {
                missing_literals.push(format!("{}:{value}", op.as_str()));
            }
        }
    }
    DmnGaps {
        missing_ids,
        missing_hit_policies,
        missing_literals,
    }
}

fn decision_draft(decision: &Decision) -> DraftPassage {
    DraftPassage {
        id: format!("dmn/{}", decision.id),
        parent: None,
        heading: Some(decision.name.clone()),
        level: 1,
        text: decision_text(decision),
        start_line: decision.span.start_line,
        end_line: decision.span.end_line,
        facts: Vec::new(),
    }
}

fn rule_draft(decision: &Decision, rule: &Rule) -> DraftPassage {
    let mut facts = Vec::new();
    for cell in &rule.inputs {
        push_facts(&mut facts, &cell.expr.literals(true), cell.span.start_line);
    }
    for cell in &rule.outputs {
        push_facts(&mut facts, &cell.expr.literals(false), cell.span.start_line);
    }
    DraftPassage {
        id: format!("dmn/{}/rule/{}", decision.id, rule.id),
        parent: Some(format!("dmn/{}", decision.id)),
        heading: None,
        level: 2,
        text: rule_text(rule),
        start_line: rule.span.start_line,
        end_line: rule.span.end_line,
        facts,
    }
}

fn push_facts(
    facts: &mut Vec<LiteralFact>,
    literals: &[(Option<ComparatorKind>, String)],
    line: u32,
) {
    for (comparator, canonical) in literals {
        if canonical.starts_with('-') {
            continue;
        }
        facts.push(LiteralFact {
            canonical: canonical.clone(),
            comparator: *comparator,
            line,
        });
    }
}

fn decision_text(decision: &Decision) -> String {
    let policy = decision
        .table
        .as_ref()
        .map(|table| table.hit_policy.label())
        .unwrap_or("UNIQUE");
    let mut lines = vec![format!(
        "Decision {} \"{}\" hitPolicy {}.",
        decision.id, decision.name, policy
    )];
    if let Some(description) = &decision.description {
        let description = description.trim();
        if !description.is_empty() {
            lines.push(description.to_string());
        }
    }
    lines.join("\n")
}

fn rule_text(rule: &Rule) -> String {
    let inputs = join_raw(&rule.inputs);
    let outputs = join_raw(&rule.outputs);
    let mut lines = vec![format!("{}: {inputs} => {outputs}", rule.id)];
    if let Some(description) = &rule.description {
        let description = description.trim();
        if !description.is_empty() {
            lines.push(description.to_string());
        }
    }
    for note in &rule.annotations {
        let note = note.trim();
        if !note.is_empty() {
            lines.push(note.to_string());
        }
    }
    lines.join("\n")
}

fn join_raw(cells: &[Cell]) -> String {
    if cells.is_empty() {
        "-".to_string()
    } else {
        cells
            .iter()
            .map(|cell| cell.raw.trim())
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

fn required_ids(decisions: &[Decision]) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for decision in decisions {
        push_id(&mut ids, &decision.id);
        if let Some(table) = &decision.table {
            push_id(&mut ids, &table.id);
            for column in table.inputs.iter().chain(table.outputs.iter()) {
                push_id(&mut ids, &column.id);
            }
            for rule in &table.rules {
                push_id(&mut ids, &rule.id);
            }
        }
    }
    ids
}

fn push_id(ids: &mut BTreeSet<String>, id: &str) {
    if !id.is_empty() {
        ids.insert(id.to_string());
    }
}

fn all_literals(decisions: &[Decision]) -> Vec<(Option<ComparatorKind>, String, u32)> {
    let mut found = Vec::new();
    for decision in decisions {
        let Some(table) = &decision.table else {
            continue;
        };
        for rule in &table.rules {
            for cell in &rule.inputs {
                for (op, value) in cell.expr.literals(true) {
                    found.push((op, value, cell.span.start_line));
                }
            }
            for cell in &rule.outputs {
                for (op, value) in cell.expr.literals(false) {
                    found.push((op, value, cell.span.start_line));
                }
            }
        }
    }
    found
}

fn number_accounted(quantities: &BTreeSet<String>, masked: &str, canonical: &str) -> bool {
    quantities.contains(canonical)
        || (canonical.starts_with('-') && contains_token(masked, canonical))
}

fn pair_accounted(
    pairs: &BTreeSet<(ComparatorKind, String)>,
    masked: &str,
    op: ComparatorKind,
    value: &str,
) -> bool {
    if pairs.contains(&(op, value.to_string())) {
        return true;
    }
    value.starts_with('-') && count_ctor(masked, op.as_str()) > 0 && contains_token(masked, value)
}

pub fn count_ctor(text: &str, ctor: &str) -> u32 {
    let token = format!(".{ctor}");
    let mut count = 0u32;
    let mut rest = text;
    while let Some(pos) = rest.find(&token) {
        let end = pos + token.len();
        let before_ok = pos == 0
            || rest[..pos]
                .chars()
                .next_back()
                .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_');
        let after_ok = end >= rest.len()
            || rest[end..]
                .chars()
                .next()
                .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_');
        if before_ok && after_ok {
            count += 1;
        }
        rest = &rest[end..];
    }
    count
}

fn contains_token(text: &str, token: &str) -> bool {
    let mut rest = text;
    while let Some(pos) = rest.find(token) {
        let end = pos + token.len();
        let before_ok = pos == 0
            || rest[..pos]
                .chars()
                .next_back()
                .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_');
        let after_ok = end >= rest.len()
            || rest[end..]
                .chars()
                .next()
                .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_');
        if before_ok && after_ok {
            return true;
        }
        rest = &rest[pos + token.len()..];
    }
    false
}

fn strip_call<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let text = text.trim();
    let rest = text.strip_prefix(name)?.trim_start();
    if !rest.starts_with('(') || !rest.ends_with(')') {
        return None;
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in rest.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 && index != rest.len() - 1 {
                    return None;
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    Some(rest[1..rest.len() - 1].trim())
}

fn split_commas(text: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(text[start..index].trim());
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }
    if parts.is_empty() {
        return None;
    }
    parts.push(text[start..].trim());
    if parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    Some(parts)
}

fn parse_interval(text: &str) -> Option<FeelUnary> {
    let open = text.chars().next()?;
    let close = text.chars().next_back()?;
    if !matches!(open, '[' | '(') || !matches!(close, ']' | ')') {
        return None;
    }
    let inner = text[open.len_utf8()..text.len() - close.len_utf8()].trim();
    let (lo, hi) = inner.split_once("..")?;
    Some(FeelUnary::Interval {
        lo_open: open == '(',
        lo: optional_number(lo)?,
        hi_open: close == ')',
        hi: optional_number(hi)?,
    })
}

fn optional_number(raw: &str) -> Option<Option<String>> {
    let raw = raw.trim();
    if raw.is_empty() {
        Some(None)
    } else {
        Some(Some(canonical_signed(raw)?))
    }
}

fn parse_comparison(text: &str) -> Option<FeelUnary> {
    const OPS: &[(&str, ComparatorKind)] = &[
        ("<=", ComparatorKind::Le),
        (">=", ComparatorKind::Ge),
        ("!=", ComparatorKind::Ne),
        ("<", ComparatorKind::Lt),
        (">", ComparatorKind::Gt),
        ("=", ComparatorKind::Eq),
    ];
    for (token, op) in OPS {
        let Some(rest) = text.strip_prefix(token) else {
            continue;
        };
        let rest = rest.trim();
        if rest.is_empty()
            || rest.starts_with('<')
            || rest.starts_with('>')
            || rest.starts_with('=')
        {
            return None;
        }
        return Some(cmp_from_atom(*op, parse_atom(rest)?));
    }
    None
}

fn cmp_from_atom(op: ComparatorKind, atom: FeelUnary) -> FeelUnary {
    match atom {
        FeelUnary::Num { value } => FeelUnary::Cmp {
            op,
            value,
            numeric: true,
        },
        FeelUnary::Str { value } | FeelUnary::Raw { value } => FeelUnary::Cmp {
            op,
            value,
            numeric: false,
        },
        FeelUnary::Bool { value } => FeelUnary::Cmp {
            op,
            value: value.to_string(),
            numeric: false,
        },
        other => other,
    }
}

fn parse_atom(text: &str) -> Option<FeelUnary> {
    if text == "true" {
        return Some(FeelUnary::Bool { value: true });
    }
    if text == "false" {
        return Some(FeelUnary::Bool { value: false });
    }
    if let Some(value) = parse_string(text) {
        return Some(FeelUnary::Str { value });
    }
    if let Some(value) = canonical_signed(text) {
        return Some(FeelUnary::Num { value });
    }
    None
}

fn parse_string(text: &str) -> Option<String> {
    let text = text.trim();
    if !text.starts_with('"') || !text.ends_with('"') || text.len() < 2 {
        return None;
    }
    let inner = &text[1..text.len() - 1];
    let mut decoded = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next()? {
                '"' => decoded.push('"'),
                '\\' => decoded.push('\\'),
                other => decoded.push(other),
            }
        } else {
            decoded.push(ch);
        }
    }
    Some(decoded)
}

fn canonical_signed(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let (negative, digits) = if let Some(rest) = raw.strip_prefix('-') {
        (true, rest.trim())
    } else if let Some(rest) = raw.strip_prefix('+') {
        (false, rest.trim())
    } else {
        (false, raw)
    };
    if !is_number_token(digits) {
        return None;
    }
    let canonical = canonical_number(digits);
    if negative {
        Some(format!("-{canonical}"))
    } else {
        Some(canonical)
    }
}

fn is_number_token(text: &str) -> bool {
    let mut seen_dot = false;
    let mut digits = 0u32;
    for ch in text.chars() {
        if ch == '.' {
            if seen_dot || digits == 0 {
                return false;
            }
            seen_dot = true;
            continue;
        }
        if !ch.is_ascii_digit() {
            return false;
        }
        digits += 1;
    }
    digits > 0 && !text.ends_with('.')
}

fn signed_numbers(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0usize;
    while index < chars.len() {
        let negative = chars[index] == '-'
            && index + 1 < chars.len()
            && chars[index + 1].is_ascii_digit()
            && (index == 0 || !chars[index - 1].is_ascii_alphanumeric());
        if negative || chars[index].is_ascii_digit() {
            let start = index;
            if negative {
                index += 1;
            }
            while index < chars.len() && chars[index].is_ascii_digit() {
                index += 1;
            }
            if index < chars.len() && chars[index] == '.' {
                let dot = index;
                index += 1;
                let frac = index;
                while index < chars.len() && chars[index].is_ascii_digit() {
                    index += 1;
                }
                if index == frac {
                    index = dot;
                }
            }
            let token: String = chars[start..index].iter().collect();
            if let Some(canonical) = canonical_signed(&token) {
                found.push(canonical);
            }
            continue;
        }
        index += 1;
    }
    found
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Other,
    Definitions,
    Decision,
    DecisionTable,
    Input,
    InputExpression,
    Output,
    Rule,
    InputEntry,
    OutputEntry,
    AnnotationEntry,
    Description,
    Text,
}

struct Frame {
    kind: Kind,
    start: usize,
    id: String,
    name: String,
    label: String,
    type_ref: String,
    hit_policy: Option<HitPolicy>,
    aggregation: Option<Aggregation>,
    text: String,
    description: Option<String>,
    expr: String,
    inputs: Vec<Column>,
    outputs: Vec<Column>,
    rules: Vec<Rule>,
    input_cells: Vec<Cell>,
    output_cells: Vec<Cell>,
    annotations: Vec<String>,
    table: Option<DecisionTable>,
}

impl Frame {
    fn new(kind: Kind, start: usize, attrs: &BTreeMap<String, String>) -> Self {
        Self {
            kind,
            start,
            id: attrs.get("id").cloned().unwrap_or_default(),
            name: attrs.get("name").cloned().unwrap_or_default(),
            label: attrs.get("label").cloned().unwrap_or_default(),
            type_ref: attrs.get("typeRef").cloned().unwrap_or_default(),
            hit_policy: None,
            aggregation: None,
            text: String::new(),
            description: None,
            expr: String::new(),
            inputs: Vec::new(),
            outputs: Vec::new(),
            rules: Vec::new(),
            input_cells: Vec::new(),
            output_cells: Vec::new(),
            annotations: Vec::new(),
            table: None,
        }
    }
}

enum Step {
    Start {
        name: String,
        attrs: BTreeMap<String, String>,
    },
    Empty {
        name: String,
        attrs: BTreeMap<String, String>,
    },
    End {
        name: String,
    },
    Text(String),
    Eof,
    Skip,
}

struct XmlParser<'a> {
    text: &'a str,
    lines: Vec<usize>,
    reader: Reader<&'a [u8]>,
    buf: Vec<u8>,
    stack: Vec<Frame>,
    decisions: Vec<Decision>,
    title: Option<String>,
    decision_count: u32,
}

impl<'a> XmlParser<'a> {
    fn new(text: &'a str) -> Self {
        let mut reader = Reader::from_str(text);
        reader.config_mut().trim_text(false);
        Self {
            text,
            lines: line_starts(text),
            reader,
            buf: Vec::new(),
            stack: Vec::new(),
            decisions: Vec::new(),
            title: None,
            decision_count: 0,
        }
    }

    fn parse(&mut self) -> Result<()> {
        loop {
            let start = usize::try_from(self.reader.buffer_position()).unwrap_or(0);
            let event = self.reader.read_event_into(&mut self.buf).map_err(|err| {
                Error::message(format!(
                    "DMN XML at line {}: {err}",
                    line_of(&self.lines, start)
                ))
            })?;
            let end = usize::try_from(self.reader.buffer_position()).unwrap_or(start);
            let action = match &event {
                Event::Start(element) => Step::Start {
                    name: local_name(element.name()),
                    attrs: attributes(element)?,
                },
                Event::Empty(element) => Step::Empty {
                    name: local_name(element.name()),
                    attrs: attributes(element)?,
                },
                Event::End(element) => Step::End {
                    name: local_name(element.name()),
                },
                Event::Text(text) => Step::Text(
                    text.decode()
                        .map_err(|err| Error::message(format!("DMN text: {err}")))?
                        .into_owned(),
                ),
                Event::CData(text) => Step::Text(
                    text.decode()
                        .map_err(|err| Error::message(format!("DMN cdata: {err}")))?
                        .into_owned(),
                ),
                Event::GeneralRef(reference) => {
                    let name = reference
                        .decode()
                        .map_err(|err| Error::message(format!("DMN entity: {err}")))?;
                    Step::Text(resolve_entity(&name))
                }
                Event::Eof => Step::Eof,
                _ => Step::Skip,
            };
            drop(event);
            self.buf.clear();
            match action {
                Step::Start { name, attrs } => self.push(name, start, attrs)?,
                Step::Empty { name, attrs } => {
                    self.push(name, start, attrs)?;
                    self.finish(end)?;
                }
                Step::End { name } => self.finish_end(&name, end)?,
                Step::Text(text) => self.append_text(&text),
                Step::Eof => break,
                Step::Skip => {}
            }
        }
        if !self.stack.is_empty() {
            return Err(Error::message("DMN file ended inside an open element"));
        }
        Ok(())
    }

    fn finish_end(&mut self, name: &str, end: usize) -> Result<()> {
        let top = self
            .stack
            .last()
            .map(|frame| kind_name(frame.kind))
            .unwrap_or("");
        if top != name && kind_of(name) != Kind::Other {
            return Err(Error::message(format!(
                "DMN end tag `{name}` does not close `{top}`"
            )));
        }
        let closes = self
            .stack
            .last()
            .is_some_and(|frame| kind_name(frame.kind) == name)
            || kind_of(name) == Kind::Other
                && self
                    .stack
                    .last()
                    .is_some_and(|frame| frame.kind == Kind::Other);
        if closes {
            self.finish(end)?;
        }
        Ok(())
    }

    fn append_text(&mut self, text: &str) {
        if let Some(frame) = self.stack.last_mut() {
            if matches!(frame.kind, Kind::Text | Kind::Description) {
                frame.text.push_str(text);
            }
        }
    }

    fn push(&mut self, name: String, start: usize, attrs: BTreeMap<String, String>) -> Result<()> {
        let kind = kind_of(&name);
        if kind == Kind::Definitions && self.title.is_none() {
            self.title = attrs.get("name").cloned();
        }
        let mut frame = Frame::new(kind, start, &attrs);
        if kind == Kind::DecisionTable {
            frame.hit_policy = Some(require_policy(attrs.get("hitPolicy").map(String::as_str))?);
            if let Some(raw) = attrs.get("aggregation") {
                frame.aggregation =
                    Some(Aggregation::parse(raw).ok_or_else(|| {
                        Error::message(format!("unknown DMN aggregation `{raw}`"))
                    })?);
            }
        }
        if kind == Kind::Decision {
            self.decision_count += 1;
            if frame.id.is_empty() {
                frame.id = format!("decision-{}", self.decision_count);
            }
        }
        self.stack.push(frame);
        Ok(())
    }

    fn finish(&mut self, end: usize) -> Result<()> {
        let Some(frame) = self.stack.pop() else {
            return Err(Error::message("DMN file has an extra end tag"));
        };
        let span = self.span(frame.start, end)?;
        match frame.kind {
            Kind::Text => {
                if let Some(parent) = self.stack.last_mut() {
                    parent.expr = frame.text;
                }
            }
            Kind::Description => {
                let description = frame.text.trim().to_string();
                if let Some(parent) = self.stack.last_mut() {
                    if matches!(parent.kind, Kind::Decision | Kind::Rule) && !description.is_empty()
                    {
                        parent.description = Some(description);
                    }
                }
            }
            Kind::InputExpression => {
                if let Some(parent) = self.stack.last_mut() {
                    if parent.kind == Kind::Input {
                        if parent.type_ref.is_empty() {
                            parent.type_ref = frame.type_ref;
                        }
                        if parent.name.is_empty() {
                            parent.name = frame.expr.trim().to_string();
                        }
                    }
                }
            }
            Kind::InputEntry => {
                let cell = cell_from(frame, span);
                if let Some(parent) = self.stack.last_mut() {
                    if parent.kind == Kind::Rule {
                        parent.input_cells.push(cell);
                    }
                }
            }
            Kind::OutputEntry => {
                let cell = cell_from(frame, span);
                if let Some(parent) = self.stack.last_mut() {
                    if parent.kind == Kind::Rule {
                        parent.output_cells.push(cell);
                    }
                }
            }
            Kind::AnnotationEntry => {
                let note = frame.expr.trim().to_string();
                if let Some(parent) = self.stack.last_mut() {
                    if parent.kind == Kind::Rule && !note.is_empty() {
                        parent.annotations.push(note);
                    }
                }
            }
            Kind::Input => {
                let column = column_from(&frame, span);
                if let Some(parent) = self.stack.last_mut() {
                    if parent.kind == Kind::DecisionTable {
                        parent.inputs.push(column);
                    }
                }
            }
            Kind::Output => {
                let column = column_from(&frame, span);
                if let Some(parent) = self.stack.last_mut() {
                    if parent.kind == Kind::DecisionTable {
                        parent.outputs.push(column);
                    }
                }
            }
            Kind::Rule => {
                let rule = rule_from(frame, span);
                if let Some(parent) = self.stack.last_mut() {
                    if parent.kind == Kind::DecisionTable {
                        let mut rule = rule;
                        if rule.id.is_empty() {
                            rule.id = format!("rule-{}", parent.rules.len() + 1);
                        }
                        parent.rules.push(rule);
                    }
                }
            }
            Kind::DecisionTable => {
                let table = table_from(frame, span);
                if let Some(parent) = self.stack.last_mut() {
                    if parent.kind == Kind::Decision {
                        if parent.table.is_some() {
                            return Err(Error::message(format!(
                                "decision `{}` has more than one decisionTable",
                                parent.id
                            )));
                        }
                        parent.table = Some(table);
                    }
                }
            }
            Kind::Decision => {
                self.decisions.push(Decision {
                    id: frame.id,
                    name: frame.name,
                    description: frame.description,
                    span,
                    table: frame.table,
                });
            }
            Kind::Definitions | Kind::Other => {}
        }
        Ok(())
    }

    fn span(&self, start: usize, end: usize) -> Result<SourceSpan> {
        if start > end || end > self.text.len() {
            return Err(Error::message(format!(
                "DMN span {start}..{end} is outside the file"
            )));
        }
        let last = if end == start { start } else { end - 1 };
        Ok(SourceSpan {
            start_line: line_of(&self.lines, start),
            end_line: line_of(&self.lines, last),
            sha256: sha256_hex(&self.text.as_bytes()[start..end]),
        })
    }
}

fn cell_from(frame: Frame, span: SourceSpan) -> Cell {
    let raw = frame.expr.trim().to_string();
    Cell {
        id: frame.id,
        expr: parse_unary(&raw),
        raw,
        span,
    }
}

fn column_from(frame: &Frame, span: SourceSpan) -> Column {
    Column {
        id: frame.id.clone(),
        label: frame.label.clone(),
        name: frame.name.clone(),
        type_ref: frame.type_ref.clone(),
        span,
    }
}

fn rule_from(frame: Frame, span: SourceSpan) -> Rule {
    Rule {
        id: frame.id,
        description: frame.description,
        annotations: frame.annotations,
        inputs: frame.input_cells,
        outputs: frame.output_cells,
        span,
    }
}

fn table_from(frame: Frame, span: SourceSpan) -> DecisionTable {
    DecisionTable {
        id: frame.id,
        hit_policy: frame.hit_policy.unwrap_or(HitPolicy::Unique),
        aggregation: frame.aggregation,
        inputs: frame.inputs,
        outputs: frame.outputs,
        rules: frame.rules,
        span,
    }
}

fn attributes(element: &BytesStart<'_>) -> Result<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for attr in element.attributes() {
        let attr = attr.map_err(|err| Error::message(format!("DMN attribute: {err}")))?;
        let key = String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned();
        let value = attr
            .normalized_value(quick_xml::XmlVersion::Explicit1_0)
            .map_err(|err| Error::message(format!("DMN attribute value: {err}")))?
            .into_owned();
        map.insert(key, value);
    }
    Ok(map)
}

fn resolve_entity(name: &str) -> String {
    if let Some(rest) = name.strip_prefix('#') {
        let code = if let Some(hex) = rest.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            rest.parse().ok()
        };
        if let Some(ch) = code.and_then(char::from_u32) {
            return ch.to_string();
        }
    }
    quick_xml::escape::resolve_xml_entity(name)
        .map(str::to_string)
        .unwrap_or_else(|| format!("&{name};"))
}

fn local_name(name: QName<'_>) -> String {
    String::from_utf8_lossy(name.local_name().as_ref()).into_owned()
}

fn kind_of(name: &str) -> Kind {
    match name {
        "definitions" => Kind::Definitions,
        "decision" => Kind::Decision,
        "decisionTable" => Kind::DecisionTable,
        "input" => Kind::Input,
        "inputExpression" => Kind::InputExpression,
        "output" => Kind::Output,
        "rule" => Kind::Rule,
        "inputEntry" => Kind::InputEntry,
        "outputEntry" => Kind::OutputEntry,
        "annotationEntry" => Kind::AnnotationEntry,
        "description" => Kind::Description,
        "text" => Kind::Text,
        _ => Kind::Other,
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Other => "",
        Kind::Definitions => "definitions",
        Kind::Decision => "decision",
        Kind::DecisionTable => "decisionTable",
        Kind::Input => "input",
        Kind::InputExpression => "inputExpression",
        Kind::Output => "output",
        Kind::Rule => "rule",
        Kind::InputEntry => "inputEntry",
        Kind::OutputEntry => "outputEntry",
        Kind::AnnotationEntry => "annotationEntry",
        Kind::Description => "description",
        Kind::Text => "text",
    }
}

fn require_policy(raw: Option<&str>) -> Result<HitPolicy> {
    match raw {
        None => Ok(HitPolicy::Unique),
        Some(raw) => HitPolicy::parse(raw)
            .ok_or_else(|| Error::message(format!("unknown DMN hit policy `{raw}`"))),
    }
}

fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

fn line_of(starts: &[usize], byte: usize) -> u32 {
    let line = match starts.binary_search(&byte) {
        Ok(index) => index + 1,
        Err(index) => index.max(1),
    };
    u32::try_from(line).unwrap_or(u32::MAX)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Num(i128, i128),
    Str(String),
    Bool(bool),
}

impl Value {
    pub fn num(canonical: &str) -> Option<Self> {
        let (negative, digits) = if let Some(rest) = canonical.strip_prefix('-') {
            (true, rest)
        } else {
            (false, canonical)
        };
        let (num, den) = if let Some((whole, frac)) = digits.split_once('.') {
            let scale = 10i128.checked_pow(u32::try_from(frac.len()).ok()?)?;
            let whole: i128 = if whole.is_empty() {
                0
            } else {
                whole.parse().ok()?
            };
            let frac: i128 = frac.parse().ok()?;
            (whole.checked_mul(scale)?.checked_add(frac)?, scale)
        } else {
            (digits.parse().ok()?, 1)
        };
        Some(Self::Num(if negative { -num } else { num }, den))
    }
}

pub fn holds(test: &FeelUnary, value: &Value) -> bool {
    match test {
        FeelUnary::Any => true,
        FeelUnary::Not { test } => !holds(test, value),
        FeelUnary::Bool { value: expected } => matches!(value, Value::Bool(bit) if bit == expected),
        FeelUnary::Str { value: expected } => matches!(value, Value::Str(text) if text == expected),
        FeelUnary::Num { value: expected } => {
            matches!((Value::num(expected), value), (Some(left), right) if num_cmp(&left, right) == Ordering::Equal)
        }
        FeelUnary::Cmp {
            op,
            value: bound,
            numeric,
        } => {
            if !numeric {
                return false;
            }
            let Some(bound) = Value::num(bound) else {
                return false;
            };
            let ordering = num_cmp(value, &bound);
            match op {
                ComparatorKind::Lt => ordering == Ordering::Less,
                ComparatorKind::Le => ordering != Ordering::Greater,
                ComparatorKind::Gt => ordering == Ordering::Greater,
                ComparatorKind::Ge => ordering != Ordering::Less,
                ComparatorKind::Eq => ordering == Ordering::Equal,
                ComparatorKind::Ne => ordering != Ordering::Equal,
            }
        }
        FeelUnary::Interval {
            lo_open,
            lo,
            hi_open,
            hi,
        } => {
            let lo_ok = match lo {
                None => true,
                Some(bound) => bound_holds(*lo_open, true, value, bound),
            };
            let hi_ok = match hi {
                None => true,
                Some(bound) => bound_holds(*hi_open, false, value, bound),
            };
            lo_ok && hi_ok
        }
        FeelUnary::OneOf { tests } => tests.iter().any(|test| holds(test, value)),
        FeelUnary::Raw { .. } => false,
    }
}

fn bound_holds(open: bool, low: bool, value: &Value, bound: &str) -> bool {
    let Some(bound) = Value::num(bound) else {
        return false;
    };
    let ordering = num_cmp(value, &bound);
    if low {
        if open {
            ordering == Ordering::Greater
        } else {
            ordering != Ordering::Less
        }
    } else if open {
        ordering == Ordering::Less
    } else {
        ordering != Ordering::Greater
    }
}

fn num_cmp(left: &Value, right: &Value) -> Ordering {
    match (left, right) {
        (Value::Num(an, ad), Value::Num(bn, bd)) => {
            an.saturating_mul(*bd).cmp(&bn.saturating_mul(*ad))
        }
        _ => Ordering::Less,
    }
}

pub fn matching_ids(table: &DecisionTable, values: &[Value]) -> Vec<String> {
    table
        .rules
        .iter()
        .filter(|rule| rule_matches(rule, values))
        .map(|rule| rule.id.clone())
        .collect()
}

fn rule_matches(rule: &Rule, values: &[Value]) -> bool {
    if rule.inputs.len() != values.len() {
        return false;
    }
    rule.inputs
        .iter()
        .zip(values.iter())
        .all(|(cell, value)| holds(&cell.expr, value))
}

#[cfg(test)]
mod tests {
    use super::{drafts, holds, matching_ids, parse_dmn, parse_unary, FeelUnary, HitPolicy, Value};
    use crate::evidence::sha256_hex;
    use crate::kinds::ComparatorKind;

    #[test]
    fn feel_unary_tests_cover_the_s_feel_subset() {
        assert!(matches!(parse_unary(" - "), FeelUnary::Any));
        assert!(matches!(parse_unary(""), FeelUnary::Any));
        match parse_unary(">= 2.50") {
            FeelUnary::Cmp { op, value, numeric } => {
                assert_eq!(op, ComparatorKind::Ge);
                assert_eq!(value, "2.5");
                assert!(numeric);
            }
            other => panic!("{other:?}"),
        }
        match parse_unary("<= -1") {
            FeelUnary::Cmp { op, value, numeric } => {
                assert_eq!(op, ComparatorKind::Le);
                assert_eq!(value, "-1");
                assert!(numeric);
            }
            other => panic!("{other:?}"),
        }
        match parse_unary("[ 0 .. 100 )") {
            FeelUnary::Interval {
                lo_open,
                lo,
                hi_open,
                hi,
            } => {
                assert!(!lo_open);
                assert_eq!(lo.as_deref(), Some("0"));
                assert!(hi_open);
                assert_eq!(hi.as_deref(), Some("100"));
            }
            other => panic!("{other:?}"),
        }
        match parse_unary("(1..5]") {
            FeelUnary::Interval {
                lo_open, hi_open, ..
            } => {
                assert!(lo_open);
                assert!(!hi_open);
            }
            other => panic!("{other:?}"),
        }
        match parse_unary("[..100]") {
            FeelUnary::Interval { lo, hi, .. } => {
                assert!(lo.is_none());
                assert_eq!(hi.as_deref(), Some("100"));
            }
            other => panic!("{other:?}"),
        }
        match parse_unary("1, 2, 3") {
            FeelUnary::OneOf { tests } => assert_eq!(tests.len(), 3),
            other => panic!("{other:?}"),
        }
        match parse_unary("\"express\", \"standard\"") {
            FeelUnary::OneOf { tests } => {
                assert!(matches!(&tests[0], FeelUnary::Str { value } if value == "express"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            parse_unary("true"),
            FeelUnary::Bool { value: true }
        ));
        assert!(matches!(
            parse_unary("\"a\\\"b\""),
            FeelUnary::Str { value } if value == "a\"b"
        ));
        match parse_unary("not( >= 5 )") {
            FeelUnary::Not { test } => {
                assert!(
                    matches!(test.as_ref(), FeelUnary::Cmp { op: ComparatorKind::Ge, value, .. } if value == "5")
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(holds(&parse_unary("[4..5)"), &Value::num("4").expect("4")));
        assert!(!holds(&parse_unary("[4..5)"), &Value::num("5").expect("5")));
        assert!(holds(&parse_unary("-"), &Value::Bool(false)));
        assert!(!holds(
            &parse_unary("true"),
            &Value::Str("true".to_string())
        ));
    }

    #[test]
    fn dmn_xml_keeps_hit_policy_spans_and_hashes() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<definitions xmlns="https://www.omg.org/spec/DMN/20240513/MODEL/" id="defs" name="Sample" namespace="https://example.test/sample">
  <decision id="d1" name="Route">
    <description>Gap below 2 for premium.</description>
    <decisionTable id="t1" hitPolicy="PRIORITY" aggregation="SUM">
      <input id="in1" label="Acuity">
        <inputExpression id="e1" typeRef="number"><text>acuity</text></inputExpression>
      </input>
      <output id="out1" label="Queue" name="queue" typeRef="string"/>
      <rule id="r-high">
        <inputEntry id="c1"><text>&gt;= 5</text></inputEntry>
        <outputEntry id="c2"><text>"resus"</text></outputEntry>
        <annotationEntry><text>High acuity.</text></annotationEntry>
      </rule>
    </decisionTable>
  </decision>
</definitions>
"#;
        let parsed = parse_dmn(text).expect("dmn");
        assert_eq!(parsed.title.as_deref(), Some("Sample"));
        let decision = &parsed.decisions[0];
        assert_eq!(
            decision.description.as_deref(),
            Some("Gap below 2 for premium.")
        );
        let table = decision.table.as_ref().expect("table");
        assert_eq!(table.hit_policy, HitPolicy::Priority);
        assert_eq!(table.inputs[0].name, "acuity");
        assert_eq!(table.inputs[0].type_ref, "number");
        assert_eq!(table.outputs[0].name, "queue");
        let rule = &table.rules[0];
        assert_eq!(rule.inputs[0].raw, ">= 5");
        assert_eq!(rule.outputs[0].raw, "\"resus\"");
        assert_eq!(rule.annotations, vec!["High acuity.".to_string()]);
        let start = text.find("<rule id=\"r-high\">").expect("rule");
        let end = text[start..].find("</rule>").expect("close") + start + "</rule>".len();
        assert_eq!(rule.span.sha256, sha256_hex(&text.as_bytes()[start..end]));
        let rule_line = text
            .lines()
            .position(|line| line.contains("<rule id=\"r-high\""))
            .expect("rule line") as u32
            + 1;
        assert_eq!(rule.span.start_line, rule_line);
        assert_eq!(table.aggregation, Some(crate::dmn::Aggregation::Sum));
        assert_eq!(parse_dmn(text).unwrap(), parsed);
        let passage = &drafts(&parsed.decisions)[1];
        assert_eq!(passage.text, "r-high: >= 5 => \"resus\"\nHigh acuity.");
        assert!(passage
            .facts
            .iter()
            .any(|fact| fact.comparator == Some(ComparatorKind::Ge) && fact.canonical == "5"));
    }

    #[test]
    fn every_hit_policy_token_parses() {
        for (label, policy) in [
            ("UNIQUE", HitPolicy::Unique),
            ("FIRST", HitPolicy::First),
            ("PRIORITY", HitPolicy::Priority),
            ("ANY", HitPolicy::Any),
            ("COLLECT", HitPolicy::Collect),
            ("RULE ORDER", HitPolicy::RuleOrder),
            ("OUTPUT ORDER", HitPolicy::OutputOrder),
        ] {
            let text = format!(
                r#"<definitions xmlns="https://www.omg.org/spec/DMN/20240513/MODEL/" name="P">
                  <decision id="d" name="D"><decisionTable id="t" hitPolicy="{label}">
                    <rule id="r"><inputEntry><text>-</text></inputEntry></rule>
                  </decisionTable></decision></definitions>"#
            );
            let parsed = parse_dmn(&text).unwrap_or_else(|err| panic!("{label}: {err}"));
            assert_eq!(
                parsed.decisions[0].table.as_ref().unwrap().hit_policy,
                policy
            );
        }
    }

    #[test]
    fn clinic_table_has_an_overlap_and_a_gap() {
        let text = include_str!("../examples/clinic-routing-sla/sources/routing.dmn");
        let parsed = parse_dmn(text).expect("clinic dmn");
        let table = parsed.decisions[0].table.as_ref().expect("table");
        let at = |acuity: &str, premium: bool| {
            matching_ids(table, &[Value::num(acuity).unwrap(), Value::Bool(premium)])
        };
        assert_eq!(
            at("5", true),
            vec!["r-resus".to_string(), "r-premium".to_string()]
        );
        assert_eq!(at("5", false), vec!["r-resus".to_string()]);
        assert_eq!(at("4", true), vec!["r-premium".to_string()]);
        assert_eq!(at("4", false), vec!["r-acute".to_string()]);
        assert_eq!(at("3", true), vec!["r-fast".to_string()]);
        assert_eq!(at("2", false), vec!["r-fast".to_string()]);
        assert_eq!(at("1", false), vec!["r-standard".to_string()]);
        assert!(at("1", true).is_empty());
        assert_eq!(at("6", false), vec!["r-resus".to_string()]);
        let again = drafts(&parsed.decisions);
        assert_eq!(drafts(&parsed.decisions), again);
    }
}
