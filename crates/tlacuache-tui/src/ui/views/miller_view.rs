//! Column widths of the Miller view: ancestors | current folder | folder under the cursor

/// Narrowest column, in cells
pub const MIN_COLUMN: u16 = 16;
/// Widest ancestor column, in cells
const MAX_ANCESTOR: u16 = 28;

/// How the list area is split for the Miller view
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MillerLayout {
    /// How many ancestor columns fit (nearest ancestors first)
    pub ancestors: usize,
    /// Width of each ancestor column
    pub ancestor_width: u16,
    /// Width of the current folder's column
    pub active: u16,
    /// Width of the column showing the folder under the cursor (0 when it does not fit)
    pub right: u16,
}

/// Split `width` cells for a folder `depth` levels below `/`
pub fn miller_layout(width: u16, depth: usize) -> MillerLayout {
    let right = if width >= MIN_COLUMN * 3 {
        (width * 3 / 10).max(MIN_COLUMN)
    } else {
        0
    };
    let active_min = (width * 2 / 5).max(MIN_COLUMN).min(width);
    let rest = width.saturating_sub(right + active_min);
    let ancestor_width = (width / 6).clamp(MIN_COLUMN, MAX_ANCESTOR);
    let ancestors = ((rest / ancestor_width) as usize).min(depth);
    let active = width - right - ancestors as u16 * ancestor_width;
    MillerLayout {
        ancestors,
        ancestor_width,
        active,
        right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_panels_show_ancestors_and_the_right_column() {
        let l = miller_layout(160, 5);
        assert_eq!(l.right, 48);
        assert_eq!((l.ancestors, l.ancestor_width), (1, 26));
        assert_eq!(
            l.ancestors as u16 * l.ancestor_width + l.active + l.right,
            160
        );
        assert!(l.active >= 64);
    }

    #[test]
    fn ancestors_are_limited_by_depth() {
        let l = miller_layout(400, 2);
        assert_eq!(l.ancestors, 2);
        assert_eq!(
            l.ancestors as u16 * l.ancestor_width + l.active + l.right,
            400
        );
        assert_eq!(miller_layout(400, 0).ancestors, 0);
    }

    #[test]
    fn narrow_panels_keep_only_the_current_folder() {
        assert_eq!(
            miller_layout(40, 5),
            MillerLayout {
                ancestors: 1,
                ancestor_width: 16,
                active: 24,
                right: 0
            }
        );
        assert_eq!(
            miller_layout(30, 5),
            MillerLayout {
                ancestors: 0,
                ancestor_width: 16,
                active: 30,
                right: 0
            }
        );
        assert_eq!(miller_layout(10, 5).active, 10);
        assert_eq!(miller_layout(0, 5).active, 0);
    }
}
