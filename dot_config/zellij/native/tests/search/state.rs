use super::test_support::{found, labels, update, HOME, WIDE};
use super::*;

#[test]
fn offsets_matches_by_viewport_top_and_retains_labels_after_rebasing() {
    let mut search = Search::default();
    let rows: Vec<String> = ["foo", "bar foo"].into_iter().map(String::from).collect();
    search.update(&rows, 10, (10, 0), WIDE, "foo");
    assert_eq!(
        found(&search),
        [((10, 0), (10, 2), Some('a')), ((11, 4), (11, 6), Some('s')),]
    );
    assert_eq!(
        search.target.map(|index| search.matches[index].start),
        Some((11, 4))
    );
    search.rebase_labels(10, 60);
    search.update(&rows, 60, (61, 4), WIDE, "foo");
    assert_eq!(
        found(&search),
        [((60, 0), (60, 2), Some('a')), ((61, 4), (61, 6), Some('s')),]
    );
    assert_eq!(
        search.target.map(|index| search.matches[index].start),
        Some((60, 0))
    );
}

#[test]
fn clears_matches_and_target_for_an_empty_or_unmatched_pattern() {
    let rows = ["x x"];
    let mut search = Search::default();
    update(&mut search, &rows, HOME, WIDE, "x");
    assert_eq!(labels(&search), "as");
    assert!(search.target.is_some());
    for pattern in ["zz", ""] {
        update(&mut search, &rows, HOME, WIDE, pattern);
        assert!(search.matches.is_empty(), "{pattern:?}");
        assert_eq!(search.target, None, "{pattern:?}");
    }
    update(&mut search, &rows, HOME, WIDE, "x");
    assert_eq!(labels(&search), "as");
    assert!(search.target.is_some());
}
