//! Grid geometry of the icons view

/// Cell width, in cells
pub const CELL_WIDTH: u16 = 16;
/// Cell height: glyph line plus two lines for the name
pub const CELL_HEIGHT: u16 = 3;

/// Grid columns that fit in `width` (at least one)
pub fn grid_columns(width: u16) -> usize {
    (width / CELL_WIDTH).max(1) as usize
}

/// Move `index` by `dx` cells and `dy` rows in a grid of `len` entries with
/// `cols` columns, staying inside the grid
pub fn move_in_grid(index: usize, len: usize, cols: usize, dx: isize, dy: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let cols = cols.max(1) as isize;
    let target = index as isize + dx + dy * cols;
    if dy != 0 && !(0..len as isize).contains(&target) {
        // Leaving the grid vertically: clamp to the first/last entry instead of wrapping
        return if dy < 0 {
            index % cols as usize
        } else {
            len - 1
        };
    }
    target.clamp(0, len as isize - 1) as usize
}

/// First visible row so that `selected`'s row is on screen
pub fn scroll_to(selected: usize, cols: usize, first_row: usize, visible_rows: usize) -> usize {
    let row = selected / cols.max(1);
    let visible_rows = visible_rows.max(1);
    if row < first_row {
        row
    } else if row >= first_row + visible_rows {
        row + 1 - visible_rows
    } else {
        first_row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fit_the_width() {
        assert_eq!(grid_columns(0), 1);
        assert_eq!(grid_columns(31), 1);
        assert_eq!(grid_columns(32), 2);
        assert_eq!(grid_columns(100), 6);
    }

    #[test]
    fn moves_in_two_dimensions() {
        // 10 entries in 4 columns: rows [0..4) [4..8) [8..10)
        assert_eq!(move_in_grid(5, 10, 4, 1, 0), 6);
        assert_eq!(move_in_grid(5, 10, 4, -1, 0), 4);
        assert_eq!(move_in_grid(5, 10, 4, 0, 1), 9);
        assert_eq!(move_in_grid(5, 10, 4, 0, -1), 1);
        assert_eq!(move_in_grid(1, 10, 4, 0, -1), 1);
        assert_eq!(move_in_grid(7, 10, 4, 0, 1), 9);
        assert_eq!(move_in_grid(9, 10, 4, 1, 0), 9);
        assert_eq!(move_in_grid(0, 10, 4, -1, 0), 0);
        assert_eq!(move_in_grid(3, 0, 4, 1, 0), 0);
    }

    #[test]
    fn scrolls_to_keep_the_selection_visible() {
        assert_eq!(scroll_to(0, 4, 0, 3), 0);
        assert_eq!(scroll_to(13, 4, 0, 3), 1);
        assert_eq!(scroll_to(2, 4, 2, 3), 0);
        assert_eq!(scroll_to(9, 4, 1, 3), 1);
    }
}
