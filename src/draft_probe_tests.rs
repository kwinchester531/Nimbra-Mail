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
