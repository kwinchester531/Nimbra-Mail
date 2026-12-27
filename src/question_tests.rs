//! The question before a misleading link (`question.rs`, `reading::open_mail_link`), in
//! GPUI's test app.

use super::app_tests::signed_in;
use nimbra_core::testing::Fake;

const LINK: &str = "https://example.org/pay";

/// Clicks a link that shows another site than it opens, then presses `key`: whether the
/// question went, and what opened.
fn asked_then(key: &str) -> (bool, Option<String>) {
    let mut app = gpui::TestAppContext::single();
    let (_one, _nimbra, cx) = signed_in(&mut app, Fake::new("me@example.com"));
    let behind = std::rc::Rc::new(std::cell::Cell::new(false));
    let heard = behind.clone();
    let _acted = cx.update(|_, cx| {
        cx.observe_keystrokes(move |event, _, _| {
            if event.action.is_some() {
                heard.set(true);
            }
        })
    });
    cx.update(|window, cx| {
        cx.set_prompt_builder(crate::question::ask);
        let check = super::scam_card::LinkCheck {
            allowed: Vec::new(),
            warned: true,
        };
        let shown = "northwind.studio/invoices";
        super::reading::open_mail_link(LINK, shown, Some(&check), "", window, cx);
        assert!(window.has_active_prompt());
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(key);
    cx.run_until_parked();
    assert!(!behind.get(), "{key} acted on the window behind");
    let gone = cx.update(|window, _| !window.has_active_prompt());
    (gone, cx.opened_url())
}

#[test]
fn return_and_escape_do_not_open_a_misleading_link() {
    for key in ["enter", "escape"] {
        assert_eq!(asked_then(key), (true, None), "{key}");
    }
}

#[test]
fn no_other_key_answers_or_reaches_the_window_behind() {
    assert_eq!(asked_then("e"), (false, None));
}
