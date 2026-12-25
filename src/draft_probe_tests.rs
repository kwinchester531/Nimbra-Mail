//! Drafts opened from Drafts, then saved, closed, erased or deleted. In GPUI's test app
//! with a server in memory, as `app_tests`.

use super::app_tests::{signed_in, wait};
use super::*;
use nimbra_core::testing::Fake;

/// (to, subject, text) of each draft on the server.
fn drafts(fake: &Fake) -> Vec<(String, String, String)> {
    fake.drafts
        .lock()
        .unwrap()
        .values()
        .map(|d| (d.to.clone(), d.subject.clone(), d.body.clone()))
        .collect()
}

/// A server with a draft "d1" to Mira (not a reply) whose text is `body`, listed in Drafts as
/// its thread "dt1".
fn a_draft(body: &str) -> Arc<Fake> {
    let fake = Fake::new("me@example.com");
    let at = super::composer::now_ms() - 60_000;
    fake.add_message("dt1", "m-d1", &["DRAFT"], at);
    let draft = mail::Outgoing {
        to: "mira@example.com".into(),
        subject: "Lunch".into(),
        body: body.into(),
        ..Default::default()
    };
    fake.drafts.lock().unwrap().insert("d1".into(), draft);
    fake.draft_threads
        .lock()
        .unwrap()
        .insert("d1".into(), "dt1".into());
    fake
}

/// Edit draft on its row in Drafts.
fn edit_in_drafts(nimbra: &Entity<Nimbra>, thread: &str, cx: &mut gpui::VisualTestContext) {
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Drafts, cx));
    wait(cx, Duration::from_secs(1));
    let thread = thread.to_string();
    nimbra.update(cx, |n, cx| {
        let row = n.row_of(&thread, &n.account_id.clone()).expect("in Drafts");
        n.on_desk(None, cx, |n, cx| n.open_draft(row, false, cx));
    });
    cx.run_until_parked();
}

/// The open composer's message as it would be saved.
fn written(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> Option<mail::Outgoing> {
    nimbra.read_with(cx, |n, cx| n.compose.as_ref().map(|c| c.outgoing(cx)))
}

/// Puts `text` as the last line of the open composer, as typing does, without running
/// anything it starts.
fn type_at_end(n: &mut Nimbra, text: &str, cx: &mut Context<Nimbra>) {
    let Some(composer) = &mut n.compose else {
        panic!("a composer");
    };
    let line = composer.lines.last().cloned().expect("a line");
    let now = format!("{}{text}", line.read(cx).text());
    line.update(cx, |input, cx| input.set(now, usize::MAX, cx));
    n.composer_changed(cx);
}

#[test]
fn a_long_draft_opened_from_drafts_keeps_every_line_when_saved_again() {
    let body: Vec<String> = (1..=500).map(|n| format!("Line {n}")).collect();
    let body = body.join("\n");
    let fake = a_draft(&body);
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    let out = written(&nimbra, cx).expect("open");
    assert_eq!(out.body.lines().count(), 500, "as it was saved");
    nimbra.update(cx, |n, cx| type_at_end(n, " and more", cx));
    wait(cx, Duration::from_secs(5));
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].2.lines().count(), 500);
    assert!(saved[0].2.ends_with("Line 500 and more"));
}

#[test]
fn a_draft_emptied_and_closed_does_not_keep_what_it_had() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| {
        let composer = n.compose.as_mut().expect("open");
        composer.chips = Default::default();
        for input in [composer.to.clone(), composer.subject.clone()]
            .into_iter()
            .chain(composer.lines.iter().cloned())
        {
            input.update(cx, |input, cx| input.set(String::new(), 0, cx));
        }
        n.composer_changed(cx);
    });
    wait(cx, Duration::from_secs(5));
    nimbra.update(cx, |n, cx| n.close_compose(cx));
    wait(cx, Duration::from_secs(30));
    // Discarded once the time to undo is over: not kept with what was erased, nor empty.
    assert!(drafts(&fake).is_empty(), "{:?}", drafts(&fake));
}

#[test]
fn a_draft_emptied_in_the_editor_and_closed_is_discarded() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| {
        let composer = n.compose.as_mut().expect("open");
        // Erased in the editor (which tests do not have, so said here, and closed before it
        // is drawn), where the signature stays apart; the plain lines beside it keep the text
        // the draft opened with.
        composer.rich = true;
        composer.text = String::new();
        composer.html = String::new();
        composer.chips = Default::default();
        for input in [composer.to.clone(), composer.subject.clone()] {
            input.update(cx, |input, cx| input.set(String::new(), 0, cx));
        }
        composer.edits += 1;
        assert!(!composer.has_content(cx));
        n.close_compose(cx);
    });
    wait(cx, Duration::from_secs(30));
    // Discarded once the time to undo is over: not kept with what was erased.
    assert!(drafts(&fake).is_empty(), "{:?}", drafts(&fake));
}

#[test]
fn a_draft_erased_while_it_is_first_being_saved_is_not_kept() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    nimbra.update(cx, |n, cx| {
        n.open_compose(ComposeKind::New, cx);
        type_at_end(n, "See you at noon", cx);
        // Its first save starts, and it is erased and closed before the answer.
        n.save_draft(cx);
        let composer = n.compose.as_ref().expect("open");
        assert!(composer.saving && composer.draft_id.is_none());
        let line = composer.lines[0].clone();
        line.update(cx, |input, cx| input.set(String::new(), 0, cx));
        n.composer_changed(cx);
        n.close_compose(cx);
    });
    wait(cx, Duration::from_secs(30));
    assert!(drafts(&fake).is_empty(), "{:?}", drafts(&fake));
}

#[test]
fn a_draft_deleted_in_drafts_just_after_a_save_moved_it_is_deleted() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| type_at_end(n, ", or one", cx));
    wait(cx, Duration::from_secs(5));
    let thread = fake.draft_threads.lock().unwrap().get("d1").cloned();
    let thread = thread.expect("saved");
    assert_ne!(
        thread, "dt1",
        "a draft that is no reply is in a new thread at each save"
    );
    nimbra.update(cx, |n, cx| n.close_compose(cx));
    cx.run_until_parked();
    // As Gmail does for a moment after a save: not found by its new thread yet, only by
    // its id.
    fake.draft_threads.lock().unwrap().clear();
    nimbra.update(cx, |n, cx| {
        let row = n
            .row_of(&thread, &n.account_id.clone())
            .expect("listed by its thread");
        n.trash_thread(row, cx);
    });
    wait(cx, Duration::from_secs(10));
    assert!(drafts(&fake).is_empty(), "deleted");
}
