//! A draft its server cannot take (offline, or no answer) is kept on this computer: it
//! stays listed in Drafts, opens again, and is saved again until the server has it, once.
//! In GPUI's test app with a server in memory, as `app_tests`.

use super::app_tests::{sent, signed_in, undo_time, wait, write_new};
use super::*;
use nimbra_core::testing::Fake;
use std::sync::atomic::Ordering::SeqCst;

fn server() -> Arc<Fake> {
    Fake::new("me@example.com")
}

/// Closes the composer and keeps its draft, as Escape then Return do.
fn close_and_keep(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) {
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    if nimbra.read_with(cx, |n, _| n.compose_ask) {
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
    assert!(nimbra.read_with(cx, |n, _| n.compose.is_none()), "closed");
}

/// The bodies of the drafts the server has.
fn drafts_on_server(fake: &Fake) -> Vec<String> {
    let drafts = fake.drafts.lock().unwrap();
    let mut bodies: Vec<String> = drafts.values().map(|d| d.body.trim().to_string()).collect();
    bodies.sort();
    bodies
}

/// How many drafts wait on this computer.
fn local(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> usize {
    nimbra.read_with(cx, |n, _| n.local_waiting())
}

/// A new message to Mira written and closed to keep while the server cannot be reached.
fn kept_offline(fake: &Fake, nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) {
    fake.offline.store(true, SeqCst);
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    close_and_keep(nimbra, cx);
    wait(cx, Duration::from_secs(1));
}

/// Its row in Drafts, made up while the server has not listed it.
fn drafts_row(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> Option<usize> {
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Drafts, cx));
    wait(cx, Duration::from_millis(500));
    nimbra.read_with(cx, |n, _| n.mails.iter().position(|m| m.subject == "Lunch"))
}

#[test]
fn a_draft_closed_while_offline_stays_closed_and_listed_as_kept_here() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    kept_offline(&fake, &nimbra, cx);
    // Before: it came back on screen saying it was not saved, and showed nowhere else.
    assert!(
        nimbra.read_with(cx, |n, _| n.compose.is_none()),
        "not back on screen"
    );
    assert_eq!(local(&nimbra, cx), 1);
    let row = drafts_row(&nimbra, cx).expect("listed in Drafts");
    nimbra.read_with(cx, |n, _| {
        let mail = &n.mails[row];
        assert!(n.kept_locally(mail), "says it is kept here");
        assert!(!n.draft_saving(mail), "not dimmed: it opens");
    });
    assert!(drafts_on_server(&fake).is_empty());
}

#[test]
fn a_draft_kept_here_is_saved_once_the_server_answers_again() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    kept_offline(&fake, &nimbra, cx);
    // Still offline: tried again, still kept.
    wait(cx, crate::outbox::RETRY_EVERY);
    assert_eq!(local(&nimbra, cx), 1);
    fake.offline.store(false, SeqCst);
    wait(cx, crate::outbox::RETRY_EVERY);
    wait(cx, Duration::from_secs(1));
    assert_eq!(drafts_on_server(&fake), ["See you at noon"]);
    assert_eq!(local(&nimbra, cx), 0, "nothing kept here any more");
    wait(cx, Duration::from_secs(1));
    assert_eq!(kept_on_disk(&nimbra, cx), 0, "nor on disk");
    // And no more saves after: one draft, saved once.
    wait(cx, crate::outbox::RETRY_EVERY * 2);
    assert_eq!(drafts_on_server(&fake).len(), 1);
}

#[test]
fn a_draft_kept_here_opens_again_and_only_its_latest_text_reaches_the_server() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    kept_offline(&fake, &nimbra, cx);
    let row = drafts_row(&nimbra, cx).expect("listed in Drafts");
    nimbra.update(cx, |n, cx| {
        n.on_desk(None, cx, |n, cx| n.open_draft(row, false, cx))
    });
    cx.run_until_parked();
    let status = nimbra.read_with(cx, |n, _| n.compose.as_ref().map(|c| c.local));
    assert_eq!(status, Some(true), "its own composer, still kept here");
    cx.simulate_input(" sharp");
    wait(cx, Duration::from_secs(3));
    close_and_keep(&nimbra, cx);
    fake.offline.store(false, SeqCst);
    wait(cx, crate::outbox::RETRY_EVERY);
    wait(cx, Duration::from_secs(1));
    assert_eq!(drafts_on_server(&fake), ["See you at noon sharp"]);
    assert_eq!(local(&nimbra, cx), 0);
}

#[test]
fn a_draft_kept_here_and_sent_goes_once_and_is_kept_no_more() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    kept_offline(&fake, &nimbra, cx);
    let row = drafts_row(&nimbra, cx).expect("listed in Drafts");
    nimbra.update(cx, |n, cx| {
        n.on_desk(None, cx, |n, cx| n.open_draft(row, false, cx))
    });
    cx.run_until_parked();
    fake.offline.store(false, SeqCst);
    cx.simulate_keystrokes("secondary-enter");
    let undo = undo_time(&nimbra, cx);
    wait(cx, undo);
    wait(cx, crate::outbox::RETRY_EVERY * 2);
    assert_eq!(sent(&fake).len(), 1);
    assert_eq!(local(&nimbra, cx), 0);
    assert!(drafts_on_server(&fake).is_empty(), "no draft left behind");
}

#[test]
fn an_open_draft_whose_save_cannot_reach_the_server_says_saved_locally() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    fake.offline.store(true, SeqCst);
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    wait(cx, Duration::from_secs(5));
    let (local, error) = nimbra.read_with(cx, |n, _| {
        let composer = n.compose.as_ref().expect("open");
        (composer.local, composer.error.clone())
    });
    // Before: "The draft was not saved: You're offline…" under the composer.
    assert!(local);
    assert_eq!(error, None);
}

#[test]
fn only_a_save_that_did_not_reach_the_server_is_kept_here() {
    use super::composer::waits_for_server;
    assert!(waits_for_server(&anyhow::Error::from(mail::Offline)));
    assert!(waits_for_server(
        &anyhow::Error::from(mail::Offline).context("APPEND")
    ));
    assert!(waits_for_server(&anyhow::Error::from(mail::Busy)));
    // A server that took too long ("The mail server took too long"), not offline.
    let slow = mail::NoAnswer {
        host: "imap.zoho.com".into(),
    };
    assert!(waits_for_server(&anyhow::Error::from(slow)));
    // A refusal is said in the composer, as before: kept here, it would never get through.
    assert!(!waits_for_server(&anyhow::anyhow!("Message too large")));
}

/// The messages kept on disk for the shown account, that the next launch picks up.
fn kept_on_disk(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> usize {
    nimbra.read_with(cx, |n, _| {
        let store = n.store_of(&n.account_id.clone()).expect("its store");
        store.names("sending-").len()
    })
}

#[test]
fn a_draft_kept_here_is_on_disk_once_and_still_once_after_quitting() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    kept_offline(&fake, &nimbra, cx);
    // A crash now would not lose it.
    assert_eq!(kept_on_disk(&nimbra, cx), 1);
    // Tried again and kept again: still one copy.
    wait(cx, crate::outbox::RETRY_EVERY * 2);
    assert_eq!(kept_on_disk(&nimbra, cx), 1);
    // Quitting writes it as it is then, in place of that copy.
    nimbra.update(cx, |n, cx| n.finish_before_quit(cx));
    wait(cx, Duration::from_secs(1));
    assert_eq!(kept_on_disk(&nimbra, cx), 1);
}

#[test]
fn a_reply_kept_here_says_draft_on_its_conversation() {
    let fake = server();
    let at = super::composer::now_ms() - 3_600_000;
    fake.add_message("t1", "m1", &["INBOX"], at);
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        assert!(n.open_listed(&account, "t1", cx), "t1 is listed");
    });
    wait(cx, Duration::from_secs(1));
    fake.offline.store(true, SeqCst);
    nimbra.update(cx, |n, cx| n.open_compose(ComposeKind::Reply, cx));
    cx.run_until_parked();
    cx.simulate_input("Sounds good");
    close_and_keep(&nimbra, cx);
    wait(cx, Duration::from_secs(1));
    nimbra.read_with(cx, |n, _| {
        let row = n.row_of("t1", &n.account_id).expect("t1 listed");
        assert!(n.local_draft_in(&n.mails[row]), "its draft is kept here");
        assert!(n.holds_draft(&n.mails[row]), "says Draft");
    });
}

#[test]
fn a_draft_left_kept_here_by_an_earlier_run_shows_in_drafts_until_it_is_saved() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    fake.offline.store(true, SeqCst);
    // What quitting left: a draft its server could not take, picked up at launch.
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        let client = n.client_for(None).expect("signed in");
        let store = n.store_of(&account);
        let mail = crate::sending::QueuedMail {
            draft_id: None,
            outgoing: mail::Outgoing {
                to: "mira@example.com".into(),
                subject: "Lunch".into(),
                body: "See you at noon".into(),
                ..Default::default()
            },
        };
        let stage = crate::sending::Stage::Writing;
        let job =
            crate::sending::Job::unfinished(account, 0, client, store, mail, stage).expect("a job");
        assert!(job.keep());
        n.pick_up_send(job, cx);
    });
    wait(cx, Duration::from_secs(1));
    // Before: only a notice said it was kept; nothing showed it.
    let row = drafts_row(&nimbra, cx).expect("listed in Drafts");
    nimbra.read_with(cx, |n, _| assert!(n.kept_locally(&n.mails[row])));
    assert!(
        nimbra.read_with(cx, |n, _| n.compose.is_none()),
        "not opened on screen"
    );
    fake.offline.store(false, SeqCst);
    wait(cx, crate::outbox::RETRY_EVERY);
    wait(cx, Duration::from_secs(1));
    assert_eq!(drafts_on_server(&fake), ["See you at noon"]);
    assert_eq!(local(&nimbra, cx), 0);
    assert_eq!(kept_on_disk(&nimbra, cx), 0);
}

#[test]
fn a_reply_kept_here_opens_again_from_its_conversation() {
    let fake = server();
    let at = super::composer::now_ms() - 3_600_000;
    fake.add_message("t1", "m1", &["INBOX"], at);
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        assert!(n.open_listed(&account, "t1", cx), "t1 is listed");
    });
    wait(cx, Duration::from_secs(1));
    fake.offline.store(true, SeqCst);
    nimbra.update(cx, |n, cx| n.open_compose(ComposeKind::Reply, cx));
    cx.run_until_parked();
    cx.simulate_input("Sounds good");
    close_and_keep(&nimbra, cx);
    wait(cx, Duration::from_secs(1));
    // Edit draft on the conversation, not in Drafts: before, it asked the server, which
    // has no copy, and nothing opened.
    nimbra.update(cx, |n, cx| {
        let row = n.row_of("t1", &n.account_id).expect("t1 listed");
        n.selected = row;
        n.open_draft(row, false, cx);
    });
    cx.run_until_parked();
    nimbra.read_with(cx, |n, _| {
        let composer = n.compose.as_ref().expect("its composer is back");
        assert!(composer.local, "the one kept here");
    });
    close_and_keep(&nimbra, cx);
    fake.offline.store(false, SeqCst);
    wait(cx, crate::outbox::RETRY_EVERY);
    wait(cx, Duration::from_secs(1));
    let saved = drafts_on_server(&fake);
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert!(saved[0].starts_with("Sounds good"), "{saved:?}");
}

#[test]
fn a_draft_left_kept_here_shows_at_launch_before_its_save_is_answered() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        let client = n.client_for(None).expect("signed in");
        let store = n.store_of(&account);
        let mail = crate::sending::QueuedMail {
            draft_id: None,
            outgoing: mail::Outgoing {
                to: "mira@example.com".into(),
                subject: "Lunch".into(),
                body: "See you at noon".into(),
                ..Default::default()
            },
        };
        let stage = crate::sending::Stage::Writing;
        let job =
            crate::sending::Job::unfinished(account, 0, client, store, mail, stage).expect("a job");
        assert!(job.keep());
        n.pick_up_send(job, cx);
        // Before: hidden until the server answered (on a lost connection, minutes).
        assert_eq!(n.local_waiting(), 1, "shown at once, kept here");
    });
    wait(cx, Duration::from_secs(2));
    assert_eq!(drafts_on_server(&fake).len(), 1, "saved once");
    nimbra.read_with(cx, |n, _| assert_eq!(n.local_waiting(), 0));
    assert_eq!(kept_on_disk(&nimbra, cx), 0, "nothing left on disk");
}
