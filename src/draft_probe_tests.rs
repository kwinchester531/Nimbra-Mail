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
