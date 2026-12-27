//! A test of Clean up that changes no mail: with `NIMBRA_CLEANUP_REPORT` set to a folder,
//! each account's inbox is read once per launch (`cleanup::scan`) and what Clean up would
//! list is written there as `cleanup-<account>.md`, to check for anyone listed by mistake.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use nimbra_core::cleanup::{self, Group, Leave, Report, Sender, Skipped};
use nimbra_core::mail;

/// Accounts already started this launch.
static STARTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Reads `account`'s inbox on a thread of its own and writes its report, when
/// `NIMBRA_CLEANUP_REPORT` names a folder. Once per account and launch.
pub(crate) fn start(account: &str, email: &str, client: Arc<mail::Client>) {
    let Some(folder) = std::env::var_os("NIMBRA_CLEANUP_REPORT") else {
        return;
    };
    {
        let mut started = STARTED.lock().unwrap();
        if started.iter().any(|a| a == account) {
            return;
        }
        started.push(account.to_string());
    }
    let name = if email.is_empty() { account } else { email }.to_string();
    std::thread::spawn(move || {
        let Some(contacts) = client.contacts().cloned() else {
            return;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let started = std::time::Instant::now();
        let progress = |step: cleanup::Step| eprintln!("nimbra: clean up report {name}: {step:?}");
        let text = match cleanup::scan(&*client, &*contacts, now, &progress) {
            Ok(report) => markdown(&name, &report, started.elapsed()),
            Err(error) => format!("# Clean up report: {name}\n\nThe scan stopped: {error:#}\n"),
        };
        let file: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '.' || c == '@' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let path = std::path::Path::new(&folder).join(format!("cleanup-{file}.md"));
        match std::fs::write(&path, text) {
            Ok(()) => eprintln!("nimbra: clean up report written to {}", path.display()),
            Err(error) => eprintln!("nimbra: could not write {}: {error}", path.display()),
        }
    });
}

fn markdown(account: &str, report: &Report, took: std::time::Duration) -> String {
    let mut out = String::new();
    let listed: Vec<&Sender> = report.senders.iter().filter(|s| s.listed()).collect();
    let clearable = report.clearable();
    let share = |n: usize| (n * 100).checked_div(report.inbox).unwrap_or(0);
    let _ = writeln!(out, "# Clean up report: {account}\n");
    let _ = writeln!(
        out,
        "Nothing was changed. This lists what Clean up would show.\n\n\
         **Please check:**\n\
         1. *Would be listed*: is anyone there you'd never want listed? (Any one is a bug.)\n\
         2. *Not listed: not bulk*: is any newsletter or shop there that should be listed?\n"
    );
    let _ = writeln!(
        out,
        "- Inbox: {} conversations{}\n- People your Sent mail was written to: {}\n- \
         Senders listed: {}\n- Could leave the inbox (never/sometimes-read senders + old mail): \
         {} ({}%)\n- Scan took {}s\n",
        report.inbox,
        if report.cut_short {
            " (more than were read)"
        } else {
            ""
        },
        report.written_to,
        listed.len(),
        clearable,
        share(clearable),
        took.as_secs()
    );
    let _ = writeln!(out, "## Would be listed\n");
    for (group, title) in [
        (Group::NeverRead, "Never read"),
        (Group::SometimesRead, "Sometimes read"),
        (Group::MostlyRead, "Mostly read (folded)"),
        (Group::Notifications, "Notifications (folded)"),
    ] {
        let senders: Vec<&&Sender> = listed.iter().filter(|s| s.group == Some(group)).collect();
        let emails: usize = senders.iter().map(|s| s.threads.len()).sum();
        let _ = writeln!(
            out,
            "### {title}: {} senders, {emails} conversations\n",
            senders.len()
        );
        if senders.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "| Sender | Addresses | In inbox | Read | Would move | Kept | Unsubscribe | Newest subject |\n|---|---|---|---|---|---|---|---|"
        );
        for s in senders {
            let leave = match (s.forged, s.leave) {
                (true, _) => "none (forged)",
                (_, Leave::OneClick) => "one click",
                (_, Leave::Mail) => "email",
                (_, Leave::Page) => "page",
                (_, Leave::None) => "none",
            };
            let subject = s
                .subjects
                .first()
                .map_or("", |(subject, _)| subject.as_str());
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} | {} | {} |",
                cell(&s.name),
                cell(&s.addresses.join(", ")),
                s.count,
                s.read,
                s.threads.len(),
                s.protected,
                leave,
                cell(subject)
            );
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(
        out,
        "## Old mail (outside the listed senders above)\n\n- Read, older than {} days: {}\n- \
         Codes, alerts, shipping notices older than {} days: {}\n- Together (each once): {}\n- \
         Unread, older than {} days (offered, unticked): {}\n",
        cleanup::OLD_READ_DAYS,
        report.old_read,
        cleanup::OLD_NOTICE_DAYS,
        report.old_notices,
        report.old_total,
        cleanup::OLD_UNREAD_DAYS,
        report.old_unread
    );
    let _ = writeln!(out, "## Not listed\n");
    for (reason, title) in [
        (
            Skipped::NotBulk,
            "Not bulk (written by someone, or a system's mail to you alone)",
        ),
        (
            Skipped::AllKept,
            "Bulk, but all their mail is receipts and the like",
        ),
        (Skipped::WroteTo, "You've written to them"),
        (Skipped::Starred, "A conversation of theirs is starred"),
        (Skipped::Me, "Your own address"),
        (
            Skipped::Unchecked,
            "Not checked (their newest message couldn't be read, or too many)",
        ),
    ] {
        let senders: Vec<&Sender> = report
            .senders
            .iter()
            .filter(|s| s.skipped == Some(reason))
            .collect();
        let _ = writeln!(out, "### {title}: {}\n", senders.len());
        for s in senders {
            let shapes: Vec<String> = s
                .shapes
                .iter()
                .map(|(_, shape)| shape.map_or("?".into(), |shape| format!("{shape:?}")))
                .collect();
            let _ = writeln!(
                out,
                "- {} ({}): {} in inbox{}",
                s.name,
                s.addresses.join(", "),
                s.count,
                if shapes.is_empty() {
                    String::new()
                } else {
                    format!(", headers say {}", shapes.join("/"))
                }
            );
        }
        let _ = writeln!(out);
    }
    let few = report
        .senders
        .iter()
        .filter(|s| s.skipped == Some(Skipped::Few))
        .count();
    let _ = writeln!(
        out,
        "### Fewer than {} conversations in the inbox: {few} senders (not listed one by one)",
        cleanup::FEWEST
    );
    out
}

/// `text` for a Markdown table cell.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_lists_each_group_and_why_others_are_not_listed() {
        let sender = |name: &str, group: Option<Group>, skipped: Option<Skipped>| Sender {
            name: name.into(),
            addresses: vec![format!("{}@shop.example", name.to_lowercase())],
            count: 4,
            read: 0,
            newest_ms: 0,
            oldest_ms: 0,
            recent: 4,
            subjects: vec![("40% off | today".into(), 0)],
            protected: 1,
            threads: vec!["a".into(), "b".into(), "c".into()],
            group,
            leave: Leave::OneClick,
            forged: false,
            skipped,
            shapes: Vec::new(),
        };
        let report = Report {
            inbox: 10,
            senders: vec![
                sender("Bramble", Some(Group::NeverRead), None),
                sender("Pat", None, Some(Skipped::NotBulk)),
            ],
            written_to: 2,
            old_total: 2,
            ..Report::default()
        };
        let text = markdown("me@example.com", &report, std::time::Duration::ZERO);
        assert!(text.contains("### Never read: 1 senders, 3 conversations"));
        assert!(text.contains(
            "| Bramble | bramble@shop.example | 4 | 0 | 3 | 1 | one click | 40% off \\| today |"
        ));
        // 3 from the sender and 2 old, of 10.
        assert!(text.contains("5 (50%)"));
        assert!(text.contains("- Pat (pat@shop.example): 4 in inbox"));
    }
}
