//! What goes out while there is no network waits at once and says so, and Send now always
//! answers. In GPUI's test app with servers in memory, as `app_tests`.

use super::app_tests::{asked_of, launched_with, sent, server_with, wait, write_new};
use super::*;

#[test]
fn with_no_network_what_goes_out_waits_at_once_and_says_so() {
    let work = server_with("me@work.example", "w1");
    let mut app = gpui::TestAppContext::single();
    let (_one, ids, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&work));
    // Not found out by asking: a kept connection takes a minute to time out.
    nimbra.update(cx, |n, cx| {
        n.on_system_event(crate::integration::Event::NoNetwork, cx)
    });
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    cx.simulate_keystrokes("secondary-enter");
    // A save of its draft is still waiting for that connection.
    nimbra.update(cx, |n, _| n.parked[0].1.saving = true);
    let waits = |n: &Nimbra| (n.offline, n.mail_to_go(), n.outbox.changes.len());
    let undoable = |n: &Nimbra| (n.undo_window.is_some(), n.can_undo());
    assert_eq!(nimbra.read_with(cx, |n, _| waits(n)), (false, 0, 0));
    nimbra.update(cx, |n, cx| n.send_now(cx));
    assert_eq!(nimbra.read_with(cx, |n, _| waits(n)), (true, 1, 0));
    assert_eq!(nimbra.read_with(cx, |n, _| undoable(n)), (false, false));
    // Archived meanwhile: it waits as well, and Undo brings back that, not the message.
    let archived = nimbra.update(cx, |n, cx| {
        let id = n.mails[0].id.clone().expect("a thread");
        let client = n.connection.clone().expect("connected");
        n.sync_thread(
            client,
            ids[0].clone(),
            id.clone(),
            mail::Change::Archive,
            true,
            cx,
        );
        id
    });
    cx.run_until_parked();
    assert!(
        asked_of(&work, &archived).is_empty(),
        "not asked for nothing"
    );
    assert_eq!(nimbra.read_with(cx, |n, _| waits(n)), (true, 1, 1));
    // The save gives up, the network comes back, and both go once.
    nimbra.update(cx, |n, _| n.parked[0].1.saving = false);
    wait(cx, Duration::from_secs(1));
    assert_eq!(nimbra.read_with(cx, |n, _| n.queue.len()), 1);
    assert!(sent(&work).is_empty());
    nimbra.update(cx, |n, cx| {
        n.on_system_event(crate::integration::Event::Online, cx)
    });
    wait(cx, crate::outbox::RETRY_EVERY);
    assert_eq!(sent(&work).len(), 1);
    assert_eq!(asked_of(&work, &archived).len(), 1);
    assert_eq!(nimbra.read_with(cx, |n, _| waits(n)), (false, 0, 0));
}

#[test]
fn send_now_answers_while_the_draft_is_still_being_saved() {
    let work = server_with("me@work.example", "w1");
    let mut app = gpui::TestAppContext::single();
    let (_one, _ids, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&work));
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    cx.simulate_keystrokes("secondary-enter");
    nimbra.update(cx, |n, _| n.parked[0].1.saving = true);
    nimbra.update(cx, |n, cx| n.send_now(cx));
    assert!(!nimbra.read_with(cx, |n, _| n.can_undo()), "on its way");
    assert!(sent(&work).is_empty());
    nimbra.update(cx, |n, _| n.parked[0].1.saving = false);
    wait(cx, Duration::from_secs(1));
    assert_eq!(sent(&work).len(), 1);
}
