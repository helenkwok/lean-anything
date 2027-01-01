//! `DoclingDocument` JSON ingestion.
//!
//! The shape matches `docling_core` `DoclingDocument`: `schema_name`, a `body`
//! tree of `$ref` pointers, `texts`, `tables`, and `prov` entries with
//! `page_no` plus `bbox` (`l`, `t`, `r`, `b`, `coord_origin`).

use std::collections::HashSet;

use serde_json::Value;

use crate::evidence::sha256_hex;
use crate::ingest::{
    build_passage, normalize_newlines, unique_id, IdStack, Passage, PassageDraft, PassageKind,
};
use crate::location::BBox;
use crate::table::{grid_text, GridCell};
use crate::MANIFEST_SCHEMA;

pub fn is_docling_document(value: &Value) -> bool {
    if value.get("schema_name").and_then(Value::as_str) == Some("DoclingDocument") {
        return true;
    }
    if value.get("schema_name").is_some() {
        return false;
    }
    let body = value.pointer("/body/children").and_then(Value::as_array);
    let texts = value.get("texts").and_then(Value::as_array);
    let version = value.get("version").and_then(Value::as_str);
    body.is_some()
        && texts.is_some()
        && version.is_some()
        && (value.get("tables").is_some()
            || value.get("pictures").is_some()
            || value.get("furniture").is_some())
}

pub fn parse(source_name: &str, original: &str) -> Result<crate::ingest::Manifest, String> {
    let text = normalize_newlines(original);
    let json = text.strip_prefix('\u{feff}').unwrap_or(text.as_str());
    let value: Value = serde_json::from_str(json).map_err(|err| format!("invalid JSON: {err}"))?;
    if !is_docling_document(&value) {
        return Err("JSON is not a DoclingDocument".to_string());
    }
    let line_starts = line_starts(json);
    let mut parser = Parser {
        raw: json,
        line_starts: &line_starts,
        doc: &value,
        passages: Vec::new(),
        ids: IdStack::new(),
        seen: HashSet::new(),
        title: None,
        silent_pictures: Vec::new(),
        depth: 0,
    };
    if let Some(furniture) = value.get("furniture") {
        parser.walk_children(furniture);
    }
    if let Some(body) = value.get("body") {
        parser.walk_children(body);
    }
    for bucket in [
        "texts",
        "tables",
        "pictures",
        "key_value_items",
        "form_items",
    ] {
        if let Some(items) = value.get(bucket).and_then(Value::as_array) {
            for index in 0..items.len() {
                parser.walk_ref(&format!("#/{bucket}/{index}"));
            }
        }
    }
    let title = parser.title.or_else(|| {
        value
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty() && *name != "Untitled")
            .map(str::to_string)
    });
    Ok(crate::ingest::Manifest {
        schema: MANIFEST_SCHEMA.to_string(),
        source: source_name.to_string(),
        source_hash: format!("sha256:{}", sha256_hex(text.as_bytes())),
        title,
        passages: parser.passages,
        format: Some("docling_document".to_string()),
        conversion: None,
        silent_pictures: parser.silent_pictures,
        decisions: Vec::new(),
    })
}

struct Parser<'a> {
    raw: &'a str,
    line_starts: &'a [usize],
    doc: &'a Value,
    passages: Vec<Passage>,
    ids: IdStack,
    seen: HashSet<String>,
    title: Option<String>,
    silent_pictures: Vec<u32>,
    depth: u32,
}

/// A group that contains itself would otherwise never end.
const MAX_DEPTH: u32 = 64;

impl<'a> Parser<'a> {
    fn walk_children(&mut self, node: &Value) {
        let refs = child_refs(node);
        for refr in refs {
            self.walk_ref(&refr);
        }
    }

    fn walk_ref(&mut self, refr: &str) {
        if refr == "#/body" || refr == "#/furniture" {
            let node = self.lookup(refr).cloned();
            if let Some(node) = node {
                self.walk_children(&node);
            }
            return;
        }
        if !self.seen.insert(refr.to_string()) {
            return;
        }
        let Some((bucket, index)) = split_ref(refr) else {
            return;
        };
        let Some(item) = self
            .doc
            .get(bucket)
            .and_then(Value::as_array)
            .and_then(|items| items.get(index))
            .cloned()
        else {
            return;
        };
        match bucket {
            "texts" => {
                self.text_item(&item);
                self.walk_children(&item);
            }
            // One paragraph that Docling cut at every change of formatting.
            "groups" if item.get("label").and_then(Value::as_str) == Some("inline") => {
                let text = self.inline_text(&item);
                if !text.trim().is_empty() {
                    let line = self.line_of_item(&item);
                    let (pages, bbox) = self.inline_provenance(&item);
                    self.emit_simple(PassageKind::Paragraph, "p", text.trim(), line, pages, bbox);
                }
                self.walk_children(&item);
            }
            "tables" => self.table_item(&item),
            "pictures" => {
                self.picture_item(&item);
                self.walk_children(&item);
            }
            "groups" => self.walk_children(&item),
            "key_value_items" | "form_items" => self.kv_item(&item),
            _ => self.walk_children(&item),
        }
    }

    fn lookup(&self, refr: &str) -> Option<&Value> {
        let rest = refr.trim_start_matches("#/");
        self.doc.pointer(&format!("/{rest}"))
    }

    fn item(&self, refr: &str) -> Option<&'a Value> {
        let (bucket, index) = split_ref(refr)?;
        self.doc.get(bucket)?.as_array()?.get(index)
    }

    /// The text of an inline group, whose runs carry their own spaces. The runs are marked as
    /// read, so they do not come back as passages of a few words each.
    fn inline_text(&mut self, group: &Value) -> String {
        let mut out = String::new();
        for refr in child_refs(group) {
            let Some(child) = self.item(&refr) else {
                continue;
            };
            let nested = child.get("label").and_then(Value::as_str) == Some("inline");
            let run = if refr.starts_with("#/texts/") {
                item_text(child).to_string()
            } else if nested && self.seen.insert(refr.clone()) {
                out.push_str(&self.inline_text(child));
                continue;
            } else {
                continue;
            };
            if self.seen.insert(refr) {
                out.push_str(&run);
            }
        }
        out
    }

    fn inline_provenance(&self, group: &Value) -> (Vec<u32>, Option<BBox>) {
        let mut pages = Vec::new();
        let mut boxes = Vec::new();
        for child in child_refs(group).iter().filter_map(|refr| self.item(refr)) {
            let (found, bbox) = provenance(child);
            for page in found {
                if !pages.contains(&page) {
                    pages.push(page);
                }
            }
            boxes.extend(bbox);
        }
        // A box of one run would point at part of the sentence.
        let bbox = if boxes.len() == 1 { boxes.pop() } else { None };
        (pages, bbox)
    }

    /// The first child when it is an inline group, which then holds the text of its parent.
    fn inline_child(&self, item: &Value) -> Option<(String, &'a Value)> {
        let refr = child_refs(item).into_iter().next()?;
        let child = self.item(&refr)?;
        (child.get("label").and_then(Value::as_str) == Some("inline")).then_some((refr, child))
    }

    fn text_item(&mut self, item: &Value) {
        let label = item.get("label").and_then(Value::as_str).unwrap_or("text");
        let orig = item.get("orig").and_then(Value::as_str).unwrap_or("");
        let mut display = item_text(item).to_string();
        if display.is_empty() {
            if let Some((refr, group)) = self.inline_child(item) {
                if self.seen.insert(refr) {
                    display = self.inline_text(group).trim().to_string();
                }
            }
        }
        // `1.` or `(a)` is how the rest of the document refers to this item.
        if let Some(marker) = item.get("marker").and_then(Value::as_str) {
            let marker = marker.trim();
            if marker.chars().any(char::is_alphanumeric) && !display.starts_with(marker) {
                display = format!("{marker} {display}").trim_end().to_string();
            }
        }
        let display = display.as_str();
        if display.is_empty() {
            return;
        }
        let (pages, bbox) = provenance(item);
        let line = self.line_of_item(item);
        match label {
            "title" | "section_header" | "field_heading" => {
                if self.title.is_none() {
                    self.title = Some(display.to_string());
                }
                let level = if label == "title" {
                    1
                } else {
                    item.get("level")
                        .and_then(Value::as_u64)
                        .and_then(|value| u32::try_from(value).ok())
                        .unwrap_or(1)
                        .max(1)
                };
                let (id, parent, path) = self.ids.open_heading(level, display, &self.passages);
                self.push(
                    id,
                    parent,
                    PassageKind::Heading,
                    level,
                    display.to_string(),
                    None,
                    line,
                    path,
                    pages,
                    bbox,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
            }
            "formula" => {
                let formula = if orig.is_empty() {
                    display.to_string()
                } else {
                    orig.to_string()
                };
                let mut account = display.to_string();
                if orig != display && !orig.is_empty() {
                    account.push('\n');
                    account.push_str(orig);
                }
                self.emit(
                    PassageKind::Formula,
                    "f",
                    0,
                    display.to_string(),
                    Some(account),
                    line,
                    pages,
                    bbox,
                    Some(formula),
                    None,
                    None,
                    None,
                    None,
                    None,
                );
            }
            "list_item" | "checkbox_selected" | "checkbox_unselected" | "marker" => {
                self.emit(
                    PassageKind::ListItem,
                    "li",
                    0,
                    display.to_string(),
                    None,
                    line,
                    pages,
                    bbox,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
            }
            "code" => {
                let language = item
                    .get("code_language")
                    .or_else(|| item.get("lang"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                self.emit(
                    PassageKind::Code,
                    "code",
                    0,
                    display.to_string(),
                    None,
                    line,
                    pages,
                    bbox,
                    None,
                    None,
                    None,
                    None,
                    None,
                    language,
                );
            }
            "caption" => {
                self.emit(
                    PassageKind::Caption,
                    "cap",
                    0,
                    display.to_string(),
                    None,
                    line,
                    pages,
                    bbox,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
            }
            "footnote" => self.emit_simple(PassageKind::Footnote, "fn", display, line, pages, bbox),
            "page_header" => {
                self.emit_simple(PassageKind::PageHeader, "ph", display, line, pages, bbox);
            }
            "page_footer" => {
                self.emit_simple(PassageKind::PageFooter, "pf", display, line, pages, bbox);
            }
            "field_key" | "key" => {
                self.emit_simple(PassageKind::Key, "key", display, line, pages, bbox);
            }
            "field_value" | "empty_value" => {
                self.emit_simple(PassageKind::Value, "val", display, line, pages, bbox);
            }
            "picture" | "chart" => {
                self.emit_simple(PassageKind::Picture, "pic", display, line, pages, bbox);
            }
            _ => self.emit_simple(PassageKind::Paragraph, "p", display, line, pages, bbox),
        }
    }

    fn table_item(&mut self, item: &Value) {
        let (pages, bbox) = provenance(item);
        let line = self.line_of_item(item);
        let cells = item
            .pointer("/data/table_cells")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let grid = render_cell_grid(&cells);
        let (id, parent) = self.ids.alloc("tbl", &self.passages);
        let path = self.ids.path();
        if !grid.is_empty() {
            self.push(
                id.clone(),
                parent,
                PassageKind::Table,
                0,
                grid,
                Some(String::new()),
                line,
                path,
                pages.clone(),
                bbox,
                None,
                None,
                None,
                None,
                None,
                None,
            );
        }
        for cell in &cells {
            let text = cell.get("text").and_then(Value::as_str).unwrap_or("");
            if text.is_empty() {
                continue;
            }
            let row = index_field(cell, "start_row_offset_idx");
            let col = index_field(cell, "start_col_offset_idx");
            let row_span = span_field(cell, "row_span", "end_row_offset_idx", row);
            let col_span = span_field(cell, "col_span", "end_col_offset_idx", col);
            if let Some(refr) = cell.pointer("/ref/$ref").and_then(Value::as_str) {
                self.mark_read_in(refr, &squash(text));
            }
            let cell_bbox = cell.get("bbox").and_then(bbox_value);
            let cell_id = unique_id(&format!("{id}/r{row}c{col}"), &self.passages);
            self.push(
                cell_id,
                id.clone(),
                PassageKind::TableCell,
                0,
                text.to_string(),
                None,
                line,
                self.ids.path(),
                pages.clone(),
                cell_bbox,
                None,
                Some(row),
                Some(col),
                Some(row_span),
                Some(col_span),
                None,
            );
        }
    }

    /// A cell with rich content repeats its text in `texts`. Marks what the cell already shows.
    fn mark_read_in(&mut self, refr: &str, cell_text: &str) {
        let Some(item) = self.item(refr) else {
            return;
        };
        if refr.starts_with("#/texts/") {
            if cell_text.contains(&squash(item_text(item))) {
                self.seen.insert(refr.to_string());
            }
        } else if !refr.starts_with("#/groups/") {
            return;
        }
        if self.depth < MAX_DEPTH {
            self.depth += 1;
            for child in child_refs(item) {
                self.mark_read_in(&child, cell_text);
            }
            self.depth -= 1;
        }
    }

    fn picture_item(&mut self, item: &Value) {
        let (pages, bbox) = provenance(item);
        let line = self.line_of_item(item);
        let mut text = item_text(item).to_string();
        // The numbers behind a chart, which Docling reads from Office files.
        let chart = item
            .pointer("/meta/tabular_chart/chart_data/table_cells")
            .and_then(Value::as_array);
        if let Some(cells) = chart {
            let grid = render_cell_grid(cells);
            if !text.is_empty() && !grid.is_empty() {
                text.push('\n');
            }
            text.push_str(&grid);
        }
        if !text.is_empty() {
            self.emit_simple(PassageKind::Picture, "pic", &text, line, pages, bbox);
            return;
        }
        let read = child_refs(item).iter().any(|refr| {
            self.item(refr).is_some_and(|child| {
                let caption = child.get("label").and_then(Value::as_str) == Some("caption");
                !caption && (!item_text(child).is_empty() || !child_refs(child).is_empty())
            })
        });
        if !read {
            self.silent_pictures
                .push(pages.first().copied().unwrap_or(0));
        }
    }

    fn kv_item(&mut self, item: &Value) {
        let Some(cells) = item.pointer("/graph/cells").and_then(Value::as_array) else {
            return;
        };
        for cell in cells {
            let text = cell
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                continue;
            }
            let kind = match cell.get("label").and_then(Value::as_str).unwrap_or("") {
                "key" => PassageKind::Key,
                "value" => PassageKind::Value,
                _ => PassageKind::Paragraph,
            };
            let prefix = match kind {
                PassageKind::Key => "key",
                PassageKind::Value => "val",
                _ => "p",
            };
            let (pages, bbox) = provenance(cell);
            let (pages, bbox) = if pages.is_empty() && bbox.is_none() {
                provenance(item)
            } else {
                (pages, bbox)
            };
            self.emit_simple(kind, prefix, text, self.line_of_item(item), pages, bbox);
        }
    }

    fn emit_simple(
        &mut self,
        kind: PassageKind,
        prefix: &str,
        text: &str,
        line: u32,
        pages: Vec<u32>,
        bbox: Option<BBox>,
    ) {
        self.emit(
            kind,
            prefix,
            0,
            text.to_string(),
            None,
            line,
            pages,
            bbox,
            None,
            None,
            None,
            None,
            None,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn emit(
        &mut self,
        kind: PassageKind,
        prefix: &str,
        level: u32,
        text: String,
        account: Option<String>,
        line: u32,
        pages: Vec<u32>,
        bbox: Option<BBox>,
        formula: Option<String>,
        row: Option<u32>,
        col: Option<u32>,
        row_span: Option<u32>,
        col_span: Option<u32>,
        heading: Option<String>,
    ) {
        let (id, parent) = self.ids.alloc(prefix, &self.passages);
        let path = self.ids.path();
        self.push(
            id, parent, kind, level, text, account, line, path, pages, bbox, formula, row, col,
            row_span, col_span, heading,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        id: String,
        parent: String,
        kind: PassageKind,
        level: u32,
        text: String,
        account: Option<String>,
        line: u32,
        section_path: Vec<String>,
        pages: Vec<u32>,
        bbox: Option<BBox>,
        formula: Option<String>,
        row: Option<u32>,
        col: Option<u32>,
        row_span: Option<u32>,
        col_span: Option<u32>,
        heading: Option<String>,
    ) {
        self.passages.push(build_passage(PassageDraft {
            id,
            parent: Some(parent),
            heading,
            kind,
            level,
            text,
            start_line: line,
            end_line: line,
            section_path,
            pages,
            bbox,
            row,
            col,
            row_span,
            col_span,
            formula,
            account_text: account,
        }));
    }

    fn line_of_item(&self, item: &Value) -> u32 {
        let Some(self_ref) = item.get("self_ref").and_then(Value::as_str) else {
            return 1;
        };
        let spaced = format!("\"self_ref\": \"{self_ref}\"");
        let tight = format!("\"self_ref\":\"{self_ref}\"");
        let offset = self
            .raw
            .find(&spaced)
            .or_else(|| self.raw.find(&tight))
            .unwrap_or(0);
        line_no(self.line_starts, offset)
    }
}

fn item_text(item: &Value) -> &str {
    let text = item.get("text").and_then(Value::as_str).unwrap_or("");
    if text.is_empty() {
        item.get("orig").and_then(Value::as_str).unwrap_or("")
    } else {
        text
    }
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn render_cell_grid(cells: &[Value]) -> String {
    grid_text(
        cells
            .iter()
            .map(|cell| {
                let row = index_field(cell, "start_row_offset_idx");
                let col = index_field(cell, "start_col_offset_idx");
                GridCell {
                    row,
                    col,
                    row_span: span_field(cell, "row_span", "end_row_offset_idx", row),
                    col_span: span_field(cell, "col_span", "end_col_offset_idx", col),
                    text: cell
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                }
            })
            .collect(),
    )
}

fn index_field(cell: &Value, name: &str) -> u32 {
    cell.get(name)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0)
}

fn span_field(cell: &Value, explicit: &str, end_name: &str, start: u32) -> u32 {
    if let Some(span) = cell.get(explicit).and_then(Value::as_u64) {
        return u32::try_from(span).unwrap_or(1).max(1);
    }
    let end = index_field(cell, end_name);
    end.saturating_sub(start).max(1)
}

fn provenance(item: &Value) -> (Vec<u32>, Option<BBox>) {
    let Some(items) = item.get("prov").and_then(Value::as_array) else {
        return (Vec::new(), None);
    };
    let mut pages = Vec::new();
    let mut bbox = None;
    for prov in items {
        if let Some(page) = prov.get("page_no").and_then(Value::as_u64) {
            if let Ok(page) = u32::try_from(page) {
                if !pages.contains(&page) {
                    pages.push(page);
                }
            }
        }
        if bbox.is_none() {
            bbox = prov.get("bbox").and_then(bbox_value);
        }
    }
    (pages, bbox)
}

fn bbox_value(value: &Value) -> Option<BBox> {
    if !value.is_object() {
        return None;
    }
    BBox::from_ltrb(
        value.get("l")?,
        value.get("t")?,
        value.get("r")?,
        value.get("b")?,
        value.get("coord_origin").and_then(Value::as_str),
    )
}

fn child_refs(node: &Value) -> Vec<String> {
    node.get("children")
        .and_then(Value::as_array)
        .map(|children| {
            children
                .iter()
                .filter_map(|child| {
                    child
                        .get("$ref")
                        .or_else(|| child.get("cref"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn split_ref(refr: &str) -> Option<(&str, usize)> {
    let rest = refr.trim_start_matches("#/");
    let (bucket, index) = rest.split_once('/')?;
    let index = index.parse().ok()?;
    Some((bucket, index))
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

fn line_no(starts: &[usize], offset: usize) -> u32 {
    let index = match starts.binary_search(&offset) {
        Ok(found) => found,
        Err(insert) => insert.saturating_sub(1),
    };
    u32::try_from(index + 1).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::{is_docling_document, parse};
    use crate::ingest::PassageKind;
    use crate::kinds::{ComparatorKind, OverrideKind};
    use serde_json::json;
    use std::fs;
    use std::path::Path;

    #[test]
    fn fixture_extracts_pages_boxes_cells_and_formula() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/docling/travel-policy.json");
        let text = fs::read_to_string(&path).expect("fixture");
        let manifest = parse("fixtures/docling/travel-policy.json", &text).expect("parse");
        assert_eq!(manifest.format.as_deref(), Some("docling_document"));
        assert_eq!(manifest.title.as_deref(), Some("Travel Policy"));

        let meals = manifest
            .passages
            .iter()
            .find(|passage| passage.text == "1. Meals")
            .expect("section");
        assert_eq!(meals.kind, PassageKind::Heading);
        assert_eq!(meals.level, 2);
        assert_eq!(meals.pages, vec![1]);
        assert!(meals
            .section_path
            .iter()
            .any(|item| item == "Travel Policy"));
        let bbox = meals.bbox.as_ref().expect("bbox");
        assert_eq!(bbox.x0.as_str(), "40");
        assert_eq!(bbox.coord_origin.as_deref(), Some("TOPLEFT"));

        let dinner = manifest
            .passages
            .iter()
            .find(|passage| passage.text.contains("not exceed 75"))
            .expect("paragraph");
        assert_eq!(dinner.kind, PassageKind::Paragraph);
        assert_eq!(
            dinner.section_path,
            vec!["Travel Policy".to_string(), "1. Meals".to_string()]
        );
        assert_eq!(
            dinner
                .bbox
                .as_ref()
                .and_then(|box_| box_.coord_origin.as_deref()),
            Some("BOTTOMLEFT")
        );
        assert!(dinner.comparators.iter().any(|item| {
            item.kind == ComparatorKind::Le && item.value.as_deref() == Some("75")
        }));
        assert!(dinner
            .overrides
            .iter()
            .any(|item| item.kind == OverrideKind::SubjectTo));
        assert!(dinner.cross_refs.iter().any(|item| item.target == "2"));

        let amount = manifest
            .passages
            .iter()
            .find(|passage| {
                passage.kind == PassageKind::TableCell && passage.text.contains("25 dollars")
            })
            .expect("cell");
        assert_eq!(amount.row, Some(1));
        assert_eq!(amount.col, Some(1));
        assert_eq!(amount.pages, vec![1]);
        let cell_box = amount.bbox.as_ref().expect("cell bbox");
        assert_eq!(cell_box.x0.as_str(), "200");
        assert_eq!(cell_box.y1.as_str(), "240");

        let taxi = manifest
            .passages
            .iter()
            .find(|passage| {
                passage.kind == PassageKind::TableCell && passage.text.contains("except")
            })
            .expect("taxi");
        assert!(taxi
            .overrides
            .iter()
            .any(|item| item.kind == OverrideKind::Exception));
        assert!(taxi.numbers.iter().any(|number| number.canonical == "40"));

        let table = manifest
            .passages
            .iter()
            .find(|passage| passage.kind == PassageKind::Table)
            .expect("table");
        assert!(table.numbers.is_empty());
        assert!(table.text.contains("Breakfast"));

        let formula = manifest
            .passages
            .iter()
            .find(|passage| passage.kind == PassageKind::Formula)
            .expect("formula");
        assert_eq!(formula.pages, vec![2]);
        assert_eq!(
            formula.formula.as_deref(),
            Some(r"reimbursement = \min(actual, 75)")
        );
        assert!(formula
            .numbers
            .iter()
            .any(|number| number.canonical == "75"));
        assert!(formula.start_line > 1);
    }

    fn document(texts: serde_json::Value, rest: serde_json::Value) -> crate::ingest::Manifest {
        let mut doc = json!({
            "schema_name": "DoclingDocument",
            "version": "1.8.0",
            "name": "x",
            "texts": texts,
            "body": {"children": []}
        });
        for (key, value) in rest.as_object().unwrap() {
            doc[key] = value.clone();
        }
        parse("x.json", &doc.to_string()).expect("parse")
    }

    #[test]
    fn a_paragraph_cut_at_its_formatting_is_put_back_together() {
        let run = |text: &str| json!({"label": "text", "text": text, "children": []});
        let manifest = document(
            json!([
                run("A meal "),
                run("must not"),
                run(" exceed 75 dollars."),
                {"label": "list_item", "text": "", "enumerated": true, "marker": "2.",
                 "children": [{"$ref": "#/groups/1"}]},
                run("Taxi fares"),
                run(" over 40 dollars"),
                {"label": "list_item", "text": "Tips", "enumerated": false, "marker": "-"},
            ]),
            json!({
                "groups": [
                    {"label": "inline", "children": [
                        {"$ref": "#/texts/0"}, {"$ref": "#/texts/1"}, {"$ref": "#/texts/2"}]},
                    {"label": "inline", "children": [{"$ref": "#/texts/4"}, {"$ref": "#/texts/5"}]},
                ],
                "body": {"children": [
                    {"$ref": "#/groups/0"}, {"$ref": "#/texts/3"}, {"$ref": "#/texts/6"}]}
            }),
        );
        let texts: Vec<_> = manifest.passages.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "A meal must not exceed 75 dollars.",
                "2. Taxi fares over 40 dollars",
                "Tips"
            ]
        );
        let limit = &manifest.passages[0].comparators[0];
        assert_eq!(
            (limit.kind, limit.value.as_deref()),
            (ComparatorKind::Le, Some("75"))
        );
    }

    #[test]
    fn rich_cells_are_read_once_and_chart_numbers_are_read() {
        let cell = |row: u32, col: u32, text: &str| {
            json!({"start_row_offset_idx": row, "end_row_offset_idx": row + 1,
                   "start_col_offset_idx": col, "end_col_offset_idx": col + 1, "text": text})
        };
        let mut rich = cell(0, 0, "At most 200 dollars");
        rich["ref"] = json!({"$ref": "#/groups/0"});
        let manifest = document(
            json!([
                {"label": "text", "text": "At most "},
                {"label": "text", "text": "200 dollars"},
            ]),
            json!({
                "groups": [{"label": "unspecified", "children": [
                    {"$ref": "#/texts/0"}, {"$ref": "#/texts/1"}]}],
                "tables": [{"label": "table", "data": {"table_cells": [rich]}}],
                "pictures": [
                    {"label": "picture", "meta": {"tabular_chart": {"chart_data": {
                        "table_cells": [cell(0, 0, "Europe"), cell(0, 1, "210")]}}}},
                    {"label": "picture", "prov": [{"page_no": 3}]},
                ],
                "body": {"children": [{"$ref": "#/tables/0"}]},
            }),
        );
        let texts: Vec<_> = manifest.passages.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(
            texts,
            ["At most 200 dollars", "At most 200 dollars", "Europe | 210"],
            "the table, its cell, and the chart"
        );
        assert_eq!(manifest.silent_pictures, [3]);
    }

    #[test]
    fn ordinary_json_is_not_a_docling_document() {
        assert!(!is_docling_document(&json!({"title": "notes"})));
        assert!(is_docling_document(&json!({
            "schema_name": "DoclingDocument",
            "version": "1.8.0",
            "name": "x",
            "texts": [],
            "body": {"children": []}
        })));
    }
}
