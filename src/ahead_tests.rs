//! The conversations likely opened next are read before they are asked for, from the server
//! too when they are not kept on this Mac (`Nimbra::rows_beside`, `fetch_beside`).

use super::app_tests::launched_with;
use super::*;
use gpui::VisualTestContext;
use nimbra_core::testing::Fake;

/// An inbox of twelve, t1 the newest, all older than the mail kept on this Mac goes back.
fn twelve() -> Arc<Fake> {
    let fake = Fake::new("me@example.com");
    let then = chrono::Utc::now().timestamp_millis() - 2 * 365 * 86_400_000;
    for n in 1..=12 {
        fake.add(Fake::thread(&format!("t{n}"), &["INBOX"], then - n * 1_000));
    }
    fake
}

/// The threads read from the server since `before` reads, in order of their names.
fn read_since(fake: &Fake, before: usize) -> Vec<String> {
    let mut ids: Vec<String> = fake.threads_read()[before..]
        .iter()
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

fn rest(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
}

fn open_row(nimbra: &Entity<Nimbra>, row: usize, cx: &mut VisualTestContext) {
    nimbra.update(cx, |nimbra, cx| {
        nimbra.open(row);
        nimbra.open_selected(cx);
    });
    cx.run_until_parked();
}

#[test]
fn the_next_two_the_way_the_list_is_gone_through_are_read_from_the_server() {
    let fake = twelve();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);
    // The top one, not read with those under it while it was lit.
    open_row(&nimbra, 0, cx);
    rest(cx, 300);

    // Opened from afar: the one below and the one above.
    let before = fake.threads_read().len();
    open_row(&nimbra, 6, cx);
    rest(cx, 300);
    assert_eq!(read_since(&fake, before), ["t6", "t7", "t8"]);

    // Down: the next two below. t8 is there.
    let before = fake.threads_read().len();
    cx.simulate_keystrokes("j");
    rest(cx, 300);
    assert_eq!(read_since(&fake, before), ["t10", "t9"]);

    // Up, and up again: the next two above.
    let before = fake.threads_read().len();
    cx.simulate_keystrokes("k k");
    rest(cx, 300);
    assert_eq!(read_since(&fake, before), ["t4", "t5"]);
}

#[test]
fn a_list_gone_through_quickly_asks_the_server_for_none_ahead() {
    let fake = twelve();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);
    open_row(&nimbra, 0, cx);
    rest(cx, 300);
    open_row(&nimbra, 4, cx);
    let before = fake.threads_read().len();
    for _ in 0..4 {
        cx.simulate_keystrokes("j");
        rest(cx, 50);
    }
    assert_eq!(
        read_since(&fake, before),
        ["t6", "t7", "t8", "t9"],
        "only those opened"
    );
    rest(cx, 300);
    assert_eq!(read_since(&fake, before).len(), 6, "then the next two");
}

#[test]
fn archiving_one_after_the_other_has_the_next_two_read() {
    let fake = twelve();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);
    open_row(&nimbra, 4, cx);
    rest(cx, 300);
    // t5 goes, t6 opens: t7 and t8 are next.
    let before = fake.threads_read().len();
    cx.simulate_keystrokes("e");
    rest(cx, 300);
    assert_eq!(read_since(&fake, before), ["t7", "t8"]);
}

#[test]
fn another_mailbox_starts_with_no_way_gone() {
    let fake = twelve();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);
    open_row(&nimbra, 6, cx);
    cx.simulate_keystrokes("k");
    rest(cx, 300);
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::AllMail, cx));
    rest(cx, 1_000);
    open_row(&nimbra, 0, cx);
    let beside = nimbra.read_with(cx, |nimbra, _| nimbra.rows_beside());
    assert_eq!(beside, [1]);
}

#[test]
fn at_the_end_of_the_list_nothing_past_it_is_looked_for() {
    let fake = twelve();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);
    open_row(&nimbra, 10, cx);
    cx.simulate_keystrokes("j");
    rest(cx, 300);
    let beside = nimbra.read_with(cx, |nimbra, _| nimbra.rows_beside());
    assert!(beside.is_empty(), "{beside:?}");
}

#[test]
fn switching_mailbox_from_the_top_after_stepping_up_resets_direction() {
    let fake = twelve();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);

    // Step up onto row 1 (t2), then switch to AllMail and open row 0 (t1):
    // t2 is row 1 in AllMail too, yet switching lists must not treat t2 -> t1 as stepping up.
    open_row(&nimbra, 2, cx);
    cx.simulate_keystrokes("k");
    rest(cx, 300);
    assert_eq!(nimbra.read_with(cx, |n, _| n.stepped), -1);

    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::AllMail, cx));
    rest(cx, 1_000);
    open_row(&nimbra, 0, cx);
    let (stepped, beside) = nimbra.read_with(cx, |n, _| (n.stepped, n.rows_beside()));
    assert_eq!(stepped, 0);
    assert_eq!(beside, [1]);

    // Step up onto row 0 (t1) in AllMail, switch back to Inbox, and open row 0 (t1) again:
    // opening the same thread in another mailbox must still reset the step direction.
    open_row(&nimbra, 1, cx);
    cx.simulate_keystrokes("k");
    rest(cx, 300);
    assert_eq!(nimbra.read_with(cx, |n, _| n.stepped), -1);

    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
    rest(cx, 1_000);
    open_row(&nimbra, 0, cx);
    let (stepped, beside) = nimbra.read_with(cx, |n, _| (n.stepped, n.rows_beside()));
    assert_eq!(stepped, 0);
    assert_eq!(beside, [1]);
}

#[test]
fn starting_a_search_after_stepping_up_resets_direction() {
    let fake = twelve();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);

    open_row(&nimbra, 2, cx);
    cx.simulate_keystrokes("k");
    rest(cx, 300);
    assert_eq!(nimbra.read_with(cx, |n, _| n.stepped), -1);

    nimbra.update(cx, |nimbra, cx| nimbra.search_for("Subject t", None, cx));
    rest(cx, 1_000);
    assert_eq!(nimbra.read_with(cx, |n, _| n.stepped), 0);

    open_row(&nimbra, 0, cx);
    let (stepped, beside) = nimbra.read_with(cx, |n, _| (n.stepped, n.rows_beside()));
    assert_eq!(stepped, 0);
    assert_eq!(beside, [1]);
}

#[test]
fn stepping_while_a_prefetch_is_running_fetches_the_new_neighbors_once_it_finishes() {
    let fake = twelve();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);
    open_row(&nimbra, 0, cx);
    rest(cx, 300);

    // Open row 5 (t6), then start its prefetch without letting its async work finish yet.
    open_row(&nimbra, 5, cx);
    let before = fake.threads_read().len();
    nimbra.update(cx, |nimbra, cx| {
        nimbra.prefetch(cx);
        assert!(nimbra.prefetching);
        assert!(!nimbra.prefetch_owed);
        // Step down to row 6 (t7) and ask for its neighbors while the first prefetch is in flight.
        nimbra.open(6);
        nimbra.open_selected(cx);
        nimbra.prefetch(cx);
        assert!(nimbra.prefetching);
        assert!(nimbra.prefetch_owed);
    });

    // Once the first prefetch finishes, the owed prefetch runs and reads t8 and t9.
    cx.run_until_parked();
    nimbra.read_with(cx, |nimbra, _| {
        assert!(!nimbra.prefetching);
        assert!(!nimbra.prefetch_owed);
        assert!(nimbra.mails[7].loaded, "t8 prefetched");
        assert!(nimbra.mails[8].loaded, "t9 prefetched");
    });
    let read = read_since(&fake, before);
    assert!(read.contains(&"t8".to_string()), "{read:?}");
    assert!(read.contains(&"t9".to_string()), "{read:?}");
}

#[test]
fn a_too_large_neighbor_is_not_prefetched_again() {
    let fake = twelve();
    fake.fail_thread("t8", nimbra_core::testing::Failure::TooLarge, usize::MAX);
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    rest(cx, 1_000);

    // Open t8 so Nimbra records BodyFailure::TooLarge for it.
    open_row(&nimbra, 7, cx);
    rest(cx, 300);

    // Move to t6 (distance 2, so stepped resets), then step down to t7 so t8 is beside it.
    open_row(&nimbra, 5, cx);
    rest(cx, 300);
    let before = fake.threads_read().len();
    cx.simulate_keystrokes("j");
    rest(cx, 300);
    nimbra.update(cx, |nimbra, cx| nimbra.prefetch(cx));
    cx.run_until_parked();
    let read = read_since(&fake, before);
    assert!(!read.contains(&"t8".to_string()), "{read:?}");
}
