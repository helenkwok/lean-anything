use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::kinds::{canonical_number, ComparatorKind, OverrideKind};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Located {
    pub file: String,
    pub line: u32,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleDecl {
    pub name: String,
    pub qualified: String,
    pub id: String,
    pub fidelity: Option<String>,
    pub passage_id: Option<String>,
    pub quotes: Vec<String>,
    pub content_hash: Option<String>,
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WitnessDecl {
    pub name: String,
    pub qualified: String,
    pub rule_id: String,
    pub vacuous: bool,
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedDecl {
    pub name: String,
    pub qualified: String,
    pub passage_id: Option<String>,
    pub quotes: Vec<String>,
    pub content_hash: Option<String>,
    pub file: String,
    pub line: u32,
    pub vacuous: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFacts {
    pub quantities: BTreeSet<String>,
    pub pairs: BTreeSet<(ComparatorKind, String)>,
    pub overrides: BTreeMap<OverrideKind, u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectScan {
    pub sorry: Vec<Located>,
    pub admit: Vec<Located>,
    pub axioms: Vec<Located>,
    pub rules: Vec<RuleDecl>,
    pub witnesses: Vec<WitnessDecl>,
    pub theorems: Vec<NamedDecl>,
    pub boundary_suites: Vec<NamedDecl>,
    pub conflicts: Vec<NamedDecl>,
    pub gaps: Vec<NamedDecl>,
    pub counterexamples: Vec<NamedDecl>,
    pub cross_ref_faults: Vec<NamedDecl>,
    pub circular_definitions: Vec<NamedDecl>,
    pub completeness_checks: Vec<NamedDecl>,
    pub in_force_traces: Vec<NamedDecl>,
    pub axiom_constants: Vec<String>,
    pub model: ModelFacts,
}

static LEAN_NUMBER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\d+(?:\.\d+)?").expect("lean number"));

pub fn scan_sources(files: &[(String, String)]) -> ProjectScan {
    let mut scan = ProjectScan {
        sorry: Vec::new(),
        admit: Vec::new(),
        axioms: Vec::new(),
        rules: Vec::new(),
        witnesses: Vec::new(),
        theorems: Vec::new(),
        boundary_suites: Vec::new(),
        conflicts: Vec::new(),
        gaps: Vec::new(),
        counterexamples: Vec::new(),
        cross_ref_faults: Vec::new(),
        circular_definitions: Vec::new(),
        completeness_checks: Vec::new(),
        in_force_traces: Vec::new(),
        axiom_constants: Vec::new(),
        model: ModelFacts {
            quantities: BTreeSet::new(),
            pairs: BTreeSet::new(),
            overrides: BTreeMap::new(),
        },
    };
    for (file, source) in files {
        scan_forbidden(file, source, &mut scan);
        scan_declarations(file, source, &mut scan);
        scan_model(source, &mut scan.model);
    }
    scan.axiom_constants.sort();
    scan.axiom_constants.dedup();
    scan
}

fn scan_forbidden(file: &str, source: &str, scan: &mut ProjectScan) {
    let chars: Vec<char> = source.chars().collect();
    let mut index = 0usize;
    let mut line = 1u32;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\n' {
            line += 1;
            index += 1;
            continue;
        }
        let next = chars.get(index + 1).copied();
        if ch == '-' && next == Some('-') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if ch == '/' && next == Some('-') {
            index += 2;
            let mut depth = 1i32;
            while index < chars.len() && depth > 0 {
                if chars[index] == '\n' {
                    line += 1;
                    index += 1;
                    continue;
                }
                if chars[index] == '/' && chars.get(index + 1) == Some(&'-') {
                    depth += 1;
                    index += 2;
                    continue;
                }
                if chars[index] == '-' && chars.get(index + 1) == Some(&'/') {
                    depth -= 1;
                    index += 2;
                    continue;
                }
                index += 1;
            }
            continue;
        }
        if ch == '"' {
            index += 1;
            while index < chars.len() {
                if chars[index] == '\n' {
                    line += 1;
                    index += 1;
                    continue;
                }
                if chars[index] == '\\' {
                    index += 1;
                    if index < chars.len() {
                        if chars[index] == '\n' {
                            line += 1;
                        }
                        index += 1;
                    }
                    continue;
                }
                if chars[index] == '"' {
                    index += 1;
                    break;
                }
                index += 1;
            }
            continue;
        }
        if ch == '«' {
            let start = index;
            index += 1;
            while index < chars.len() && chars[index] != '»' && chars[index] != '\n' {
                index += 1;
            }
            if chars.get(index) == Some(&'»') {
                let name: String = chars[start + 1..index].iter().collect();
                index += 1;
                if matches!(name.as_str(), "sorry" | "admit" | "axiom") {
                    push_forbidden(file, source, line, &name, scan);
                }
            }
            continue;
        }
        if is_ident_start(ch) {
            let start = index;
            index += 1;
            while index < chars.len() && is_ident_continue(chars[index]) {
                index += 1;
            }
            let ident: String = chars[start..index].iter().collect();
            let preceded_by_dot = start > 0 && chars[start - 1] == '.';
            match ident.as_str() {
                "sorry" | "admit" => push_forbidden(file, source, line, &ident, scan),
                "axiom" if !preceded_by_dot => push_forbidden(file, source, line, &ident, scan),
                _ => {}
            }
            continue;
        }
        index += 1;
    }
}

fn push_forbidden(file: &str, source: &str, line: u32, kind: &str, scan: &mut ProjectScan) {
    let excerpt = source
        .lines()
        .nth(usize::try_from(line - 1).unwrap_or(0))
        .unwrap_or("")
        .trim()
        .to_string();
    let located = Located {
        file: file.to_string(),
        line,
        excerpt,
    };
    match kind {
        "sorry" => scan.sorry.push(located),
        "admit" => scan.admit.push(located),
        "axiom" => scan.axioms.push(located),
        _ => {}
    }
}

fn is_ident_start(ch: char) -> bool {
    ch == '_' || ch.is_ascii_alphabetic()
}

fn is_ident_continue(ch: char) -> bool {
    ch == '_' || ch == '\'' || ch.is_ascii_alphanumeric()
}

#[derive(Clone, Copy)]
enum FrameKind {
    Namespace,
    Section,
}

fn scan_declarations(file: &str, source: &str, scan: &mut ProjectScan) {
    let lines: Vec<&str> = source.lines().collect();
    let mut index = 0usize;
    let mut namespaces: Vec<String> = Vec::new();
    let mut frames: Vec<FrameKind> = Vec::new();
    while index < lines.len() {
        let line = lines[index];
        let line_no = u32::try_from(index + 1).unwrap_or(u32::MAX);
        if let Some(name) = namespace_name(line) {
            namespaces.push(name);
            frames.push(FrameKind::Namespace);
            index += 1;
            continue;
        }
        if is_section(line) {
            frames.push(FrameKind::Section);
            index += 1;
            continue;
        }
        if is_end(line) {
            if let Some(FrameKind::Namespace) = frames.pop() {
                namespaces.pop();
            }
            index += 1;
            continue;
        }
        if let Some((keyword, name)) = decl_name(line) {
            let mut end = index + 1;
            while end < lines.len()
                && namespace_name(lines[end]).is_none()
                && !is_section(lines[end])
                && !is_end(lines[end])
                && decl_name(lines[end]).is_none()
            {
                end += 1;
            }
            let block = lines[index..end].join("\n");
            let qualified = qualify(&namespaces, &name);
            classify_decl(file, line_no, &keyword, &name, &qualified, &block, scan);
            index = end;
            continue;
        }
        index += 1;
    }
}

fn namespace_name(line: &str) -> Option<String> {
    let rest = line.strip_prefix("namespace ")?;
    let name = rest.split_whitespace().next()?;
    if line.starts_with(' ') || line.starts_with('\t') {
        return None;
    }
    Some(name.to_string())
}

fn is_section(line: &str) -> bool {
    let trimmed = line.trim_end();
    trimmed == "section" || trimmed.starts_with("section ")
}

fn is_end(line: &str) -> bool {
    if line.starts_with(' ') || line.starts_with('\t') {
        return false;
    }
    let trimmed = line.trim_end();
    trimmed == "end" || trimmed.starts_with("end ")
}

fn decl_name(line: &str) -> Option<(String, String)> {
    if line.starts_with(' ') || line.starts_with('\t') || line.is_empty() {
        return None;
    }
    let mut rest = line;
    loop {
        let token = rest.split_whitespace().next()?;
        if matches!(
            token,
            "noncomputable" | "private" | "public" | "protected" | "unsafe" | "scoped" | "local"
        ) {
            rest = rest[token.len()..].trim_start();
            continue;
        }
        if matches!(token, "def" | "theorem" | "abbrev" | "axiom" | "opaque") {
            let after = rest[token.len()..].trim_start();
            let name = after
                .split(|ch: char| ch.is_whitespace() || ch == '(' || ch == '{' || ch == ':')
                .next()?;
            if name.is_empty() {
                return None;
            }
            return Some((token.to_string(), name.to_string()));
        }
        return None;
    }
}

fn qualify(namespaces: &[String], name: &str) -> String {
    if namespaces.is_empty() {
        name.to_string()
    } else {
        format!("{}.{}", namespaces.join("."), name)
    }
}

fn classify_decl(
    file: &str,
    line: u32,
    keyword: &str,
    name: &str,
    qualified: &str,
    block: &str,
    scan: &mut ProjectScan,
) {
    let vacuous = is_vacuous(block);
    if keyword == "theorem" {
        scan.theorems
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    }
    if has_type(block, "Rule") {
        let quotes = string_fields(block, "quote");
        scan.rules.push(RuleDecl {
            name: name.to_string(),
            qualified: qualified.to_string(),
            id: string_fields(block, "id")
                .into_iter()
                .next()
                .unwrap_or_default(),
            fidelity: dot_field(block, "fidelity"),
            passage_id: string_fields(block, "passageId").into_iter().next(),
            content_hash: string_fields(block, "contentHash").into_iter().next(),
            quotes,
            file: file.to_string(),
            line,
        });
    } else if has_type(block, "NonVacuousWitness") {
        let rule_id = string_fields(block, "ruleId")
            .into_iter()
            .next()
            .or_else(|| witness_call_id(block))
            .unwrap_or_default();
        scan.witnesses.push(WitnessDecl {
            name: name.to_string(),
            qualified: qualified.to_string(),
            rule_id,
            vacuous,
            file: file.to_string(),
            line,
        });
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "BoundarySuite") {
        scan.boundary_suites
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "ConflictFinding") {
        scan.conflicts
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "GapFinding") {
        scan.gaps
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "Counterexample") {
        scan.counterexamples
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "DmnBoundary") {
        scan.boundary_suites.push(named(
            file,
            line,
            name,
            qualified,
            block,
            is_trivial_proof(block),
        ));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "DmnOverlap") {
        scan.conflicts.push(named(
            file,
            line,
            name,
            qualified,
            block,
            is_trivial_proof(block),
        ));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "DmnGap") {
        scan.gaps.push(named(
            file,
            line,
            name,
            qualified,
            block,
            is_trivial_proof(block),
        ));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "FaultWitness") {
        scan.cross_ref_faults
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "CircularWitness") {
        scan.circular_definitions
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "CompletenessCheck") {
        scan.completeness_checks
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    } else if has_type(block, "InForceTrace") {
        scan.in_force_traces
            .push(named(file, line, name, qualified, block, vacuous));
        scan.axiom_constants.push(qualified.to_string());
    }
}

pub fn string_literals(source: &str) -> BTreeSet<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut index = 0usize;
    let mut found = BTreeSet::new();
    while index < chars.len() {
        let ch = chars[index];
        let next = chars.get(index + 1).copied();
        if ch == '-' && next == Some('-') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if ch == '/' && next == Some('-') {
            index += 2;
            let mut depth = 1i32;
            while index < chars.len() && depth > 0 {
                if chars[index] == '/' && chars.get(index + 1) == Some(&'-') {
                    depth += 1;
                    index += 2;
                    continue;
                }
                if chars[index] == '-' && chars.get(index + 1) == Some(&'/') {
                    depth -= 1;
                    index += 2;
                    continue;
                }
                index += 1;
            }
            continue;
        }
        if ch == '"' {
            index += 1;
            let mut value = String::new();
            while index < chars.len() {
                if chars[index] == '\\' {
                    index += 1;
                    if let Some(escaped) = chars.get(index).copied() {
                        value.push(match escaped {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            other => other,
                        });
                        index += 1;
                    }
                    continue;
                }
                if chars[index] == '"' {
                    index += 1;
                    break;
                }
                value.push(chars[index]);
                index += 1;
            }
            found.insert(value);
            continue;
        }
        index += 1;
    }
    found
}

fn named(
    file: &str,
    line: u32,
    name: &str,
    qualified: &str,
    block: &str,
    vacuous: bool,
) -> NamedDecl {
    NamedDecl {
        name: name.to_string(),
        qualified: qualified.to_string(),
        passage_id: string_fields(block, "passageId").into_iter().next(),
        quotes: string_fields(block, "quote"),
        content_hash: string_fields(block, "contentHash").into_iter().next(),
        file: file.to_string(),
        line,
        vacuous,
    }
}

fn signature_text(block: &str) -> String {
    let mut lines = Vec::new();
    for line in block.lines() {
        lines.push(line);
        if line.contains(":=") || line.contains(" where") {
            break;
        }
    }
    lines.join(" ")
}

fn has_type(block: &str, ty: &str) -> bool {
    signature_text(block).split(':').skip(1).any(|part| {
        let token = part.split_whitespace().next().unwrap_or("");
        let token = token.trim_matches(|ch: char| matches!(ch, '=' | '{' | '(' | ')' | ','));
        token == ty || token.ends_with(&format!(".{ty}"))
    })
}

fn is_trivial_proof(block: &str) -> bool {
    block.lines().any(|line| {
        let trimmed = line.trim();
        matches!(
            trimmed,
            "trivial" | "by trivial" | "True.intro" | "by True.intro"
        )
    }) || block.contains(":= trivial")
        || block.contains(":= by trivial")
}

fn is_vacuous(block: &str) -> bool {
    let compact: String = block.chars().filter(|ch| !ch.is_whitespace()).collect();
    if compact.contains(".booltrue") && !compact.contains(".cmp") && !compact.contains(".var") {
        return true;
    }
    block.lines().any(|line| {
        let trimmed = line.trim();
        trimmed == "trivial"
            || trimmed == "by trivial"
            || trimmed == "True.intro"
            || trimmed == "by True.intro"
    }) || block.contains(":= trivial")
        || block.contains(":= by trivial")
}

fn witness_call_id(block: &str) -> Option<String> {
    let marker = "witness \"";
    let start = block.find(marker)? + marker.len();
    let rest = &block[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn string_fields(block: &str, field: &str) -> Vec<String> {
    let mut values = Vec::new();
    let pattern = format!("{field} :=");
    let mut rest = block;
    while let Some(pos) = rest.find(&pattern) {
        rest = &rest[pos + pattern.len()..];
        let trimmed = rest.trim_start();
        if let Some(value) = parse_lean_string(trimmed) {
            values.push(value);
        }
    }
    values
}

fn parse_lean_string(text: &str) -> Option<String> {
    let mut chars = text.chars();
    if chars.next() != Some('"') {
        return None;
    }
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some(other) => out.push(other),
                None => break,
            }
            continue;
        }
        if ch == '"' {
            return Some(out);
        }
        out.push(ch);
    }
    None
}

fn dot_field(block: &str, field: &str) -> Option<String> {
    let pattern = format!("{field} :=");
    let pos = block.find(&pattern)?;
    let rest = block[pos + pattern.len()..].trim_start();
    let token = rest.split_whitespace().next().unwrap_or("");
    let token = token.trim_matches(|ch: char| matches!(ch, ',' | '}'));
    let name = token.trim_start_matches('.');
    let name = name.trim_start_matches('«').trim_end_matches('»');
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

pub fn mask_comments_and_strings(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        let next = chars.get(index + 1).copied();
        if ch == '-' && next == Some('-') {
            while index < chars.len() && chars[index] != '\n' {
                out.push(if chars[index] == '\n' { '\n' } else { ' ' });
                index += 1;
            }
            continue;
        }
        if ch == '/' && next == Some('-') {
            out.push(' ');
            out.push(' ');
            index += 2;
            let mut depth = 1i32;
            while index < chars.len() && depth > 0 {
                if chars[index] == '/' && chars.get(index + 1) == Some(&'-') {
                    depth += 1;
                    out.push(' ');
                    out.push(' ');
                    index += 2;
                    continue;
                }
                if chars[index] == '-' && chars.get(index + 1) == Some(&'/') {
                    depth -= 1;
                    out.push(' ');
                    out.push(' ');
                    index += 2;
                    continue;
                }
                out.push(if chars[index] == '\n' { '\n' } else { ' ' });
                index += 1;
            }
            continue;
        }
        if ch == '"' {
            out.push(' ');
            index += 1;
            while index < chars.len() {
                if chars[index] == '\\' {
                    out.push(' ');
                    index += 1;
                    if index < chars.len() {
                        out.push(if chars[index] == '\n' { '\n' } else { ' ' });
                        index += 1;
                    }
                    continue;
                }
                if chars[index] == '"' {
                    out.push(' ');
                    index += 1;
                    break;
                }
                out.push(if chars[index] == '\n' { '\n' } else { ' ' });
                index += 1;
            }
            continue;
        }
        out.push(ch);
        index += 1;
    }
    out
}

fn scan_model(source: &str, model: &mut ModelFacts) {
    let masked = mask_comments_and_strings(source);
    for line in masked.lines() {
        if line.trim_start().starts_with("set_option") {
            continue;
        }
        let numbers: Vec<String> = LEAN_NUMBER_RE
            .find_iter(line)
            .filter(|item| number_boundary(line, item.start(), item.end()))
            .map(|item| canonical_number(item.as_str()))
            .collect();
        for number in &numbers {
            model.quantities.insert(number.clone());
        }
        for kind in comparators_on_line(line) {
            for number in &numbers {
                model.pairs.insert((kind, number.clone()));
            }
        }
    }
    for kind in [
        OverrideKind::SubjectTo,
        OverrideKind::Notwithstanding,
        OverrideKind::Exception,
        OverrideKind::Deeming,
        OverrideKind::Supersedes,
    ] {
        let count = count_token(&masked, kind.lean_token())
            + count_token(&masked, &format!("OverrideKind.{}", kind.as_str()));
        if count > 0 {
            *model.overrides.entry(kind).or_insert(0) += count;
        }
    }
}

fn number_boundary(line: &str, start: usize, end: usize) -> bool {
    let before_ok = start == 0
        || line[..start]
            .chars()
            .next_back()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_');
    let after_ok = end >= line.len()
        || line[end..]
            .chars()
            .next()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_');
    before_ok && after_ok
}

fn comparators_on_line(line: &str) -> Vec<ComparatorKind> {
    let mut kinds = Vec::new();
    for kind in [
        ComparatorKind::Lt,
        ComparatorKind::Le,
        ComparatorKind::Gt,
        ComparatorKind::Ge,
        ComparatorKind::Eq,
        ComparatorKind::Ne,
    ] {
        let dotted = format!(".{}", kind.as_str());
        let qualified = format!("Comparator.{}", kind.as_str());
        if contains_token(line, &dotted) || contains_token(line, &qualified) {
            kinds.push(kind);
        }
    }
    if line.contains('≥') || contains_op(line, ">=") {
        kinds.push(ComparatorKind::Ge);
    }
    if line.contains('≤') || contains_op(line, "<=") {
        kinds.push(ComparatorKind::Le);
    }
    if line.contains('≠') || contains_op(line, "!=") {
        kinds.push(ComparatorKind::Ne);
    }
    if contains_bare_gt(line) {
        kinds.push(ComparatorKind::Gt);
    }
    if contains_bare_lt(line) {
        kinds.push(ComparatorKind::Lt);
    }
    kinds.sort();
    kinds.dedup();
    kinds
}

fn contains_token(line: &str, token: &str) -> bool {
    let mut rest = line;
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
        rest = &rest[pos + 1..];
    }
    false
}

fn contains_op(line: &str, op: &str) -> bool {
    line.contains(op)
}

fn contains_bare_gt(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    for (index, ch) in chars.iter().enumerate() {
        if *ch != '>' {
            continue;
        }
        let prev = index.checked_sub(1).and_then(|pos| chars.get(pos)).copied();
        let next = chars.get(index + 1).copied();
        if prev == Some('-') || next == Some('=') || next == Some('>') {
            continue;
        }
        return true;
    }
    false
}

fn contains_bare_lt(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    for (index, ch) in chars.iter().enumerate() {
        if *ch != '<' {
            continue;
        }
        let prev = index.checked_sub(1).and_then(|pos| chars.get(pos)).copied();
        let next = chars.get(index + 1).copied();
        if prev == Some('<') || next == Some('=') || next == Some('-') {
            continue;
        }
        return true;
    }
    false
}

fn count_token(text: &str, token: &str) -> u32 {
    let mut count = 0u32;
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
            count += 1;
        }
        rest = &rest[pos + token.len()..];
    }
    count
}

#[cfg(test)]
mod tests {
    use super::{mask_comments_and_strings, scan_sources};
    use crate::kinds::{ComparatorKind, OverrideKind};

    #[test]
    fn scanner_ignores_comments_and_strings_and_counts_model_terms() {
        let source = r#"
namespace Sample

-- sorry in a comment is documentation, not a proof hole
def note : String := "sorry axiom 25"

def receiptThreshold : Rule where
  id := "receipt_threshold"
  fidelity := .modeled
  ref := { passageId := "doc/sec-1/cl-1.1", quote := "The fee is 25 dollars.", contentHash := "abc" }
  overrides := [{ kind := .subjectTo, targetRuleId := "other", quote := "subject to review" }]
  amount := some (Amount.ofInt 25)

def receiptThresholdWitness : NonVacuousWitness :=
  witness "receipt_threshold" "26 exceeds 25" (.cmp .gt (.lit (n 26)) (.lit (n 25))) [] (by decide)

theorem hole : True := by
  sorry

axiom invented : True

end Sample
"#;
        let scan = scan_sources(&[("Sample.lean".to_string(), source.to_string())]);
        assert_eq!(scan.sorry.len(), 1);
        assert!(scan.sorry[0].excerpt.contains("sorry"));
        assert_eq!(scan.axioms.len(), 1);
        assert!(scan.admit.is_empty());
        assert_eq!(scan.rules.len(), 1);
        assert_eq!(scan.rules[0].id, "receipt_threshold");
        assert_eq!(
            scan.rules[0].passage_id.as_deref(),
            Some("doc/sec-1/cl-1.1")
        );
        assert_eq!(scan.rules[0].quotes[0], "The fee is 25 dollars.");
        assert_eq!(scan.witnesses.len(), 1);
        assert_eq!(scan.witnesses[0].rule_id, "receipt_threshold");
        assert!(!scan.witnesses[0].vacuous);
        assert!(scan.model.quantities.contains("25"));
        assert!(scan.model.quantities.contains("26"));
        assert!(!scan.model.quantities.contains("abc"));
        assert!(scan
            .model
            .pairs
            .contains(&(ComparatorKind::Gt, "25".to_string())));
        assert_eq!(scan.model.overrides.get(&OverrideKind::SubjectTo), Some(&1));
        assert!(scan
            .axiom_constants
            .iter()
            .any(|name| name == "Sample.hole"));
        assert!(scan
            .axiom_constants
            .iter()
            .any(|name| name == "Sample.receiptThresholdWitness"));
        assert!(scan.cross_ref_faults.is_empty());
        assert!(scan.circular_definitions.is_empty());
        assert!(scan.completeness_checks.is_empty());
        assert!(scan.in_force_traces.is_empty());
    }

    #[test]
    fn scanner_records_cross_ref_and_timeline_witnesses() {
        let source = r#"
namespace Policy

def danglingRef : FaultWitness where
  description := "Every reading of clause 9 fails."
  proved := by decide

def definedInCircle : CircularWitness where
  description := "covered record and retained record define each other."
  noOrder := circular_no_topological_order

def onlyTheseRefs : CompletenessCheck where
  description := "The bad list is exactly the failing citations."
  exact := by decide

def regimeTrace : InForceTrace where
  description := "Quotes and coverage hold on every date."
  citesHold := rules_cite_text_in_force_of_regimes
  coversHold := rules_cover_text_of_regimes

end Policy
"#;
        let scan = scan_sources(&[("Policy.lean".to_string(), source.to_string())]);
        assert_eq!(
            scan.cross_ref_faults
                .iter()
                .map(|item| item.qualified.as_str())
                .collect::<Vec<_>>(),
            vec!["Policy.danglingRef"]
        );
        assert_eq!(
            scan.circular_definitions
                .iter()
                .map(|item| item.qualified.as_str())
                .collect::<Vec<_>>(),
            vec!["Policy.definedInCircle"]
        );
        assert_eq!(
            scan.completeness_checks
                .iter()
                .map(|item| item.qualified.as_str())
                .collect::<Vec<_>>(),
            vec!["Policy.onlyTheseRefs"]
        );
        assert_eq!(
            scan.in_force_traces
                .iter()
                .map(|item| item.qualified.as_str())
                .collect::<Vec<_>>(),
            vec!["Policy.regimeTrace"]
        );
        assert!(scan.rules.is_empty());
        assert!(scan
            .axiom_constants
            .iter()
            .any(|name| name == "Policy.danglingRef"));
    }

    #[test]
    fn mask_preserves_newlines() {
        let masked = mask_comments_and_strings("def x := \"a\nb\"\n-- sorry\naxiom a : True\n");
        assert_eq!(masked.lines().count(), 4);
        assert!(!masked.contains("sorry"));
        assert!(masked.contains("axiom"));
    }
}
