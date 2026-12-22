//! Notes: one private note on a conversation, as a reminder to oneself. Kept only on this
//! computer, encrypted in an app-wide store of its own (`Store::open_shared`), by account
//! and thread: never sent to the mail server. Shown at the top of the conversation and
//! under its row's preview (Settings › Appearance › Notes), written in the reader, and
//! read, written and searched by assistants (`mcp`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::Hsla;
use serde::{Deserialize, Serialize};

use crate::store::Store;

/// The record the notes are kept under.
const RECORD: &str = "notes";
/// The longest note kept, in characters.
pub const MOST_CHARS: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    /// The conversation's subject when the note was written, to list the notes by.
    pub subject: String,
    pub at_ms: i64,
}

/// Every note: by account id, then by thread id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Notes(HashMap<String, HashMap<String, Note>>);

impl Notes {
    pub fn get(&self, account: &str, thread: &str) -> Option<&Note> {
        self.0.get(account)?.get(thread)
    }

    /// Writes the note on `thread`, or removes it when `text` is blank. Whether it changed.
    pub fn set(
        &mut self,
        account: &str,
        thread: &str,
        text: &str,
        subject: &str,
        at_ms: i64,
    ) -> bool {
        let text: String = text.trim().chars().take(MOST_CHARS).collect();
        if text.is_empty() {
            let Some(threads) = self.0.get_mut(account) else {
                return false;
            };
            let removed = threads.remove(thread).is_some();
            if threads.is_empty() {
                self.0.remove(account);
            }
            return removed;
        }
        let threads = self.0.entry(account.to_string()).or_default();
        if threads.get(thread).is_some_and(|n| n.text == text) {
            return false;
        }
        let subject = subject.to_string();
        threads.insert(
            thread.to_string(),
            Note {
                text,
                subject,
                at_ms,
            },
        );
        true
    }

    /// The account's notes whose text or subject has every word of `query` (any case),
    /// newest first. All of them for a blank query.
    pub fn search(&self, account: &str, query: &str) -> Vec<(String, Note)> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut found: Vec<(String, Note)> = self
            .0
            .get(account)
            .into_iter()
            .flatten()
            .filter(|(_, note)| {
                let hay = format!("{} {}", note.text, note.subject).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .map(|(thread, note)| (thread.clone(), note.clone()))
            .collect();
        found.sort_by(|a, b| b.1.at_ms.cmp(&a.1.at_ms).then_with(|| a.0.cmp(&b.0)));
        found
    }
}

struct Kept {
    store: Option<Arc<Store>>,
    notes: Notes,
}

/// None until read from the store (`load`).
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn kept<T>(f: impl FnOnce(&mut Option<Kept>) -> T) -> T {
    f(&mut KEPT.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Reads the notes from their store, once. Blocking (the keychain): off the main thread.
/// Test copies and screenshots keep theirs in memory only.
pub fn load() {
    if kept(|k| k.is_some()) {
        return;
    }
    let store = (crate::window_frame::kept() && !cfg!(test))
        .then(|| Store::open_shared(RECORD).ok().map(Arc::new))
        .flatten();
    let notes = store
        .as_ref()
        .and_then(|s| s.load::<Notes>(RECORD))
        .unwrap_or_default();
    kept(|k| {
        k.get_or_insert(Kept { store, notes });
    });
    crate::integration::post(crate::integration::Event::Notes);
}

/// Every note, to look up many at once; None before they are read.
pub fn read<T>(f: impl FnOnce(&Notes) -> T) -> Option<T> {
    kept(|k| k.as_ref().map(|k| f(&k.notes)))
}

/// The colour notes have out of the box: the yellow of the labels' colours.
pub const YELLOW: u32 = 0xfad165;

/// A note's background and edge in the theme, from its colour (Settings › Appearance ›
/// Notes; None for yellow): light enough that its text reads as any other.
pub fn colors(t: &crate::theme::Theme, color: Option<u32>) -> (Hsla, Hsla) {
    let base = Hsla::from(gpui::rgb(color.unwrap_or(YELLOW)));
    let (fill, edge) = if t.dark { (0.16, 0.32) } else { (0.3, 0.6) };
    (base.opacity(fill), base.opacity(edge))
}

/// The note on a conversation; None before the notes are read.
pub fn get(account: &str, thread: &str) -> Option<Note> {
    kept(|k| k.as_ref()?.notes.get(account, thread).cloned())
}

/// Writes (or, blank, removes) the note on a conversation and keeps it; every window
/// shows it. Whether it changed: never before the notes are read.
pub fn set(account: &str, thread: &str, text: &str, subject: &str) -> bool {
    let at_ms = chrono::Utc::now().timestamp_millis();
    let changed = kept(|k| {
        let k = k.as_mut()?;
        k.notes
            .set(account, thread, text, subject, at_ms)
            .then(|| (k.store.clone(), k.notes.clone()))
    });
    let Some((store, notes)) = changed else {
        return false;
    };
    if let Some(store) = store {
        store.save_soon(RECORD, notes);
    }
    crate::integration::post(crate::integration::Event::Notes);
    true
}

/// The account's notes matching `query` (`Notes::search`).
pub fn search(account: &str, query: &str) -> Vec<(String, Note)> {
    kept(|k| {
        k.as_ref()
            .map(|k| k.notes.search(account, query))
            .unwrap_or_default()
    })
}

/// Lets go of a removed account's notes.
pub fn forget_account(account: &str) {
    let changed = kept(|k| {
        let k = k.as_mut()?;
        k.notes.0.remove(account)?;
        Some((k.store.clone()?, k.notes.clone()))
    });
    if let Some((store, notes)) = changed {
        store.save_soon(RECORD, notes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_one_per_conversation_and_blank_removes_it() {
        let mut notes = Notes::default();
        assert!(notes.set("a1", "t1", "  Call back Friday ", "Quote", 1));
        assert_eq!(notes.get("a1", "t1").unwrap().text, "Call back Friday");
        assert!(!notes.set("a1", "t1", "Call back Friday", "Quote", 2));
        assert!(notes.set("a1", "t1", "Call back Monday", "Quote", 3));
        assert_eq!(notes.get("a1", "t1").unwrap().at_ms, 3);
        assert!(notes.get("a2", "t1").is_none());
        assert!(notes.set("a1", "t1", "   ", "Quote", 4));
        assert_eq!(notes, Notes::default());
        assert!(!notes.set("a1", "t1", "", "Quote", 5));
    }

    #[test]
    fn a_long_note_is_cut() {
        let mut notes = Notes::default();
        notes.set("a1", "t1", &"x".repeat(MOST_CHARS + 10), "", 1);
        assert_eq!(
            notes.get("a1", "t1").unwrap().text.chars().count(),
            MOST_CHARS
        );
    }

    #[test]
    fn search_finds_every_word_in_the_note_or_subject_newest_first() {
        let mut notes = Notes::default();
        notes.set("a1", "t1", "Pay the deposit", "Barn door", 1);
        notes.set("a1", "t2", "Ask about the deposit", "Roof repair", 2);
        notes.set("a2", "t3", "Deposit", "Other account", 3);
        let ids = |q: &str| -> Vec<String> {
            notes.search("a1", q).into_iter().map(|(t, _)| t).collect()
        };
        assert_eq!(ids("deposit"), ["t2", "t1"]);
        assert_eq!(ids("DEPOSIT barn"), ["t1"]);
        assert_eq!(ids(""), ["t2", "t1"]);
        assert!(ids("invoice").is_empty());
    }
}
