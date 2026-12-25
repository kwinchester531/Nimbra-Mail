//! Drafts opened from Drafts, then saved, closed, erased or deleted. In GPUI's test app
//! with a server in memory, as `app_tests`.

use super::app_tests::wait;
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
