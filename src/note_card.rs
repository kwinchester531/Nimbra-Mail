//! A conversation's note in the reader and the list (`crate::notes`): a card in the notes'
//! colour under the subject, which a click (or N, or Add note in a ⋯ or row menu) turns
//! into a field to write it in; and one line of it under its row's preview.

use super::*;
use crate::notes;

/// A row's note under its preview: the pill and the room under it.
pub(super) const NOTE_H: f32 = 28.;
const PILL_H: f32 = 24.;

impl Nimbra {
    /// The note on `mail`'s conversation, if it has one.
    pub(super) fn note_of(&self, mail: &Mail) -> Option<notes::Note> {
        notes::get(self.account_of(mail), &message_window::key_of(mail))
    }

    /// The card at the top of the open conversation: its note, or the field it is written
    /// in. Nothing for a conversation with neither.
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
            .gap(dp(10.))
            .px(dp(14.))
            .py(dp(10.))
            .rounded(dp(12.))
            .bg(bg)
            .border_1()
            .border_color(edge);
        if let Some((editing, input)) = &self.note_edit
            && *editing == key
        {
            let had = self.note_of(m).is_some();
            return Some(
                card.flex_col()
                    .child(meta(t!("notes-title"), t.text2))
                    .child(
                        div()
                            .px(dp(10.))
                            .py(dp(6.))
                            .rounded(dp(8.))
                            .bg(t.surface)
                            .border_1()
                            .border_color(edge)
                            .text_color(t.text)
                            .child(input.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(dp(8.))
                            .child(
                                button(t, ButtonKind::Primary, &t!("notes-save"), None)
                                    .id("note-save")
                                    .on_click(cx.listener(|this, _, _, cx| this.save_note(cx))),
                            )
                            .child(
                                button(t, ButtonKind::Secondary, &t!("notes-cancel"), None)
                                    .id("note-cancel")
                                    .on_click(cx.listener(|this, _, _, cx| this.close_note(cx))),
                            )
                            .when(had, |d| {
                                d.child(div().flex_1()).child(
                                    button(t, ButtonKind::Ghost, &t!("notes-delete"), None)
                                        .id("note-delete")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.delete_note(cx)),
                                        ),
                                )
                            }),
                    )
                    .into_any_element(),
            );
        }
        let note = self.note_of(m)?;
        Some(
            card.id("note-card")
                .group("note-card")
                .items_start()
                .cursor_pointer()
                .child(icon("sticky-note", 16., t.text2).flex_none().mt(dp(1.)))
                .child(
                    div()
                        .flex_1()
                        .min_w(dp(0.))
                        .text_color(t.text)
                        .child(note.text),
                )
                .child(
                    icon("pencil", 14., t.text3)
                        .flex_none()
                        .mt(dp(2.))
                        .invisible()
                        .group_hover("note-card", |s| s.visible()),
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

    /// One line of a row's note, under its preview (Settings › Appearance › Notes): a click
    /// opens the conversation at its note, to change it.
    pub(super) fn row_note(&self, t: &Theme, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.mails[i];
        let text = self.row_text();
        let line = self
            .note_of(m)
            .and_then(|n| n.text.lines().next().map(str::to_string))
            .unwrap_or_default();
        let (bg, edge) = notes::colors(t, self.look.note_color);
        div()
            .flex()
            .flex_none()
            .h(dp(NOTE_H))
            // Under the subject and preview: past the avatar, as they are.
            .pl(dp(ROW_PAD + text.avatar + ROW_PAD))
            .pr(dp(ROW_PAD))
            .child(
                div()
                    .id(("row-note", i))
                    .group("row-note")
                    .relative()
                    // Up into the row's padding, close under its last line.
                    .top(dp(-(text.pad - 4.).max(0.)))
                    .flex()
                    .items_center()
                    .gap(dp(6.))
                    .min_w(dp(0.))
                    .h(dp(PILL_H))
                    .px(dp(9.))
                    .rounded(dp(7.))
                    .bg(bg)
                    .border_1()
                    .border_color(edge)
                    .text_size(dp(12.5))
                    .text_color(t.text)
                    .cursor_pointer()
                    .child(div().min_w(dp(0.)).truncate().child(line))
                    .child(icon("pencil", 12., t.text3).flex_none())
                    .on_click(cx.listener(move |this, _, _, cx| this.edit_note(i, cx))),
            )
            .into_any_element()
    }

    /// Opens row `i` in the reader with its note's field (Add note, N, a click on a note).
    pub(super) fn edit_note(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(m) = self.mails.get(i) else {
            return;
        };
        let key = self.thread_key(m);
        let text = self.note_of(m).map(|n| n.text).unwrap_or_default();
        if i != self.selected || self.picked.len() >= 2 {
            self.picked.clear();
            self.open(i);
            self.open_selected(cx);
        }
        let t = self.theme();
        let input = cx.new(|cx| TextInput::new(cx, &t!("notes-placeholder"), t.faint, t.violet));
        input.update(cx, |input, cx| input.set(text, usize::MAX, cx));
        self._note_subscription = Some(cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Enter) {
                this.save_note(cx);
            }
        }));
        self.pending_focus = Some(input.read(cx).focus_handle(cx));
        self.note_edit = Some((key, input));
        cx.notify();
    }

    /// N and Add note: the open conversation's note, to write or change.
    pub(super) fn edit_open_note(&mut self, cx: &mut Context<Self>) {
        if self.picked.len() < 2 && self.mails.get(self.selected).is_some() {
            self.edit_note(self.selected, cx);
        }
    }

    fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some((key, input)) = &self.note_edit else {
            return;
        };
        let text = input.read(cx).text();
        let subject = self
            .row_of(&key.0, &key.1)
            .map(|i| self.mails[i].shown_subject().to_string())
            .unwrap_or_default();
        notes::set(&key.1, &key.0, &text, &subject);
        self.close_note(cx);
    }

    fn delete_note(&mut self, cx: &mut Context<Self>) {
        if let Some((key, _)) = &self.note_edit {
            notes::set(&key.1, &key.0, "", "");
        }
        self.close_note(cx);
    }

    /// Lets the field go, unsaved (Esc, Cancel), and gives the keyboard back to the mail.
    pub(super) fn close_note(&mut self, cx: &mut Context<Self>) {
        self.note_edit = None;
        self._note_subscription = None;
        self.pending_focus = Some(self.focus.clone());
        cx.notify();
    }
}
