//! The text of a table as rows of cells, shared by the DocLang and DoclingDocument parsers.

pub(crate) struct GridCell {
    pub row: u32,
    pub col: u32,
    pub row_span: u32,
    pub col_span: u32,
    pub text: String,
}

/// Past these sizes each cell is written once, so a hostile span cannot fill memory.
const MAX_CELLS: u64 = 1_000_000;
const MAX_TEXT: u64 = 64 * 1024 * 1024;

/// One line per row, cells separated by ` | `. A merged cell is repeated in every row and column
/// it covers. Without that the rest of the row moves left, and `Meal` in a row under a merged
/// `Europe` reads as a region.
pub(crate) fn grid_text(cells: Vec<GridCell>) -> String {
    // One line is one row, so a line break inside a cell would look like another row.
    let cells: Vec<GridCell> = cells
        .into_iter()
        .map(|cell| GridCell {
            text: cell.text.split_whitespace().collect::<Vec<_>>().join(" "),
            ..cell
        })
        .collect();
    let end = |at: u32, span: u32| u64::from(at) + u64::from(span.max(1));
    let rows = cells.iter().map(|c| end(c.row, c.row_span)).max();
    let cols = cells.iter().map(|c| end(c.col, c.col_span)).max();
    let (Some(rows), Some(cols)) = (rows, cols) else {
        return String::new();
    };
    let text = cells.iter().fold(0u64, |sum, cell| {
        let copies = u64::from(cell.row_span.max(1)) * u64::from(cell.col_span.max(1));
        sum.saturating_add(copies.saturating_mul(cell.text.len() as u64))
    });
    if rows.saturating_mul(cols) > MAX_CELLS || text > MAX_TEXT {
        return cells
            .into_iter()
            .map(|cell| cell.text)
            .collect::<Vec<_>>()
            .join("\n");
    }
    let mut grid = vec![vec![String::new(); cols as usize]; rows as usize];
    for cell in cells {
        for row in u64::from(cell.row)..end(cell.row, cell.row_span) {
            for col in u64::from(cell.col)..end(cell.col, cell.col_span) {
                grid[row as usize][col as usize].clone_from(&cell.text);
            }
        }
    }
    grid.into_iter()
        .filter(|row| row.iter().any(|text| !text.is_empty()))
        .map(|row| row.join(" | "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{grid_text, GridCell};

    fn cell(row: u32, col: u32, row_span: u32, col_span: u32, text: &str) -> GridCell {
        GridCell {
            row,
            col,
            row_span,
            col_span,
            text: text.to_string(),
        }
    }

    #[test]
    fn a_merged_cell_keeps_every_row_in_its_columns() {
        let cells = vec![
            cell(0, 0, 1, 1, "Region"),
            cell(0, 1, 1, 1, "Item"),
            cell(0, 2, 1, 1, "Limit"),
            cell(1, 0, 2, 1, "Europe"),
            cell(1, 1, 1, 1, "Hotel"),
            cell(1, 2, 1, 1, "200 dollars"),
            cell(2, 1, 1, 1, "Meal"),
            cell(2, 2, 1, 1, "75 dollars"),
        ];
        assert_eq!(
            grid_text(cells),
            "Region | Item | Limit\nEurope | Hotel | 200 dollars\nEurope | Meal | 75 dollars"
        );
    }

    #[test]
    fn a_hostile_span_is_not_expanded() {
        assert_eq!(grid_text(vec![cell(0, 0, u32::MAX, u32::MAX, "x")]), "x");
        assert_eq!(grid_text(Vec::new()), "");
    }
}
