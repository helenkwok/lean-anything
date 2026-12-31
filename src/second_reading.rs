//! A second reading of a converted source, made without the converter.
//!
//! A quote check compares Lean with the converter's output. It cannot see a clause the converter
//! left out, because nothing in the manifest says the clause existed. This module reads the
//! original file again by a different route, `pdftotext` for a PDF and the file's own XML for
//! Office, OpenDocument, and HTML files, and compares the numbers and the rule words
//! ("must", "not", "except") of the two readings.
//!
//! The second reading is only used to find what is missing. It has no tables, reading order, or
//! headings, so it never supplies passage text.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};

use crate::ingest::{Manifest, Passage, PassageKind};
use crate::kinds::canonical_number;
use crate::records::pdf_text;

/// Words that change what a rule says. English, like the comparator and override scans.
const RULE_WORDS: &[&str] = &[
    "cannot",
    "deemed",
    "exceed",
    "exceeding",
    "exceeds",
    "except",
    "exception",
    "least",
    "less",
    "may",
    "more",
    "most",
    "must",
    "no",
    "not",
    "notwithstanding",
    "only",
    "permitted",
    "prohibited",
    "required",
    "requires",
    "shall",
    "subject",
    "supersede",
    "supersedes",
    "than",
    "unless",
    "until",
    "within",
    "without",
];

/// Largest XML part read from an Office file.
const MAX_PART: u64 = 64 * 1024 * 1024;
const MAX_LINES: usize = 8;
const MAX_LINE_CHARS: usize = 200;

/// Numbers and words, in one pass, so `25 dollars` split over two lines still gives both.
static TOKEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\d[\d,]*(?:\.\d+)?|\p{L}+").expect("token regex"));
static HYPHEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\p{L})[-\u{ad}]\n\s*(\p{Ll})").expect("hyphen regex"));

/// One page of a PDF, or one part of an Office file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub location: String,
    /// 1-based, for a PDF.
    pub page: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub tool: String,
    pub sections: Vec<Section>,
}

/// The outcome of comparing a manifest with a second reading. Saved with the conversion record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comparison {
    pub tool: String,
    /// Numbers and rule words in the second reading, and how many of them the manifest has.
    pub checked: u64,
    pub found: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<Missing>,
    /// Passages with a number that the second reading does not have anywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unconfirmed: Vec<Unconfirmed>,
    /// Pages with no text layer, such as scans. Nothing on them was compared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub no_text: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Missing {
    /// `page 3`, or a part such as `word/footnotes.xml`.
    pub location: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
    /// Lines of the original that hold them.
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unconfirmed {
    pub passage_id: String,
    pub numbers: Vec<String>,
}

impl Missing {
    pub fn items(&self) -> impl Iterator<Item = &str> {
        self.numbers.iter().chain(&self.words).map(String::as_str)
    }

    /// What is still missing once `listed` is accounted for.
    pub fn without(&self, listed: &BTreeSet<&str>) -> Self {
        let rest = |items: &[String]| {
            items
                .iter()
                .filter(|item| !listed.contains(item.as_str()))
                .cloned()
                .collect()
        };
        Self {
            numbers: rest(&self.numbers),
            words: rest(&self.words),
            ..self.clone()
        }
    }

    pub fn describe(&self) -> String {
        let mut what = Vec::new();
        for (items, one, many) in [
            (&self.numbers, "number", "numbers"),
            (&self.words, "rule word", "rule words"),
        ] {
            if !items.is_empty() {
                let distinct: BTreeSet<&str> = items.iter().map(String::as_str).collect();
                let shown = distinct.iter().take(6).copied().collect::<Vec<_>>();
                let more = if distinct.len() > 6 { ", ..." } else { "" };
                let noun = if items.len() == 1 { one } else { many };
                what.push(format!(
                    "{} {noun} ({}{more})",
                    items.len(),
                    shown.join(", ")
                ));
            }
        }
        let line = self.lines.iter().max_by_key(|line| line.len());
        format!(
            "{}: the original has {} that the converted text does not, near \"{}\"",
            self.location,
            what.join(" and "),
            line.map_or("", String::as_str)
        )
    }
}

/// `Err` says why there is no second reading. That is a gap in the check, not a failed one.
pub fn read(path: &Path, bytes: &[u8]) -> Result<Reading, String> {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let reading = match ext.as_str() {
        "pdf" => read_pdf(path)?,
        "docx" | "pptx" | "odt" | "ods" | "odp" => read_package(bytes, &ext)?,
        "html" | "htm" | "xhtml" => Reading {
            tool: "HTML text".to_string(),
            sections: vec![Section {
                location: "page text".to_string(),
                page: None,
                text: html_text(&String::from_utf8_lossy(bytes)),
            }],
        },
        _ => {
            return Err(format!(
                "lean-anything has no second reader for .{ext} files"
            ))
        }
    };
    if reading
        .sections
        .iter()
        .all(|section| is_blank(&section.text))
    {
        return Err(format!("{} found no text, as in a scan", reading.tool));
    }
    Ok(reading)
}

fn is_blank(text: &str) -> bool {
    !text.chars().any(char::is_alphanumeric)
}

fn read_pdf(path: &Path) -> Result<Reading, String> {
    let text = pdf_text(path).map_err(|err| err.to_string())?;
    let text = text.strip_suffix('\u{c}').unwrap_or(&text);
    Ok(Reading {
        tool: "pdftotext".to_string(),
        sections: text
            .split('\u{c}')
            .zip(1u32..)
            .map(|(page_text, page)| Section {
                location: format!("page {page}"),
                page: Some(page),
                text: page_text.to_string(),
            })
            .collect(),
    })
}

fn read_package(bytes: &[u8], ext: &str) -> Result<Reading, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|err| format!("the .{ext} file is not a readable package: {err}"))?;
    let mut names: Vec<String> = archive
        .file_names()
        .filter(|name| is_text_part(name, ext))
        .map(str::to_string)
        .collect();
    names.sort_by_key(|name| (name.len(), name.clone()));
    let mut sections = Vec::new();
    for name in names {
        let mut xml = Vec::new();
        archive
            .by_name(&name)
            .map_err(|err| format!("cannot open {name}: {err}"))?
            .take(MAX_PART)
            .read_to_end(&mut xml)
            .map_err(|err| format!("cannot unpack {name}: {err}"))?;
        let xml = String::from_utf8_lossy(&xml);
        let xml = xml.strip_prefix('\u{feff}').unwrap_or(&xml);
        let document =
            Document::parse(xml).map_err(|err| format!("{name} is not valid XML: {err}"))?;
        let mut text = String::new();
        if name == "styles.xml" {
            // Only page headers and footers. The rest is formatting.
            for node in document.descendants() {
                if matches!(node.tag_name().name(), "header" | "footer") {
                    package_text(node, &mut text);
                }
            }
        } else {
            package_text(document.root_element(), &mut text);
        }
        sections.push(Section {
            location: name,
            page: None,
            text,
        });
    }
    Ok(Reading {
        tool: format!("{ext} package text"),
        sections,
    })
}

fn is_text_part(name: &str, ext: &str) -> bool {
    let part = |prefix: &str| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(".xml"))
            .is_some_and(|rest| rest.chars().all(|ch| ch.is_ascii_digit()))
    };
    match ext {
        "docx" => [
            "word/document",
            "word/header",
            "word/footer",
            "word/footnotes",
            "word/endnotes",
        ]
        .iter()
        .any(|prefix| part(prefix)),
        "pptx" => part("ppt/slides/slide") || part("ppt/notesSlides/notesSlide"),
        "odt" => matches!(name, "content.xml" | "styles.xml"),
        _ => name == "content.xml",
    }
}

/// Text of an Office Open XML or OpenDocument part, one paragraph to a line.
fn package_text(node: Node<'_, '_>, out: &mut String) {
    let name = node.tag_name().name();
    let odf = node
        .tag_name()
        .namespace()
        .is_some_and(|ns| ns.starts_with("urn:oasis:names:tc:opendocument"));
    match name {
        // Text a tracked change removed, and the second copy of a drawing kept for old readers.
        "del" | "moveFrom" | "Fallback" | "tracked-changes" => return,
        // Struck-out words. A converter that keeps them as live text should not be confirmed.
        "r" if is_struck(node) => return,
        // The number of a note, which is not part of the sentence it sits in.
        "note-citation" => return,
        // Slide numbers and dates are filled in by the program that shows the slide.
        "fld" if node.attribute("type").is_some() => return,
        "tab" | "br" | "cr" | "s" | "line-break" => out.push(' '),
        // `w:t`, `a:t`, and `m:t` hold the text. Everything else is structure.
        "t" => {
            out.push_str(node.text().unwrap_or(""));
            return;
        }
        _ => {}
    }
    for child in node.children() {
        if child.is_text() && odf {
            out.push_str(child.text().unwrap_or(""));
        } else if child.is_element() {
            package_text(child, out);
        }
    }
    if matches!(name, "p" | "h" | "tc" | "table-cell") {
        out.push('\n');
    }
}

fn is_struck(run: Node<'_, '_>) -> bool {
    let Some(format) = run.children().find(|node| node.tag_name().name() == "rPr") else {
        return false;
    };
    let attribute = |node: Node<'_, '_>, name: &str| {
        node.attributes()
            .find(|item| item.name() == name)
            .map(|item| item.value().to_string())
    };
    // PowerPoint uses an attribute, Word an element that `w:val` can switch off.
    attribute(format, "strike").is_some_and(|value| value != "noStrike")
        || format.children().any(|node| {
            matches!(node.tag_name().name(), "strike" | "dstrike")
                && !matches!(
                    attribute(node, "val").as_deref(),
                    Some("0" | "false" | "off")
                )
        })
}

/// HTML is rarely valid XML, so this reads tags one at a time.
fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&unescape(&rest[..at]));
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(name) = tag_name(rest) else {
            // A bare `<`, as in `a < b`.
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let tag = rest;
        rest = after_tag(rest);
        let tag = &tag[..tag.len() - rest.len()];
        let hidden = is_hidden(tag)
            || matches!(
                name.as_str(),
                "script" | "style" | "head" | "template" | "del" | "s" | "strike"
            );
        if hidden {
            rest = after_element(rest, &name);
        } else if !is_inline_html(name.trim_start_matches('/')) {
            out.push('\n');
        }
    }
    out.push_str(&unescape(rest));
    out
}

/// `hidden` or `display: none`, which a browser does not show.
fn is_hidden(tag: &str) -> bool {
    static HIDDEN_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\shidden(?:[\s=>/]|$)|style\s*=\s*["'][^"']*display\s*:\s*none"#)
            .expect("hidden regex")
    });
    HIDDEN_RE.is_match(tag)
}

/// The lowercase name after `<`, with its `/` when the tag closes.
fn tag_name(tag: &str) -> Option<String> {
    let body = &tag[1..];
    let (slash, body) = match body.strip_prefix('/') {
        Some(body) => ("/", body),
        None => ("", body),
    };
    let first = body.chars().next()?;
    if !first.is_ascii_alphabetic() && first != '!' && first != '?' {
        return None;
    }
    let name: String = body
        .chars()
        .take_while(|ch| !ch.is_whitespace() && !matches!(ch, '>' | '/'))
        .collect();
    Some(format!("{slash}{}", name.to_ascii_lowercase()))
}

/// Skips to the end of a tag. A `>` inside a quoted attribute does not end it.
fn after_tag(tag: &str) -> &str {
    let mut quote = None;
    for (at, ch) in tag.char_indices() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => {}
            None if ch == '>' => return &tag[at + 1..],
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None => {}
        }
    }
    ""
}

fn after_element<'a>(rest: &'a str, name: &str) -> &'a str {
    let mut from = 0;
    while let Some(at) = rest[from..].find("</") {
        let close = from + at;
        if tag_name(&rest[close..]).is_some_and(|found| found[1..] == *name) {
            return after_tag(&rest[close..]);
        }
        from = close + 2;
    }
    ""
}

fn is_inline_html(name: &str) -> bool {
    matches!(
        name,
        "a" | "abbr"
            | "b"
            | "bdi"
            | "bdo"
            | "big"
            | "cite"
            | "code"
            | "data"
            | "dfn"
            | "em"
            | "font"
            | "i"
            | "ins"
            | "kbd"
            | "mark"
            | "q"
            | "samp"
            | "small"
            | "span"
            | "strong"
            | "sub"
            | "sup"
            | "time"
            | "tt"
            | "u"
            | "var"
            | "wbr"
    )
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| Some((decode_entity(&rest[1..=end])?, end + 2)));
        if let Some((ch, len)) = entity {
            out.push(ch);
            rest = &rest[len..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Only what separates or forms words and numbers. Any other name is left as it is written.
fn decode_entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" | "ensp" | "emsp" | "thinsp" => ' ',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Token {
    Number(String),
    Word(String),
}

/// The tokens that are compared: every number, and every rule word.
fn tokens(text: &str) -> Vec<Token> {
    TOKEN_RE
        .find_iter(text)
        .filter_map(|found| {
            let raw = found.as_str();
            if raw.starts_with(|ch: char| ch.is_numeric()) {
                return Some(Token::Number(canonical_number(raw)));
            }
            let word = raw.to_lowercase();
            RULE_WORDS
                .contains(&word.as_str())
                .then_some(Token::Word(word))
        })
        .collect()
}

fn count(tokens: impl IntoIterator<Item = Token>) -> HashMap<Token, i64> {
    let mut counts = HashMap::new();
    for token in tokens {
        *counts.entry(token).or_insert(0) += 1;
    }
    counts
}

/// All words and numbers, lowercase, with one space between them and at both ends.
fn stream(text: &str) -> String {
    let mut out = String::from(" ");
    for found in TOKEN_RE.find_iter(text) {
        out.push_str(&found.as_str().to_lowercase());
        out.push(' ');
    }
    out
}

struct Place<'a> {
    section: usize,
    line: usize,
    /// The manifest is short of this token on this page too.
    page_short: bool,
    /// The whole line is in the manifest, so this is probably another copy of the token.
    line_known: bool,
    text: &'a str,
}

pub fn compare(manifest: &Manifest, reading: &Reading) -> Comparison {
    // A table passage repeats its cells, and would hide a cell that is missing elsewhere.
    let passages: Vec<&Passage> = manifest
        .passages
        .iter()
        .filter(|passage| passage.kind != PassageKind::Table)
        .collect();
    let have = count(passages.iter().flat_map(|passage| tokens(&passage.text)));
    let sections: Vec<String> = reading
        .sections
        .iter()
        .map(|section| HYPHEN_RE.replace_all(&section.text, "$1$2").into_owned())
        .collect();
    let want = count(sections.iter().flat_map(|text| tokens(text)));

    let mut result = Comparison {
        tool: reading.tool.clone(),
        checked: want.values().sum::<i64>().unsigned_abs(),
        ..Comparison::default()
    };
    let mut short: BTreeMap<Token, i64> = BTreeMap::new();
    for (token, wanted) in &want {
        let missing = wanted - have.get(token).copied().unwrap_or(0);
        if missing > 0 {
            short.insert(token.clone(), missing);
        }
    }
    result.found = result.checked - short.values().sum::<i64>().unsigned_abs();
    result.missing = locate(&short, reading, &sections, &passages);
    result.unconfirmed = passages
        .iter()
        .filter_map(|passage| {
            let mut numbers: Vec<String> = tokens(&passage.text)
                .into_iter()
                .filter(|token| !want.contains_key(token))
                .filter_map(|token| match token {
                    Token::Number(number) => Some(number),
                    Token::Word(_) => None,
                })
                .collect();
            numbers.dedup();
            (!numbers.is_empty()).then(|| Unconfirmed {
                passage_id: passage.id.clone(),
                numbers,
            })
        })
        .collect();
    result.no_text = reading
        .sections
        .iter()
        .filter(|section| section.page.is_some() && is_blank(&section.text))
        .map(|section| section.location.clone())
        .collect();
    result
}

/// Which copy of a token is the missing one cannot be known when others are present. Prefer a
/// page that is short of it, then a line that is not in the manifest as a whole.
fn locate(
    short: &BTreeMap<Token, i64>,
    reading: &Reading,
    sections: &[String],
    passages: &[&Passage],
) -> Vec<Missing> {
    if short.is_empty() {
        return Vec::new();
    }
    let known = stream(
        &passages
            .iter()
            .map(|passage| passage.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let mut places: BTreeMap<&Token, Vec<Place<'_>>> = BTreeMap::new();
    for (index, text) in sections.iter().enumerate() {
        let page_short: HashSet<Token> =
            reading.sections[index]
                .page
                .map_or_else(HashSet::new, |page| {
                    let on_page = count(
                        passages
                            .iter()
                            .filter(|passage| passage.pages.contains(&page))
                            .flat_map(|passage| tokens(&passage.text)),
                    );
                    count(tokens(text))
                        .into_iter()
                        .filter(|(token, wanted)| {
                            *wanted > on_page.get(token).copied().unwrap_or(0)
                        })
                        .map(|(token, _)| token)
                        .collect()
                });
        for (line_no, line) in text.lines().enumerate() {
            let mut line_known = None;
            for token in tokens(line) {
                let Some((token, _)) = short.get_key_value(&token) else {
                    continue;
                };
                places.entry(token).or_default().push(Place {
                    section: index,
                    line: line_no,
                    page_short: page_short.contains(token),
                    line_known: *line_known.get_or_insert_with(|| known.contains(&stream(line))),
                    text: line,
                });
            }
        }
    }
    let mut found: BTreeMap<usize, (Vec<&Token>, BTreeMap<usize, &str>)> = BTreeMap::new();
    for (token, mut candidates) in places {
        candidates.sort_by_key(|place| (!place.page_short, place.line_known));
        let wanted = usize::try_from(short[token]).unwrap_or(0);
        for place in candidates.into_iter().take(wanted) {
            let entry = found.entry(place.section).or_default();
            entry.0.push(token);
            entry.1.insert(place.line, place.text);
        }
    }
    found
        .into_iter()
        .map(|(section, (tokens, lines))| {
            let mut numbers = Vec::new();
            let mut words = Vec::new();
            for token in tokens {
                match token {
                    Token::Number(number) => numbers.push(number.clone()),
                    Token::Word(word) => words.push(word.clone()),
                }
            }
            Missing {
                location: reading.sections[section].location.clone(),
                numbers,
                words,
                lines: lines
                    .into_values()
                    .take(MAX_LINES)
                    .map(|line| line.trim().chars().take(MAX_LINE_CHARS).collect())
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{compare, html_text, package_text, read, Reading, Section};
    use crate::doclang;
    use std::path::Path;

    fn pages(texts: &[&str]) -> Reading {
        Reading {
            tool: "pdftotext".to_string(),
            sections: texts
                .iter()
                .zip(1u32..)
                .map(|(text, page)| Section {
                    location: format!("page {page}"),
                    page: Some(page),
                    text: (*text).to_string(),
                })
                .collect(),
        }
    }

    fn manifest(body: &str) -> crate::ingest::Manifest {
        doclang::parse("x.pdf", &format!("<doclang>{body}</doclang>")).expect("doclang")
    }

    #[test]
    fn a_dropped_clause_is_named_with_its_page() {
        let original = pages(&[
            "A meal must not\nexceed 75 dollars.\n1",
            "Claims after 30 days are void, except for tips.\nA fee of 75 dollars applies.\n2",
        ]);
        let kept = manifest(
            "<text>A meal must not exceed 75 dollars.</text><page_footer>1</page_footer>\
             <page_break/><text>A fee of 75 dollars applies.</text><page_footer>2</page_footer>",
        );
        let result = compare(&kept, &original);
        assert_eq!((result.checked, result.found), (9, 7));
        assert_eq!(result.missing.len(), 1);
        let missing = &result.missing[0];
        assert_eq!(missing.location, "page 2");
        assert_eq!(missing.numbers, ["30"]);
        assert_eq!(missing.words, ["except"]);
        assert_eq!(
            missing.lines,
            ["Claims after 30 days are void, except for tips."]
        );
        assert_eq!(
            missing.describe(),
            "page 2: the original has 1 number (30) and 1 rule word (except) that the converted text does not, near \"Claims after 30 days are void, except for tips.\""
        );
    }

    #[test]
    fn the_missing_copy_of_a_repeated_number_is_found_on_its_page() {
        let original = pages(&["Hotel: 200 dollars", "Taxi: 200 dollars"]);
        let kept = manifest("<text>Hotel: 200 dollars</text><page_break/><text>Taxi</text>");
        let result = compare(&kept, &original);
        assert_eq!(result.missing.len(), 1);
        assert_eq!(result.missing[0].location, "page 2");
        // The table passage repeats its cells, and must not stand in for a lost copy.
        let original = pages(&["200 dollars\nLater: 200 dollars"]);
        let kept = manifest("<table><fcel/>200 dollars<nl/></table>");
        assert_eq!(compare(&kept, &original).missing.len(), 1);
    }

    #[test]
    fn line_breaks_punctuation_and_number_style_are_not_differences() {
        let original = pages(&["The limit is $5,000.00, notwith-\nstanding clause 2."]);
        let kept = manifest("<text>The limit is $5000, notwithstanding clause 2.</text>");
        let result = compare(&kept, &original);
        assert_eq!(result.found, result.checked);
        assert!(result.missing.is_empty() && result.unconfirmed.is_empty());
    }

    #[test]
    fn a_number_only_the_converter_saw_is_reported() {
        let original = pages(&["The cap is 25 dollars.", ""]);
        let kept = manifest("<text>The cap is 25 dollars.</text><text>The cap is 250.</text>");
        let result = compare(&kept, &original);
        assert!(result.missing.is_empty());
        assert_eq!(result.unconfirmed.len(), 1);
        assert_eq!(result.unconfirmed[0].numbers, ["250"]);
        assert_eq!(result.no_text, ["page 2"]);
    }

    #[test]
    fn office_text_leaves_out_what_is_deleted_and_keeps_the_rest() {
        let read = |xml: &str| {
            let xml = format!(
                "<w:body xmlns:w='w' xmlns:a='a' xmlns:mc='mc' xmlns:text='urn:oasis:names:tc:opendocument:xmlns:text:1.0'>{xml}</w:body>"
            );
            let mut out = String::new();
            package_text(
                roxmltree::Document::parse(&xml).unwrap().root_element(),
                &mut out,
            );
            out.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        assert_eq!(
            read(
                "<w:p><w:r><w:t>The cap is </w:t></w:r><w:del><w:r><w:delText>500</w:delText></w:r></w:del>\
                 <w:ins><w:r><w:t>700</w:t></w:r></w:ins><w:r><w:rPr><w:strike/></w:rPr><w:t>9</w:t></w:r>\
                 <w:r><w:rPr><w:strike w:val='0'/></w:rPr><w:t> dollars</w:t></w:r></w:p>"
            ),
            "The cap is 700 dollars"
        );
        assert_eq!(
            read(
                "<mc:AlternateContent><mc:Choice><w:p><w:r><w:t>Box 4</w:t></w:r></w:p></mc:Choice>\
                 <mc:Fallback><w:p><w:r><w:t>Box 4</w:t></w:r></w:p></mc:Fallback></mc:AlternateContent>\
                 <a:p><a:r><a:rPr strike='sngStrike'/><a:t>8</a:t></a:r><a:fld type='slidenum'><a:t>3</a:t></a:fld></a:p>"
            ),
            "Box 4"
        );
        assert_eq!(
            read("<text:p>Pay<text:s/>20 <text:span>dollars</text:span></text:p><text:p>Now</text:p>"),
            "Pay 20 dollars Now"
        );
    }

    #[test]
    fn html_text_is_what_a_browser_shows() {
        let html = "<head><title>9</title></head><p title=\"a > 8\">Up to &euro;5 &amp; <b>no</b>t &#54;<!-- 7 --></p>\
                    <script>if (1 < 2) {}</script><p>a < 3</p><del>4</del><p hidden>10</p>\
                    <p style='color:red; display: none'>11</p><td>12</td><td>13</td>";
        let text = html_text(html);
        assert_eq!(
            text.split_whitespace().collect::<Vec<_>>().join(" "),
            "Up to &euro;5 & not 6 a < 3 12 13"
        );
        assert_eq!(html_text("a <b"), "a ");
        assert_eq!(html_text("1 & 2 &bogus; <"), "1 & 2 &bogus; <");
    }

    #[test]
    fn formats_without_a_second_reader_say_so() {
        let reason = read(Path::new("a.xlsx"), b"PK").unwrap_err();
        assert!(reason.contains(".xlsx"), "{reason}");
        assert!(read(Path::new("a.docx"), b"not a zip").is_err());
        assert!(read(Path::new("a.html"), b"<img src=x>")
            .unwrap_err()
            .contains("no text"));
    }
}
