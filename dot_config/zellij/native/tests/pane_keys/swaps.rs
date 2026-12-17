use super::*;

fn apply_move(order: &mut Vec<usize>, moved_id: usize, position: usize) {
    // Mirrors the zellij server's move_tab_to_position: re-insert at the target slot.
    let current = order.iter().position(|id| *id == moved_id).unwrap();
    let target = position.min(order.len() - 1);
    let id = order.remove(current);
    order.insert(target, id);
}

fn snapshot(order: &[usize]) -> Vec<Tab> {
    order
        .iter()
        .enumerate()
        .map(|(position, id)| Tab { id: *id, position })
        .collect()
}

#[test]
fn swap_plan_rejects_self_and_unavailable_tabs() {
    let tabs = [
        Tab {
            id: 10,
            position: 0,
        },
        Tab {
            id: 20,
            position: 1,
        },
    ];
    assert!(Swap::plan(1, &tabs, 10, 1).is_none(), "swapping with self");
    assert!(
        Swap::plan(1, &tabs, 10, 3).is_none(),
        "no tab at that position"
    );
    assert!(Swap::plan(1, &tabs, 30, 2).is_none(), "unknown source tab");
    let swap = Swap::plan(1, &tabs, 10, 2).unwrap();
    assert_eq!((swap.target_id, swap.target_position), (20, 1));
    assert!(!swap.needs_target_move, "adjacent swap needs one move");
}

#[test]
fn target_move_waits_for_the_source_move_to_land() {
    let tabs = [
        Tab {
            id: 10,
            position: 0,
        },
        Tab {
            id: 20,
            position: 1,
        },
        Tab {
            id: 30,
            position: 2,
        },
    ];
    let swap = Swap::plan(7, &tabs, 10, 3).unwrap();
    assert!(swap.needs_target_move);
    assert_eq!(
        swap.target_move(Some(2)),
        Some(Action::MoveTabToPosition {
            id: 30,
            position: 0
        })
    );
    assert!(swap.target_move(Some(0)).is_none(), "first move failed");
    let adjacent = Swap::plan(8, &tabs, 10, 2).unwrap();
    assert!(
        adjacent.target_move(Some(1)).is_none(),
        "adjacent swap completes with the first move"
    );
}

#[test]
fn rapid_input_cannot_overwrite_an_in_flight_swap() {
    let tabs = [
        Tab {
            id: 10,
            position: 0,
        },
        Tab {
            id: 20,
            position: 1,
        },
        Tab {
            id: 30,
            position: 2,
        },
    ];
    let mut plugin = PaneKeys {
        swap: Some(Swap::plan(7, &tabs, 10, 3).unwrap()),
        ..Default::default()
    };
    plugin.start_swap(2);
    let swap = plugin.swap.expect("in-flight swap kept");
    assert_eq!(swap.generation, 7);
    assert_eq!((swap.source_id, swap.target_id), (10, 30));
}

#[test]
fn finishing_swap_stays_guarded_until_its_own_completion() {
    let tabs = [
        Tab {
            id: 10,
            position: 0,
        },
        Tab {
            id: 20,
            position: 1,
        },
        Tab {
            id: 30,
            position: 2,
        },
    ];
    let mut swap = Swap::plan(7, &tabs, 10, 3).unwrap();
    swap.finishing = true;
    let mut plugin = PaneKeys {
        swap: Some(swap),
        ..Default::default()
    };
    plugin.complete_swap(&swap_context(8));
    assert!(
        plugin.swap.is_some(),
        "a stale completion must not release the in-flight guard"
    );
    plugin.complete_swap(&swap_context(7));
    assert!(
        plugin.swap.is_none(),
        "the final move's completion releases the guard"
    );
    plugin.complete_swap(&swap_context(7));
}

#[test]
fn swaps_use_at_most_two_direct_moves_and_keep_the_intermediates() {
    for source_position in 0..4 {
        for target_position in 0..4 {
            if source_position == target_position {
                continue;
            }
            let mut order = vec![0, 1, 2, 3];
            let source_id = order[source_position];
            let target_id = order[target_position];
            let swap = Swap::plan(1, &snapshot(&order), source_id, target_position + 1)
                .expect("planned swap");
            let mut moves = 0;

            if let Action::MoveTabToPosition { id, position } = swap.source_move() {
                assert_eq!((id, position), (source_id as u64, target_position as u64));
                apply_move(&mut order, id as usize, position as usize);
                moves += 1;
            }
            let source_position_now = order.iter().position(|id| *id == source_id);
            if let Some(Action::MoveTabToPosition { id, position }) =
                swap.target_move(source_position_now)
            {
                assert_eq!((id, position), (target_id as u64, source_position as u64));
                apply_move(&mut order, id as usize, position as usize);
                moves += 1;
            }

            let adjacent = source_position.abs_diff(target_position) == 1;
            assert_eq!(moves, if adjacent { 1 } else { 2 });
            let mut expected = vec![0, 1, 2, 3];
            expected.swap(source_position, target_position);
            assert_eq!(order, expected, "{source_position} <-> {target_position}");
        }
    }
}
