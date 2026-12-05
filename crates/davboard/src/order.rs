//! Manual order inside a column, kept in `X-APPLE-SORT-ORDER`.
//!
//! Smaller comes first. A card dropped between two others takes the middle of
//! their values; where no whole number is left between them the column is
//! numbered afresh, which rewrites every card in it.

/// The distance between neighbours after a renumbering, and from the ends.
pub const STEP: i64 = 1024;

/// What placing one card writes.
#[derive(Debug, PartialEq, Eq)]
pub enum Placement {
    /// Only the moved card gets a new value.
    Single(i64),
    /// Every card of the column gets one: the moved card at its index, the
    /// others in their order around it.
    Renumber(Vec<i64>),
}

/// Places a card at `index` among the ascending `others` of its column.
#[must_use]
pub fn place(others: &[i64], index: usize) -> Placement {
    let index = index.min(others.len());
    let before = index.checked_sub(1).map(|i| others[i]);
    let after = others.get(index).copied();
    match (before, after) {
        (None, None) => Placement::Single(0),
        (None, Some(after)) => Placement::Single(after.saturating_sub(STEP)),
        (Some(before), None) => Placement::Single(before.saturating_add(STEP)),
        (Some(before), Some(after)) if after.saturating_sub(before) >= 2 => {
            Placement::Single(before + (after - before) / 2)
        }
        (Some(_), Some(_)) => {
            let first = others[0];
            let count = i64::try_from(others.len()).unwrap_or(i64::MAX);
            Placement::Renumber(
                (0..=count)
                    .map(|i| first.saturating_add(i * STEP))
                    .collect(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_takes_the_middle_or_a_step_beyond_the_end() {
        assert_eq!(place(&[], 0), Placement::Single(0));
        assert_eq!(place(&[100, 200], 0), Placement::Single(100 - STEP));
        assert_eq!(place(&[100, 200], 1), Placement::Single(150));
        assert_eq!(place(&[100, 200], 2), Placement::Single(200 + STEP));
        assert_eq!(place(&[100, 200], 9), Placement::Single(200 + STEP));
        assert_eq!(place(&[-5, -3], 1), Placement::Single(-4));
    }

    #[test]
    fn neighbours_without_room_between_them_renumber_the_column() {
        assert_eq!(
            place(&[7, 8, 8, 500], 2),
            Placement::Renumber(vec![7, 7 + STEP, 7 + 2 * STEP, 7 + 3 * STEP, 7 + 4 * STEP])
        );
    }
}
