//! A conversation's note in the reader and the list (`crate::notes`): a card in the notes'
//! colour under the subject, which a click (or N, or Add note in a ⋯ or row menu) turns
//! into a field to write it in, in place; and its first line under its row's preview.

use super::*;
use crate::notes;

/// A row's note pill: a line of the row's text, and a little room around it.
fn pill_h(text: &RowText) -> f32 {
    text.second + 6.
}

/// The room a note adds under its row (its slot holds this less the gap between slots).
pub(super) fn noted_h(text: &RowText) -> f32 {
    LINE_GAP + pill_h(text) + 3.
}

/// The note being written: whose, and its field, where ⌘Return saves it.
pub(super) struct NoteEdit {
    key: ThreadKey,
    input: Entity<TextInput>,
    _saves: gpui::Subscription,
}

impl Nimbra {
    /// The note on `mail`'s conversation, if it has one.
    pub(super) fn note_of(&self, mail: &Mail) -> Option<notes::Note> {
        notes::get(self.account_of(mail), &message_window::key_of(mail))
    }

    /// Whether a search finds `mail` by its note (`notes::Asks`): its note or subject has
    /// the words, and with has:note it has a note at all.
    pub(super) fn note_found(&self, mail: &Mail, asks: &notes::Asks) -> bool {
        asks.words().is_some_and(|words| {
            self.note_of(mail).is_some_and(|note| {
                notes::has_words(&format!("{} {}", note.text, note.subject), words)
            })
        })
    }

    /// The card at the top of the open conversation: its note, or the field it is written
    /// in, in the same place. Nothing for a conversation with neither.
    pub(super) fn note_card(
        &self,
        t: &Theme,
        m: &Mail,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let key = self.thread_key(m);
        let (bg, edge) = notes::colors(t, self.look.note_color);
        let card = div()
            .flex()
            .items_start()
            .gap(dp(10.))
            .px(dp(14.))
            .py(dp(10.))
            .rounded(dp(12.))
            .bg(bg)
            .border_1()
            .border_color(edge)
            .text_color(t.text)
            .child(icon("sticky-note", 16., t.text2).flex_none().mt(dp(2.)));
        if let Some(edit) = self.note_edit.as_ref().filter(|e| e.key == key) {
            let had = self.note_of(m).is_some();
            let actions = div()
                .flex()
                .items_center()
                .gap(dp(8.))
                .child(
                    button(t, ButtonKind::Secondary, &t!("notes-save"), Some("⌘↵"))
                        .id("note-save")
                        .on_click(cx.listener(|this, _, _, cx| this.save_note(cx))),
                )
                .child(
                    button(t, ButtonKind::Ghost, &t!("app-cancel"), Some("esc"))
                        .id("note-cancel")
                        .on_click(cx.listener(|this, _, _, cx| this.close_note(cx))),
                )
                .when(had, |d| {
                    d.child(div().flex_1()).child(
                        button(t, ButtonKind::Ghost, &t!("notes-delete"), None)
                            .id("note-delete")
                            .on_click(cx.listener(|this, _, _, cx| this.delete_note(cx))),
                    )
                });
            return Some(
                card.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(dp(0.))
                        .gap(dp(10.))
                        .child(edit.input.clone())
                        .child(actions),
                )
                .into_any_element(),
            );
        }
        let note = self.note_of(m)?;
        Some(
            card.id("note-card")
                .role(gpui::Role::Button)
                .aria_label(t!("notes-edit"))
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .min_w(dp(0.))
                        .child(linked(t, note.text, self.account_of(m))),
                )
                .tooltip(crate::ui::tip(t.dark, t!("notes-edit"), ""))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(row) = this.row_of(&key.0, &key.1) {
                        this.edit_note(row, cx);
                    }
                }))
                .into_any_element(),
        )
    }

    /// The first line of row `i`'s note, in a pill under its preview (Settings › Appearance
    /// › Notes): as wide as it, at most `most` letters, as the preview's line is. A click
    /// opens the conversation at its note, to change it.
    pub(super) fn row_note(
        &self,
        t: &Theme,
        i: usize,
        most: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let line = self
            .note_of(&self.mails[i])
            .map(|n| short(&notes::one_line(&n.text), most))
            .unwrap_or_default();
        let (bg, edge) = notes::colors(t, self.look.note_color);
        let text = self.row_text();
        div()
            .id(("row-note", i))
            .role(gpui::Role::Button)
            .aria_label(t!("notes-edit"))
            .flex()
            .flex_none()
            .items_center()
            .gap(dp(6.))
            .min_w(dp(0.))
            .max_w_full()
            .h(dp(pill_h(&text)))
            .mt(dp(3.))
            .px(dp(8.))
            .rounded(dp(7.))
            .bg(bg)
            .border_1()
            .border_color(edge)
            .text_size(dp(text.size - 0.5))
            .text_color(t.text)
            .child(icon("sticky-note", text.size, t.text2).flex_none())
            .child(div().min_w(dp(0.)).truncate().child(line))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.edit_note(i, cx)
            }))
    }

    /// Opens row `i` in the reader with its note's field (Add note, N, a click on a note).
    pub(super) fn edit_note(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(m) = self.mails.get(i) else {
            return;
        };
        let key = self.thread_key(m);
        let text = self.note_of(m).map(|n| n.text).unwrap_or_default();
        // No split: the conversation in the list's place, where its note is.
        if i != self.selected || self.picked.len() >= 2 || self.list_fills() {
            self.picked.clear();
            self.open(i);
            self.show_list(false, cx);
            self.open_selected(cx);
        }
        let t = self.theme();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx, &t!("notes-placeholder"), t.text3, t.violet);
            input.multiline();
            input.set(text, usize::MAX, cx);
            input
        });
        let _saves = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Enter) {
                this.save_note(cx);
            }
        });
        self.pending_focus = Some(input.read(cx).focus_handle(cx));
        self.note_edit = Some(NoteEdit { key, input, _saves });
        cx.notify();
    }

    /// N and Add note: the open conversation's note, to write or change.
    pub(super) fn edit_open_note(&mut self, cx: &mut Context<Self>) {
        if self.picked.len() < 2 && self.mails.get(self.selected).is_some() {
            self.edit_note(self.selected, cx);
        }
    }

    fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some(NoteEdit { key, input, .. }) = &self.note_edit else {
            return;
        };
        let text = input.read(cx).text();
        let subject = self
            .row_of(&key.0, &key.1)
            .map(|i| self.mails[i].shown_subject().to_string())
            .unwrap_or_default();
        let key = key.clone();
        self.write_note(key, &text, &subject, cx);
        self.close_note(cx);
    }

    fn delete_note(&mut self, cx: &mut Context<Self>) {
        if let Some(NoteEdit { key, .. }) = &self.note_edit {
            let key = key.clone();
            self.write_note(key, "", "", cx);
        }
        self.close_note(cx);
    }

    /// Writes a conversation's note; one deleted (Delete, or saved blank) says so, with
    /// Undo to bring it back.
    fn write_note(&mut self, key: ThreadKey, text: &str, subject: &str, cx: &mut Context<Self>) {
        let before = notes::get(&key.1, &key.0);
        if notes::set(&key.1, &key.0, text, subject)
            && text.trim().is_empty()
            && let Some(note) = before
        {
            let said = t!("notes-deleted");
            self.notice_action = Some((said.clone(), NoticeAction::RestoreNote(key, note)));
            self.notice = Some(said);
            cx.notify();
        }
    }

    /// Undo on the notice of a deleted note: it is back as it was.
    pub(super) fn restore_note(&mut self, key: ThreadKey, note: notes::Note) {
        notes::set(&key.1, &key.0, &note.text, &note.subject);
    }

    /// Lets the field go, unsaved (Esc, Cancel), and gives the keyboard back to the mail.
    pub(super) fn close_note(&mut self, cx: &mut Context<Self>) {
        self.note_edit = None;
        self.pending_focus = Some(self.focus.clone());
        cx.notify();
    }
}

/// A note's text with its links (`notes::links`): a web address opens in the browser, an
/// email address starts a message to it from `account`. A click elsewhere on it reaches
/// the card, to change it.
fn linked(t: &Theme, text: String, account: &str) -> AnyElement {
    let links = notes::links(&text);
    if links.is_empty() {
        return text.into_any_element();
    }
    let style = gpui::HighlightStyle {
        color: Some(t.violet),
        underline: Some(gpui::UnderlineStyle {
            thickness: px(1.),
            color: Some(t.violet.opacity(0.5)),
            wavy: false,
        }),
        ..Default::default()
    };
    let highlights = links.iter().map(|(range, _)| (range.clone(), style));
    let styled = StyledText::new(text).with_highlights(highlights);
    let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    let account = account.to_string();
    gpui::InteractiveText::new("note-links", styled)
        .on_click(ranges, move |index, window, cx| {
            cx.stop_propagation();
            let (from, here) = (Some(account.clone()), Some(window.window_handle()));
            if !crate::integration::mailto_from_mail(&urls[index], from, here) {
                cx.open_url(&urls[index]);
            }
        })
        .into_any_element()
}
