use super::test_support::{found, labels, spans, update, HOME, WIDE};
use super::*;

#[test]
fn labels_the_nearest_matches_first_breaking_ties_in_reading_order() {
    let mut search = Search::default();
    update(&mut search, &["7 7 7 7"], (0, 3), WIDE, "7");
    assert_eq!(labels(&search), "dasf");
}

#[test]
fn measures_distance_across_rows_by_the_pane_width() {
    let rows = ["xxxx", "xxxx"];
    for (width, expected) in [(4, "hfsadgjk"), (40, "fdsaghjk")] {
        let mut search = Search::default();
        update(&mut search, &rows, (0, 3), width, "x");
        assert_eq!(labels(&search), expected, "width {width}");
    }
}

#[test]
fn ranks_as_if_the_width_fitted_the_rows_when_it_does_not() {
    for width in [0, 2, 3] {
        let mut search = Search::default();
        update(&mut search, &["777", "7"], (0, 2), width, "7");
        assert_eq!(labels(&search), "fsad", "width {width}");
    }
}

#[test]
fn hands_out_lowercase_labels_before_uppercase_and_only_52_in_total() {
    let row = format!("{}7", "7 ".repeat(53));
    let mut search = Search::default();
    update(&mut search, &[&row], HOME, 400, "7");
    let labels = labels(&search);
    assert_eq!(labels.len(), 54);
    assert_eq!(&labels[..26], "asdfghjklqwertyuiopzxcvbnm");
    assert_eq!(&labels[26..52], "ASDFGHJKLQWERTYUIOPZXCVBNM");
    assert_eq!(&labels[52..], "__");
}

#[test]
fn never_labels_a_key_that_continues_the_pattern() {
    let rows = ["xaxs x"];
    let mut search = Search::default();
    update(&mut search, &rows, HOME, WIDE, "x");
    assert_eq!(labels(&search), "dfg");
    update(&mut search, &rows, HOME, WIDE, "xa");
    assert_eq!(spans(&found(&search)), [((0, 0), (0, 1))]);
}

#[test]
fn keeps_labels_of_matches_that_survive_a_longer_pattern() {
    let rows = ["eb ec eb"];
    let mut search = Search::default();
    update(&mut search, &rows, HOME, WIDE, "e");
    assert_eq!(labels(&search), "asd");
    update(&mut search, &rows, HOME, WIDE, "eb");
    assert_eq!(
        found(&search),
        [((0, 0), (0, 1), Some('a')), ((0, 6), (0, 7), Some('d'))]
    );
}

#[test]
fn offers_remembered_labels_to_the_nearest_match_first() {
    let rows = ["ab ac"];
    for (cursor, expected) in [((0, 0), "as"), ((0, 5), "sa")] {
        let mut search = Search::default();
        update(&mut search, &rows, cursor, WIDE, "ab");
        update(&mut search, &rows, cursor, WIDE, "ac");
        update(&mut search, &rows, cursor, WIDE, "a");
        assert_eq!(labels(&search), expected, "cursor {cursor:?}");
    }
}

#[test]
fn draws_the_label_after_the_match_unless_it_reaches_the_right_edge() {
    let single = |col| Match {
        start: (0, col),
        end: (0, col),
        label: None,
    };
    assert_eq!(label_column(&single(8), 80), 9);
    assert_eq!(label_column(&single(78), 80), 79);
    assert_eq!(label_column(&single(79), 80), 79);
    assert_eq!(label_column(&single(8), 0), 9);
}
