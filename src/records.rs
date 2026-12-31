//! Rule records read out of a compiled project, and their quotes against the source documents.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::evidence::sha256_hex;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Record {
    pub doc: String,
    pub id: String,
    /// 1-based. 0 means the record cites the document as a whole, such as a note without pages.
    pub page: u64,
    pub quote: String,
    #[serde(default)]
    pub module: String,
}

impl Record {
    fn name(&self) -> String {
        format!("{} ({}, {})", self.id, self.doc, self.module)
    }
}

/// The same record often sits in several lists; keep one of each.
pub fn distinct(mut all: Vec<Record>) -> Vec<Record> {
    all.sort();
    all.dedup_by(|a, b| (&a.doc, &a.id, a.page, &a.quote) == (&b.doc, &b.id, b.page, &b.quote));
    all
}

pub fn problems(all: &[Record]) -> Vec<String> {
    let mut out = Vec::new();
    for record in all {
        let name = record.name();
        if record.quote.trim().is_empty() {
            out.push(format!("{name} has no quote"));
        }
        if record.doc.trim().is_empty() {
            out.push(format!("{name} names no document"));
        }
    }
    out
}

/// Records that share an id and document but not their page or quote. A project may do this on
/// purpose, for example one variant per reading of an ambiguous clause, so it is not an error.
pub fn repeated(all: &[Record]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    all.iter()
        .filter(|record| !seen.insert((&record.doc, &record.id)))
        .map(Record::name)
        .collect()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceList {
    sources: Vec<Source>,
    /// Characters to swap before comparing, for fonts whose text extraction is wrong.
    #[serde(default)]
    replace: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    doc: String,
    file: PathBuf,
    sha256: String,
    /// `page` (default) or `line`: what a record's page number counts.
    #[serde(default)]
    unit: Unit,
}

#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Unit {
    #[default]
    Page,
    Line,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct QuoteOutcome {
    pub matched: usize,
    pub failures: Vec<String>,
    /// Documents that records cite and the source list does not mention.
    pub uncovered: Vec<String>,
}

pub fn check_quotes(all: &[Record], list: &Path) -> Result<QuoteOutcome> {
    let text = fs::read_to_string(list)
        .map_err(|err| Error::message(format!("cannot read {}: {err}", list.display())))?;
    let list_file: SourceList = serde_yaml::from_str(&text)?;
    let base = list.parent().unwrap_or(Path::new("."));
    let cited: BTreeSet<&str> = all.iter().map(|record| record.doc.as_str()).collect();
    let mut outcome = QuoteOutcome::default();
    let mut texts: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut listed = BTreeSet::new();
    for source in &list_file.sources {
        listed.insert(source.doc.as_str());
        if !cited.contains(source.doc.as_str()) {
            continue;
        }
        let path = base.join(&source.file);
        let bytes = fs::read(&path)
            .map_err(|err| Error::message(format!("cannot read {}: {err}", path.display())))?;
        let hash = sha256_hex(&bytes);
        if hash != source.sha256.to_lowercase() {
            outcome.failures.push(format!(
                "{}: {} has sha256 {hash}, not the pinned one",
                source.doc,
                path.display()
            ));
            continue;
        }
        let raw = extract(&path, bytes)?;
        let separator = match source.unit {
            Unit::Page => '\u{c}',
            Unit::Line => '\n',
        };
        // Index 0 is the whole document, so a record's page number is its index.
        let mut units = vec![normalize(&raw.replace('\u{c}', "\n"), &list_file.replace)];
        units.extend(
            raw.split(separator)
                .map(|part| normalize(part, &list_file.replace)),
        );
        texts.insert(&source.doc, units);
    }
    for record in all {
        let Some(units) = texts.get(record.doc.as_str()) else {
            continue;
        };
        let quote = normalize(&record.quote, &list_file.replace);
        let unit = usize::try_from(record.page)
            .ok()
            .and_then(|page| units.get(page));
        if !quote.is_empty() && unit.is_some_and(|text| text.contains(&quote)) {
            outcome.matched += 1;
        } else {
            let elsewhere: Vec<String> = units
                .iter()
                .enumerate()
                .skip(1)
                .filter(|(_, text)| !quote.is_empty() && text.contains(&quote))
                .map(|(page, _)| page.to_string())
                .take(3)
                .collect();
            outcome.failures.push(format!(
                "{} is not on {} {}{}",
                record.id,
                record.doc,
                record.page,
                if elsewhere.is_empty() {
                    String::new()
                } else {
                    format!(" (it is on {})", elsewhere.join(", "))
                }
            ));
        }
    }
    outcome.uncovered = cited
        .difference(&listed)
        .map(|doc| (*doc).to_string())
        .collect();
    Ok(outcome)
}

fn extract(path: &Path, bytes: Vec<u8>) -> Result<String> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        return pdf_text(path);
    }
    String::from_utf8(bytes)
        .map_err(|_| Error::message(format!("{} is not UTF-8 text", path.display())))
}

/// The text layer of a PDF, with a form feed after each page.
pub(crate) fn pdf_text(path: &Path) -> Result<String> {
    let run = Command::new("pdftotext")
        .arg(path)
        .arg("-")
        .output()
        .map_err(|err| Error::message(format!("a PDF source needs `pdftotext`: {err}")))?;
    if !run.status.success() {
        return Err(Error::message(format!(
            "pdftotext failed on {}: {}",
            path.display(),
            String::from_utf8_lossy(&run.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&run.stdout).into_owned())
}

/// Quotation marks, soft hyphens and line breaks differ between a PDF and a quote of it.
fn normalize(text: &str, replace: &BTreeMap<String, String>) -> String {
    let mut text = text
        .replace(['\u{2018}', '\u{2019}'], "'")
        .replace(['\u{201c}', '\u{201d}'], "\"")
        .replace(['\u{ad}', '\u{feff}'], "");
    for (from, to) in replace {
        text = text.replace(from, to);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, page: u64, quote: &str) -> Record {
        Record {
            doc: "fees".into(),
            id: id.into(),
            page,
            quote: quote.into(),
            module: "Demo".into(),
        }
    }

    #[test]
    fn records_are_deduplicated_and_contradictions_reported() {
        let all = distinct(vec![
            record("A", 1, "x"),
            record("A", 1, "x"),
            record("B", 0, " "),
        ]);
        assert_eq!(all.len(), 2);
        assert_eq!(problems(&all), ["B (fees, Demo) has no quote"]);
        let variants = [record("A", 1, "x"), record("A", 2, "x")];
        assert!(problems(&variants).is_empty());
        assert_eq!(repeated(&variants), ["A (fees, Demo)"]);
    }

    #[test]
    fn quotes_are_found_on_their_own_page_only() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/lake/records/app/sources/sources.yaml");
        let good = record("FEE-1", 3, "A fee over 25 dollars needs a receipt.");
        let outcome = check_quotes(std::slice::from_ref(&good), &fixture).unwrap();
        assert_eq!((outcome.matched, outcome.failures.len()), (1, 0));
        let moved = Record {
            page: 4,
            ..good.clone()
        };
        let outcome = check_quotes(&[moved], &fixture).unwrap();
        assert!(outcome.failures[0].contains("it is on 3"), "{outcome:?}");
        let whole = |quote: &str| Record {
            page: 0,
            quote: quote.into(),
            ..good.clone()
        };
        let outcome =
            check_quotes(&[whole(&good.quote), whole("No such text.")], &fixture).unwrap();
        assert_eq!((outcome.matched, outcome.failures.len()), (1, 1));
        let altered = Record {
            quote: "A fee over 26 dollars needs a receipt.".into(),
            ..good.clone()
        };
        assert_eq!(check_quotes(&[altered], &fixture).unwrap().matched, 0);
        let other = Record {
            doc: "unlisted".into(),
            ..good
        };
        assert_eq!(
            check_quotes(&[other], &fixture).unwrap().uncovered,
            ["unlisted"]
        );
    }
}
