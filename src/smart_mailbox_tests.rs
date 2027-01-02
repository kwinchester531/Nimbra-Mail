//! Smart mailboxes in the window: made in the sheet, listed, counted, changed and deleted.
//!
//! They are the whole app's, so every test here holds the `OneApp` while it has some
//! (`Smart` takes them away before it goes).

use super::a11y_tests::{A11yTree, press, screen_reader_on};
use super::app_tests::launched_with;
use super::*;
use crate::smart_mailboxes::{self, Condition, Field, How, SmartMailbox};
use gpui::VisualTestContext;
use nimbra_core::testing::Fake;
use std::sync::atomic::Ordering;

pub(super) struct Smart;

impl Smart {
    pub(super) fn new(list: Vec<SmartMailbox>) -> Self {
        smart_mailboxes::show_sample(list);
        Smart
    }
}

impl Drop for Smart {
    fn drop(&mut self) {
        smart_mailboxes::show_sample(Vec::new());
    }
}

/// An inbox of three: two from Dana, the first unread, and one of Raj's, unread.
fn server() -> Arc<Fake> {
    let fake = Fake::new("me@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    for (id, from, labels, ago) in [
        ("t1", "dana@example.com", &["INBOX", "UNREAD"][..], 1_000),
        ("t2", "raj@example.com", &["INBOX", "UNREAD"][..], 2_000),
        ("t3", "dana@example.com", &["INBOX"][..], 3_000),
    ] {
        let mut thread = Fake::thread(id, labels, now - ago);
        thread.sender_address = from.into();
        thread.senders = vec![from.into()];
        fake.add(thread);
    }
    fake
}

pub(super) fn danas() -> SmartMailbox {
    SmartMailbox {
        id: "dana".into(),
        name: "Dana's".into(),
        any: true,
        conditions: vec![Condition {
            field: Field::From,
            how: How::Begins,
            value: "dana@".into(),
            ..Condition::blank(Field::Message)
        }],
        trash: false,
        sent: false,
    }
}

/// Writes enough to keep the kept mail busy for the whole of a test.
const BEFORE: usize = 300_000;

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..5 {
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
    }
}

fn listed(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) -> Vec<String> {
    nimbra.read_with(cx, |nimbra, _| {
        let rows = nimbra.visible().into_iter();
        rows.map(|i| nimbra.mails[i].id.clone().unwrap_or_default())
            .collect()
    })
}

#[test]
fn one_lists_and_counts_the_mail_its_conditions_take() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(vec![danas()]);
    screen_reader_on(cx);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    settle(cx);
    let count = nimbra.read_with(cx, |nimbra, _| nimbra.smart_counts.get("dana").copied());
    assert_eq!(count, Some(1), "the unread one of the two");

    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t1", "t3"]);
    let tree = A11yTree::of(cx);
    assert_eq!(tree.expect("TreeItem", "Dana's").selected(), Some(true));

    // The inbox is as it was: nothing went anywhere.
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t1", "t2", "t3"]);
}

#[test]
fn opened_under_unread_it_lists_its_unread() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(vec![danas()]);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.smart_changed(cx);
        nimbra.set_unread_only(true, cx);
    });
    settle(cx);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    assert!(nimbra.read_with(cx, |nimbra, _| nimbra.unread_only));
    assert_eq!(listed(&nimbra, cx), ["t1"]);
    // All picked there: all of it, and the inbox after it too.
    nimbra.update(cx, |nimbra, cx| nimbra.set_unread_only(false, cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t1", "t3"]);
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
    settle(cx);
    assert!(!nimbra.read_with(cx, |nimbra, _| nimbra.unread_only));
}

#[test]
fn opened_under_unread_with_only_read_mail_it_stays_under_unread() {
    let fake = Fake::new("me@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    for (id, from, labels, ago) in [
        ("t1", "raj@example.com", &["INBOX", "UNREAD"][..], 1_000),
        ("t2", "dana@example.com", &["INBOX"][..], 2_000),
    ] {
        let mut thread = Fake::thread(id, labels, now - ago);
        thread.sender_address = from.into();
        thread.senders = vec![from.into()];
        fake.add(thread);
    }
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[fake]);
    let _smart = Smart::new(vec![danas()]);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.smart_changed(cx);
        nimbra.set_unread_only(true, cx);
    });
    settle(cx);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    nimbra.read_with(cx, |nimbra, _| {
        assert!(nimbra.unread_only && nimbra.unread_empty() && nimbra.aimless());
    });
    assert!(listed(&nimbra, cx).is_empty());
    // Switching back to All lists its read mail.
    nimbra.update(cx, |nimbra, cx| nimbra.set_unread_only(false, cx));
    settle(cx);
    assert!(!nimbra.read_with(cx, |nimbra, _| nimbra.unread_only));
    assert_eq!(listed(&nimbra, cx), ["t2"]);
}

#[test]
fn one_is_made_in_the_sheet_then_deleted() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(Vec::new());
    screen_reader_on(cx);
    // With nothing selected, it starts blank.
    nimbra.update(cx, |nimbra, cx| {
        nimbra.targets_for = Some(Vec::new());
        nimbra.open_smart_sheet(None, cx);
        nimbra.targets_for = None;
    });
    cx.run_until_parked();
    let tree = A11yTree::of(cx);
    tree.expect("Dialog", &t!("smart-title-new"));
    assert!(tree.expect("Button", &t!("smart-save")).disabled(), "blank");
    assert!(
        nimbra.read_with(cx, |nimbra, _| nimbra.modal_open()),
        "the open message goes from over it"
    );

    // Typed where the keyboard is: the name, then four stops on, the first value.
    cx.simulate_input("Raj");
    cx.simulate_keystrokes("tab tab tab tab");
    cx.simulate_input("raj@example.com");
    cx.run_until_parked();
    let made = nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx));
    assert_eq!(made.name, "Raj");
    assert_eq!(made.conditions[0].value, "raj@example.com");
    cx.simulate_keystrokes("enter");
    settle(cx);
    let all = smart_mailboxes::all();
    assert_eq!(all.len(), 1);
    assert!(
        nimbra.read_with(cx, |nimbra, _| nimbra.smart_shown().is_some()),
        "a new one opens"
    );

    nimbra.update(cx, |nimbra, cx| nimbra.delete_smart(&all[0].id, cx));
    settle(cx);
    assert!(smart_mailboxes::all().is_empty());
    let mailbox = nimbra.read_with(cx, |nimbra, _| nimbra.mailbox);
    assert_ne!(mailbox.base(), View::Search, "back in the inbox");
}

#[test]
fn a_new_one_starts_with_the_sender_of_the_selected_mail() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(Vec::new());
    let row = |nimbra: &Nimbra, id: &str| {
        let at = |i: &usize| nimbra.mails[*i].id.as_deref() == Some(id);
        nimbra.visible().into_iter().find(at).expect("listed")
    };
    nimbra.update(cx, |nimbra, cx| {
        let raj = row(nimbra, "t2");
        nimbra.mails[raj].sender = "Raj Patel".into();
        nimbra.selected = raj;
        nimbra.open_smart_sheet(None, cx);
    });
    cx.run_until_parked();
    let made = nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx));
    assert_eq!(made.name, "Raj Patel");
    assert_eq!(made.conditions, [from("raj@example.com")]);
    assert!(!made.any);

    // The name proposed is selected: typing takes its place, and Return keeps it.
    cx.simulate_input("Raj");
    cx.simulate_keystrokes("enter");
    settle(cx);
    let all = smart_mailboxes::all();
    assert_eq!(all[0].name, "Raj");
    assert_eq!(all[0].conditions, [from("raj@example.com")]);
    assert_eq!(listed(&nimbra, cx), ["t2"]);
}

#[test]
fn a_new_one_in_settings_starts_blank_whatever_is_selected() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(Vec::new());
    nimbra.update(cx, |nimbra, cx| {
        nimbra.selected = nimbra.visible()[0];
        nimbra.open_smart_sheet_in_settings(None, cx);
    });
    let made = nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx));
    assert_eq!(made.name, "");
    assert_eq!(made.conditions, [Condition::blank(Field::Recipient)]);
}

#[test]
fn a_new_one_from_mail_the_user_sent_is_about_whom_it_went_to() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(Vec::new());
    nimbra.update(cx, |nimbra, cx| {
        let row = nimbra.visible()[0];
        nimbra.selected = row;
        let mail = &mut nimbra.mails[row];
        mail.sender_address = "me@example.com".into();
        mail.sender = "Me".into();
        mail.header.to = vec![mail::Person {
            name: "Raj Patel".into(),
            address: "raj@example.com".into(),
        }];
        nimbra.open_smart_sheet(None, cx);
    });
    let made = nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx));
    assert_eq!(made.name, "raj@example.com");
    assert_eq!(made.conditions, [from("raj@example.com")]);
}

#[test]
fn one_too_long_to_open_is_not_saved() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(vec![danas()]);
    screen_reader_on(cx);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.open_smart_sheet(Some("dana".into()), cx)
    });
    cx.run_until_parked();
    let tree = A11yTree::of(cx);
    assert!(!tree.expect("Button", &t!("smart-save")).disabled());
    assert!(tree.find("Status", &t!("smart-too-long")).is_none());

    cx.simulate_keystrokes("tab tab tab tab");
    cx.simulate_input(&"x".repeat(nimbra_core::query::MAX_LEN));
    cx.run_until_parked();
    let tree = A11yTree::of(cx);
    tree.expect("Status", &t!("smart-too-long"));
    let save = tree.expect("Button", &t!("smart-save"));
    assert!(save.disabled());
    press(cx, &save);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(smart_mailboxes::all(), [danas()]);

    // Shortening it back clears the error and lets Save run again.
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("dana@example.com");
    cx.run_until_parked();
    let tree = A11yTree::of(cx);
    assert!(tree.find("Status", &t!("smart-too-long")).is_none());
    assert!(!tree.expect("Button", &t!("smart-save")).disabled());
}

#[test]
fn escape_leaves_the_sheet_and_keeps_nothing() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(vec![danas()]);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.open_smart_sheet(Some("dana".into()), cx)
    });
    cx.run_until_parked();
    cx.simulate_input("x");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(nimbra.read_with(cx, |nimbra, _| nimbra.smart_sheet.is_none()));
    assert_eq!(smart_mailboxes::all(), [danas()]);
}

fn from(value: &str) -> Condition {
    Condition {
        field: Field::From,
        how: How::Contains,
        value: value.into(),
        ..Condition::blank(Field::Message)
    }
}

/// Dana's unread.
fn unread() -> SmartMailbox {
    SmartMailbox {
        id: "unread".into(),
        name: "To read".into(),
        any: false,
        conditions: vec![Condition::blank(Field::Unread), from("dana")],
        trash: false,
        sent: false,
    }
}

#[test]
fn what_is_read_in_one_stays_listed_and_is_counted_again() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(vec![danas(), unread()]);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    settle(cx);
    let count = |cx: &mut VisualTestContext| {
        nimbra.read_with(cx, |nimbra, _| nimbra.smart_counts.get("dana").copied())
    };
    assert_eq!(count(cx), Some(1));
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("unread", cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t1"]);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.click_row(0, Default::default(), 1, cx);
        nimbra.set_unread(0, false, cx);
    });
    cx.run_until_parked();
    assert_eq!(listed(&nimbra, cx), ["t1"], "still there once read");
    settle(cx);
    assert_eq!(count(cx), Some(0), "without opening it");
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("unread", cx));
    settle(cx);
    assert!(listed(&nimbra, cx).is_empty(), "gone once opened again");
}

/// Dana's mail that is not in Projects, a mailbox `server` does not have.
fn outside_projects() -> SmartMailbox {
    let mut outside = from("Projects");
    (outside.field, outside.how) = (Field::NotInMailbox, How::Is);
    SmartMailbox {
        any: false,
        conditions: vec![from("dana"), outside],
        ..danas()
    }
}

/// "Is not in Projects" takes the mail of an account that has no Projects at all: in the
/// count, which the kept mail gives.
#[test]
fn one_on_not_being_in_a_mailbox_counts_the_mail_of_an_account_without_it() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(vec![outside_projects()]);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    settle(cx);
    let count = nimbra.read_with(cx, |nimbra, _| nimbra.smart_counts.get("dana").copied());
    assert_eq!(count, Some(1), "the unread one of Dana's two");
}

/// And in its list while offline, when the kept mail alone is searched.
#[test]
fn one_on_not_being_in_a_mailbox_lists_an_account_without_it_offline() {
    let fake = server();
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    super::app_tests::downloaded(&nimbra, cx);
    let _smart = Smart::new(vec![outside_projects()]);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    fake.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t1", "t3"]);
}

/// With two accounts, "is not in Projects" keeps mail in Projects out for the account that
/// has it while counting and listing offline the account that has no Projects at all.
#[test]
fn one_on_not_being_in_a_mailbox_excludes_it_where_present_and_includes_accounts_without_it() {
    let with_projects = Fake::new("work@example.com");
    let projects = mail::Client::create_label(&*with_projects, "Projects").expect("a label");
    let without_projects = Fake::new("home@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    let add = |fake: &Fake, id: &str, labels: &[&str], ago: i64| {
        let mut thread = Fake::thread(id, labels, now - ago);
        thread.sender_address = "dana@example.com".into();
        thread.senders = vec!["dana@example.com".into()];
        fake.add(thread);
    };
    add(
        &with_projects,
        "w_in",
        &["INBOX", "UNREAD", &projects.id],
        1_000,
    );
    add(&with_projects, "w_out", &["INBOX", "UNREAD"], 2_000);
    add(&without_projects, "h_out", &["INBOX", "UNREAD"], 3_000);

    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) =
        launched_with(&mut app, &[with_projects.clone(), without_projects.clone()]);
    super::app_tests::downloaded(&nimbra, cx);
    settle(cx);
    assert!(
        nimbra.read_with(cx, |nimbra, _| {
            nimbra.labels.iter().any(|l| l.name == "Projects")
        }),
        "account 1's Projects label is loaded"
    );

    let _smart = Smart::new(vec![outside_projects()]);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    settle(cx);
    let count = nimbra.read_with(cx, |nimbra, _| nimbra.smart_counts.get("dana").copied());
    assert_eq!(
        count,
        Some(2),
        "unread outside Projects on account 1, plus unread on account 2 without Projects"
    );

    with_projects.offline.store(true, Ordering::SeqCst);
    without_projects.offline.store(true, Ordering::SeqCst);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["w_out", "h_out"]);
}

#[test]
fn its_count_follows_what_is_done_at_once() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let starred = SmartMailbox {
        id: "starred".into(),
        any: false,
        conditions: vec![Condition::blank(Field::Flagged), from("dana")],
        ..danas()
    };
    let binned = SmartMailbox {
        id: "binned".into(),
        trash: true,
        ..danas()
    };
    let _smart = Smart::new(vec![danas(), starred, binned]);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    settle(cx);
    let counts = |nimbra: &Nimbra| {
        ["dana", "starred", "binned"].map(|id| nimbra.smart_counts.get(id).copied())
    };
    let some = |counts: [usize; 3]| counts.map(Some);
    assert_eq!(nimbra.read_with(cx, |n, _| counts(n)), some([1, 0, 1]));
    type Act = fn(&mut Nimbra, &mut Context<Nimbra>);
    let acts: [(&str, Act, [usize; 3]); 7] = [
        ("read", |n, cx| n.set_unread(0, false, cx), [0, 0, 0]),
        ("unread", |n, cx| n.set_unread(0, true, cx), [1, 0, 1]),
        ("starred", |n, cx| n.set_row_starred(0, true, cx), [1, 1, 1]),
        ("trashed", |n, cx| n.trash(cx), [0, 0, 1]),
        ("trash undone", |n, cx| n.undo(cx), [1, 1, 1]),
        ("archived", |n, cx| n.mark_done(cx), [1, 1, 1]),
        ("archive undone", |n, cx| n.undo(cx), [1, 1, 1]),
    ];
    for (what, act, after) in acts {
        let now = nimbra.update(cx, |nimbra, cx| {
            nimbra.picked.clear();
            nimbra.selected = 0;
            act(nimbra, cx);
            counts(nimbra)
        });
        assert_eq!(now, some(after), "{what}: at once");
        settle(cx);
        let counted = nimbra.read_with(cx, |n, _| counts(n));
        assert_eq!(counted, some(after), "{what}: in the kept mail");
    }
}

#[test]
fn its_unread_are_all_listed_though_far_down() {
    let fake = Fake::new("me@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    for n in 0..100 {
        // The unread are the oldest four.
        let labels = &["INBOX", "UNREAD"][..if n < 96 { 1 } else { 2 }];
        let mut thread = Fake::thread(&format!("t{n:02}"), labels, now - 1_000 * (n + 1));
        thread.sender_address = "dana@example.com".into();
        thread.senders = vec![thread.sender_address.clone()];
        fake.add(thread);
    }
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[fake]);
    super::app_tests::downloaded(&nimbra, cx);
    let _smart = Smart::new(vec![danas()]);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    settle(cx);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    let shown = nimbra.read_with(cx, |nimbra, _| nimbra.unread_shown());
    assert_eq!(shown, 4, "told while they are not listed yet");

    nimbra.update(cx, |nimbra, cx| nimbra.set_unread_only(true, cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t96", "t97", "t98", "t99"]);
    nimbra.read_with(cx, |nimbra, _| {
        assert!(nimbra.unread_only && nimbra.unread_shown() == 4);
        assert!(nimbra.smart_shown().is_some_and(|m| m.id == "dana"));
    });

    nimbra.update(cx, |nimbra, cx| nimbra.set_unread_only(false, cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx)[0], "t00");
    assert!(!nimbra.read_with(cx, |nimbra, _| nimbra.unread_only));
}

#[test]
fn only_the_one_open_is_marked_in_the_sidebar() {
    let other = Fake::new("me@home.example");
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server(), other]);
    let _smart = Smart::new(vec![danas()]);
    screen_reader_on(cx);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.smart_changed(cx);
        nimbra.select_mailbox(View::ALL_INBOXES, cx);
    });
    settle(cx);
    let every = t!("sidebar-all-inboxes").to_string();
    let marked = |cx: &mut VisualTestContext| {
        let tree = A11yTree::of(cx);
        [every.as_str(), "Dana's"].map(|name| tree.expect("TreeItem", name).selected())
    };
    assert_eq!(marked(cx), [Some(true), Some(false)]);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    assert_eq!(marked(cx), [Some(false), Some(true)]);
}

#[test]
fn search_opens_empty_in_one() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(vec![danas()]);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    nimbra.update(cx, |nimbra, cx| nimbra.focus_search(cx));
    cx.run_until_parked();
    let typed = nimbra.read_with(cx, |nimbra, cx| nimbra.finder.read(cx).text().to_string());
    assert_eq!(typed, "");
}

#[test]
fn its_menu_opens_from_the_keyboard() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let _smart = Smart::new(vec![danas(), unread()]);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    settle(cx);
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    nimbra.update(cx, |nimbra, cx| {
        let rows = nimbra.sidebar_now().rows();
        let row = SidebarRow::Smart("unread".into());
        nimbra.sidebar_cursor = rows.iter().position(|r| *r == row).expect("its row");
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    let menu = cx.update(|_, cx| {
        let nimbra = nimbra.read(cx);
        match (&nimbra.menu_window, &nimbra.menu_inline) {
            (Some(handle), _) => handle.read(cx).ok().map(|popup| popup.menu),
            (None, Some((view, ..))) => Some(view.read(cx).menu),
            _ => None,
        }
    });
    assert!(menu == Some(Menu::Smart(1)));
}

#[test]
fn one_on_an_account_asks_that_account_alone() {
    let work = Fake::new("work@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    let mut thread = Fake::thread("w1", &["INBOX"], now - 1_000);
    thread.sender_address = "dana@example.com".into();
    thread.senders = vec!["dana@example.com".into()];
    work.add(thread);
    let mut app = gpui::TestAppContext::single();
    let (_one, ids, nimbra, cx) = launched_with(&mut app, &[server(), work]);
    let _smart = Smart::new(vec![SmartMailbox {
        conditions: vec![
            from("dana"),
            Condition {
                field: Field::Account,
                how: How::Is,
                value: "work@example.com".into(),
                ..Condition::blank(Field::Message)
            },
        ],
        ..unread()
    }]);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("unread", cx));
    settle(cx);
    nimbra.read_with(cx, |nimbra, _| {
        assert!(nimbra.search_scope == finder::Scope::Account(ids[1].clone()));
    });
    assert_eq!(listed(&nimbra, cx), ["w1"]);
}

/// How long the list takes to be worked out with many rows, as it is several times a frame:
/// `cargo test --bin nimbra how_long_a_large_one -- --ignored --nocapture`
#[test]
#[ignore = "a measure"]
fn how_long_a_large_one_takes_to_list() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let words = SmartMailbox {
        any: true,
        conditions: vec![
            Condition {
                field: Field::Message,
                how: How::Contains,
                value: "weekly".into(),
                ..Condition::blank(Field::Message)
            },
            Condition {
                field: Field::Recipient,
                how: How::Contains,
                value: "emailings@example.com".into(),
                ..Condition::blank(Field::Message)
            },
        ],
        ..unread()
    };
    let _smart = Smart::new(vec![words]);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("unread", cx));
    settle(cx);
    nimbra.update(cx, |nimbra, cx| {
        let mut row = Mail::from(nimbra_core::listing::Row::from_summary(Fake::thread(
            "x",
            &["INBOX"],
            1_000,
        )));
        row.snippet = "Words and more words, some of them long. ".repeat(4);
        let rows = (0..2_000).map(|n| {
            let mut row = row.clone();
            row.id = Some(format!("x{n}"));
            row
        });
        nimbra.mails = rows.collect();
        nimbra.done = vec![false; nimbra.mails.len()];
        for pass in ["first", "then"] {
            let began = std::time::Instant::now();
            for _ in 0..10 {
                assert_eq!(nimbra.visible().len(), 2_000);
            }
            eprintln!("{pass}: {:?} a pass", began.elapsed() / 10);
        }
        nimbra.smart_judged.take();
        let began = std::time::Instant::now();
        nimbra.visible();
        eprintln!("judging them all: {:?}", began.elapsed());
        cx.notify();
    });
}

#[test]
fn a_mailbox_is_chosen_by_its_name_here_and_kept_by_one_name_everywhere() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[server()]);
    let inbox = SmartMailbox {
        conditions: vec![Condition {
            field: Field::InMailbox,
            how: How::Is,
            value: "Inbox".into(),
            ..Condition::blank(Field::Message)
        }],
        ..danas()
    };
    let _smart = Smart::new(vec![inbox]);
    screen_reader_on(cx);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.open_smart_sheet(Some("dana".into()), cx)
    });
    cx.run_until_parked();
    // To the value, past the name, any or all and the condition's field: its list, then two down.
    cx.simulate_keystrokes("tab tab tab enter");
    // A field opens its list as the key comes up.
    let keystroke = gpui::Keystroke::parse("enter").expect("a key");
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    let tree = A11yTree::of(cx);
    for name in [
        t!("app-view-inbox"),
        t!("app-view-sent"),
        t!("app-view-trash"),
    ] {
        tree.expect("ListBoxOption", &name);
    }
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    let kept = nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx));
    assert_eq!(kept.conditions[0].value, "Drafts");
}

/// What was done in one shows in it opened again, though the kept mail has not written it.
#[test]
fn one_opened_again_before_the_kept_mail_is_written_has_what_was_done() {
    let mut app = gpui::TestAppContext::single();
    let fake = server();
    let (_one, ids, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    super::app_tests::downloaded(&nimbra, cx);
    // Only the kept mail answers.
    fake.searches_fail.store(true, Ordering::SeqCst);
    let _smart = Smart::new(vec![danas()]);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t1", "t3"]);
    nimbra.update(cx, |nimbra, cx| {
        // Long to write, and before what is done next.
        let db = nimbra.db_of(&ids[0]).unwrap();
        for n in 0..BEFORE {
            db.relabel_soon(&format!("other{n}"), vec!["A".into()], Vec::new());
        }
        nimbra.set_unread(0, false, cx);
        nimbra.selected = 1;
        nimbra.trash(cx);
    });
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
    cx.run_until_parked();
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    let row = |nimbra: &Nimbra| nimbra.mails[nimbra.visible()[0]].unread;
    assert_eq!(listed(&nimbra, cx), ["t1"]);
    assert!(!nimbra.read_with(cx, |nimbra, _| row(nimbra)), "still read");
}

/// The same of the rows further down, which come a page at a time.
#[test]
fn the_next_pages_leave_out_what_was_deleted_before_the_kept_mail_is_written() {
    let fake = Fake::new("me@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    for n in 0..100 {
        let mut thread = Fake::thread(&format!("t{n:02}"), &["INBOX"], now - 1_000 * (n + 1));
        thread.sender_address = "dana@example.com".into();
        thread.senders = vec![thread.sender_address.clone()];
        fake.add(thread);
    }
    let mut app = gpui::TestAppContext::single();
    let (_one, ids, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    super::app_tests::downloaded(&nimbra, cx);
    fake.searches_fail.store(true, Ordering::SeqCst);
    let _smart = Smart::new(vec![danas()]);
    let further = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            nimbra.update(cx, |nimbra, cx| nimbra.load_more(cx));
            cx.run_until_parked();
        }
    };
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    settle(cx);
    further(cx);
    assert_eq!(listed(&nimbra, cx).len(), 100);
    nimbra.update(cx, |nimbra, cx| {
        let db = nimbra.db_of(&ids[0]).unwrap();
        for n in 0..BEFORE {
            db.relabel_soon(&format!("other{n}"), vec!["A".into()], Vec::new());
        }
        // The first page and most of the next ones.
        nimbra.picked = nimbra.visible().into_iter().take(80).collect();
        nimbra.trash(cx);
        nimbra.select_mailbox(View::Inbox, cx);
    });
    cx.run_until_parked();
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
    cx.run_until_parked();
    further(cx);
    let left: Vec<String> = (80..100).map(|n| format!("t{n}")).collect();
    assert_eq!(listed(&nimbra, cx), left);
}

/// Every mail it has is listed at once, not a page of it until the servers answer or the
/// list is scrolled, and Select all takes them all.
#[test]
fn one_lists_all_its_mail_at_once() {
    for servers in [1, 2] {
        for answers in [false, true] {
            let now = chrono::Utc::now().timestamp_millis();
            let fakes: Vec<_> = (0..servers)
                .map(|at| {
                    let fake = Fake::new(&format!("me{at}@example.com"));
                    for n in 0..70 {
                        let id = format!("{at}t{n:02}");
                        let mut row = Fake::thread(&id, &["INBOX"], now - 1_000 * (n + 1));
                        row.sender_address = "dana@example.com".into();
                        row.senders = vec![row.sender_address.clone()];
                        fake.add(row);
                    }
                    fake
                })
                .collect();
            let mut app = gpui::TestAppContext::single();
            let (_one, _, nimbra, cx) = launched_with(&mut app, &fakes);
            super::app_tests::downloaded(&nimbra, cx);
            for fake in &fakes {
                fake.searches_fail.store(!answers, Ordering::SeqCst);
            }
            let _smart = Smart::new(vec![danas()]);
            nimbra.update(cx, |nimbra, cx| nimbra.open_smart("dana", cx));
            settle(cx);
            let mut expected: Vec<String> = (0..servers)
                .flat_map(|at| (0..70).map(move |n| format!("{at}t{n:02}")))
                .collect();
            let mut all = listed(&nimbra, cx);
            all.sort();
            expected.sort();
            assert_eq!(
                all, expected,
                "{servers} accounts, servers answer: {answers}"
            );
            nimbra.update(cx, |nimbra, cx| nimbra.select_all(cx));
            nimbra.read_with(cx, |nimbra, _| {
                assert_eq!(nimbra.picked.len(), 70 * servers);
                let dates: Vec<i64> = nimbra.mails.iter().map(|m| m.timestamp_ms).collect();
                assert!(dates.is_sorted_by(|a, b| a >= b), "newest first");
                assert!(
                    !nimbra.has_search_cache_page(),
                    "kept mail exhausted under MOST_AT_ONCE should not keep a cached search page"
                );
                if !answers {
                    assert!(
                        nimbra.next_pages.get(&nimbra.mailbox).is_none(),
                        "kept mail exhausted under MOST_AT_ONCE should not keep a next page"
                    );
                    assert!(
                        !nimbra.more_to_list(),
                        "kept mail exhausted under MOST_AT_ONCE should leave no next page to list"
                    );
                }
            });
        }
    }
}

#[test]
fn include_trash_keeps_freshly_trashed_mail_but_not_spam_before_the_kept_mail_is_written() {
    let mut app = gpui::TestAppContext::single();
    let fake = server();
    let (_one, ids, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    super::app_tests::downloaded(&nimbra, cx);
    fake.searches_fail.store(true, Ordering::SeqCst);
    let binned = SmartMailbox {
        id: "binned".into(),
        trash: true,
        ..danas()
    };
    let _smart = Smart::new(vec![binned]);
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("binned", cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t1", "t3"]);
    nimbra.update(cx, |nimbra, cx| {
        let db = nimbra.db_of(&ids[0]).unwrap();
        for n in 0..BEFORE {
            db.relabel_soon(&format!("other{n}"), vec!["A".into()], Vec::new());
        }
        nimbra.selected = 1;
        nimbra.trash(cx);
        nimbra.selected = 0;
        nimbra.report_spam(cx);
        nimbra.select_mailbox(View::Inbox, cx);
    });
    cx.run_until_parked();
    nimbra.update(cx, |nimbra, cx| nimbra.open_smart("binned", cx));
    settle(cx);
    assert_eq!(listed(&nimbra, cx), ["t3"]);
}

#[test]
fn shift_smart_counts_uses_the_changed_accounts_copy_and_space() {
    let work = Fake::new("work@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    let mut thread = Fake::thread("w1", &["INBOX", "UNREAD"], now - 1_000);
    thread.sender_address = "dana@example.com".into();
    thread.senders = vec!["dana@example.com".into()];
    work.add(thread);
    let mut app = gpui::TestAppContext::single();
    let (_one, ids, nimbra, cx) = launched_with(&mut app, &[server(), work]);
    super::app_tests::downloaded(&nimbra, cx);
    let work_only = SmartMailbox {
        id: "work".into(),
        any: false,
        conditions: vec![
            from("dana"),
            Condition {
                field: Field::Account,
                how: How::Is,
                value: "work@example.com".into(),
                ..Condition::blank(Field::Message)
            },
        ],
        ..danas()
    };
    let not_bob = SmartMailbox {
        id: "not_bob".into(),
        any: false,
        conditions: vec![Condition {
            field: Field::From,
            how: How::ContainsNot,
            value: "bob".into(),
            ..Condition::blank(Field::Message)
        }],
        ..danas()
    };
    let _smart = Smart::new(vec![danas(), work_only, not_bob]);
    nimbra.update(cx, |nimbra, cx| nimbra.smart_changed(cx));
    settle(cx);

    let mut work_mail = Mail::from(nimbra_core::listing::Row::from_summary(Fake::thread(
        "w1",
        &["INBOX", "UNREAD"],
        now - 1_000,
    )));
    work_mail.sender_address = "dana@example.com".into();
    // Reflect for the second account while the first account is shown and `mail.account` is None.
    nimbra.update(cx, |nimbra, _| {
        assert_eq!(nimbra.account_id, ids[0]);
        assert_eq!(nimbra.smart_counts.get("work").copied(), Some(1));
        nimbra.reflect(&ids[1], &work_mail, mail::Change::MarkRead);
        assert_eq!(nimbra.smart_counts.get("work").copied(), Some(0));
        // `loaded` is still true when shift_smart_counts runs (before without_text clears it).
        nimbra.smart_counts.insert("not_bob".into(), 1);
        let mut loaded = Mail::from(nimbra_core::listing::Row::from_summary(Fake::thread(
            "t1",
            &["INBOX", "UNREAD"],
            now - 1_000,
        )));
        loaded.sender = "Alice".into();
        loaded.sender_address = "alice@example.com".into();
        loaded.loaded = true;
        nimbra.reflect(&ids[0], &loaded, mail::Change::MarkRead);
        assert_eq!(nimbra.smart_counts.get("not_bob").copied(), Some(0));
        // A merged row whose primary copy is already read does not shift its count on Trash.
        nimbra.smart_counts.insert("not_bob".into(), 1);
        loaded.primary_flags = Some(crate::data::PrimaryFlags {
            unread: false,
            starred: false,
            timestamp_ms: loaded.timestamp_ms,
            has_attachments: None,
            has_invite: None,
            beyond: false,
        });
        nimbra.reflect(&ids[0], &loaded, mail::Change::Trash);
        assert_eq!(nimbra.smart_counts.get("not_bob").copied(), Some(1));
        // An account in another Space does not shift the active Space's smart counts.
        let other = nimbra.settings.add_space("Home", "Other", None, None);
        nimbra.settings.set_account_space(&ids[1], &other);
        nimbra.smart_counts.insert("dana".into(), 1);
        nimbra.reflect(&ids[1], &work_mail, mail::Change::MarkRead);
        assert_eq!(nimbra.smart_counts.get("dana").copied(), Some(1));
    });
}

/// Mail of Dana's (`t1`, the archived `t4` and `t5` of three days ago), Raj's (`t2`) and
/// Mira's (`t3`).
fn three_senders() -> Arc<Fake> {
    let fake = Fake::new("me@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    for (id, from, labels, ago) in [
        ("t1", "dana", &["INBOX", "UNREAD"][..], 1_000),
        ("t2", "raj", &["INBOX", "UNREAD"][..], 2_000),
        ("t3", "mira", &["INBOX"][..], 3_000),
        ("t4", "dana", &[][..], 4_000),
        ("t5", "dana", &["INBOX"][..], 3 * 86_400_000),
    ] {
        let mut thread = Fake::thread(id, labels, now - ago);
        thread.sender_address = format!("{from}@example.com");
        thread.senders = vec![thread.sender_address.clone()];
        fake.add(thread);
    }
    fake
}

fn smart(id: &str, conditions: Vec<Condition>) -> SmartMailbox {
    SmartMailbox {
        id: id.into(),
        name: id.into(),
        any: false,
        conditions,
        trash: false,
        sent: false,
    }
}

fn shown(nimbra: &Entity<Nimbra>, id: &str, cx: &mut VisualTestContext) -> Vec<String> {
    nimbra.update(cx, |nimbra, cx| {
        nimbra.smart_changed(cx);
        nimbra.open_smart(id, cx)
    });
    settle(cx);
    let mut rows = listed(nimbra, cx);
    rows.sort();
    rows
}

fn today() -> Condition {
    Condition {
        field: Field::Received,
        how: How::Today,
        value: String::new(),
        ..Condition::blank(Field::Message)
    }
}

fn in_inbox() -> Condition {
    Condition {
        field: Field::InMailbox,
        how: How::Is,
        value: "Inbox".into(),
        ..Condition::blank(Field::Message)
    }
}

/// A group is one condition among the others: (from Dana or from Raj), came today, still in
/// the inbox. All of a group's conditions can be asked for too, and a group can be one of
/// several of which any is enough.
#[test]
fn a_group_of_conditions_counts_as_one_among_the_others() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[three_senders()]);
    let either = |any| Condition::group(any, vec![from("dana@"), from("raj@")]);
    let _smart = Smart::new(vec![
        smart("open", vec![either(true), today(), in_inbox()]),
        smart("theirs", vec![either(true)]),
        smart("both", vec![either(false)]),
        SmartMailbox {
            any: true,
            ..smart(
                "or",
                vec![
                    Condition::group(false, vec![from("raj@"), today()]),
                    Condition::group(false, vec![from("dana@"), in_inbox()]),
                ],
            )
        },
    ]);
    assert_eq!(shown(&nimbra, "open", cx), ["t1", "t2"]);
    assert_eq!(shown(&nimbra, "theirs", cx), ["t1", "t2", "t4", "t5"]);
    assert!(shown(&nimbra, "both", cx).is_empty());
    assert_eq!(shown(&nimbra, "or", cx), ["t1", "t2", "t5"]);
    // Its unread are counted in the kept mail, by the searches the kept mail answers.
    let counts = nimbra.read_with(cx, |nimbra, _| nimbra.smart_counts.clone());
    let unread = |id: &str| counts.get(id).copied();
    assert_eq!(unread("both"), Some(0));
    assert_eq!(unread("open"), Some(2));
    assert_eq!(unread("theirs"), Some(2));
}

/// What the accounts are asked for a group, and how one is kept: a mailbox kept before
/// there were groups reads as it was.
#[test]
fn a_group_is_searched_as_either_of_its_conditions_and_kept_with_them() {
    let group = Condition::group(true, vec![from("dana@"), from("raj@")]);
    let mailbox = smart("open", vec![group.clone(), today()]);
    assert!(mailbox.ready());
    let search = mailbox.search();
    assert!(
        search.contains("dana@") && search.contains("raj@"),
        "{search}"
    );
    assert!(search.contains(" OR ") || search.contains('{'), "{search}");
    // One search for each way to take it, for the kept mail.
    assert_eq!(mailbox.searches().len(), 2);
    assert!(!smart("empty", vec![Condition::group(true, Vec::new())]).ready());
    let kept = serde_json::to_string(&mailbox).expect("kept");
    let read: SmartMailbox = serde_json::from_str(&kept).expect("read");
    assert_eq!(read, mailbox);
    let before = r#"{"id":"a","name":"A","any":false,
        "conditions":[{"field":"from","how":"contains","value":"dana"}]}"#;
    let read: SmartMailbox = serde_json::from_str(before).expect("one kept before");
    assert_eq!(read.conditions, [from("dana")]);
    // A group on an account asks that account alone.
    let account = |how, value: &str| Condition {
        field: Field::Account,
        how,
        value: value.into(),
        ..Condition::blank(Field::Message)
    };
    let here = Condition::group(
        true,
        vec![
            account(How::Is, "a@example.com"),
            account(How::Is, "b@example.com"),
        ],
    );
    let only = smart("here", vec![here, today()]);
    assert!(only.asks("a@example.com") && only.asks("b@example.com"));
    assert!(!only.asks("c@example.com"));
    let words = super::smart_mailbox_sheet::condition_words(&group);
    assert!(words.contains("dana@") && words.contains("raj@"), "{words}");
}

/// In the sheet a group is a line of its own with its conditions under it: opened as kept,
/// one added by its button, a condition added in it, and gone with its last condition.
#[test]
fn a_group_is_set_up_in_the_sheet() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[three_senders()]);
    let group = Condition::group(true, vec![from("dana@"), from("raj@")]);
    let mailbox = smart("open", vec![group, today()]);
    let _smart = Smart::new(vec![mailbox.clone()]);
    screen_reader_on(cx);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.open_smart_sheet(Some("open".into()), cx)
    });
    cx.run_until_parked();
    let now = |cx: &mut VisualTestContext| {
        nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx))
    };
    assert_eq!(now(cx), mailbox, "as it was kept");
    let tree = A11yTree::of(cx);
    tree.expect("Group", &t!("smart-group-a11y", n = 1));
    let press = |cx: &mut VisualTestContext, words: &SharedString| {
        let button = A11yTree::of(cx).expect("Button", words);
        super::a11y_tests::press(cx, &button);
        cx.run_until_parked();
    };
    // A second group, with a first condition of its own to fill in.
    press(cx, &t!("smart-group-add"));
    cx.simulate_input("raj@");
    cx.run_until_parked();
    let made = now(cx);
    assert_eq!(made.conditions.len(), 3);
    let added = &made.conditions[2];
    assert_eq!((added.field, added.any), (Field::Group, true));
    assert_eq!(added.group, [from("raj@")]);
    // Another in it, by the button of its condition: two stops on from its value.
    cx.simulate_keystrokes("tab tab enter");
    let keystroke = gpui::Keystroke::parse("enter").expect("a key");
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    cx.simulate_input("dana@");
    cx.run_until_parked();
    assert_eq!(now(cx).conditions[2].group, [from("raj@"), from("dana@")]);
    assert!(now(cx).ready());
    // Conditions and groups are each counted from the first.
    let tree = A11yTree::of(cx);
    tree.expect("Group", &t!("smart-group-a11y", n = 2));
    tree.expect(
        "Group",
        &t!("smart-condition-in-group-a11y", n = 5, group = 2),
    );
    tree.expect("Group", &t!("smart-condition-a11y", n = 3));
    // A group goes with its last condition.
    press(cx, &t!("smart-remove", n = 5));
    assert_eq!(now(cx).conditions[2].group, [from("raj@")]);
    press(cx, &t!("smart-remove", n = 4));
    assert_eq!(now(cx), mailbox);
    // With only a group left, a condition of its own can still be added under it.
    press(cx, &t!("smart-remove", n = 3));
    assert_eq!(now(cx).conditions.len(), 1);
    press(cx, &t!("smart-condition-add"));
    cx.simulate_input("raj@");
    cx.run_until_parked();
    let made = now(cx);
    assert_eq!(made.conditions.len(), 2);
    assert_eq!(made.conditions[1].field, Field::Recipient);
    assert_eq!(made.conditions[1].value, "raj@");
    // And its conditions go with a group.
    press(cx, &t!("smart-group-remove", n = 1));
    assert_eq!(now(cx).conditions.len(), 1);
    assert_eq!(now(cx).conditions[0].field, Field::Recipient);
    cx.simulate_keystrokes("escape");
}

/// A group kept inside a group (a restored backup, an assistant of a later version) is
/// shown in words in the sheet and kept as it is.
#[test]
fn a_group_in_a_group_is_kept_whole_by_the_sheet() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[three_senders()]);
    let inner = Condition::group(false, vec![from("raj@"), in_inbox()]);
    let outer = Condition::group(true, vec![from("dana@"), inner, today()]);
    let mailbox = smart("nested", vec![outer, in_inbox()]);
    assert!(mailbox.ready());
    let _smart = Smart::new(vec![mailbox.clone()]);
    screen_reader_on(cx);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.open_smart_sheet(Some("nested".into()), cx)
    });
    cx.run_until_parked();
    let kept = nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx));
    assert_eq!(kept, mailbox);
    // A screen reader hears it in words, and its button by the line's own number.
    let Condition { group, .. } = &mailbox.conditions[0];
    let tree = A11yTree::of(cx);
    let line = tree.expect(
        "Group",
        &t!("smart-condition-in-group-a11y", n = 2, group = 1),
    );
    let words = super::smart_mailbox_sheet::condition_words(&group[1]);
    let inside = tree.descendants(&line);
    assert!(inside.iter().any(|node| node.label() == Some(&words)));
    press(cx, &tree.expect("Button", &t!("smart-remove", n = 2)));
    cx.run_until_parked();
    let left = nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx));
    assert_eq!(left.conditions[0].group, [from("dana@"), today()]);
    cx.simulate_keystrokes("escape");
}

/// Whether all or any of a group's conditions have to match is chosen on its own line, with
/// the keyboard too, and the last condition left can't be removed, nor can its group.
#[test]
fn how_many_of_a_groups_conditions_match_is_chosen_on_its_line() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[three_senders()]);
    let group = Condition::group(true, vec![from("dana@")]);
    let _smart = Smart::new(vec![smart("one", vec![group])]);
    screen_reader_on(cx);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.open_smart_sheet(Some("one".into()), cx)
    });
    cx.run_until_parked();
    let tree = A11yTree::of(cx);
    for button in [t!("smart-group-remove", n = 1), t!("smart-remove", n = 1)] {
        assert!(tree.expect("Button", &button).disabled(), "{button}");
    }
    tree.expect("Button", &t!("smart-group-condition-add", n = 1));
    // From the name: how many of all the conditions, then how many of the group's.
    cx.simulate_keystrokes("tab tab");
    let focused = A11yTree::of(cx).focused().expect("a stop");
    assert_eq!(focused.label(), Some(&*t!("smart-group-match")));
    assert_eq!(focused.value(), Some(&*t!("smart-any")));
    // A field opens its list as the key comes up.
    cx.simulate_keystrokes("enter");
    let keystroke = gpui::Keystroke::parse("enter").expect("a key");
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let made = nimbra.read_with(cx, |nimbra, cx| nimbra.smart_sheet_mailbox(cx));
    assert!(!made.conditions[0].any, "all of them");
    assert!(!made.any, "the mailbox's own is as it was");
    cx.simulate_keystrokes("escape");
}

/// A search says nothing twice: with "unread" in each of several groups it is asked for
/// once, and the kept mail answers it.
#[test]
fn a_groups_search_says_nothing_twice() {
    let unread = || Condition::blank(Field::Unread);
    let each =
        ["dana@", "raj@", "mira@"].map(|who| Condition::group(false, vec![from(who), unread()]));
    let or = SmartMailbox {
        any: true,
        ..smart("or", each.to_vec())
    };
    let asked = nimbra_core::query::Query::parse(&or.search()).expect("a search");
    let groups: Vec<usize> = asked.groups.iter().map(|group| group.0.len()).collect();
    assert_eq!(groups, [3, 1], "{}", or.search());
    assert!(nimbra_core::mailstore::can_search(&asked));
    assert!(or.searches().iter().all(nimbra_core::mailstore::can_search));
}

/// What the accounts are asked for a group leaves out nothing the group takes, however
/// many ways there are to take it; and what is kept of a plain condition has no more parts
/// than before there were groups.
#[test]
fn a_groups_search_is_built_from_its_conditions() {
    let recipient = |value: &str| Condition {
        how: How::Contains,
        value: value.into(),
        ..Condition::blank(Field::Recipient)
    };
    // Each of six recipients is To or Cc: sixty-four ways, asked as six groups.
    let names = ["a", "b", "c", "d", "e", "f"];
    let all = Condition::group(false, names.map(recipient).to_vec());
    let mailbox = smart("many", vec![all]);
    let search = mailbox.search();
    for name in names {
        assert!(search.contains(&format!("to:{name}")), "{search}");
        assert!(search.contains(&format!("cc:{name}")), "{search}");
    }
    assert!(mailbox.searches().is_empty(), "too many for the kept mail");
    // All of a group, as one of two ways: each of its parts with the other way.
    let both = Condition::group(false, vec![from("dana"), from("raj")]);
    let or = SmartMailbox {
        any: true,
        ..smart("or", vec![both, from("mira")])
    };
    let asked = nimbra_core::query::Query::parse(&or.search()).expect("a search");
    let groups: Vec<usize> = asked.groups.iter().map(|group| group.0.len()).collect();
    assert_eq!(groups[..2], [2, 2], "{}", or.search());
    // A condition that no search can say (an account) in an any-group asks for everything.
    let account = Condition {
        how: How::Is,
        value: "a@example.com".into(),
        ..Condition::blank(Field::Account)
    };
    let wide = smart(
        "wide",
        vec![Condition::group(true, vec![from("dana"), account])],
    );
    assert!(!wide.search().contains("from:"), "{}", wide.search());
    let kept = serde_json::to_value(from("dana")).expect("kept");
    assert_eq!(
        kept,
        serde_json::json!({"field": "from", "how": "contains", "value": "dana"})
    );
}
