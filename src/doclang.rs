//! DocLang (`.dclg`) ingestion.
//!
//! The markup follows the DocLang spec: XML, `<location value>` runs of 4 or 8
//! integers from the top-left of the page, and page breaks that advance a
//! 1-based page counter. DocTags-style `<loc_N>` tokens are accepted as well.

use roxmltree::{Document, Node};

use crate::evidence::sha256_hex;
use crate::ingest::{build_passage, IdStack, Passage, PassageDraft, PassageKind};
use crate::location::BBox;
use crate::table::{grid_text, GridCell};
use crate::{ingest::normalize_newlines, MANIFEST_SCHEMA};

pub fn parse(source_name: &str, original: &str) -> Result<crate::ingest::Manifest, String> {
    let text = normalize_newlines(original);
    let xml = text.strip_prefix('\u{feff}').unwrap_or(text.as_str());
    let doc = Document::parse(xml).map_err(|err| format!("invalid DocLang XML: {err}"))?;
    let line_starts = line_starts(xml);
    let mut parser = Parser {
        line_starts: &line_starts,
        passages: Vec::new(),
        ids: IdStack::new(),
        page: 1,
        title: None,
        silent_pictures: Vec::new(),
    };
    parser.walk(find_root(&doc));
    Ok(crate::ingest::Manifest {
        schema: MANIFEST_SCHEMA.to_string(),
        source: source_name.to_string(),
        source_hash: format!("sha256:{}", sha256_hex(text.as_bytes())),
        title: parser.title,
        passages: parser.passages,
        format: Some("doclang".to_string()),
        conversion: None,
        silent_pictures: parser.silent_pictures,
        decisions: Vec::new(),
    })
}

struct Parser<'a> {
    line_starts: &'a [usize],
    passages: Vec<Passage>,
    ids: IdStack,
    page: u32,
    title: Option<String>,
    silent_pictures: Vec<u32>,
}

impl<'a> Parser<'a> {
    fn walk(&mut self, node: Node<'_, '_>) {
        if !node.is_element() {
            return;
        }
        let name = local(node);
        match name {
            "page_break" => self.page = self.page.saturating_add(1),
            "head" => self.capture_head(node),
            "heading" | "field_heading" => self.heading(node),
            "text" => self.block(node, PassageKind::Paragraph, "p"),
            "list" => self.list(node),
            "table" | "tabular" => self.table(node),
            "formula" => self.formula(node),
            "code" => self.code(node),
            "caption" => self.block(node, PassageKind::Caption, "cap"),
            "picture" => self.picture(node),
            "footnote" => self.block(node, PassageKind::Footnote, "fn"),
            "page_header" => self.block(node, PassageKind::PageHeader, "ph"),
            "page_footer" => self.block(node, PassageKind::PageFooter, "pf"),
            "key" => self.block(node, PassageKind::Key, "key"),
            "value" => self.block(node, PassageKind::Value, "val"),
            "field_region" | "field_item" | "group" | "surface" | "index" | "doclang" | "body" => {
                self.walk_children(node)
            }
            "location" | "loc" | "thread" | "label" | "layer" | "custom" | "src"
            | "description" | "summary" | "content" | "ldiv" | "fcel" | "ched" | "rhed"
            | "ecel" | "corn" | "srow" | "lcel" | "ucel" | "xcel" | "nl" => {}
            other if other.starts_with("loc_") => {}
            _ => self.walk_children(node),
        }
    }

    /// Text that sits in a container with no `<text>` around it is a paragraph of its own.
    /// DocLang calls it virtual text, and Docling writes every paragraph with bold, italic, or
    /// other formatting inside it that way.
    fn walk_children(&mut self, node: Node<'_, '_>) {
        self.walk_nodes(&node.children().collect::<Vec<_>>());
    }

    fn walk_nodes(&mut self, nodes: &[Node<'_, '_>]) {
        let mut run: Vec<Node<'_, '_>> = Vec::new();
        for &child in nodes {
            if is_virtual_text_part(child) {
                run.push(child);
            } else if !child.is_comment() && !child.is_pi() {
                self.virtual_text(&run);
                run.clear();
                self.walk(child);
            }
        }
        self.virtual_text(&run);
    }

    fn virtual_text(&mut self, run: &[Node<'_, '_>]) {
        let has_own_text = run
            .iter()
            .any(|node| !is_inline_block(*node) && !render_nodes(&[*node], false).is_empty());
        if !has_own_text {
            // Formulas and code between blocks, with no sentence around them.
            for node in run {
                if node.is_element() {
                    self.walk(*node);
                }
            }
            return;
        }
        let text = render_nodes(run, false);
        let account = render_nodes(run, true);
        // The line span covers the words, not the white space that leads up to them.
        let filled = |node: &&Node<'_, '_>| !render_nodes(&[**node], false).is_empty();
        let first = run.iter().find(filled).copied().unwrap_or(run[0]);
        let last = run.iter().rev().find(filled).copied().unwrap_or(first);
        self.emit(
            PassageKind::Paragraph,
            "p",
            0,
            text,
            Some(account),
            first,
            None,
            None,
            None,
            None,
            None,
            None,
        );
        let lines = self.line_starts;
        if let Some(passage) = self.passages.last_mut() {
            let (start, end) = (text_start(first), text_end(last));
            passage.start_line = line_no(lines, start);
            passage.end_line = line_no(lines, end.saturating_sub(1).max(start));
            passage.bbox = BBox::from_locations(&locations_in(run));
        }
        for node in run {
            if node.is_element() {
                if is_inline_block(*node) {
                    self.walk(*node);
                } else {
                    self.walk_nested(*node);
                }
            }
        }
    }

    fn walk_nested(&mut self, node: Node<'_, '_>) {
        for child in node.children() {
            if !child.is_element() {
                continue;
            }
            let name = local(child);
            if is_nested_block(name) || name == "page_break" || name == "caption" {
                self.walk(child);
            } else if !is_skipped_head(name) && !name.starts_with("loc_") {
                self.walk_nested(child);
            }
        }
    }

    fn capture_head(&mut self, node: Node<'_, '_>) {
        if self.title.is_some() {
            return;
        }
        for child in node.children() {
            if child.is_element() && local(child) == "title" {
                let text = render_element(child, false);
                if !text.is_empty() {
                    self.title = Some(text);
                    return;
                }
            }
        }
    }

    fn heading(&mut self, node: Node<'_, '_>) {
        let text = render_element(node, false);
        if text.is_empty() {
            self.walk_nested(node);
            return;
        }
        if self.title.is_none() {
            self.title = Some(text.clone());
        }
        let level = level_attr(node);
        let (id, parent, path) = self.ids.open_heading(level, &text, &self.passages);
        self.push_id(
            id,
            parent,
            PassageKind::Heading,
            level,
            text,
            None,
            node,
            path,
            None,
            None,
            None,
            None,
            None,
            None,
        );
        self.walk_nested(node);
    }

    fn block(&mut self, node: Node<'_, '_>, kind: PassageKind, prefix: &str) {
        let display = render_element(node, false);
        let account = render_element(node, true);
        if display.is_empty() && account.is_empty() {
            self.walk_nested(node);
            return;
        }
        self.emit(
            kind,
            prefix,
            level_of(node),
            display,
            Some(account),
            node,
            None,
            None,
            None,
            None,
            None,
            None,
        );
        self.walk_nested(node);
    }

    fn formula(&mut self, node: Node<'_, '_>) {
        let display = render_element(node, false);
        let account = render_element(node, true);
        let formula = if display.is_empty() {
            None
        } else {
            Some(display.clone())
        };
        if display.is_empty() {
            self.emit_captions(node);
            return;
        }
        self.emit(
            PassageKind::Formula,
            "f",
            0,
            display,
            Some(account),
            node,
            formula,
            None,
            None,
            None,
            None,
            None,
        );
        self.emit_captions(node);
    }

    fn code(&mut self, node: Node<'_, '_>) {
        let display = render_element(node, false);
        if display.is_empty() {
            self.emit_captions(node);
            return;
        }
        let language = label_value(node);
        self.emit(
            PassageKind::Code,
            "code",
            0,
            display.clone(),
            Some(display),
            node,
            None,
            None,
            None,
            None,
            None,
            language,
        );
        self.emit_captions(node);
    }

    fn picture(&mut self, node: Node<'_, '_>) {
        self.emit_captions(node);
        let display = render_element(node, false);
        if display.is_empty() {
            self.silent_pictures.push(self.page);
            return;
        }
        self.emit(
            PassageKind::Picture,
            "pic",
            0,
            display.clone(),
            Some(display),
            node,
            None,
            None,
            None,
            None,
            None,
            None,
        );
    }

    fn list(&mut self, node: Node<'_, '_>) {
        let children: Vec<Node<'_, '_>> = node.children().collect();
        let mut items: Vec<Vec<Node<'_, '_>>> = Vec::new();
        let mut before: Vec<Node<'_, '_>> = Vec::new();
        let mut current: Option<Vec<Node<'_, '_>>> = None;
        for child in children {
            if child.is_element() && local(child) == "ldiv" {
                if let Some(item) = current.take() {
                    items.push(item);
                }
                current = Some(vec![child]);
            } else if let Some(item) = current.as_mut() {
                item.push(child);
            } else {
                before.push(child);
            }
        }
        if let Some(item) = current {
            items.push(item);
        }
        self.walk_nodes(&before);
        for item in items {
            let display = render_nodes(&item, false);
            let account = render_nodes(&item, true);
            let anchor = item.iter().find(|node| node.is_element()).copied();
            if !display.is_empty() {
                if let Some(anchor) = anchor {
                    self.emit(
                        PassageKind::ListItem,
                        "li",
                        0,
                        display,
                        Some(account),
                        anchor,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    );
                }
            }
            for child in &item {
                if child.is_element() {
                    self.walk_nested(*child);
                }
            }
        }
    }

    fn table(&mut self, node: Node<'_, '_>) {
        self.emit_captions(node);
        let extracted = table_cells(node);
        let grid = render_grid(&extracted);
        let (id, parent) = self.ids.alloc("tbl", &self.passages);
        let path = self.ids.path();
        if !grid.is_empty() {
            self.push_id(
                id.clone(),
                parent,
                PassageKind::Table,
                0,
                grid,
                Some(String::new()),
                node,
                path,
                None,
                None,
                None,
                None,
                None,
                None,
            );
        }
        for cell in &extracted {
            let display = render_nodes(&cell.nodes, false);
            let account = render_nodes(&cell.nodes, true);
            if display.is_empty() {
                continue;
            }
            let cell_id = format!("{id}/r{}c{}", cell.row, cell.col);
            let cell_id = crate::ingest::unique_id(&cell_id, &self.passages);
            self.push_id(
                cell_id,
                id.clone(),
                PassageKind::TableCell,
                0,
                display,
                Some(account),
                node,
                self.ids.path(),
                None,
                Some(cell.row),
                Some(cell.col),
                Some(cell.row_span),
                Some(cell.col_span),
                None,
            );
            if let Some(passage) = self.passages.last_mut() {
                passage.bbox = bbox_of_nodes(&cell.nodes);
            }
            for child in &cell.nodes {
                if child.is_element() {
                    self.walk_nested(*child);
                }
            }
        }
    }

    fn emit_captions(&mut self, node: Node<'_, '_>) {
        for child in node.children() {
            if child.is_element() && local(child) == "caption" {
                self.block(child, PassageKind::Caption, "cap");
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit(
        &mut self,
        kind: PassageKind,
        prefix: &str,
        level: u32,
        text: String,
        account: Option<String>,
        node: Node<'_, '_>,
        formula: Option<String>,
        row: Option<u32>,
        col: Option<u32>,
        row_span: Option<u32>,
        col_span: Option<u32>,
        heading: Option<String>,
    ) {
        let (id, parent) = self.ids.alloc(prefix, &self.passages);
        let path = self.ids.path();
        self.push_id(
            id, parent, kind, level, text, account, node, path, formula, row, col, row_span,
            col_span, heading,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push_id(
        &mut self,
        id: String,
        parent: String,
        kind: PassageKind,
        level: u32,
        text: String,
        account: Option<String>,
        node: Node<'_, '_>,
        section_path: Vec<String>,
        formula: Option<String>,
        row: Option<u32>,
        col: Option<u32>,
        row_span: Option<u32>,
        col_span: Option<u32>,
        heading: Option<String>,
    ) {
        let range = node.range();
        let bbox = BBox::from_locations(&location_values(node));
        self.passages.push(build_passage(PassageDraft {
            id,
            parent: Some(parent),
            heading,
            kind,
            level,
            text,
            start_line: line_no(self.line_starts, range.start),
            end_line: line_no(self.line_starts, range.end.saturating_sub(1)),
            section_path,
            pages: vec![self.page],
            bbox,
            row,
            col,
            row_span,
            col_span,
            formula,
            account_text: account,
        }));
    }
}

struct RawCell<'a, 'input> {
    row: u32,
    col: u32,
    row_span: u32,
    col_span: u32,
    nodes: Vec<Node<'a, 'input>>,
}

fn table_cells<'a, 'input>(node: Node<'a, 'input>) -> Vec<RawCell<'a, 'input>> {
    let mut cells: Vec<RawCell<'a, 'input>> = Vec::new();
    let mut row = 0u32;
    let mut col = 0u32;
    let mut open: Option<usize> = None;
    for child in node.children() {
        if child.is_element() {
            let name = local(child);
            if is_cell_start(name) {
                cells.push(RawCell {
                    row,
                    col,
                    row_span: 1,
                    col_span: 1,
                    nodes: Vec::new(),
                });
                open = Some(cells.len() - 1);
                col += 1;
                continue;
            }
            if name == "nl" {
                open = None;
                row += 1;
                col = 0;
                continue;
            }
            if name == "lcel" {
                if let Some(prev) = cells.iter_mut().rev().find(|cell| cell.row == row) {
                    prev.col_span += 1;
                }
                col += 1;
                continue;
            }
            if name == "ucel" {
                if let Some(above) = cells
                    .iter_mut()
                    .rev()
                    .find(|cell| cell.col == col && cell.row + cell.row_span == row)
                {
                    above.row_span += 1;
                }
                col += 1;
                continue;
            }
            if name == "xcel" {
                // Inside a merge of rows and columns: `lcel` and `ucel` already sized it.
                col += 1;
                continue;
            }
            if is_skipped_head(name) || name.starts_with("loc_") {
                continue;
            }
        }
        if let Some(index) = open {
            cells[index].nodes.push(child);
        }
    }
    cells
}

fn render_grid(cells: &[RawCell<'_, '_>]) -> String {
    grid_text(
        cells
            .iter()
            .map(|cell| GridCell {
                row: cell.row,
                col: cell.col,
                row_span: cell.row_span,
                col_span: cell.col_span,
                text: render_nodes(&cell.nodes, false),
            })
            .collect(),
    )
}

fn bbox_of_nodes(nodes: &[Node<'_, '_>]) -> Option<BBox> {
    for node in nodes {
        if !node.is_element() {
            continue;
        }
        if let Some(bbox) = BBox::from_locations(&location_values(*node)) {
            return Some(bbox);
        }
        let children: Vec<Node<'_, '_>> = node.children().collect();
        if let Some(bbox) = bbox_of_nodes(&children) {
            return Some(bbox);
        }
    }
    None
}

fn is_cell_start(name: &str) -> bool {
    matches!(name, "fcel" | "ched" | "rhed" | "ecel" | "corn" | "srow")
}

/// Formatting and other text-level elements, which never start a passage of their own.
fn is_inline(name: &str) -> bool {
    matches!(
        name,
        "bold"
            | "italic"
            | "underline"
            | "strikethrough"
            | "subscript"
            | "superscript"
            | "handwriting"
            | "rtl"
            | "content"
            | "br"
            | "checkbox"
    )
}

/// A formula or code element reads as part of a sentence when there is text beside it.
fn is_inline_block(node: Node<'_, '_>) -> bool {
    node.is_element() && matches!(local(node), "formula" | "code")
}

fn is_virtual_text_part(node: Node<'_, '_>) -> bool {
    node.is_text()
        || is_inline_block(node)
        || (node.is_element()
            && (is_inline(local(node))
                || matches!(local(node), "location" | "loc")
                || local(node).starts_with("loc_")))
}

fn text_start(node: Node<'_, '_>) -> usize {
    let lead = node
        .text()
        .filter(|_| node.is_text())
        .map_or(0, |text| text.len() - text.trim_start().len());
    node.range().start + lead
}

fn text_end(node: Node<'_, '_>) -> usize {
    let tail = node
        .text()
        .filter(|_| node.is_text())
        .map_or(0, |text| text.len() - text.trim_end().len());
    node.range().end.saturating_sub(tail)
}

fn is_nested_block(name: &str) -> bool {
    matches!(
        name,
        "formula" | "code" | "table" | "tabular" | "list" | "picture" | "heading" | "field_heading"
    )
}

fn is_skipped_head(name: &str) -> bool {
    matches!(
        name,
        "location"
            | "loc"
            | "thread"
            | "label"
            | "layer"
            | "custom"
            | "src"
            | "description"
            | "summary"
            | "caption"
            | "page_break"
    )
}

fn local<'input>(node: Node<'_, 'input>) -> &'input str {
    node.tag_name().name()
}

fn level_attr(node: Node<'_, '_>) -> u32 {
    node.attribute("level")
        .and_then(|raw| raw.parse::<u32>().ok())
        .unwrap_or(1)
        .max(1)
}

fn level_of(node: Node<'_, '_>) -> u32 {
    node.attribute("level")
        .and_then(|raw| raw.parse::<u32>().ok())
        .unwrap_or(0)
}

fn label_value(node: Node<'_, '_>) -> Option<String> {
    node.children().find_map(|child| {
        if child.is_element() && local(child) == "label" {
            child.attribute("value").map(str::to_string)
        } else {
            None
        }
    })
}

fn location_values(node: Node<'_, '_>) -> Vec<i64> {
    locations_in(&node.children().collect::<Vec<_>>())
}

fn locations_in(nodes: &[Node<'_, '_>]) -> Vec<i64> {
    let mut values = Vec::new();
    for &child in nodes {
        if !child.is_element() {
            continue;
        }
        let name = local(child);
        if name == "location" || name == "loc" {
            if let Some(raw) = child.attribute("value") {
                if let Ok(value) = raw.parse::<i64>() {
                    values.push(value);
                }
            }
        } else if let Some(raw) = name.strip_prefix("loc_") {
            if let Ok(value) = raw.parse::<i64>() {
                values.push(value);
            }
        }
    }
    values
}

fn find_root<'a, 'input>(doc: &'a Document<'input>) -> Node<'a, 'input> {
    let root = doc.root_element();
    if local(root) == "doclang" {
        return root;
    }
    doc.descendants()
        .find(|node| node.is_element() && local(*node) == "doclang")
        .unwrap_or(root)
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

enum Seg {
    Raw(String),
    Lit(String),
}

fn render_element(node: Node<'_, '_>, skip_nested: bool) -> String {
    let children: Vec<Node<'_, '_>> = node.children().collect();
    render_nodes(&children, skip_nested)
}

fn render_nodes(nodes: &[Node<'_, '_>], skip_nested: bool) -> String {
    let mut segs = Vec::new();
    for node in nodes {
        collect_node(*node, skip_nested, false, &mut segs);
    }
    finish_segs(&segs)
}

fn collect_node(node: Node<'_, '_>, skip_nested: bool, in_content: bool, segs: &mut Vec<Seg>) {
    if node.is_text() {
        let text = node.text().unwrap_or("");
        if text.is_empty() {
            return;
        }
        if in_content {
            segs.push(Seg::Lit(text.to_string()));
        } else {
            segs.push(Seg::Raw(text.to_string()));
        }
        return;
    }
    if !node.is_element() {
        return;
    }
    let name = local(node);
    if name == "content" {
        for child in node.children() {
            collect_node(child, false, true, segs);
        }
        return;
    }
    if skip_nested && is_nested_block(name) {
        return;
    }
    if name == "br" {
        segs.push(Seg::Raw(" ".to_string()));
        return;
    }
    if is_skipped_head(name) || name.starts_with("loc_") || is_cell_start(name) || name == "nl" {
        return;
    }
    // Blocks side by side are separate words: `<marker>4.</marker>50 dollars` is not 4.50.
    let block = !is_inline(name) && !is_inline_block(node);
    if block {
        segs.push(Seg::Raw(" ".to_string()));
    }
    for child in node.children() {
        collect_node(child, skip_nested, in_content, segs);
    }
    if block {
        segs.push(Seg::Raw(" ".to_string()));
    }
}

fn finish_segs(segs: &[Seg]) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    let mut started = false;
    for seg in segs {
        match seg {
            Seg::Lit(text) => {
                if pending_space && started {
                    out.push(' ');
                }
                pending_space = false;
                out.push_str(text);
                if !text.is_empty() {
                    started = true;
                }
            }
            Seg::Raw(text) => {
                for ch in text.chars() {
                    if is_doclang_space(ch) {
                        if started {
                            pending_space = true;
                        }
                    } else {
                        if pending_space {
                            out.push(' ');
                            pending_space = false;
                        }
                        out.push(ch);
                        started = true;
                    }
                }
            }
        }
    }
    out
}

fn is_doclang_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\r' | '\n')
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::ingest::PassageKind;
    use crate::kinds::{ComparatorKind, OverrideKind};
    use std::fs;
    use std::path::Path;

    #[test]
    fn whitespace_follows_the_doclang_rules() {
        let xml = r#"<doclang><text>
  Water (H<subscript>2</subscript>O) is <bold>clear </bold>
  <italic> and odorless</italic>.
  This keeps <content>two  spaces</content> as written.
</text></doclang>"#;
        let manifest = parse("ws.dclg", xml).expect("parse");
        let text = &manifest.passages[0].text;
        assert_eq!(
            text,
            "Water (H2O) is clear and odorless. This keeps two  spaces as written."
        );
    }

    fn texts(xml: &str) -> Vec<(PassageKind, String)> {
        parse("t.dclg", xml)
            .expect("parse")
            .passages
            .into_iter()
            .map(|passage| (passage.kind, passage.text))
            .collect()
    }

    #[test]
    fn text_outside_an_element_is_a_paragraph() {
        let xml = r#"<doclang>
  <text>Before.</text>
  A meal <bold>must not</bold> exceed 75 dollars.
  <group>In a group, <formula>x = 3</formula> holds.</group>
  <page_break/>
  <location value="1"/><location value="2"/><location value="3"/><location value="4"/>
  <italic>Except</italic> for alcohol.
  <formula>y = 4</formula>
</doclang>"#;
        let manifest = parse("t.dclg", xml).expect("parse");
        let found: Vec<_> = manifest
            .passages
            .iter()
            .map(|passage| (passage.kind, passage.text.as_str(), passage.start_line))
            .collect();
        assert_eq!(
            found,
            [
                (PassageKind::Paragraph, "Before.", 2),
                (
                    PassageKind::Paragraph,
                    "A meal must not exceed 75 dollars.",
                    3
                ),
                (PassageKind::Paragraph, "In a group, x = 3 holds.", 4),
                (PassageKind::Formula, "x = 3", 4),
                (PassageKind::Paragraph, "Except for alcohol. y = 4", 7),
                (PassageKind::Formula, "y = 4", 8),
            ]
        );
        assert_eq!(manifest.passages[4].pages, [2]);
        assert!(manifest.passages[4].bbox.is_some());
        assert_eq!(manifest.passages[1].comparators.len(), 1);
    }

    #[test]
    fn no_element_loses_its_text() {
        // Every DocLang 0.11 element that can hold text. Descriptions and summaries are left
        // out on purpose: a model wrote them, not the author of the document.
        let blocks = [
            "text",
            "heading",
            "caption",
            "footnote",
            "page_header",
            "page_footer",
            "formula",
            "code",
            "key",
            "value",
            "hint",
            "field_heading",
            "marker",
            "handwriting",
            "rtl",
            "content",
            "bold",
            "italic",
            "underline",
            "strikethrough",
            "subscript",
            "superscript",
            "group",
            "index",
            "field_region",
            "field_item",
            "picture",
            "track",
            "voice",
            "chapter",
        ];
        for name in blocks {
            let xml = format!("<doclang><text>a</text><{name}>word 41</{name}></doclang>");
            assert!(
                texts(&xml).iter().any(|(_, text)| text.contains("word 41")),
                "<{name}> lost its text"
            );
        }
        for (xml, wanted) in [
            ("<list>Loose 41 <ldiv/>b</list>", "Loose 41"),
            (
                "<list><ldiv><marker>4.</marker></ldiv>50 for 41</list>",
                "4. 50 for 41",
            ),
            ("<table><fcel/>over 41<br/>42<nl/></table>", "over 41 42"),
        ] {
            let found = texts(&format!("<doclang>{xml}</doclang>"));
            assert!(
                found.iter().any(|(_, text)| text == wanted),
                "{xml}: {found:?}"
            );
        }
    }

    #[test]
    fn a_merge_of_rows_and_columns_keeps_its_size() {
        let xml = "<doclang><table><fcel/>a<fcel/>b<fcel/>c<nl/><fcel/>big<lcel/><fcel/>d<nl/>\
                   <ucel/><xcel/><fcel/>e<nl/></table></doclang>";
        let manifest = parse("t.dclg", xml).expect("parse");
        let span = |text: &str| {
            let cell = manifest
                .passages
                .iter()
                .find(|passage| passage.text == text)
                .unwrap();
            (cell.row_span, cell.col_span)
        };
        assert_eq!(span("big"), (Some(2), Some(2)));
        // `xcel` used to stretch whichever cell stood above it.
        assert_eq!(span("b"), (Some(1), Some(1)));
        assert_eq!(
            manifest.passages[0].text,
            "a | b | c\nbig | big | d\nbig | big | e"
        );
    }

    #[test]
    fn a_picture_without_text_is_counted() {
        let xml = "<doclang><picture><caption>Figure 1</caption></picture><page_break/>\
                   <picture/><picture>Cap 9</picture></doclang>";
        assert_eq!(parse("t.dclg", xml).unwrap().silent_pictures, [1, 2]);
    }

    #[test]
    fn travel_policy_fixture_keeps_structure_geometry_and_accounting() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/doclang/travel-policy.dclg");
        let xml = fs::read_to_string(&path).expect("fixture");
        let manifest = parse("fixtures/doclang/travel-policy.dclg", &xml).expect("parse");
        assert_eq!(manifest.format.as_deref(), Some("doclang"));
        assert_eq!(manifest.title.as_deref(), Some("Travel Policy"));

        let meals = manifest
            .passages
            .iter()
            .find(|passage| passage.text == "1. Meals")
            .expect("meals heading");
        assert_eq!(meals.kind, PassageKind::Heading);
        assert_eq!(meals.level, 2);
        assert_eq!(
            meals.section_path,
            vec!["Travel Policy".to_string(), "1. Meals".to_string()]
        );
        assert_eq!(meals.pages, vec![1]);
        let bbox = meals.bbox.as_ref().expect("heading bbox");
        assert_eq!(bbox.x0.as_str(), "40");
        assert_eq!(bbox.y0.as_str(), "100");
        assert_eq!(bbox.x1.as_str(), "300");
        assert_eq!(bbox.y1.as_str(), "130");
        assert_eq!(bbox.coord_origin.as_deref(), Some("TOPLEFT"));
        assert!(meals
            .numbers
            .iter()
            .any(|number| number.role == crate::ingest::NumberRole::Structural));

        let dinner = manifest
            .passages
            .iter()
            .find(|passage| passage.text.contains("not exceed 75"))
            .expect("dinner");
        assert_eq!(dinner.kind, PassageKind::Paragraph);
        assert!(dinner.section_path.iter().any(|item| item == "1. Meals"));
        assert!(dinner.comparators.iter().any(|item| {
            item.kind == ComparatorKind::Le && item.value.as_deref() == Some("75")
        }));
        assert!(!dinner
            .comparators
            .iter()
            .any(|item| item.kind == ComparatorKind::Gt));
        assert!(dinner
            .overrides
            .iter()
            .any(|item| item.kind == OverrideKind::SubjectTo));
        assert!(dinner.cross_refs.iter().any(|item| item.target == "2"));

        let breakfast = manifest
            .passages
            .iter()
            .find(|passage| {
                passage.kind == PassageKind::ListItem && passage.text.contains("25 dollars")
            })
            .expect("breakfast item");
        assert!(breakfast
            .numbers
            .iter()
            .any(|number| number.canonical == "25"
                && number.role == crate::ingest::NumberRole::Quantity));

        let cell = manifest
            .passages
            .iter()
            .find(|passage| {
                passage.kind == PassageKind::TableCell && passage.text.contains("40 dollars")
            })
            .expect("taxi cell");
        assert_eq!(cell.row, Some(2));
        assert_eq!(cell.col, Some(1));
        assert!(cell
            .overrides
            .iter()
            .any(|item| item.kind == OverrideKind::Exception));
        assert!(cell.normative);

        let table = manifest
            .passages
            .iter()
            .find(|passage| passage.kind == PassageKind::Table)
            .expect("table");
        assert!(table.text.contains("25 dollars"));
        assert!(
            table.numbers.is_empty(),
            "table grid must not double-count cells"
        );
        let table_box = table.bbox.as_ref().expect("table bbox");
        assert_eq!(table_box.x0.as_str(), "40");
        assert_eq!(table_box.y1.as_str(), "360");

        let caption = manifest
            .passages
            .iter()
            .find(|passage| passage.kind == PassageKind::Caption)
            .expect("caption");
        assert_eq!(caption.text, "Table 1: Daily caps");
        assert!(caption.bbox.is_some());

        let formula = manifest
            .passages
            .iter()
            .find(|passage| passage.kind == PassageKind::Formula)
            .expect("formula");
        assert_eq!(
            formula.formula.as_deref(),
            Some(r"reimbursement = \min(actual, 75)")
        );
        assert!(formula
            .numbers
            .iter()
            .any(|number| number.canonical == "75"));

        let page_two = manifest
            .passages
            .iter()
            .find(|passage| passage.text.contains("67 cents"))
            .expect("page two");
        assert_eq!(page_two.pages, vec![2]);

        let code = manifest
            .passages
            .iter()
            .find(|passage| passage.kind == PassageKind::Code)
            .expect("code");
        assert_eq!(code.heading.as_deref(), Some("Python"));
        assert_eq!(code.text, "limit = 75");
        assert!(code.numbers.iter().any(|number| number.canonical == "75"));
    }

    #[test]
    fn eight_locations_and_loc_tags_become_boxes() {
        let xml = r#"<doclang>
          <text><loc_10/><loc_20/><loc_30/><loc_40/>Tagged box</text>
          <formula>
            <location value="1"/><location value="2"/><location value="3"/><location value="4"/>
            <location value="5"/><location value="6"/><location value="7"/><location value="8"/>
            a+b
          </formula>
        </doclang>"#;
        let manifest = parse("loc.dclg", xml).expect("parse");
        let tagged = manifest
            .passages
            .iter()
            .find(|passage| passage.text == "Tagged box")
            .expect("loc tags");
        let box_ = tagged.bbox.as_ref().expect("bbox");
        assert_eq!(box_.x0.as_str(), "10");
        assert_eq!(box_.y1.as_str(), "40");
        let formula = manifest
            .passages
            .iter()
            .find(|passage| passage.kind == PassageKind::Formula)
            .expect("quad");
        let quad = formula.bbox.as_ref().expect("quad");
        assert_eq!(quad.corners.len(), 8);
        assert_eq!(quad.x1.as_str(), "5");
        assert_eq!(quad.y1.as_str(), "6");
    }

    #[test]
    fn malformed_xml_is_an_error() {
        let error = parse("bad.dclg", "<doclang><text>").expect_err("error");
        assert!(error.contains("invalid DocLang XML"), "{error}");
    }
}
