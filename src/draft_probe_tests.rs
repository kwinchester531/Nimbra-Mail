//! Drafts saved, closed, discarded and sent while a save is still on its way, and drafts
//! opened again from Drafts. In GPUI's test app with a server in memory, as `app_tests`.

use super::app_tests::{sent, signed_in, undo_time, wait, write_new};
use super::*;
use nimbra_core::mail::Provider as _;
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
fn a_message_discarded_while_its_first_save_is_on_its_way_leaves_no_draft() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    nimbra.update(cx, |n, cx| {
        n.save_draft(cx);
        n.discard_compose(cx);
    });
    wait(cx, Duration::from_secs(30));
    assert!(drafts(&fake).is_empty());
    assert!(sent(&fake).is_empty());
}

#[test]
fn a_message_sent_while_its_first_save_is_on_its_way_goes_once_and_leaves_no_draft() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    nimbra.update(cx, |n, cx| {
        n.save_draft(cx);
        n.send_mail(cx);
    });
    let undo = undo_time(&nimbra, cx);
    wait(cx, undo + Duration::from_secs(5));
    assert_eq!(sent(&fake).len(), 1);
    assert!(drafts(&fake).is_empty());
}

#[test]
fn an_edit_made_while_a_save_is_on_its_way_is_saved_once_closed() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| {
        type_at_end(n, ", or one", cx);
        n.save_draft(cx);
        type_at_end(n, " at the latest", cx);
        n.close_compose(cx);
    });
    wait(cx, Duration::from_secs(10));
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].2, "See you at noon, or one at the latest");
}

#[test]
fn a_draft_closed_while_saving_opens_again_from_drafts_with_its_last_edits() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| {
        type_at_end(n, ", or one", cx);
        n.close_compose(cx);
        // Edit draft on its row again before the save is answered.
        let row = n.row_of("dt1", &n.account_id.clone());
        if let Some(row) = row {
            n.open_draft(row, false, cx);
        }
    });
    wait(cx, Duration::from_secs(2));
    if written(&nimbra, cx).is_none() {
        // Its row is listed under the thread the save gave it now.
        let rows: Vec<String> = nimbra.read_with(cx, |n, _| {
            n.mails.iter().filter_map(|m| m.id.clone()).collect()
        });
        let row = rows.first().cloned().expect("a row in Drafts");
        edit_in_drafts(&nimbra, &row, cx);
    }
    let out = written(&nimbra, cx).expect("open again");
    assert_eq!(out.body, "See you at noon, or one");
    assert_eq!(drafts(&fake).len(), 1);
}

#[test]
fn a_draft_discarded_then_undone_and_edited_is_kept_with_the_edit() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| n.discard_compose(cx));
    cx.run_until_parked();
    nimbra.update(cx, |n, cx| n.undo(cx));
    cx.run_until_parked();
    assert!(written(&nimbra, cx).is_some(), "back");
    nimbra.update(cx, |n, cx| {
        type_at_end(n, ", or one", cx);
        n.close_compose(cx);
    });
    wait(cx, Duration::from_secs(30));
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].2, "See you at noon, or one");
}

#[test]
fn a_draft_sent_then_undone_and_edited_is_kept_with_the_edit_and_not_sent() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| n.send_mail(cx));
    cx.run_until_parked();
    nimbra.update(cx, |n, cx| n.undo(cx));
    cx.run_until_parked();
    assert!(written(&nimbra, cx).is_some(), "back");
    nimbra.update(cx, |n, cx| {
        type_at_end(n, ", or one", cx);
        n.close_compose(cx);
    });
    wait(cx, Duration::from_secs(30));
    assert!(sent(&fake).is_empty());
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].2, "See you at noon, or one");
}

#[test]
fn a_save_that_failed_offline_is_made_once_back_and_leaves_one_draft() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    fake.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    wait(cx, Duration::from_secs(5));
    assert!(drafts(&fake).is_empty());
    fake.offline
        .store(false, std::sync::atomic::Ordering::SeqCst);
    nimbra.update(cx, |n, cx| type_at_end(n, "!", cx));
    wait(cx, Duration::from_secs(5));
    nimbra.update(cx, |n, cx| type_at_end(n, "!", cx));
    wait(cx, Duration::from_secs(5));
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].2, "See you at noon!!");
    let error = nimbra.read_with(cx, |n, _| n.compose.as_ref().and_then(|c| c.error.clone()));
    assert_eq!(error, None);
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
fn a_draft_deleted_from_drafts_while_open_in_its_window_is_not_saved_back() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| n.detach_compose(cx));
    cx.run_until_parked();
    // Deleted in Drafts, on its row.
    nimbra.update(cx, |n, cx| {
        let row = n.row_of("dt1", &n.account_id.clone()).expect("listed");
        n.trash_thread(row, cx);
    });
    wait(cx, Duration::from_secs(10));
    assert!(drafts(&fake).is_empty(), "deleted");
}

#[test]
fn a_scheduled_draft_deleted_in_drafts_is_no_longer_scheduled() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    let later = chrono::Utc::now().timestamp_millis() + 3_600_000;
    nimbra.update(cx, |n, cx| n.schedule_send(later, cx));
    wait(cx, Duration::from_secs(2));
    let scheduled = nimbra.read_with(cx, |n, _| n.scheduled.len());
    assert_eq!(scheduled, 1);
    // Deleted on its row in Drafts (listed under the thread its save put it in).
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Drafts, cx));
    wait(cx, Duration::from_secs(1));
    nimbra.update(cx, |n, cx| {
        assert_eq!(n.mails.len(), 1, "one row in Drafts");
        n.trash_thread(0, cx);
    });
    wait(cx, Duration::from_secs(10));
    assert!(drafts(&fake).is_empty(), "deleted");
    let scheduled = nimbra.read_with(cx, |n, _| n.scheduled.len());
    assert_eq!(scheduled, 0, "nothing is left to send at its time");
}

/// `Fake` as an IMAP server keeps drafts: every save is a new message with an id of its
/// own, in a conversation of its own (not a reply), and the one before is deleted.
struct ImapLike(Arc<Fake>);

impl ImapLike {
    fn save(
        &self,
        id: Option<&str>,
        outgoing: &mail::Outgoing,
    ) -> anyhow::Result<mail::SavedDraft> {
        if let Some(id) = id
            && !self.0.drafts.lock().unwrap().contains_key(id)
        {
            return Err(mail::DraftGone.into());
        }
        let old = id.and_then(|id| self.0.draft_threads.lock().unwrap().get(id).cloned());
        let saved = self.0.save_draft(None, outgoing)?;
        if let Some(id) = id {
            self.0.delete_draft(id)?;
        }
        // Its row in Drafts is the new message's.
        if let Some(old) = old.filter(|old| *old != saved.thread_id) {
            self.0
                .messages
                .lock()
                .unwrap()
                .retain(|m| mail::message_row(&m.id).is_none_or(|(t, _)| t != old));
            self.0.threads.lock().unwrap().retain(|t| t.id != old);
        }
        let at = super::composer::now_ms();
        self.0
            .add_message(&saved.thread_id, &saved.message_id, &["DRAFT"], at);
        Ok(saved)
    }
}

use super::app_tests::fake_provider;

impl mail::Provider for ImapLike {
    fake_provider!();

    fn save_draft(
        &self,
        id: Option<&str>,
        outgoing: &mail::Outgoing,
    ) -> anyhow::Result<mail::SavedDraft> {
        self.save(id, outgoing)
    }
    fn send_draft(&self, id: &str, outgoing: &mail::Outgoing) -> anyhow::Result<()> {
        self.0.send_draft(id, outgoing)
    }
    fn keep_as_draft(
        &self,
        id: Option<&str>,
        outgoing: &mail::Outgoing,
    ) -> anyhow::Result<mail::SavedDraft> {
        self.save(id, outgoing)
    }
    fn send_message(&self, outgoing: &mail::Outgoing) -> anyhow::Result<()> {
        self.0.send_message(outgoing)
    }
}

fn imap_signed_in(
    app: &mut gpui::TestAppContext,
    fake: Arc<Fake>,
) -> (
    super::app_tests::OneApp,
    Entity<Nimbra>,
    &mut gpui::VisualTestContext,
) {
    let email = fake.email.clone();
    super::app_tests::signed_in_to(app, &email, Arc::new(ImapLike(fake)))
}

/// The only Drafts row's id, once Drafts is listed again.
fn only_row(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> String {
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Inbox, cx));
    wait(cx, Duration::from_secs(1));
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Drafts, cx));
    wait(cx, Duration::from_secs(1));
    nimbra.read_with(cx, |n, _| {
        let ids: Vec<String> = n
            .visible()
            .into_iter()
            .filter_map(|row| n.mails[row].id.clone())
            .collect();
        assert_eq!(ids.len(), 1, "one row in Drafts: {ids:?}");
        ids[0].clone()
    })
}

#[test]
fn an_imap_draft_edited_closed_and_opened_again_has_its_edits_once() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = imap_signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| type_at_end(n, ", or one", cx));
    wait(cx, Duration::from_secs(5));
    nimbra.update(cx, |n, cx| type_at_end(n, " at the latest", cx));
    nimbra.update(cx, |n, cx| n.close_compose(cx));
    wait(cx, Duration::from_secs(5));
    let row = only_row(&nimbra, cx);
    edit_in_drafts(&nimbra, &row, cx);
    let out = written(&nimbra, cx).expect("open again");
    assert_eq!(out.body, "See you at noon, or one at the latest");
    nimbra.update(cx, |n, cx| type_at_end(n, "!", cx));
    wait(cx, Duration::from_secs(5));
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert_eq!(saved[0].2, "See you at noon, or one at the latest!");
}

#[test]
fn an_imap_draft_discarded_after_saves_leaves_nothing() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = imap_signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    nimbra.update(cx, |n, cx| type_at_end(n, ", or one", cx));
    wait(cx, Duration::from_secs(5));
    nimbra.update(cx, |n, cx| {
        type_at_end(n, "!", cx);
        n.save_draft(cx);
        n.discard_compose(cx);
    });
    wait(cx, Duration::from_secs(30));
    assert!(drafts(&fake).is_empty(), "{:?}", drafts(&fake));
}

#[test]
fn an_imap_scheduled_draft_edited_keeps_its_time_under_its_new_id() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = imap_signed_in(&mut app, fake.clone());
    edit_in_drafts(&nimbra, "dt1", cx);
    let later = chrono::Utc::now().timestamp_millis() + 3_600_000;
    nimbra.update(cx, |n, cx| n.schedule_send(later, cx));
    wait(cx, Duration::from_secs(2));
    let row = only_row(&nimbra, cx);
    edit_in_drafts(&nimbra, &row, cx);
    nimbra.update(cx, |n, cx| {
        type_at_end(n, ", or one", cx);
        n.close_compose(cx);
    });
    wait(cx, Duration::from_secs(5));
    let ids: Vec<String> = fake.drafts.lock().unwrap().keys().cloned().collect();
    assert_eq!(ids.len(), 1);
    let scheduled: Vec<String> = nimbra.read_with(cx, |n, _| {
        n.scheduled.iter().map(|s| s.draft_id.clone()).collect()
    });
    assert_eq!(scheduled, ids);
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

/// The open row's text, as the reader shows it now (`held_open`, while it is read again).
fn shown_text(n: &Nimbra) -> String {
    let mail = n.open_mail().expect("a row open");
    let text: Vec<String> = mail.body.iter().map(|b| b.text.to_string()).collect();
    text.join("\n")
}

#[test]
fn an_imap_draft_closed_from_drafts_shows_its_edits_in_the_reader_before_its_save_is_answered() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = imap_signed_in(&mut app, fake.clone());
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Drafts, cx));
    wait(cx, Duration::from_secs(1));
    // Open in the reader, then Edit draft on it.
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        assert!(n.open_listed(&account, "dt1", cx), "dt1 is listed");
    });
    wait(cx, Duration::from_secs(1));
    nimbra.update(cx, |n, cx| {
        let row = n.selected;
        n.on_desk(None, cx, |n, cx| n.open_draft(row, false, cx));
    });
    cx.run_until_parked();
    assert!(written(&nimbra, cx).is_some(), "open");
    nimbra.update(cx, |n, cx| {
        type_at_end(n, ", or one", cx);
        n.close_compose(cx);
        // Its save is on its way (on a slow server, for seconds): the reader has the
        // edits already, not the old text or a wait.
        let mail = &n.mails[n.selected];
        assert!(n.draft_saving(mail), "still saving");
        assert!(mail.loaded, "nothing to wait for");
        assert!(!n.reader_loading());
        assert_eq!(shown_text(n), "See you at noon, or one");
    });
    wait(cx, Duration::from_secs(5));
    // Saved: the server's copy took its place.
    nimbra.read_with(cx, |n, _| {
        let mail = &n.mails[n.selected];
        assert!(mail.loaded && !super::composer::stands_in(&mail.header));
        assert!(shown_text(n).starts_with("Body of"), "{}", shown_text(n));
    });
    assert_eq!(drafts(&fake).len(), 1);
}

/// The key the reader's email for the open row shows under (`mail_views::message_key`).
fn shown_key(n: &Nimbra) -> String {
    let mail = n.open_mail().expect("a row open");
    crate::mail_views::message_key(&n.original_thread(&mail), &mail, 0)
}

#[test]
fn an_imap_draft_s_server_copy_takes_over_the_view_its_edits_showed_in() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = imap_signed_in(&mut app, fake.clone());
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Drafts, cx));
    wait(cx, Duration::from_secs(1));
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        assert!(n.open_listed(&account, "dt1", cx), "dt1 is listed");
    });
    wait(cx, Duration::from_secs(1));
    nimbra.update(cx, |n, cx| {
        let row = n.selected;
        n.on_desk(None, cx, |n, cx| n.open_draft(row, false, cx));
    });
    cx.run_until_parked();
    let stood = nimbra.update(cx, |n, cx| {
        type_at_end(n, ", or one", cx);
        n.close_compose(cx);
        let stood = n.standing_in_key().expect("its edits stand in");
        assert_eq!(stood, shown_key(n));
        assert!(n.stood_in.is_empty(), "nothing has taken its place yet");
        stood
    });
    wait(cx, Duration::from_secs(5));
    nimbra.read_with(cx, |n, _| {
        let mail = &n.mails[n.selected];
        assert!(mail.loaded && !super::composer::stands_in(&mail.header));
        // Its view went, in order, from the key its edits showed under (the old thread) to
        // the server copy's (a new thread, and a new Message-ID).
        let pairs = &n.stood_in;
        assert!(!pairs.is_empty(), "handed over");
        assert_eq!(pairs[0].0, stood);
        for step in pairs.windows(2) {
            assert_eq!(step[0].1, step[1].0, "{pairs:?}");
        }
        let copy = shown_key(n);
        assert_eq!(pairs.last().map(|p| &p.1), Some(&copy), "{pairs:?}");
        assert_ne!(copy, stood);
        assert!(!copy.contains(":dt1<"), "a new thread: {copy}");
        assert_eq!(n.standing_in_key(), None);
    });
    assert_eq!(drafts(&fake).len(), 1);
}

/// Closes the open composer on dt1, opened from its row in Drafts on an IMAP server, with
/// ", or one" added: its save is on its way.
fn close_from_drafts_on_imap(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> usize {
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Drafts, cx));
    wait(cx, Duration::from_secs(1));
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        assert!(n.open_listed(&account, "dt1", cx), "dt1 is listed");
    });
    wait(cx, Duration::from_secs(1));
    nimbra.update(cx, |n, cx| {
        let row = n.selected;
        n.on_desk(None, cx, |n, cx| n.open_draft(row, false, cx));
    });
    cx.run_until_parked();
    nimbra.update(cx, |n, cx| {
        type_at_end(n, ", or one", cx);
        n.close_compose(cx);
        assert!(n.compose.is_none(), "closed");
        assert!(n.draft_saving(&n.mails[n.selected]), "still saving");
        n.selected
    })
}

#[test]
fn an_imap_draft_opened_again_while_its_save_is_on_its_way_comes_back_with_its_edits() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = imap_signed_in(&mut app, fake.clone());
    let row = close_from_drafts_on_imap(&nimbra, cx);
    // Edit draft in the reader, before the save is answered: the composer is back at once.
    nimbra.update(cx, |n, cx| {
        n.on_desk(None, cx, |n, cx| n.open_draft(row, false, cx))
    });
    let out = written(&nimbra, cx).expect("back on screen");
    assert_eq!(out.body, "See you at noon, or one");
    wait(cx, Duration::from_secs(5));
    // Its save answered to it: the draft it saves over from now on, and one draft in all.
    nimbra.read_with(cx, |n, _| {
        let composer = n.compose.as_ref().expect("still open");
        assert!(!composer.saving);
        let saved = composer.draft_id.clone().expect("saved");
        assert!(fake.drafts.lock().unwrap().contains_key(&saved), "{saved}");
    });
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert_eq!(saved[0].2, "See you at noon, or one");
    // Written on and closed again: saved over it, once.
    nimbra.update(cx, |n, cx| {
        type_at_end(n, " at the latest", cx);
        n.close_compose(cx);
    });
    wait(cx, Duration::from_secs(10));
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert_eq!(saved[0].2, "See you at noon, or one at the latest");
}

#[test]
fn an_imap_draft_double_clicked_while_its_save_is_on_its_way_comes_back_in_a_window() {
    let fake = a_draft("See you at noon");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = imap_signed_in(&mut app, fake.clone());
    let row = close_from_drafts_on_imap(&nimbra, cx);
    nimbra.update(cx, |n, cx| {
        n.on_desk(None, cx, |n, cx| {
            n.click_row(row, gpui::Modifiers::default(), 2, cx)
        })
    });
    cx.run_until_parked();
    let back = nimbra.read_with(cx, |n, cx| {
        n.composers()
            .map(|c| c.outgoing(cx).body)
            .collect::<Vec<_>>()
    });
    assert_eq!(back, vec!["See you at noon, or one".to_string()]);
    wait(cx, Duration::from_secs(5));
    let saved = drafts(&fake);
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert_eq!(saved[0].2, "See you at noon, or one");
}
