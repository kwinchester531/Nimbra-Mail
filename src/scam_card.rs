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

/// How long after launch the history of senders is learnt (`start_learning`), so the
/// accounts are open and launching is left alone.
const LEARN_AFTER: Duration = Duration::from_secs(90);

/// A while after launch: teaches each account's history of senders from the mail already kept
/// on this computer (genuine senders, and who the user wrote to), once for each account, as
/// it otherwise learns only from mail as it arrives or opens.
pub(super) fn start_learning(cx: &mut Context<Nimbra>) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(LEARN_AFTER).await;
        let Ok(jobs) = this.update(cx, |this, _| {
            this.settings
                .accounts
                .iter()
                .filter_map(|a| {
                    let db = this.db_of(&a.id)?;
                    let client = this.client_for(Some(&a.id))?;
                    Some((db, client, this.own_addresses(&a.id)))
                })
                .collect::<Vec<_>>()
        }) else {
            return;
        };
        let learnt = cx
            .background_spawn(async move {
                // Not Done, whose mail All Mail has too: a page of it read here would have
                // the store keep Done up to date from then on, though never opened.
                let views = [View::Inbox, View::AllMail];
                let mut learnt = false;
                for (db, client, own) in jobs {
                    if !client.senders().learnt_kept()
                        && let Ok(kept) = scam::kept(&db, &own, &views, 50_000)
                    {
                        client.learn_kept(&kept);
                        learnt = true;
                    }
                }
                learnt
            })
            .await;
        if REPORT_BUILD {
            write_report(this.clone(), cx).await;
        }
        if learnt {
            // Rows of thousands of conversations were read.
            crate::memory::settle();
            this.update(cx, |this, cx| {
                *this.scam.borrow_mut() = Cache::default();
                cx.notify();
            })
            .ok();
        }
    })
    .detach();
}

/// What the checks found, by message, and each account's senders as last asked for.
#[derive(Default)]
pub(super) struct Cache {
    senders: HashMap<String, (Instant, std::rc::Rc<scam::Senders>)>,
    verdicts: HashMap<String, Option<Found>>,
}

/// What the checks found in a conversation.
#[derive(Clone)]
struct Found {
    verdict: Verdict,
    /// Trusting its sender takes the red warning away: not with a disguised file, nor for
    /// a message that isn't from the sender it names.
    trust_helps: bool,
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
        Sign::Unbacked { name, opens, .. } => format!(
            "The sender's name, {name}, isn't backed by the message, which links to {opens}."
        )
        .into(),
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

/// The whole text of the link that the piece `range` of `block` is in: a link with bold
/// letters in it is several spans, and none of them alone may read as the address shown.
pub(super) fn whole_link(block: &Block, range: &std::ops::Range<usize>) -> String {
    let Some(at) = block.spans.iter().position(|span| span.range == *range) else {
        return String::new();
    };
    let link = &block.spans[at].link;
    let joined = |a: &rich::Span, b: &rich::Span| a.range.end == b.range.start && b.link == *link;
    let mut first = at;
    while first > 0
        && block.spans[first - 1].link == *link
        && joined(&block.spans[first - 1], &block.spans[first])
    {
        first -= 1;
    }
    let mut last = at;
    while let Some(next) = block.spans.get(last + 1)
        && joined(&block.spans[last], next)
    {
        last += 1;
    }
    let whole = block.spans[first].range.start..block.spans[last].range.end;
    let text = block.text.get(whole).unwrap_or_default();
    text.trim().to_string()
}

/// The links to `href` in the text of `mail`, each with its message and its text: what a
/// click in its web view is checked by, which says only where the link goes. Addresses are
/// compared as the web view writes them.
pub(super) fn link_texts<'a>(mail: &'a Mail, href: &str) -> Vec<(&'a Header, String)> {
    let normal = |link: &str| {
        url::Url::parse(link.trim())
            .map(|u| u.to_string())
            .unwrap_or_else(|_| link.trim().to_string())
    };
    let wanted = normal(href);
    std::iter::once((&mail.header, &mail.body[..]))
        .chain(mail.earlier.iter().map(|e| (&e.header, &e.blocks[..])))
        .flat_map(|(header, blocks)| blocks.iter().map(move |block| (header, block)))
        .flat_map(|(header, block)| block.spans.iter().map(move |span| (header, block, span)))
        .filter(|(_, _, span)| span.link.as_deref().is_some_and(|l| normal(l) == wanted))
        .map(|(header, block, span)| (header, whole_link(block, &span.range)))
        .collect()
}

/// What a click on a link in a message is checked against: the sites it may open without
/// asking (`scam::link_allowances`), and whether the message is warned about, when any link
/// whose text shows another site asks; otherwise only one opening a look-alike of it does.
pub(super) struct LinkCheck {
    pub(super) allowed: Vec<String>,
    pub(super) warned: bool,
}

impl LinkCheck {
    /// The site a link's text (`shown`) names and the one it opens, when to ask first.
    pub(super) fn warning(&self, shown: &str, link: &str) -> Option<(String, String)> {
        if self.warned {
            scam::link_warning(shown, link, &self.allowed)
        } else {
            scam::link_imitation(shown, link, &self.allowed)
        }
    }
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

/// What the checks find in `input`, and whether trusting its sender would help.
fn found(input: &scam::Input, senders: &scam::Senders) -> Option<Found> {
    // Test build: the report alone, no warnings shown.
    if REPORT_BUILD {
        return None;
    }
    let verdict = scam::check(input, senders)?;
    let trust_helps = verdict.level == Level::Strong && {
        let mut trusting = senders.clone();
        trusting.trust(&input.from.address);
        scam::check(input, &trusting).is_none_or(|v| v.level != Level::Strong)
    };
    Some(Found {
        verdict,
        trust_helps,
    })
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
        // Not connected yet: asked for again at the next draw.
        let Some(client) = self.client_for(Some(account)) else {
            return Default::default();
        };
        let senders = std::rc::Rc::new(client.senders());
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
    /// addresses, unless it failed the checks: anyone can put the user's address in From.
    pub(super) fn scam_own(&self, account: &str, header: &Header) -> bool {
        let from = header.from.address.trim();
        header.own_copy
            || header.draft
            || (header.authenticity != mail::Authenticity::Fail
                && (self.account_ref(account).is_some_and(|a| a.owns(from))
                    || self
                        .email_of(account)
                        .is_some_and(|me| from.eq_ignore_ascii_case(&me))))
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
        self.scam_found(m).map(|found| found.verdict)
    }

    /// Whether a conversation has the strong warning: the banner, and the shield in the list.
    pub(super) fn scam_warned(&self, m: &Mail) -> bool {
        self.scam_verdict(m)
            .is_some_and(|verdict| verdict.level == Level::Strong)
    }

    fn scam_found(&self, m: &Mail) -> Option<Found> {
        // A row of Drafts names who the draft is for. Another window's mail is still checked.
        if self.is_demo() || (self.in_drafts() && self.mails.iter().any(|row| row.id == m.id)) {
            return None;
        }
        let account = self.account_of(m).to_string();
        let senders = self.scam_senders(&account);
        let row_only = !m.loaded;
        let id = m.id.as_deref().unwrap_or_default();
        // With what a new message in the conversation changes. A Message-ID may be missing,
        // or another message's: it is the sender's to write.
        let key = if row_only {
            let from = &m.sender_address;
            format!("{account}/row/{id}/{from}/{:?}", m.authenticity)
        } else {
            let (header, html) = (&m.header, m.html.as_ref().map_or(0, |html| html.len()));
            format!(
                "{account}/{id}/{}/{}/{}/{}/{html}/{}",
                header.message_id,
                header.key,
                header.from.address,
                m.body.len(),
                m.earlier.len()
            )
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
                found(&input, &senders)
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
                    found(&input, &senders)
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
        if self.scam_own(account, header) {
            return None;
        }
        let senders = self.scam_senders(account);
        let allowed = scam::link_allowances(&scam::Input::of_header(header, &[]), &senders)?;
        Some(std::rc::Rc::new(LinkCheck { allowed, warned }))
    }

    /// Trusts the warned message's sender from now on, and draws again without the warning
    /// once that is kept.
    fn trust_sender(&mut self, address: String, account: &str, cx: &mut Context<Self>) {
        self.tell_scam(account, cx, move |client| client.trust_sender(&address));
    }

    /// Has the account note something of a sender (`tell`), and checks anew once it is kept.
    fn tell_scam(
        &self,
        account: &str,
        cx: &mut Context<Self>,
        tell: impl FnOnce(&mail::Client) + Send + 'static,
    ) {
        let Some(client) = self.client_for(Some(account)) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_spawn(async move { tell(client.as_ref()) })
                .await;
            this.update(cx, |this, cx| {
                *this.scam.borrow_mut() = Cache::default();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether the warned conversation can go to Spam: not from Spam itself, Trash or a file.
    pub(super) fn scam_can_spam(&self, m: &Mail) -> bool {
        let spam = Some(mail::Change::Spam);
        let account = self.account_of(m);
        let listed = self.row_of(&message_window::key_of(m), account).is_some();
        !crate::eml_files::is_file_mail(m)
            && self.spam_change_of(m) == spam
            && (!listed || self.spam_change() == spam)
    }

    /// Moves the warned conversation `m` to Spam, by its id where the list doesn't have it
    /// (a message window's), after which its sender's domain never counts as one the user
    /// knows. Whether it moved: a sender is reported only with their message.
    fn scam_to_spam(
        &mut self,
        (address, authenticity): (String, mail::Authenticity),
        m: &Mail,
        cx: &mut Context<Self>,
    ) -> bool {
        let account = self.account_of(m).to_string();
        let change = mail::Change::Spam;
        let row = self.row_of(&message_window::key_of(m), &account);
        match row.filter(|row| !self.done[*row]) {
            Some(row) => self.remove_thread(row, change, cx),
            None if !self.change_unlisted(m, &account, change, cx) => return false,
            None => {}
        }
        self.tell_scam(&account, cx, move |client| {
            client.report_sender(&address, authenticity)
        });
        true
    }

    /// A conversation is moved out of Spam, by Undo or Not spam: what `scam_to_spam` noted
    /// of its sender no longer holds.
    pub(super) fn scam_not_spam(&mut self, m: &Mail, cx: &mut Context<Self>) {
        let account = self.account_of(m).to_string();
        let address = match self.scam_message(&account, m) {
            Some((header, ..)) if !header.from.address.is_empty() => header.from.address.clone(),
            _ => m.sender_address.clone(),
        };
        self.tell_scam(&account, cx, move |client| client.unreport_sender(&address));
    }

    /// The warning under the subject (`scam_verdict`): a banner for a strong sign, a line
    /// for a quiet one, nothing otherwise.
    pub(super) fn scam_card(&self, t: &Theme, m: &Mail, cx: &mut Context<Self>) -> Option<Div> {
        let Found {
            verdict,
            trust_helps,
        } = self.scam_found(m)?;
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
        let account = self.account_of(m).to_string();
        let sender = self
            .scam_message(&account, m)
            .map(|(header, ..)| header.from.address.clone())
            .unwrap_or_else(|| m.sender_address.clone());
        let trusted = (sender.clone(), account.clone());
        let authenticity = self
            .scam_message(&account, m)
            .map_or(m.authenticity, |(header, ..)| header.authenticity);
        let spam = ((sender, authenticity), m.clone());
        let can_spam = self.scam_can_spam(m);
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
                                .when(can_spam, |d| {
                                    d.child(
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
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let (sender, m) = &spam;
                                                let here = window.window_handle();
                                                // Its own window closes, as with Report spam.
                                                let own = this
                                                    .message_windows
                                                    .iter()
                                                    .any(|w| **w == here);
                                                if this.scam_to_spam(sender.clone(), m, cx) && own {
                                                    window.remove_window();
                                                }
                                            })),
                                    )
                                })
                                .when(trust_helps, |d| {
                                    d.child(
                                        button(t, ButtonKind::Secondary, &t!("scam-trust"), None)
                                            .id("scam-trust")
                                            .reader_stop(
                                                self.key_stop("scam-trust", cx),
                                                9.,
                                                t.violet,
                                            )
                                            .a11y_button(t!("scam-trust"))
                                            .press_soft()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let (address, account) = &trusted;
                                                this.trust_sender(address.clone(), account, cx)
                                            })),
                                    )
                                }),
                        ),
                ),
        )
    }
}

/// Test build only: writes scam-report.txt beside the app once the history of senders is
/// learnt, counting what the checks would say of every kept conversation (Inbox, every
/// folder and label through All Mail, and Trash), today and with the company-name check
/// (`scam::UNBACKED`). Nothing is shown and nothing in the mail changes.
const REPORT_BUILD: bool = true;

/// Conversations whose text isn't kept that the report reads from the server.
const MOST_FETCHED: usize = 5_000;

async fn write_report(this: gpui::WeakEntity<Nimbra>, cx: &mut gpui::AsyncApp) {
    let Ok(jobs) = this.update(cx, |this, _| {
        this.settings
            .accounts
            .iter()
            .filter_map(|a| {
                let db = this.db_of(&a.id)?;
                let client = this.client_for(Some(&a.id))?;
                Some((a.id.clone(), db, client.clone(), this.own_addresses(&a.id)))
            })
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    let path = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("scam-report.txt")));
    let Some(path) = path else { return };
    std::fs::write(&path, "Still checking, please wait...\n").ok();
    let text = cx
        .background_spawn(async move {
            let mut out = String::from(
                "Nimbra scam check report (count only, nothing was shown or changed)\n\
                 NEW = warned only with the company-name check.\n\n",
            );
            for (account, db, client, own) in jobs {
                let senders = client.senders();
                out.push_str(&report_account(
                    &account,
                    &db,
                    Some(&*client),
                    &senders,
                    &own,
                ));
            }
            out
        })
        .await;
    std::fs::write(&path, text).ok();
}

#[derive(Default)]
struct Tally {
    red: usize,
    quiet: usize,
    red_after: usize,
    quiet_after: usize,
    new: Vec<String>,
    /// The same, with the company-name check only where the message also asks for a
    /// sign-in, a check of the account or a payment (`scam::UNBACKED_ASKS`).
    asks_after: usize,
    asks_new: Vec<String>,
    /// kurrat's idea 1: a name known from other domains, writing from a new one, on mail
    /// today's checks leave alone.
    known_name: Vec<String>,
    /// kurrat's idea 2: today's look-alike warnings between two domains both heard from for
    /// LONG_KNOWN, which that idea would take away.
    long_known: Vec<String>,
    look_alikes: usize,
}

/// How long two domains must both have been heard from for kurrat's idea 2.
const LONG_KNOWN_MS: i64 = 90 * 24 * 3600 * 1000;

/// A domain's organization, roughly: its last two labels, three for `co.uk`-style endings.
fn org_of(address: &str) -> Option<String> {
    let domain = address
        .trim()
        .rsplit_once('@')?
        .1
        .trim_end_matches('>')
        .to_lowercase();
    let labels: Vec<&str> = domain.split('.').filter(|l| !l.is_empty()).collect();
    let n = labels.len();
    if n < 2 {
        return None;
    }
    let take = if n >= 3 && labels[n - 1].len() == 2 && labels[n - 2].len() <= 3 {
        3
    } else {
        2
    };
    Some(labels[n - take..].join("."))
}

/// A sender name as kurrat's idea 1 compares it: letters and digits, lower case; none for a
/// name that is an address, a generic mailbox's or too short to say who.
fn name_key(name: &str) -> Option<String> {
    let key: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    const GENERIC: &[&str] = &[
        "info",
        "support",
        "noreply",
        "donotreply",
        "notifications",
        "notification",
        "team",
        "hello",
        "contact",
        "news",
        "newsletter",
        "admin",
        "mail",
        "service",
        "customerservice",
        "billing",
        "sales",
        "help",
        "updates",
        "alerts",
        "security",
        "accounts",
        "account",
    ];
    (key.chars().count() >= 3 && !name.contains('@') && !GENERIC.contains(&key.as_str()))
        .then_some(key)
}

/// Sending services: a name's mail through one of them says nothing of a new domain.
const SERVICES: &[&str] = &[
    "sendgrid.net",
    "mailchimp.com",
    "mcsv.net",
    "mailgun.org",
    "amazonses.com",
    "sparkpostmail.com",
    "mandrillapp.com",
    "constantcontact.com",
    "hubspot.com",
    "hubspotemail.net",
    "salesforce.com",
    "exacttarget.com",
    "klaviyo.com",
    "postmarkapp.com",
    "zendesk.com",
    "freshdesk.com",
    "intercom-mail.com",
    "substack.com",
    "beehiiv.com",
    "convertkit.com",
    "mailerlite.com",
    "brevo.com",
    "sendinblue.com",
    "google.com",
    "googlegroups.com",
    "groups.io",
    "docusign.net",
    "calendly.com",
    "eventbrite.com",
    "shopify.com",
    "squarespace.com",
    "wixemails.com",
    "github.com",
    "linkedin.com",
    "facebookmail.com",
    "paypal.com",
    "stripe.com",
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "yahoo.com",
    "icloud.com",
    "me.com",
    "aol.com",
    "proton.me",
    "protonmail.com",
    "zoho.com",
    "zohomail.com",
    "fastmail.com",
    "gmx.com",
];

fn report_account(
    account: &str,
    db: &nimbra_core::mailstore::MailStore,
    client: Option<&mail::Client>,
    senders: &scam::Senders,
    own: &[String],
) -> String {
    use std::sync::atomic::Ordering::Relaxed;
    let mut senders = senders.clone();
    senders.set_own(own);
    let strangers = {
        let mut s = scam::Senders::default();
        s.set_own(own);
        s
    };
    let mine = |h: &Header| {
        h.own_copy
            || h.draft
            || (h.authenticity != mail::Authenticity::Fail
                && own
                    .iter()
                    .any(|o| o.eq_ignore_ascii_case(h.from.address.trim())))
    };
    let (mut checked, mut full) = (0usize, 0usize);
    let (mut real, mut new) = (Tally::default(), Tally::default());
    // Who has written, from where and when, as the kept rows have it: for kurrat's ideas.
    let mut names: HashMap<String, Vec<(String, i64)>> = HashMap::new();
    let mut orgs: HashMap<String, (i64, i64)> = HashMap::new();
    for view in [View::Inbox, View::AllMail] {
        let mut cursor: Option<String> = None;
        loop {
            let Ok(page) = db.page(view, None, cursor.as_deref(), 500) else {
                break;
            };
            for row in &page.rows {
                let at = row.arrived_ms.unwrap_or(row.timestamp_ms);
                let Some(org) = org_of(&row.sender_address) else {
                    continue;
                };
                let span = orgs.entry(org.clone()).or_insert((at, at));
                span.0 = span.0.min(at);
                span.1 = span.1.max(at);
                if let Some(key) = name_key(&row.sender) {
                    names.entry(key).or_default().push((org, at));
                }
            }
            cursor = page.cursor;
            if cursor.is_none() || page.at_edge || page.rows.is_empty() {
                break;
            }
        }
    }
    let known_for = |org: &str, before: i64| {
        orgs.get(org)
            .is_some_and(|(first, _)| before - *first >= LONG_KNOWN_MS)
    };
    let judge = |input: &scam::Input,
                 real: &mut Tally,
                 new: &mut Tally,
                 from: &mail::Person,
                 date_ms: i64,
                 place: &str,
                 subject: &str| {
        for (tally, known) in [(real, &senders), (new, &strangers)] {
            scam::UNBACKED.store(false, Relaxed);
            let before = scam::check(input, known);
            scam::UNBACKED.store(true, Relaxed);
            let after = scam::check(input, known);
            scam::UNBACKED_ASKS.store(true, Relaxed);
            let asking = scam::check(input, known);
            scam::UNBACKED_ASKS.store(false, Relaxed);
            scam::UNBACKED.store(false, Relaxed);
            if asking.is_some() {
                tally.asks_after += 1;
            }
            let level = |v: &Option<Verdict>| v.as_ref().map(|v| v.level == Level::Strong);
            match level(&before) {
                Some(true) => tally.red += 1,
                Some(false) => tally.quiet += 1,
                None => {}
            }
            match level(&after) {
                Some(true) => tally.red_after += 1,
                Some(false) => tally.quiet_after += 1,
                None => {}
            }
            let line = || {
                format!(
                    "{} | {} | {} <{}> | {}",
                    super::reading::long_date(date_ms),
                    place,
                    from.name.trim(),
                    from.address.trim(),
                    subject.trim(),
                )
            };
            let org = org_of(&from.address);
            // Idea 1: the name wrote before only from other domains.
            if before.is_none()
                && let Some(org) = &org
                && !SERVICES.contains(&org.as_str())
                && let Some(key) = name_key(&from.name)
                && let Some(seen) = names.get(&key)
            {
                let earlier: Vec<&(String, i64)> =
                    seen.iter().filter(|(_, at)| *at < date_ms).collect();
                if !earlier.is_empty() && earlier.iter().all(|(o, _)| o != org) {
                    let mut others: Vec<&str> = earlier.iter().map(|(o, _)| o.as_str()).collect();
                    others.sort();
                    others.dedup();
                    tally.known_name.push(format!(
                        "{}\n      name known from: {}\n",
                        line(),
                        others.join(", ")
                    ));
                }
            }
            // Idea 2: look-alike warnings between two long-known domains.
            if let Some(verdict) = &before {
                for sign in &verdict.signs {
                    let like = match sign {
                        Sign::LookAlike { like, .. }
                        | Sign::NameInDomain { like, .. }
                        | Sign::OtherEnding { like, .. } => like,
                        _ => continue,
                    };
                    tally.look_alikes += 1;
                    let like_org = org_of(&format!("x@{like}")).unwrap_or_else(|| like.clone());
                    if let Some(org) = &org
                        && known_for(org, date_ms)
                        && known_for(&like_org, date_ms)
                    {
                        tally
                            .long_known
                            .push(format!("{}\n      looks like: {like}\n", line()));
                    }
                    break;
                }
            }
            if before.is_none()
                && let Some(asking) = &asking
            {
                let why = asking
                    .signs
                    .iter()
                    .map(|s| format!("{s:?}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                tally.asks_new.push(format!("{}\n      {why}\n", line()));
            }
            if before.is_none()
                && let Some(after) = &after
            {
                let why = after
                    .signs
                    .iter()
                    .map(|s| format!("{s:?}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                tally.new.push(format!(
                    "NEW {} | {} | {} <{}> | {}\n      {why}\n",
                    super::reading::long_date(date_ms),
                    place,
                    from.name.trim(),
                    from.address.trim(),
                    subject.trim(),
                ));
            }
        }
    };
    let judge_messages = |messages: &[mail::Message],
                          subject: &str,
                          place: &str,
                          real: &mut Tally,
                          new: &mut Tally| {
        let is_mine = |m: &mail::Message| {
            m.own_copy
                || m.draft
                || (m.authenticity != mail::Authenticity::Fail
                    && own
                        .iter()
                        .any(|o| o.eq_ignore_ascii_case(m.from.address.trim())))
        };
        let Some(m) = messages
            .iter()
            .filter(|m| !is_mine(m))
            .max_by_key(|m| m.timestamp_ms)
        else {
            return;
        };
        let answered = messages.iter().filter(|o| is_mine(o)).any(|o| {
            o.timestamp_ms > m.timestamp_ms
                && o.to
                    .iter()
                    .chain(&o.cc)
                    .any(|p| p.address.trim().eq_ignore_ascii_case(m.from.address.trim()))
        });
        let input = scam::Input {
            answered,
            subject,
            ..scam::Input::of_message(m)
        };
        judge(&input, real, new, &m.from, m.timestamp_ms, place, subject);
    };
    let mut fetched = 0usize;
    let mut seen = std::collections::HashSet::new();
    let mut places: std::collections::BTreeMap<&str, usize> = Default::default();
    for (view, place) in [
        (View::Inbox, "Inbox"),
        (View::AllMail, "Folders and labels"),
    ] {
        let mut cursor: Option<String> = None;
        loop {
            let Ok(page) = db.page(view, None, cursor.as_deref(), 200) else {
                break;
            };
            for row in &page.rows {
                let Some(id) = row.id.clone() else { continue };
                if !seen.insert(id) {
                    continue;
                }
                checked += 1;
                *places.entry(place).or_insert(0usize) += 1;
                let Some(thread) = db.thread_listed(row).ok().flatten().filter(|t| t.loaded) else {
                    // Its text isn't kept: read from the server, for a few thousand.
                    if let Some(client) = client
                        && fetched < MOST_FETCHED
                        && let Ok(messages) =
                            super::mailbox::read_row(client, row.id.as_deref().unwrap_or_default())
                    {
                        fetched += 1;
                        full += 1;
                        judge_messages(&messages, &row.subject, place, &mut real, &mut new);
                    }
                    continue;
                };
                full += 1;
                let picked =
                    std::iter::once((&thread.header, &thread.body[..], thread.html.as_deref()))
                        .chain(
                            thread
                                .earlier
                                .iter()
                                .map(|e| (&e.header, &e.blocks[..], e.html.as_deref())),
                        )
                        .find(|(h, ..)| !mine(h));
                let Some((header, blocks, html)) = picked else {
                    continue;
                };
                let mine_here = std::iter::once(&thread.header)
                    .chain(thread.earlier.iter().map(|e| &e.header))
                    .filter(|h| mine(h));
                let input = scam::Input {
                    answered: scam::answered(&header.from.address, mine_here),
                    subject: &thread.subject,
                    html,
                    ..scam::Input::of_header(header, blocks)
                };
                judge(
                    &input,
                    &mut real,
                    &mut new,
                    &header.from,
                    header.date_ms,
                    place,
                    &thread.subject,
                );
            }
            cursor = page.cursor;
            if cursor.is_none() || page.at_edge || page.rows.is_empty() {
                break;
            }
        }
    }
    // Trash isn't kept by the background download: asked of the server, each conversation
    // read whole.
    let mut trash_failed = None;
    if let Some(client) = client {
        let mut from: Option<String> = None;
        'pages: loop {
            let (page, next) = match client.threads_page(View::Trash, None, 100, from.as_deref()) {
                Ok(page) => page,
                Err(error) => {
                    trash_failed = Some(error.to_string());
                    break;
                }
            };
            for summary in &page {
                if !seen.insert(summary.id.clone()) {
                    continue;
                }
                checked += 1;
                *places.entry("Trash").or_insert(0usize) += 1;
                let Ok(messages) = client.thread(&summary.id) else {
                    continue;
                };
                full += 1;
                judge_messages(&messages, &summary.subject, "Trash", &mut real, &mut new);
                if checked > 200_000 {
                    break 'pages;
                }
            }
            match next {
                Some(next) if !page.is_empty() => from = Some(next),
                _ => break,
            }
        }
    }
    let part = |title: &str, t: &Tally| {
        let mut s = format!(
            "{title}\n  today's checks: {} red, {} quiet\n  with the company-name check: {} red, {} quiet ({} NEW)\n",
            t.red,
            t.quiet,
            t.red_after,
            t.quiet_after,
            t.new.len()
        );
        for line in &t.new {
            s.push_str("  ");
            s.push_str(line);
        }
        s.push_str(&format!(
            "  with the company-name check only when the message also asks (sign-in, account, payment): {} warned ({} NEW)\n",
            t.asks_after,
            t.asks_new.len()
        ));
        for line in &t.asks_new {
            s.push_str("  ASKS ");
            s.push_str(line);
        }
        s.push_str(&format!(
            "  kurrat's idea 1, a known name from a new domain (on mail today's checks leave alone): {}\n",
            t.known_name.len()
        ));
        for line in &t.known_name {
            s.push_str("  IDEA1 ");
            s.push_str(line);
        }
        s.push_str(&format!(
            "  kurrat's idea 2, look-alike warnings today: {}, of them between two domains both heard from for 90+ days (would be taken away): {}\n",
            t.look_alikes,
            t.long_known.len()
        ));
        for line in &t.long_known {
            s.push_str("  IDEA2 ");
            s.push_str(line);
        }
        s.push('\n');
        s
    };
    format!(
        "== {account}: {checked} conversations, {full} read whole ({fetched} of them from the server); by place {places:?}{}\n\n{}{}",
        trash_failed
            .map(|e| format!(" (Trash not read: {e})"))
            .unwrap_or_default(),
        part("What you would see", &real),
        part("Harder test: every sender taken as new to you", &new),
    )
}

#[cfg(test)]
mod report_tests {
    use super::super::app_tests::{launched_after, wait};
    use super::*;
    use nimbra_core::testing::Fake;

    #[test]
    fn report_reads_inbox_folders_and_trash() {
        let fake = Fake::new("me@example.com");
        let now = chrono::Utc::now().timestamp_millis();
        fake.add(Fake::thread("t-inbox", &["INBOX"], now - 60_000));
        fake.add(Fake::thread("t-filed", &["Work"], now - 120_000));
        fake.add(Fake::thread("t-trash", &["TRASH"], now - 180_000));
        // The name of t-filed's sender, from a domain it never wrote from.
        let mut odd = Fake::thread("t-odd", &["INBOX"], now - 30_000);
        odd.sender = "Sender t-filed".into();
        odd.sender_address = "billing@other-place.org".into();
        odd.senders = vec![odd.sender_address.clone()];
        fake.add(odd);
        let mut app = gpui::TestAppContext::single();
        let (_one, _ids, nimbra, cx) =
            launched_after(&mut app, std::slice::from_ref(&fake), |_| {
                let mut settings = crate::settings::load();
                settings.keep_mail = nimbra_core::mailstore::Window::Everything;
                crate::settings::save(&settings).expect("the tests' settings");
                crate::settings::flush();
            });
        nimbra.update(cx, |n, cx| n.select_mailbox(View::Trash, cx));
        for _ in 0..600 {
            if nimbra.read_with(cx, |n, _| n.fills[&n.account_id].progress().done) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            wait(cx, Duration::from_secs(1));
        }
        let (account, db) = nimbra.read_with(cx, |n, _| {
            (n.account_id.clone(), n.db_of(&n.account_id).expect("kept"))
        });
        let client = nimbra.read_with(cx, |n, _| {
            n.client_for(Some(&n.account_id)).expect("client")
        });
        let text = report_account(
            &account,
            &db,
            Some(&*client),
            &scam::Senders::default(),
            &["me@example.com".into()],
        );
        eprintln!("{text}");
        assert!(text.contains(": 4 conversations, 4 read whole"), "{text}");
        assert!(
            text.contains("IDEA1 ") && text.contains("name known from: example.com"),
            "{text}"
        );
    }
}
