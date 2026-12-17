use super::*;

pub(super) const HOME: Position = (0, 0);
pub(super) const WIDE: usize = 80;

/// A match as `(start, end, label)`.
pub(super) type Hit = (Position, Position, Option<char>);

pub(super) fn update(
    search: &mut Search,
    rows: &[&str],
    cursor: Position,
    width: usize,
    pattern: &str,
) {
    let rows: Vec<String> = rows.iter().map(|row| String::from(*row)).collect();
    search.update(&rows, 0, cursor, width, pattern);
}

/// Matches of one update in a `WIDE` pane searched from its top left.
pub(super) fn hit(rows: &[&str], pattern: &str) -> Vec<Hit> {
    let mut search = Search::default();
    update(&mut search, rows, HOME, WIDE, pattern);
    found(&search)
}

/// Matches in reading order.
pub(super) fn found(search: &Search) -> Vec<Hit> {
    search
        .matches
        .iter()
        .map(|m| (m.start, m.end, m.label))
        .collect()
}

/// Labels as a string, `_` for unlabelled, in reading order.
pub(super) fn labels(search: &Search) -> String {
    found(search)
        .iter()
        .map(|hit| hit.2.map_or('_', |label| label))
        .collect()
}

pub(super) fn spans(hits: &[Hit]) -> Vec<(Position, Position)> {
    hits.iter().map(|hit| (hit.0, hit.1)).collect()
}
