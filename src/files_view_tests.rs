//! Files over a real kept store (`MailStore::files`), in GPUI's test app with a server in
//! memory, as `app_tests`.

use super::app_tests::{launched_after, wait};
use super::*;
use nimbra_core::mail::FileKind;
use nimbra_core::testing::Fake;

fn file(name: &str, mime: &str, key: &str) -> mail::Attachment {
    mail::Attachment {
        message_id: key.into(),
        attachment_id: format!("a-{name}"),
        name: name.into(),
        mime: mime.into(),
        size: 2048,
        rfc_message_id: None,
    }
}

/// A conversation with one file, sent by `sender`, `minutes` ago.
fn with_file(fake: &Fake, id: &str, labels: &[&str], minutes: i64, att: mail::Attachment) {
    let now = chrono::Utc::now().timestamp_millis();
    let mut thread = Fake::thread(id, labels, now - minutes * 60_000);
    thread.has_attachments = Some(true);
    fake.add(thread);
    fake.files.lock().unwrap().insert(id.into(), vec![att]);
}

/// The names of the files listed, in order.
fn names(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> Vec<String> {
    nimbra.read_with(cx, |n, _| {
        n.files
            .shown
            .iter()
            .map(|f| f.file.attachment.name.clone())
            .collect()
    })
}

/// Waits for the files to be read (in the background, from the store).
fn listed(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext, count: usize) {
    for _ in 0..200 {
        if names(nimbra, cx).len() == count {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
        wait(cx, Duration::from_millis(50));
    }
    panic!("{count} files listed, not {:?}", names(nimbra, cx));
}

#[test]
fn files_lists_the_kept_files_newest_first_filters_them_and_opens_one_at_its_message() {
    let fake = Fake::new("me@example.com");
    with_file(
        &fake,
        "t-plan",
        &["INBOX"],
        30,
        file("Plan.pdf", "application/pdf", "t-plan-1"),
    );
    with_file(
        &fake,
        "t-photo",
        &["INBOX"],
        10,
        file("photo.png", "image/png", "t-photo-1"),
    );
    with_file(
        &fake,
        "t-junk",
        &["TRASH"],
        5,
        file("junk.pdf", "application/pdf", "t-junk-1"),
    );
    with_file(
        &fake,
        "t-old",
        &["INBOX"],
        60,
        file("budget.xlsx", "", "t-old-1"),
    );
    let mut app = gpui::TestAppContext::single();
    let (_one, _ids, nimbra, cx) = launched_after(&mut app, std::slice::from_ref(&fake), |_| {
        let mut settings = crate::settings::load();
        settings.keep_mail = nimbra_core::mailstore::Window::Everything;
        crate::settings::save(&settings).expect("the tests' settings");
        crate::settings::flush();
    });
    // Everything kept, Trash too.
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Trash, cx));
    for _ in 0..600 {
        if nimbra.read_with(cx, |n, _| n.fills[&n.account_id].progress().done) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        wait(cx, Duration::from_secs(1));
    }
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Files, cx));
    // Newest first; what is in Trash is left out.
    listed(&nimbra, cx, 3);
    assert_eq!(names(&nimbra, cx), ["photo.png", "Plan.pdf", "budget.xlsx"]);
    nimbra.read_with(cx, |n, _| {
        // Each conversation once, for the reader and the toolbar.
        assert_eq!(n.mails.len(), 3);
        assert!(
            n.files
                .shown
                .iter()
                .all(|f| n.mails[f.row].id.as_deref() == Some(f.file.thread_id.as_str()))
        );
    });

    // PDFs only: the type menu lists every kind there is, with how many.
    nimbra.update(cx, |n, cx| {
        let t = n.theme();
        let (items, counts) = n.file_kind_items(&t);
        assert_eq!(
            items.len(),
            4,
            "All files, then Images, PDFs and Spreadsheets"
        );
        assert_eq!(counts[0].as_ref(), "3");
        let pdfs = n
            .files
            .kind_items
            .iter()
            .position(|k| *k == Some(FileKind::Pdf))
            .expect("PDFs listed");
        n.pick_file_filter(Menu::FileKinds, pdfs, cx)
    });
    listed(&nimbra, cx, 1);
    assert_eq!(names(&nimbra, cx), ["Plan.pdf"]);

    // From someone else: nothing, then everything again.
    nimbra.update(cx, |n, cx| {
        n.files.filter.from = Some(nimbra_core::mailstore::FileFrom::Address(
            "nobody@example.com".into(),
        ));
        n.load_files(cx)
    });
    listed(&nimbra, cx, 0);
    nimbra.update(cx, |n, cx| n.show_all_files(cx));
    listed(&nimbra, cx, 3);

    // By name, any case. Back no longer goes to a conversation of the longer list.
    nimbra.update(cx, |n, cx| {
        n.files_step(1, cx);
        n.files_step(1, cx);
        n.files_step(1, cx);
    });
    nimbra.update(cx, |n, cx| {
        n.files.filter.name = "PLAN".into();
        n.load_files(cx)
    });
    listed(&nimbra, cx, 1);
    nimbra.update(cx, |n, cx| {
        assert!(!n.can_go_back() && !n.can_go_forward());
        n.go_back(cx);
    });
    nimbra.update(cx, |n, cx| n.show_all_files(cx));
    listed(&nimbra, cx, 3);

    // J opens the first file's conversation, then the next; its card is the one outlined.
    nimbra.update(cx, |n, cx| n.files_step(1, cx));
    nimbra.update(cx, |n, cx| n.files_step(1, cx));
    cx.run_until_parked();
    nimbra.read_with(cx, |n, _| {
        assert_eq!(n.mails[n.selected].id.as_deref(), Some("t-plan"));
        let plan = &n.files.shown[1].file.attachment;
        assert!(n.file_target(plan));
        assert!(!n.file_target(&n.files.shown[0].file.attachment));
    });

    // No split, nothing open: J lights the first file (the keys are on it).
    nimbra.update(cx, |n, cx| {
        n.look.no_split = true;
        n.reset_list();
        n.files.cursor = None;
        n.list_cursor = false;
        n.files_step(1, cx);
    });
    nimbra.read_with(cx, |n, _| {
        assert_eq!(n.file_at_cursor(&n.listed_files()), Some(0));
        assert!(n.list_fills() && n.file_lit(n.files.shown[0].row));
    });
    nimbra.update(cx, |n, _| n.look.no_split = false);

    // Shift with Down picks files, each ticked, not conversations; X takes one out.
    nimbra.update(cx, |n, cx| {
        n.files_step(-1, cx);
        n.pick_more(1, cx);
        n.pick_more(1, cx);
    });
    nimbra.read_with(cx, |n, _| {
        assert_eq!(n.files.picked.len(), 3);
        assert!(n.picked.is_empty());
    });
    nimbra.update(cx, |n, cx| {
        n.pick_more(-1, cx);
        n.pick_thread(cx);
    });
    nimbra.read_with(cx, |n, _| assert_eq!(n.files.picked.len(), 1));
    nimbra.update(cx, |n, cx| {
        n.files.picked.clear();
        cx.notify();
    });

    // No split: a click on a file opens its conversation in the list's place, as a row's
    // click does, not the reader's idle page.
    nimbra.update(cx, |n, cx| {
        n.look.no_split = true;
        n.reset_list();
        n.click_file(0, gpui::Modifiers::default(), cx);
    });
    cx.run_until_parked();
    nimbra.read_with(cx, |n, _| {
        assert!(!n.list_open && !n.reader_idle);
        assert_eq!(n.mails[n.selected].id.as_deref(), Some("t-photo"));
        assert!(n.file_target(&n.files.shown[0].file.attachment));
    });

    // Space: with the conversation in the list's place it pages that, as anywhere else.
    nimbra.update(cx, |n, cx| assert!(!n.files_look(cx)));
    // With the list in view, it looks at the file the keys are on: Quick Look on the
    // Mac; elsewhere a PDF or picture opens in the system's viewer, anything else is shown
    // in its folder, never opened in its own app.
    nimbra.update(cx, |n, cx| {
        n.look.no_split = false;
        n.reset_list();
        n.files.cursor = None;
        assert!(n.files_look(cx));
        // None lit yet: the first.
        assert_eq!(n.file_at_cursor(&n.listed_files()), Some(0));
        let file = |k: usize| n.files.shown[k].file.attachment.clone();
        let (photo, plan, sheet) = (file(0), file(1), file(2));
        for att in [&photo, &plan, &sheet] {
            assert_eq!(super::files_view::space_fetch(att, true), Fetch::Preview);
        }
        assert_eq!(super::files_view::space_fetch(&photo, false), Fetch::Open);
        assert_eq!(super::files_view::space_fetch(&plan, false), Fetch::Open);
        assert_eq!(super::files_view::space_fetch(&sheet, false), Fetch::Show);
    });
}

#[test]
fn a_launch_left_on_files_lists_them_rather_than_waiting_on_the_loading_screen() {
    let fake = Fake::new("me@example.com");
    with_file(
        &fake,
        "t-plan",
        &["INBOX"],
        30,
        file("Plan.pdf", "application/pdf", "t-plan-1"),
    );
    let mut app = gpui::TestAppContext::single();
    let (_one, _ids, nimbra, cx) = launched_after(&mut app, std::slice::from_ref(&fake), |ids| {
        let mut settings = crate::settings::load();
        settings.keep_mail = nimbra_core::mailstore::Window::Everything;
        crate::settings::save(&settings).expect("the tests' settings");
        crate::settings::flush();
        let place = crate::place::Place::of(&ids[0], View::Files, None).expect("a place");
        crate::place::save(place);
    });
    nimbra.read_with(cx, |n, _| {
        assert_eq!(n.mailbox, View::Files);
        assert!(n.status == Status::Ready);
        assert!(n.files.find.is_some(), "its Find field");
    });
    for _ in 0..600 {
        if nimbra.read_with(cx, |n, _| n.fills[&n.account_id].progress().done) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        wait(cx, Duration::from_secs(1));
    }
    nimbra.update(cx, |n, cx| n.refresh(cx));
    listed(&nimbra, cx, 1);
}
