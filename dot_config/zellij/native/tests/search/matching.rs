use super::test_support::{hit, spans, update, HOME, WIDE};
use super::*;

#[test]
fn finds_every_occurrence_in_reading_order_including_overlaps() {
    assert_eq!(
        spans(&hit(&["abab", "ab"], "ab")),
        [((0, 0), (0, 1)), ((0, 2), (0, 3)), ((1, 0), (1, 1))]
    );
    assert_eq!(
        spans(&hit(&["aaa"], "a")),
        [((0, 0), (0, 0)), ((0, 1), (0, 1)), ((0, 2), (0, 2))]
    );
}

#[test]
fn measures_unicode_display_cells() {
    let (wide, marked) = (["あa"], ["e\u{301}x"]);
    assert_eq!(spans(&hit(&wide, "a")), [((0, 2), (0, 2))]);
    assert_eq!(spans(&hit(&wide, "あ")), [((0, 0), (0, 1))]);
    assert_eq!(spans(&hit(&marked, "e")), [((0, 0), (0, 0))]);
    assert_eq!(spans(&hit(&marked, "x")), [((0, 1), (0, 1))]);
    assert_eq!(spans(&hit(&["🚀x"], "x")), [((0, 2), (0, 2))]);
    // Multi-codepoint grapheme clusters (ZWJ sequences, flags) match cluster width.
    let zwj_width = graphemes::cluster_width("👨\u{200d}👩\u{200d}👧");
    assert_eq!(
        spans(&hit(&["👨\u{200d}👩\u{200d}👧x"], "x")),
        [((0, zwj_width), (0, zwj_width))]
    );
    let flag_width = graphemes::cluster_width("🇺🇸");
    assert_eq!(
        spans(&hit(&["🇺🇸x"], "x")),
        [((0, flag_width), (0, flag_width))]
    );
}

#[test]
fn targets_the_first_match_after_the_cursor_wrapping_to_the_first() {
    let rows = ["x x", "x"];
    for (cursor, expected) in [
        ((0, 1), (0, 2)),
        ((0, 2), (1, 0)),
        ((1, 0), (0, 0)),
        ((5, 9), (0, 0)),
    ] {
        let mut search = Search::default();
        update(&mut search, &rows, cursor, WIDE, "x");
        assert_eq!(
            search.target.map(|index| search.matches[index].start),
            Some(expected)
        );
    }
    let mut search = Search::default();
    update(&mut search, &rows, HOME, WIDE, "zz");
    assert_eq!(search.target, None);
}

#[test]
fn tolerates_empty_rows_and_a_cursor_outside_the_viewport() {
    let mut search = Search::default();
    search.update(&[], 0, (3, 4), 0, "x");
    assert!(search.matches.is_empty());
    assert_eq!(search.target, None);
    update(&mut search, &["x"], (9, 9), 0, "x");
    assert_eq!(
        search.target.map(|index| search.matches[index].start),
        Some((0, 0))
    );
}
