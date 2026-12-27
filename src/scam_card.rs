//! Scam and look-alike warnings in the reader (`nimbra_core::scam`): for a strong sign a
//! banner under the subject that says why, with Move to spam and Trust this sender, and
//! a shield in place of the sender's picture; for a quiet one a line under the subject. The
//! checks read the latest message against what the account's mail says of its senders.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use nimbra_core::listing::Header;
use nimbra_core::scam::{self, Level, Sign, Verdict};

use super::reader_keys::AsStop as _;
use super::*;

/// How long an account's senders are used before they are asked for again: they change
/// only as mail arrives, and asking copies them.
const SENDERS_FOR: Duration = Duration::from_secs(30);

/// The most conversations whose result is kept (`Cache::verdicts`).
const MOST_VERDICTS: usize = 2_000;

/// Whether this build writes the count-only report (`start_report`) beside the app
/// itself, as `scam-report.txt`, in place of showing warnings: a build to try the checks on
/// real mail before anyone sees one.
const REPORT_BUILD: bool = false;

/// Where the count-only report goes (`start_report`), when one is asked for: the
/// `NIMBRA_SCAM_REPORT` file, or beside the app in a `REPORT_BUILD`. While it is, no warning
/// shows.
fn report_path() -> Option<std::path::PathBuf> {
    static PATH: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        std::env::var_os("NIMBRA_SCAM_REPORT")
            .filter(|p| !p.is_empty())
            .map(Into::into)
            .or_else(|| {
                REPORT_BUILD
                    .then(|| std::env::current_exe().ok())
                    .flatten()
                    .and_then(|exe| Some(exe.parent()?.join("scam-report.txt")))
            })
    })
    .clone()
}

/// Whether the count-only report is asked for, so no warning shows (`report_path`).
pub(super) fn reporting() -> bool {
    report_path().is_some()
}

/// How long after launch the report runs, so the accounts are open and their recent mail
/// is in.
const REPORT_AFTER: Duration = Duration::from_secs(90);

/// A while after launch: teaches each account's history of senders from the mail already kept
/// on this computer (genuine senders, and who the user wrote to in Sent), once for each
/// account, as it otherwise learns only from mail as it arrives or opens. Then, with the
/// report asked for (`report_path`), writes what the checks would say of that mail (`scam::report`): before
/// any warning shows, to find false alarms. Nothing leaves the computer.
pub(super) fn start_report(cx: &mut Context<Nimbra>) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(REPORT_AFTER).await;
        let Ok(jobs) = this.update(cx, |this, _| {
            this.settings
                .accounts
                .iter()
                .filter_map(|a| {
                    let db = this.db_of(&a.id)?;
                    let client = this.client_for(Some(&a.id))?;
                    Some((a.id.clone(), db, client, this.own_addresses(&a.id)))
                })
                .collect::<Vec<_>>()
        }) else {
            return;
        };
        let path = report_path();
        let (learnt, text) = cx
            .background_spawn(async move {
                use mail::View;
                let mut learnt = false;
                let mut accounts = Vec::new();
                for (account, db, client, own) in jobs {
                    // Not Done, whose mail All Mail has too: a page of it read here would have
                    // the store keep Done up to date from then on, though never opened.
                    let views = [View::Inbox, View::AllMail];
                    if !client.senders().learnt_kept()
                        && let Ok(kept) = scam::kept(&db, &own, &views, 50_000)
                    {
                        client.learn_kept(&kept);
                        learnt = true;
                    }
                    if path.is_some() {
                        accounts.push((account, db, client.senders(), own));
                    }
                }
                (learnt, path.is_some().then(|| report_text(accounts)))
            })
            .await;
        if learnt {
            // Rows of thousands of conversations were read.
            crate::memory::settle();
            this.update(cx, |this, cx| {
                this.scam.borrow_mut().senders.clear();
                this.scam.borrow_mut().verdicts.clear();
                cx.notify();
            })
            .ok();
        }
        let (Some(path), Some(text)) = (report_path(), text) else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&path, text) {
            Ok(()) => eprintln!("nimbra: scam report written to {}", path.display()),
            Err(error) => eprintln!("nimbra: scam report not written: {error}"),
        }
    })
    .detach();
}

/// The report's text: per account, how much was looked at and each message that would warn,
/// with its reasons.
fn report_text(
    jobs: Vec<(
        String,
        std::sync::Arc<nimbra_core::mailstore::MailStore>,
        scam::Senders,
        Vec<String>,
    )>,
) -> String {
    use mail::View;
    let views = [View::Inbox, View::Done, View::AllMail];
    let mut out = String::from(
        "Nimbra scam warnings: count-only report. Nothing was changed or sent anywhere.\n\n",
    );
    for (account, db, senders, own) in jobs {
        let mut senders = senders;
        senders.set_own(&own);
        match scam::report(&db, &senders, &own, &views, 5000) {
            Ok(report) => {
                out.push_str(&format!(
                    "== {account}: {} conversations checked ({} with their text)\n\n",
                    report.checked, report.full,
                ));
                report_found(&mut out, "What you would see", report.found);
                report_found(
                    &mut out,
                    "Harder test: every sender taken as new to you",
                    report.strangers,
                );
            }
            Err(error) => out.push_str(&format!("== {account}: not read ({error})\n\n")),
        }
    }
    out
}

/// One run's part of the report: how many it would warn about, then each sender once, with
/// their latest message, how many more were alike, and what was known of them.
fn report_found(out: &mut String, title: &str, mut found: Vec<scam::Found>) {
    let red = |f: &scam::Found| f.verdict.level == Level::Strong;
    let reds = found.iter().filter(|f| red(f)).count();
    out.push_str(&format!(
        "{title}: {reds} red, {} quiet\n",
        found.len() - reds
    ));
    found.sort_by_key(|f| (!red(f), -f.date_ms));
    let mut told: Vec<(scam::Found, usize)> = Vec::new();
    for f in found {
        let alike = told.iter_mut().find(|(t, _)| {
            t.from.address.eq_ignore_ascii_case(&f.from.address)
                && t.verdict.level == f.verdict.level
                && t.verdict.signs.first() == f.verdict.signs.first()
        });
        match alike {
            Some((_, more)) => *more += 1,
            None => told.push((f, 0)),
        }
    }
    for (f, more) in told {
        out.push_str(&format!(
            "\n{} {} | {} <{}> | {}{}{}\n",
            if red(&f) { "RED  " } else { "quiet" },
            super::reading::long_date(f.date_ms),
            f.from.name.trim(),
            f.from.address.trim(),
            f.subject.trim(),
            if f.full { "" } else { " (sender only)" },
            if more > 0 {
                format!(" (and {more} more like it)")
            } else {
                String::new()
            },
        ));
        for sign in &f.verdict.signs {
            out.push_str(&format!("      - {}\n", reason(sign)));
        }
        out.push_str(&format!(
            "      (checks: {:?}; you wrote to them: {}; you answered here: {})\n",
            f.authenticity, f.wrote, f.answered,
        ));
    }
    out.push('\n');
}

/// What the checks found, by message, and each account's senders as last asked for.
#[derive(Default)]
pub(super) struct Cache {
    senders: HashMap<String, (Instant, std::rc::Rc<scam::Senders>)>,
    verdicts: HashMap<String, Option<Verdict>>,
}

/// The reason a sign gives, in the reader's words.
fn reason(sign: &Sign) -> SharedString {
    match sign {
        Sign::LookAlike { domain, like } => t!("scam-look-alike", domain = domain, like = like),
        Sign::NameInDomain { domain, like } => {
            t!("scam-name-in-domain", domain = domain, like = like)
        }
        Sign::OtherEnding { domain, like } => {
            t!("scam-other-ending", domain = domain, like = like)
        }
        Sign::ClaimsCompany { name, domain, .. } => {
            t!("scam-claims-company", name = name, domain = domain)
        }
        Sign::PersonalMailbox { name, address, .. } => {
            t!("scam-personal-mailbox", name = name, address = address)
        }
        Sign::UnreadableSender { name, .. } => t!("scam-unreadable-sender", name = name),
        Sign::HostedPage { opens, .. } => t!("scam-hosted-page", opens = opens),
        Sign::LinkMismatch { shown, opens } => {
            t!("scam-link-mismatch", shown = shown, opens = opens)
        }
        Sign::OpensLookAlike { like, opens } => {
            t!("scam-opens-look-alike", like = like, opens = opens)
        }
        Sign::LinkLookAlike { shown, opens } => {
            t!("scam-link-look-alike", shown = shown, opens = opens)
        }
        Sign::NumberLink { opens } => t!("scam-number-link", opens = opens),
        Sign::FailedChecks { domain } => t!("scam-failed-checks", domain = domain),
        Sign::KnownName {
            name,
            address,
            usual,
        } => {
            t!(
                "scam-known-name",
                name = name,
                address = address,
                usual = usual
            )
        }
        Sign::AddressInName { name } => t!("scam-address-in-name", name = name),
        Sign::RiskyFile { name } => t!("scam-risky-file", name = name),
        Sign::RepliesElsewhere { address } => t!("scam-replies-elsewhere", address = address),
        Sign::FirstFromDomain { domain } => t!("scam-first-from-domain", domain = domain),
        Sign::Nameless { domain, opens } => {
            t!("scam-nameless", domain = domain, opens = opens)
        }
        Sign::HiddenText => t!("scam-hidden-text"),
        Sign::ImpossibleAddress { address } => {
            t!("scam-impossible-address", address = address)
        }
        Sign::OddLetters { text } => t!("scam-odd-letters", text = text),
        Sign::YourName { name } => t!("scam-your-name", name = name),
        Sign::MailboxNotice => t!("scam-mailbox-notice"),
        Sign::GreetsByAddress => t!("scam-greets-by-address"),
        Sign::OnlyPicture => t!("scam-only-picture"),
    }
}

/// The company a warning is about, when a sign names one: "This might not be from …".
fn company(verdict: &Verdict) -> Option<String> {
    verdict.signs.iter().find_map(|sign| match sign {
        Sign::ClaimsCompany { site, .. }
        | Sign::PersonalMailbox { site, .. }
        | Sign::UnreadableSender { site, .. }
        | Sign::HostedPage { site, .. } => Some(site.clone()),
        Sign::LookAlike { like, .. }
        | Sign::NameInDomain { like, .. }
        | Sign::OtherEnding { like, .. }
        | Sign::OpensLookAlike { like, .. } => Some(like.clone()),
        _ => None,
    })
}

/// The message of `mail` with a link to `href` in its text, and that link's text: what a
/// click in its web view is checked by. Addresses are compared as the web view writes them.
pub(super) fn link_text<'a>(mail: &'a Mail, href: &str) -> Option<(&'a Header, String)> {
    let normal = |link: &str| {
        url::Url::parse(link.trim())
            .map(|u| u.to_string())
            .unwrap_or_else(|_| link.trim().to_string())
    };
    let wanted = normal(href);
    std::iter::once((&mail.header, &mail.body[..]))
        .chain(mail.earlier.iter().map(|e| (&e.header, &e.blocks[..])))
        .find_map(|(header, blocks)| {
            blocks.iter().find_map(|block| {
                block.spans.iter().find_map(|span| {
                    let link = span.link.as_deref()?;
                    (normal(link) == wanted).then(|| {
                        let text = block.text.get(span.range.clone()).unwrap_or_default();
                        (header, text.trim().to_string())
                    })
                })
            })
        })
}

/// What a click on a link in a message is checked against: the sites it may open without
/// asking (`scam::link_allowances`), and whether the message is warned about, when any link
/// whose text shows another site asks; otherwise only one opening a look-alike of it does.
pub(super) struct LinkCheck {
    pub(super) allowed: Vec<String>,
    pub(super) warned: bool,
}

/// A shield on a light red circle, in place of a warned sender's picture.
pub(super) fn shield_face(t: &Theme, size: f32) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(dp(size))
        .rounded_full()
        .bg(t.rose.opacity(0.16))
        .child(icon("shield-alert", size * 0.58, t.rose))
        .into_any_element()
}

impl Nimbra {
    /// An account's senders (`scam::Senders`), asked for again once `SENDERS_FOR` has passed;
    /// what the checks found is worked out anew then.
    pub(super) fn scam_senders(&self, account: &str) -> std::rc::Rc<scam::Senders> {
        let mut cache = self.scam.borrow_mut();
        if let Some((at, senders)) = cache.senders.get(account)
            && at.elapsed() < SENDERS_FOR
        {
            return senders.clone();
        }
        let senders = std::rc::Rc::new(
            self.client_for(Some(account))
                .map(|client| client.senders())
                .unwrap_or_default(),
        );
        // The same as before, most often: what was found with them still holds.
        if let Some((at, before)) = cache.senders.get_mut(account)
            && *before == senders
        {
            *at = Instant::now();
            return before.clone();
        }
        let prefix = format!("{account}/");
        cache.verdicts.retain(|key, _| !key.starts_with(&prefix));
        cache
            .senders
            .insert(account.to_string(), (Instant::now(), senders.clone()));
        senders
    }

    /// Whether the account wrote a message from `header`: its own copy, or from one of its
    /// addresses.
    fn scam_own(&self, account: &str, header: &Header) -> bool {
        let from = header.from.address.trim();
        header.own_copy
            || header.draft
            || self.account_ref(account).is_some_and(|a| a.owns(from))
            || self
                .email_of(account)
                .is_some_and(|me| from.eq_ignore_ascii_case(&me))
    }

    /// The message of a conversation the checks read: its latest one the user didn't write
    /// (a reply of theirs must not hide a warning about what it answers), with its text and
    /// its HTML.
    fn scam_message<'a>(
        &self,
        account: &str,
        m: &'a Mail,
    ) -> Option<(&'a Header, &'a [Block], Option<&'a str>)> {
        std::iter::once((&m.header, &m.body[..], m.html.as_deref()))
            .chain(
                m.earlier
                    .iter()
                    .map(|e| (&e.header, &e.blocks[..], e.html.as_deref())),
            )
            .find(|(header, ..)| !self.scam_own(account, header))
    }

    /// What the checks find in a conversation (`scam_message`), worked out once for it. For
    /// a row whose messages aren't read yet, from what the list knows of its sender. None
    /// for the account's own mail, Drafts and sample data.
    pub(super) fn scam_verdict(&self, m: &Mail) -> Option<Verdict> {
        if self.is_demo() || self.in_drafts() || report_path().is_some() {
            return None;
        }
        let account = self.account_of(m).to_string();
        let senders = self.scam_senders(&account);
        let row_only = !m.loaded || m.header.message_id.is_empty();
        let key = if row_only {
            format!("{account}/row/{}", m.id.as_deref().unwrap_or_default())
        } else {
            let latest = m.header.message_id.as_str();
            format!("{account}/{latest}/{}/{}", m.body.len(), m.earlier.len())
        };
        if let Some(found) = self.scam.borrow().verdicts.get(&key) {
            return found.clone();
        }
        let found = if row_only {
            let from = mail::Person {
                name: m.sender.clone(),
                address: m.sender_address.clone(),
            };
            let header = Header {
                from,
                authenticity: m.authenticity,
                ..Header::default()
            };
            if m.sender_address.is_empty() || self.scam_own(&account, &header) {
                None
            } else {
                let input = scam::Input {
                    subject: &m.subject,
                    ..scam::Input::of_header(&header, &[])
                };
                scam::check(&input, &senders)
            }
        } else {
            self.scam_message(&account, m)
                .and_then(|(header, blocks, html)| {
                    let mine = std::iter::once(&m.header)
                        .chain(m.earlier.iter().map(|e| &e.header))
                        .filter(|h| self.scam_own(&account, h));
                    let input = scam::Input {
                        answered: scam::answered(&header.from.address, mine),
                        subject: &m.subject,
                        html,
                        ..scam::Input::of_header(header, blocks)
                    };
                    scam::check(&input, &senders)
                })
        };
        let verdicts = &mut self.scam.borrow_mut().verdicts;
        // More than are drawn again soon: a long scroll never piles them up.
        if verdicts.len() >= MOST_VERDICTS {
            verdicts.clear();
        }
        verdicts.insert(key, found.clone());
        found
    }

    /// For a click on a link in a message from `header`: what it is checked against
    /// (`LinkCheck`). None: no click in it asks (own mail, trusted senders).
    pub(super) fn link_allowances(
        &self,
        account: &str,
        header: &Header,
        warned: bool,
    ) -> Option<std::rc::Rc<LinkCheck>> {
        if self.scam_own(account, header) || report_path().is_some() {
            return None;
        }
        let senders = self.scam_senders(account);
        let allowed = scam::link_allowances(&scam::Input::of_header(header, &[]), &senders)?;
        Some(std::rc::Rc::new(LinkCheck { allowed, warned }))
    }

    /// Trusts the warned message's sender from now on, and draws again without the warning
    /// once that is kept.
    fn trust_sender(&mut self, address: String, account: &str, cx: &mut Context<Self>) {
        let Some(client) = self.client_for(Some(account)) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_spawn(async move { client.trust_sender(&address) })
                .await;
            this.update(cx, |this, cx| {
                *this.scam.borrow_mut() = Cache::default();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Moves the warned message to Spam, after which its sender's domain never counts
    /// as one the user knows.
    fn scam_to_spam(&mut self, address: String, key: &str, account: &str, cx: &mut Context<Self>) {
        if let Some(client) = self.client_for(Some(account)) {
            cx.background_spawn(async move { client.report_sender(&address) })
                .detach();
        }
        *self.scam.borrow_mut() = Cache::default();
        if let Some(row) = self.row_to_act_on(key, account, cx) {
            self.remove_thread(row, mail::Change::Spam, cx)
        }
    }

    /// The warning under the subject (`scam_verdict`): a banner for a strong sign, a line
    /// for a quiet one, nothing otherwise.
    pub(super) fn scam_card(&self, t: &Theme, m: &Mail, cx: &mut Context<Self>) -> Option<Div> {
        let verdict = self.scam_verdict(m)?;
        let reasons: Vec<SharedString> = verdict.signs.iter().map(reason).collect();
        if verdict.level == Level::Quiet {
            let line: SharedString = format!("{} {}", t!("scam-careful"), reasons.join(" ")).into();
            return Some(
                div().child(
                    div()
                        .id("scam-line")
                        .role(gpui::Role::Label)
                        .aria_value(line.clone())
                        .flex()
                        .items_start()
                        .gap(dp(6.))
                        .text_color(t.amber)
                        .child(icon("shield-alert", 14., t.amber).mt(dp(2.)))
                        .child(div().flex_1().min_w(dp(0.)).child(line)),
                ),
            );
        }
        let title = match company(&verdict) {
            Some(site) => t!("scam-title-company", company = site),
            None => t!("scam-title"),
        };
        let key = message_window::key_of(m);
        let account = self.account_of(m).to_string();
        let sender = self
            .scam_message(&account, m)
            .map(|(header, ..)| header.from.address.clone())
            .unwrap_or_else(|| m.sender_address.clone());
        let trusted = (sender.clone(), account.clone());
        let spam = (sender, key, account);
        Some(
            div()
                .flex()
                .items_start()
                .gap(dp(12.))
                .px(dp(16.))
                .py(dp(14.))
                .rounded(dp(12.))
                .bg(t.rose.opacity(0.10))
                .border_1()
                .border_color(t.rose.opacity(0.4))
                .child(icon("shield-alert", 18., t.rose).mt(dp(1.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(dp(6.))
                        .flex_1()
                        .min_w(dp(0.))
                        .child(
                            div()
                                .id("scam-title")
                                .role(gpui::Role::Label)
                                .aria_value(title.clone())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .children(reasons.into_iter().enumerate().map(|(i, line)| {
                            div()
                                .id(("scam-reason", i))
                                .role(gpui::Role::Label)
                                .aria_value(line.clone())
                                .flex()
                                .gap(dp(8.))
                                .text_color(t.text2)
                                .child(div().flex_none().child("•"))
                                .child(div().flex_1().min_w(dp(0.)).child(line))
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(dp(8.))
                                .pt(dp(6.))
                                .child(
                                    button(t, ButtonKind::Secondary, &t!("scam-to-spam"), None)
                                        .text_color(t.rose)
                                        .id("scam-to-spam")
                                        .reader_stop(
                                            self.key_stop("scam-to-spam", cx),
                                            9.,
                                            t.violet,
                                        )
                                        .a11y_button(t!("scam-to-spam"))
                                        .press_soft()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let (sender, key, account) = &spam;
                                            this.scam_to_spam(sender.clone(), key, account, cx)
                                        })),
                                )
                                .child(
                                    button(t, ButtonKind::Secondary, &t!("scam-trust"), None)
                                        .id("scam-trust")
                                        .reader_stop(self.key_stop("scam-trust", cx), 9., t.violet)
                                        .a11y_button(t!("scam-trust"))
                                        .press_soft()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let (address, account) = &trusted;
                                            this.trust_sender(address.clone(), account, cx)
                                        })),
                                ),
                        ),
                ),
        )
    }
}
