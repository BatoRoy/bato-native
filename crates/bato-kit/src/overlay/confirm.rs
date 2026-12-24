//! `ConfirmDialog` (`ConfirmDialog.tsx`): a confirmation on the base dialog.
//!
//! [`modal_panel`] at `max-w-sm` (384 px) with the title, the message
//! (`text-sm text-app-subtext leading-relaxed`) and a right-aligned
//! Cancel (secondary) / Confirm (primary, or danger) row 24 px below it.
//! It is a level of the overlay stack, so Esc closes it when it is on top,
//! a press on its scrim closes it, Tab is trapped in it and focus goes back
//! to the opener when it closes.
//!
//! **Enter presses the focused button.** The dialog opens on Confirm, or on
//! Cancel when it destroys something ([`ConfirmDialog::danger`]); with
//! nothing focused Enter gives that same answer. An Enter still held down
//! from opening the dialog answers nothing. (React confirmed on every Enter,
//! even on a focused Cancel.) For a danger that can be taken back, an app
//! can open it on Confirm: `.into_level().initial_focus(confirm::YES)`.
//!
//! ```ignore
//! if self.confirm {
//!     levels.push(
//!         confirm_dialog(cx, "Delete item?", "This cannot be undone.", Msg::Delete, Msg::Cancel)
//!             .confirm_label("Delete")
//!             .danger(true)
//!             .into_level(),
//!     );
//! }
//! ```

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell, overlay};
use iced::keyboard::{self, key::Named};
use iced::widget::{Space, column, row};
use iced::{Event, Length, Rectangle, Size, Vector, mouse};

use crate::El;
use crate::button::button;
use crate::ctx::Ctx;
use crate::focus::{Collect, plain};
use crate::label::label;
use crate::modal::{Kind, Modal, level, modal_panel};
use crate::style::c;

/// Builder; [`ConfirmDialog::into_level`] makes the overlay level.
pub struct ConfirmDialog<M> {
    cx: Ctx,
    title: String,
    message: String,
    confirm_label: String,
    cancel_label: String,
    danger: bool,
    loading: bool,
    on_confirm: M,
    on_close: M,
}

/// A confirmation with "Confirm" / "Cancel" buttons.
pub fn confirm_dialog<M: Clone>(
    cx: &Ctx,
    title: impl Into<String>,
    message: impl Into<String>,
    on_confirm: M,
    on_close: M,
) -> ConfirmDialog<M> {
    ConfirmDialog {
        cx: cx.clone(),
        title: title.into(),
        message: message.into(),
        confirm_label: "Confirm".into(),
        cancel_label: "Cancel".into(),
        danger: false,
        loading: false,
        on_confirm,
        on_close,
    }
}

impl<M: Clone> ConfirmDialog<M> {
    pub fn confirm_label(mut self, text: impl Into<String>) -> Self {
        self.confirm_label = text.into();
        self
    }
    pub fn cancel_label(mut self, text: impl Into<String>) -> Self {
        self.cancel_label = text.into();
        self
    }
    /// A destructive action: the confirm button is the danger variant.
    pub fn danger(mut self, on: bool) -> Self {
        self.danger = on;
        self
    }
    /// The confirm button shows its spinner and is disabled.
    pub fn loading(mut self, on: bool) -> Self {
        self.loading = on;
        self
    }

    /// The dialog as a level for [`crate::frame::Frame::view_with`].
    pub fn into_level<'a>(self) -> Modal<'a, M>
    where
        M: 'a,
    {
        let on = self.cx.on_card();
        let p = on.p();
        let mut confirm = button(&on)
            .label(self.confirm_label)
            .loading(self.loading)
            .id(YES)
            .on_press(self.on_confirm.clone());
        if self.danger {
            confirm = confirm.danger();
        }
        // What Enter does until the focus is moved.
        let (first, answer) = if self.danger {
            (NO, &self.on_close)
        } else {
            (YES, &self.on_confirm)
        };
        let answer = (!self.loading).then(|| answer.clone());
        let body = column![
            label(self.message, 14.0, 22.75)
                .color(c(p.subtext))
                .wrap()
                .break_anywhere(),
            row![
                Space::new().width(Length::Fill),
                button(&on)
                    .secondary()
                    .label(self.cancel_label)
                    .id(NO)
                    .on_press(self.on_close.clone()),
                confirm,
            ]
            .spacing(8),
        ]
        .spacing(24);
        let panel = modal_panel(
            &self.cx,
            &self.title,
            None,
            None,
            self.on_close.clone(),
            body,
        );
        level(
            Kind::Center,
            EnterAnswers {
                content: panel,
                answer,
            },
            self.on_close,
        )
        .max_width(384.0)
        .initial_focus(first)
    }
}

/// The ids of the Cancel and the Confirm button (one dialog is on top at a
/// time), for [`Modal::initial_focus`].
pub const NO: &str = "bato-confirm-no";
pub const YES: &str = "bato-confirm-yes";

/// Enter is the focused button's; with none it gives `answer`. It never
/// reaches the page.
struct EnterAnswers<'a, M> {
    content: El<'a, M>,
    /// `None` while the confirmed action runs.
    answer: Option<M>,
}

impl<'a, M: Clone + 'a> Widget<M, iced::Theme, iced::Renderer> for EnterAnswers<'a, M> {
    crate::overlay::palette::delegate!();
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let mut enter = false;
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(Named::Enter),
            modifiers,
            repeat,
            ..
        }) = event
        {
            enter = true;
            let mut all = Collect::default();
            self.content
                .as_widget_mut()
                .operate(&mut tree.children[0], layout, renderer, &mut all);
            if !all.entries.iter().any(|e| e.focused)
                && !repeat
                && plain(*modifiers)
                && let Some(m) = &self.answer
            {
                shell.publish(m.clone());
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if enter {
            shell.capture_event();
        }
    }
}

impl<'a, M: Clone + 'a> From<EnterAnswers<'a, M>> for El<'a, M> {
    fn from(w: EnterAnswers<'a, M>) -> Self {
        El::new(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::{focus_root, focus_scope};
    use crate::testkit::{Bench, cx};
    use iced::Point;
    use iced::keyboard::Modifiers;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Msg {
        Yes,
        No,
    }

    fn ask(danger: bool) -> ConfirmDialog<Msg> {
        confirm_dialog(&cx(), "Delete item?", "Gone for good.", Msg::Yes, Msg::No).danger(danger)
    }

    /// The dialog as the frame shows it.
    fn open(d: ConfirmDialog<Msg>) -> Bench<'static, Msg> {
        let l = d.into_level();
        let (initial, _) = l.focus_init();
        let el: El<'static, Msg> = l
            .animate(false)
            .wrap_panel(move |p| focus_scope(p).initial_maybe(initial).into())
            .into();
        Bench::new(focus_root(el))
    }

    /// Enter, which the page under the dialog must never get.
    fn enter(d: &mut Bench<'_, Msg>, modifiers: Modifiers) -> Vec<Msg> {
        let out = d.key(Named::Enter, modifiers);
        assert!(d.captured, "Enter reached the page");
        out
    }

    /// A click on the message: nothing has the focus any more.
    fn blur(d: &mut Bench<'_, Msg>) {
        assert_eq!(d.click(Point::new(300.0, 300.0)), vec![]);
        assert_eq!(d.focused(), None);
    }

    // The controls in Tab order.
    const CLOSE: usize = 0;
    const CANCEL: usize = 1;
    const CONFIRM: usize = 2;
    const PLAIN: Modifiers = Modifiers::empty();

    #[test]
    fn enter_presses_the_focused_button() {
        for danger in [false, true] {
            for (at, answer) in [(CLOSE, Msg::No), (CANCEL, Msg::No), (CONFIRM, Msg::Yes)] {
                let mut d = open(ask(danger));
                d.tab_to(at);
                assert_eq!(
                    enter(&mut d, PLAIN),
                    vec![answer],
                    "danger {danger}, control {at}"
                );
            }
        }
    }

    #[test]
    fn enter_with_nothing_focused_never_destroys() {
        let mut d = open(ask(true));
        blur(&mut d);
        assert_eq!(enter(&mut d, PLAIN), vec![Msg::No]);
        let mut d = open(ask(false));
        blur(&mut d);
        assert_eq!(enter(&mut d, PLAIN), vec![Msg::Yes]);
    }

    /// The same answers before anything was touched.
    #[test]
    fn it_opens_on_the_button_enter_would_press() {
        let mut d = open(ask(true));
        assert_eq!(d.focused(), Some(CANCEL));
        assert_eq!(enter(&mut d, PLAIN), vec![Msg::No]);
        let mut d = open(ask(false));
        assert_eq!(d.focused(), Some(CONFIRM));
        assert_eq!(enter(&mut d, PLAIN), vec![Msg::Yes]);
    }

    /// The Enter that opened the dialog, still held down, answers nothing.
    #[test]
    fn a_held_enter_answers_nothing() {
        for danger in [false, true] {
            let mut d = open(ask(danger));
            for at in [CLOSE, CANCEL, CONFIRM] {
                d.tab_to(at);
                assert_eq!(d.held(Named::Enter), vec![]);
                assert!(d.captured);
            }
            blur(&mut d);
            assert_eq!(d.held(Named::Enter), vec![]);
            assert!(d.captured);
        }
    }

    #[test]
    fn enter_does_not_confirm_again_while_it_works() {
        for danger in [false, true] {
            let mut d = open(ask(danger).loading(true));
            blur(&mut d);
            assert_eq!(enter(&mut d, PLAIN), vec![]);
            d.tab_to(CANCEL);
            assert_eq!(enter(&mut d, PLAIN), vec![Msg::No]);
        }
    }

    #[test]
    fn escape_cancels_and_modifiers_change_no_answer() {
        let mut d = open(ask(true));
        assert_eq!(d.key(Named::Escape, PLAIN), vec![Msg::No]);
        d.tab_to(CANCEL);
        assert_eq!(enter(&mut d, Modifiers::CTRL), vec![]);
        assert_eq!(enter(&mut d, Modifiers::SHIFT), vec![Msg::No]);
    }

    #[test]
    fn defaults_match_react() {
        let d = ask(false);
        assert_eq!(
            (d.confirm_label.as_str(), d.cancel_label.as_str()),
            ("Confirm", "Cancel")
        );
        assert!(!d.danger && !d.loading);
        let l = d.danger(true).confirm_label("Delete").into_level();
        assert_eq!(l.kind(), Kind::Center);
    }
}
