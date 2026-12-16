use super::test_support::{
    contents, ctrl, key, named, padded, plain, shift, typed, with_right_hud,
};
use super::*;

#[test]
fn motions_step_over_whole_clusters_and_reach_blank_cells() {
    let mut view = View::new(
        contents(
            &[],
            &["a界bc", "e\u{301}f", "0123456789"],
            &[],
            Some((3, 0)),
        ),
        false,
    );
    assert_eq!(view.cursor, (0, 3));
    view.key(key('h'));
    view.key(key('h'));
    assert_eq!(view.cursor, (0, 0));
    assert_eq!(view.key(key('h')), Outcome::Unchanged);
    typed(&mut view, "llllllllll");
    assert_eq!(view.cursor, (0, 9));
    assert_eq!(view.key(key('l')), Outcome::Unchanged);
    assert_eq!(view.key(key('k')), Outcome::Unchanged);
    typed(&mut view, "jjj");
    assert_eq!(view.cursor, (2, 9));
    assert_eq!(view.key(key('j')), Outcome::Unchanged);
    typed(&mut view, "hhh");
    view.key(key('k'));
    assert_eq!(view.cursor, (1, 6));
    typed(&mut view, "hhhhh");
    assert_eq!(view.cursor, (1, 1));
    view.key(key('h'));
    assert_eq!(view.cursor, (1, 0));
    view.key(key('l'));
    assert_eq!(view.cursor, (1, 1));
}

#[test]
fn vi_word_line_and_screen_motions_work() {
    let mut view = View::new(
        contents(
            &[],
            &["  foo.bar baz", "next_word end", "last"],
            &[],
            Some((0, 0)),
        ),
        false,
    );
    view.render(3, 20);
    view.key(key('^'));
    assert_eq!(view.cursor, (0, 2));
    view.key(key('w'));
    assert_eq!(view.cursor, (0, 5)); // '.'
    view.key(key('w'));
    assert_eq!(view.cursor, (0, 6)); // 'bar'
    view.key(key('e'));
    assert_eq!(view.cursor, (0, 8)); // 'r'
    view.key(key('w'));
    assert_eq!(view.cursor, (0, 10)); // 'baz'
    view.key(key('w'));
    assert_eq!(view.cursor, (1, 0)); // 'next_word'
    view.key(key('b'));
    assert_eq!(view.cursor, (0, 10)); // 'baz'
    view.key(key('B'));
    assert_eq!(view.cursor, (0, 2)); // 'foo.bar'
    view.key(key('W'));
    assert_eq!(view.cursor, (0, 10)); // 'baz'
    view.key(key('0'));
    assert_eq!(view.cursor, (0, 0));
    view.key(key('$'));
    assert_eq!(view.cursor, (0, 12));
    view.key(key('G'));
    assert_eq!(view.cursor.0, 2);
    view.key(key('g'));
    assert_eq!(view.cursor.0, 0);
    view.key(key('L'));
    assert_eq!(view.cursor.0, 2);
    view.key(key('M'));
    assert_eq!(view.cursor.0, 1);
    view.key(key('H'));
    assert_eq!(view.cursor.0, 0);
}

#[test]
fn paragraph_motions_jump_between_blank_line_boundaries_and_repeat() {
    let lines = ["one", "two", "", "", "three", "four", "", "five", "six"];
    let mut view = View::new(contents(&[], &lines, &[], Some((0, 0))), false);

    assert_eq!(view.key(key('}')), Outcome::Redraw);
    assert_eq!(view.cursor.0, 2);
    assert_eq!(view.key(key('}')), Outcome::Redraw);
    assert_eq!(view.cursor.0, 6);
    assert_eq!(view.key(key('{')), Outcome::Redraw);
    assert_eq!(view.cursor.0, 3);
    assert_eq!(view.key(key('2')), Outcome::Redraw);
    assert_eq!(view.key(key('}')), Outcome::Redraw);
    assert_eq!(view.cursor.0, 8);
    assert_eq!(view.key(key('}')), Outcome::Unchanged);
}

#[test]
fn char_find_repeat_bracket_match_and_count_prefixes_work() {
    let mut view = View::new(
        contents(
            &[],
            &[
                "alpha:beta:gamma",
                "fn call(a, [1, 2]) {",
                "    let x = (a + 1);",
                "}",
                "line 5",
            ],
            &[],
            Some((0, 0)),
        ),
        false,
    );
    view.render(5, 30);

    // f / ; / , / F / t / T
    typed(&mut view, "f:");
    assert_eq!(view.cursor, (0, 5));
    view.key(key(';'));
    assert_eq!(view.cursor, (0, 10));
    view.key(key(','));
    assert_eq!(view.cursor, (0, 5));
    typed(&mut view, "ta");
    assert_eq!(view.cursor, (0, 8)); // before 'a' in beta
    view.key(key(';'));
    assert_eq!(view.cursor, (0, 11)); // before first 'a' in gamma
    typed(&mut view, "Tb");
    assert_eq!(view.cursor, (0, 7)); // after 'b' in beta
    typed(&mut view, "Fa");
    assert_eq!(view.cursor, (0, 4)); // second 'a' in alpha

    // Count prefixes: 2f: from col 0, 2j, 3G, 2w
    view.key(key('0'));
    typed(&mut view, "2f:");
    assert_eq!(view.cursor, (0, 10));
    typed(&mut view, "3G");
    assert_eq!(view.cursor.0, 2);
    typed(&mut view, "1G");
    assert_eq!(view.cursor.0, 0);
    typed(&mut view, "2j");
    assert_eq!(view.cursor.0, 2);

    // Matching brackets across lines and on-line forward scan
    view.key(key('k'));
    view.key(key('0'));
    view.key(key('%')); // scans forward to '(' at col 7, jumps to ')' at col 17
    assert_eq!(view.cursor, (1, 17));
    view.key(key('%')); // back to '('
    assert_eq!(view.cursor, (1, 7));
    typed(&mut view, "f{");
    assert_eq!(view.cursor, (1, 19));
    view.key(key('%')); // jumps across lines to '}' on row 3
    assert_eq!(view.cursor, (3, 0));
    view.key(key('%')); // back to '{'
    assert_eq!(view.cursor, (1, 19));
}

#[test]
fn paging_and_half_page_motions_follow_cursor() {
    let above: Vec<String> = (0..30).map(|i| format!("a{i:02}")).collect();
    let above: Vec<&str> = above.iter().map(String::as_str).collect();
    let viewport: Vec<String> = (0..5).map(|i| format!("v{i}")).collect();
    let viewport: Vec<&str> = viewport.iter().map(String::as_str).collect();
    let mut view = View::new(contents(&above, &viewport, &[], Some((0, 0))), false);
    assert_eq!(view.cursor, (30, 0));
    view.key(key('k'));
    view.tick_scroll(DEFAULT_SCROLL_DURATION_SECS);
    let page = |rows: [&str; 5], hud: &str| {
        [
            with_right_hud(rows[0], hud, 12),
            padded(rows[1], 12),
            padded(rows[2], 12),
            padded(rows[3], 12),
            padded(rows[4], 12),
        ]
    };
    assert_eq!(
        plain(&view.render(5, 12)),
        page(["a27", "a28", "a29", "v0", "v1"], "[3/30]")
    );
    assert_eq!(view.key(ctrl('u')), Outcome::Redraw);
    assert_eq!(view.cursor, (27, 0));
    assert_eq!(view.key(ctrl('d')), Outcome::Redraw);
    assert_eq!(view.cursor, (29, 0));
    assert_eq!(view.key(named(BareKey::PageUp)), Outcome::Redraw);
    assert_eq!(view.cursor, (24, 0));
    assert!(view.is_animating());
    view.tick_scroll(DEFAULT_SCROLL_DURATION_SECS);
    assert!(!view.is_animating());
    assert_eq!(
        plain(&view.render(5, 12)),
        page(["a22", "a23", "a24", "a25", "a26"], "[8/30]")
    );
    for _ in 0..5 {
        view.key(ctrl('b'));
    }
    assert_eq!(view.cursor, (0, 0));
    assert_eq!(view.key(named(BareKey::PageUp)), Outcome::Unchanged);
    for _ in 0..7 {
        view.key(ctrl('f'));
    }
    assert_eq!(view.cursor, (34, 0));
    assert_eq!(view.top, 30);
    assert_eq!(view.key(named(BareKey::PageDown)), Outcome::Unchanged);
}

#[test]
fn smooth_scroll_glides_eased_frames_retargets_and_snaps_on_search() {
    let above: Vec<String> = (0..60).map(|i| format!("row{i:02}")).collect();
    let above: Vec<&str> = above.iter().map(String::as_str).collect();
    let viewport: Vec<String> = (60..80).map(|i| format!("row{i:02}")).collect();
    let viewport: Vec<&str> = viewport.iter().map(String::as_str).collect();
    let mut view = View::new(contents(&above, &viewport, &[], Some((0, 10))), false);
    view.render(20, 20);
    assert_eq!(view.cursor, (70, 0));
    assert_eq!(view.top, 60);
    assert!(!view.is_animating());

    // Single-row centered step stays instant (no animation).
    view.key(key('k'));
    assert_eq!(view.cursor, (69, 0));
    assert_eq!(view.top, 59);
    assert_eq!(view.render_top, 59);
    assert!(!view.is_animating());

    // Half-page scroll animates smoothly from 59 down to 49 over ~100ms while keeping
    // the rendered cursor pinned to the exact center screen row (10) on every frame.
    view.key(ctrl('u'));
    assert_eq!(view.cursor, (59, 0));
    assert_eq!(view.top, 49);
    assert!(view.is_animating());
    assert!(view.render_top < 59 && view.render_top > 49);
    assert_eq!(view.display_cursor().0 - view.render_top, 10);

    let mut seen = vec![view.render_top];
    while view.is_animating() {
        if view.tick_scroll(0.016) {
            assert_eq!(view.display_cursor().0 - view.render_top, 10);
            seen.push(view.render_top);
        }
    }
    assert!(seen.len() >= 3, "expected multi-frame glide: {seen:?}");
    assert!(seen.windows(2).all(|pair| pair[0] > pair[1]));
    assert_eq!(*seen.last().unwrap(), 49);
    assert_eq!(view.display_cursor(), (59, 0));

    // Retargeting mid-animation continues from current render_top without jumping the cursor.
    view.key(ctrl('u'));
    let mid = view.render_top;
    assert!(view.is_animating());
    assert_eq!(view.display_cursor().0 - view.render_top, 10);
    view.key(ctrl('u'));
    assert_eq!(view.top, 29);
    assert!(view.render_top <= mid);
    assert_eq!(view.display_cursor().0 - view.render_top, 10);

    // Entering Search snaps immediately to `top` so labels align with the settled viewport.
    view.key(key('s'));
    assert!(!view.is_animating());
    assert_eq!(view.render_top, 29);
    assert_eq!(view.display_cursor(), (39, 0));
}

#[test]
fn screen_motions_stay_within_viewport_and_narrow_search_hud_never_overflows() {
    let above: Vec<String> = (0..30).map(|i| format!("row{i:02}")).collect();
    let above: Vec<&str> = above.iter().map(String::as_str).collect();
    let viewport: Vec<String> = (30..40).map(|i| format!("row{i:02}")).collect();
    let viewport: Vec<&str> = viewport.iter().map(String::as_str).collect();
    let mut view = View::new(contents(&above, &viewport, &[], Some((0, 5))), false);
    view.render(10, 20);
    assert_eq!(view.top, 30);

    // H / M / L move the cursor within the current viewport without scrolling `top`.
    view.key(shift('h'));
    assert_eq!(view.top, 30);
    assert_eq!(view.cursor.0, 30);
    view.key(shift('h'));
    assert_eq!(view.top, 30);
    assert_eq!(view.cursor.0, 30);
    view.key(shift('l'));
    assert_eq!(view.top, 30);
    assert_eq!(view.cursor.0, 39);
    view.key(shift('m'));
    assert_eq!(view.top, 30);
    assert_eq!(view.cursor.0, 35);

    // Narrow search HUD never exceeds `cols` cells for any width or pattern.
    view.key(key('s'));
    for pattern in ["", "a", "abcdef", "界界界"] {
        view.pattern = pattern.to_owned();
        view.refresh_search();
        for cols in 1..=25 {
            let frame = plain(&view.render(2, cols));
            assert_eq!(frame.len(), 2, "cols={cols} pattern={pattern:?}");
            assert_eq!(
                display_width(&frame[0]),
                cols,
                "row 0 overflow for cols={cols} pattern={pattern:?}: {:?}",
                frame[0]
            );
        }
    }
}

#[test]
fn pins_cursor_to_middle_except_near_top_and_bottom_of_buffer() {
    let above: Vec<String> = (0..60).map(|i| format!("row{i:02}")).collect();
    let above: Vec<&str> = above.iter().map(String::as_str).collect();
    let viewport: Vec<String> = (60..80).map(|i| format!("row{i:02}")).collect();
    let viewport: Vec<&str> = viewport.iter().map(String::as_str).collect();
    let mut view = View::new(contents(&above, &viewport, &[], Some((0, 19))), false);
    view.render(20, 20);

    // Bottom of buffer: cursor sits below middle with top clamped at max_top (60).
    view.key(key('k'));
    assert_eq!(view.cursor.0, 78);
    assert_eq!(view.top, 60);

    // Ctrl-u from the bottom immediately scrolls a full half-page and centers the cursor.
    view.key(ctrl('u'));
    assert_eq!(view.top, 50);
    assert_eq!(view.cursor.0, 60);
    assert_eq!(view.cursor.0 - view.top, 10);

    // Middle of buffer: cursor stays pinned at display row `rows / 2` (10).
    view.key(key('4'));
    view.key(key('0'));
    view.key(key('G'));
    assert_eq!(view.cursor.0, 39);
    assert_eq!(view.top, 29);
    assert_eq!(view.cursor.0 - view.top, 10);

    // Top of buffer: top clamps at 0 while cursor moves into rows 0..10.
    view.key(key('5'));
    view.key(key('G'));
    assert_eq!(view.cursor.0, 4);
    assert_eq!(view.top, 0);

    // Ctrl-d from the top immediately scrolls a full half-page and centers the cursor.
    view.key(ctrl('d'));
    assert_eq!(view.top, 10);
    assert_eq!(view.cursor.0, 20);
    assert_eq!(view.cursor.0 - view.top, 10);
}
