//! What `audit` and `gate` check about a source that a converter read.
//!
//! A Markdown source is parsed again at every gate, so its manifest cannot drift. A PDF or Office
//! file cannot be: the manifest came from Docling. Two things stand in for the second parse. The
//! converted file is kept beside the manifest and parsed again, and the original is read a second
//! time without the converter and compared with the manifest.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::docling_bridge::parse_converted;
use crate::formalization::Formalization;
use crate::formats::{classify, SourceClass};
use crate::ingest::{ConversionRecord, Manifest};
use crate::second_reading::{self, Comparison, Missing};

#[derive(Debug, Default)]
pub struct Findings {
    pub failures: Vec<String>,
    pub unknowns: Vec<String>,
    /// Missing text that `formalization.yaml` lists under `unread` with a reason.
    pub acknowledged: Vec<String>,
    pub comparison: Option<Comparison>,
}

pub fn check(
    project: &Path,
    form: &Formalization,
    manifest: &Manifest,
    cited: &BTreeSet<String>,
) -> Findings {
    let mut found = Findings::default();
    found.unknowns.extend(silent_pictures(manifest));
    let source = project.join(&form.source);
    let Ok(bytes) = fs::read(&source) else {
        // `validate_formalization` reports a source that is not there.
        return found;
    };
    let comparison = if classify(&source, &bytes) == SourceClass::NeedsDocling {
        let Some(record) = &manifest.conversion else {
            found.failures.push(format!(
                "{} needs a converter, and the manifest does not say which one read it; re-run ingest",
                form.source
            ));
            return found;
        };
        check_saved(project, form, manifest, record, &mut found);
        match second_reading::read(&source, &bytes) {
            Ok(reading) => Some(second_reading::compare(manifest, &reading)),
            Err(reason) => {
                found.unknowns.push(match &record.second_reading {
                    Some(_) => format!(
                        "the second reading of {} is the one ingest recorded, because it could not be repeated here: {reason}",
                        form.source
                    ),
                    None => not_compared(&form.source, &reason),
                });
                record.second_reading.clone()
            }
        }
    } else {
        None
    };
    if let Some(comparison) = &comparison {
        judge(form, comparison, cited, &mut found);
    }
    for entry in &form.unread {
        if entry.reason.trim().is_empty() {
            found
                .failures
                .push(format!("unread `{}` needs a reason", entry.location));
        }
        let missing: BTreeSet<&str> = comparison
            .iter()
            .flat_map(|comparison| &comparison.missing)
            .filter(|item| item.location == entry.location)
            .flat_map(Missing::items)
            .collect();
        for item in &entry.items {
            if !missing.contains(item.as_str()) {
                found.failures.push(format!(
                    "unread `{}` lists {item}, which is not missing there",
                    entry.location
                ));
            }
        }
    }
    found.comparison = comparison;
    found
}

/// The manifest must be what the kept conversion parses to.
fn check_saved(
    project: &Path,
    form: &Formalization,
    manifest: &Manifest,
    record: &ConversionRecord,
    found: &mut Findings,
) {
    let (Some(saved), Some(hash)) = (&record.saved, &record.artifact_hash) else {
        found.unknowns.push(format!(
            "the manifest of {} was not checked against the conversion it came from, because ingest did not keep it; re-run ingest",
            form.source
        ));
        return;
    };
    let folder = project.join(&form.manifest);
    let path = folder.parent().unwrap_or(project).join(saved);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) => {
            found.failures.push(format!(
                "cannot read the kept conversion {}: {err}; re-run ingest",
                path.display()
            ));
            return;
        }
    };
    if crate::formats::raw_hash(&bytes) != *hash {
        found.failures.push(format!(
            "the kept conversion {} is not the file ingest wrote; re-run ingest",
            path.display()
        ));
        return;
    }
    match parse_converted(&manifest.source, &bytes) {
        Ok(fresh) => {
            if fresh.passages != manifest.passages
                || fresh.silent_pictures != manifest.silent_pictures
            {
                found.failures.push(format!(
                    "manifest passages do not match the kept conversion {}; re-run ingest",
                    path.display()
                ));
            }
        }
        Err(err) => found.failures.push(err),
    }
}

fn judge(
    form: &Formalization,
    comparison: &Comparison,
    cited: &BTreeSet<String>,
    found: &mut Findings,
) {
    for item in &comparison.missing {
        let listed: BTreeSet<&str> = form
            .unread
            .iter()
            .filter(|entry| entry.location == item.location)
            .flat_map(|entry| &entry.items)
            .map(String::as_str)
            .collect();
        let rest = item.without(&listed);
        if rest.items().next().is_none() {
            found.acknowledged.push(item.describe());
        } else {
            found.failures.push(format!("unread {}", rest.describe()));
        }
    }
    for item in &comparison.unconfirmed {
        if cited.contains(&item.passage_id) {
            found.unknowns.push(format!(
                "`{}` is cited, and {} in it is not in the second reading ({}); compare it with the original by eye",
                item.passage_id,
                item.numbers.join(", "),
                comparison.tool
            ));
        }
    }
    found.unknowns.extend(no_text(comparison));
}

pub fn not_compared(source: &str, reason: &str) -> String {
    format!("the conversion of {source} was not compared with a second reading: {reason}")
}

pub fn no_text(comparison: &Comparison) -> Option<String> {
    (!comparison.no_text.is_empty()).then(|| {
        format!(
            "{} has no text for {}, so the conversion of those pages was not compared",
            comparison.tool,
            shorten(&comparison.no_text)
        )
    })
}

pub fn silent_pictures(manifest: &Manifest) -> Option<String> {
    let pictures = &manifest.silent_pictures;
    if pictures.is_empty() {
        return None;
    }
    let mut pages: Vec<String> = pictures
        .iter()
        .filter(|page| **page > 0)
        .map(u32::to_string)
        .collect();
    pages.dedup();
    let place = if pages.is_empty() {
        String::new()
    } else {
        format!(" (page {})", shorten(&pages))
    };
    Some(format!(
        "{} without text{place}: anything written inside was not read",
        if pictures.len() == 1 {
            "1 picture".to_string()
        } else {
            format!("{} pictures", pictures.len())
        }
    ))
}

fn shorten(items: &[String]) -> String {
    let more = if items.len() > 10 { ", ..." } else { "" };
    let shown = items.iter().take(10).cloned().collect::<Vec<_>>();
    format!("{}{more}", shown.join(", "))
}
