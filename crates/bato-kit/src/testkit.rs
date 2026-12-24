//! A widget tree driven by events without a window (tiny-skia), for tests.

use iced::advanced::clipboard::{self, Clipboard};
use iced::advanced::layout::{Layout, Limits};
use iced::advanced::renderer::Headless;
use iced::advanced::widget::Tree;
use iced::advanced::{Shell, overlay};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Event, Font, Pixels, Point, Rectangle, Size, Vector, mouse};

use crate::El;
use crate::ctx::Ctx;
use crate::overlay::script::key_events;

pub const VIEW: Size = Size::new(900.0, 600.0);

pub fn cx() -> Ctx {
    Ctx::from_palette(bato_theme::palette(
        bato_theme::ThemeId::Dark,
        bato_theme::Rgb::new(0x8b, 0x5c, 0xf6),
    ))
}

/// A clipboard of its own, so no test touches the real one.
#[derive(Default)]
pub struct Clip(pub Option<String>);

impl Clipboard for Clip {
    fn read(&self, _: clipboard::Kind) -> Option<String> {
        self.0.clone()
    }
    fn write(&mut self, _: clipboard::Kind, text: String) {
        self.0 = Some(text);
    }
}

pub struct Bench<'a, M> {
    pub el: El<'a, M>,
    pub clip: Clip,
    r: iced::Renderer,
    tree: Tree,
    /// The last event was taken (nothing under the widget gets it).
    pub captured: bool,
}

impl<'a, M> Bench<'a, M> {
    pub fn new(el: impl Into<El<'a, M>>) -> Self {
        let el = el.into();
        let fut = <iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), Some("tiny-skia"));
        let mut fut = std::pin::pin!(fut);
        let mut poll = std::task::Context::from_waker(std::task::Waker::noop());
        let r = loop {
            if let std::task::Poll::Ready(r) = fut.as_mut().poll(&mut poll) {
                break r.expect("tiny-skia renderer");
            }
        };
        let tree = Tree::new(&el);
        let mut b = Self {
            el,
            clip: Clip::default(),
            r,
            tree,
            captured: false,
        };
        // Focus asked for on mount lands on the first events.
        b.send(Event::Mouse(mouse::Event::CursorLeft), None);
        b.send(Event::Mouse(mouse::Event::CursorLeft), None);
        b
    }

    /// The app rebuilt its view.
    pub fn view(&mut self, el: impl Into<El<'a, M>>) {
        self.el = el.into();
    }

    pub fn send(&mut self, event: Event, at: Option<Point>) -> Vec<M> {
        self.tree.diff(&self.el);
        let mut node =
            self.el
                .as_widget_mut()
                .layout(&mut self.tree, &self.r, &Limits::new(Size::ZERO, VIEW));
        let view = Rectangle::new(Point::ORIGIN, VIEW);
        let cursor = at.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
        let mut msgs = Vec::new();
        let mut shell = Shell::new(&mut msgs);
        // The overlay layer first, as iced does.
        if let Some(o) = self.el.as_widget_mut().overlay(
            &mut self.tree,
            Layout::new(&node),
            &self.r,
            &view,
            Vector::ZERO,
        ) {
            let mut o = overlay::Nested::new(o);
            let on = o.layout(&self.r, VIEW);
            o.update(
                &event,
                Layout::new(&on),
                cursor,
                &self.r,
                &mut self.clip,
                &mut shell,
            );
        }
        if !shell.is_event_captured() {
            node = self.el.as_widget_mut().layout(
                &mut self.tree,
                &self.r,
                &Limits::new(Size::ZERO, VIEW),
            );
            self.el.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&node),
                cursor,
                &self.r,
                &mut self.clip,
                &mut shell,
                &view,
            );
        }
        self.captured = shell.is_event_captured();
        msgs
    }

    /// Press and release a named key.
    pub fn key(&mut self, key: Named, modifiers: Modifiers) -> Vec<M> {
        self.strike(Key::Named(key), modifiers)
    }

    pub fn strike(&mut self, key: Key, modifiers: Modifiers) -> Vec<M> {
        let [press, release] = key_events(key, modifiers);
        let held = |m| Event::Keyboard(keyboard::Event::ModifiersChanged(m));
        let mut out = self.send(held(modifiers), None);
        out.extend(self.send(press, None));
        let captured = self.captured;
        out.extend(self.send(release, None));
        out.extend(self.send(held(Modifiers::empty()), None));
        self.captured = captured;
        out
    }

    /// Type one character.
    pub fn type_char(&mut self, ch: char) -> Vec<M> {
        self.strike(Key::Character(ch.to_string().into()), Modifiers::empty())
    }

    /// A press the keyboard repeats while the key is held.
    pub fn held(&mut self, key: Named) -> Vec<M> {
        let [mut press, _] = key_events(Key::Named(key), Modifiers::empty());
        if let Event::Keyboard(keyboard::Event::KeyPressed { repeat, .. }) = &mut press {
            *repeat = true;
        }
        self.send(press, None)
    }

    pub fn press(&mut self, at: Point) -> Vec<M> {
        self.send(
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Some(at),
        )
    }

    pub fn release(&mut self, at: Point) -> Vec<M> {
        self.send(
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            Some(at),
        )
    }

    pub fn moved(&mut self, at: Point) -> Vec<M> {
        self.send(
            Event::Mouse(mouse::Event::CursorMoved { position: at }),
            Some(at),
        )
    }

    pub fn click(&mut self, at: Point) -> Vec<M> {
        let mut out = self.press(at);
        out.extend(self.release(at));
        out
    }

    /// Which focusable has the focus, in document order.
    pub fn focused(&mut self) -> Option<usize> {
        self.tree.diff(&self.el);
        let node =
            self.el
                .as_widget_mut()
                .layout(&mut self.tree, &self.r, &Limits::new(Size::ZERO, VIEW));
        let mut all = crate::focus::Collect::default();
        self.el
            .as_widget_mut()
            .operate(&mut self.tree, Layout::new(&node), &self.r, &mut all);
        all.entries.iter().position(|e| e.focused)
    }

    /// Tab until focusable `n` has the focus.
    pub fn tab_to(&mut self, n: usize) {
        for _ in 0..12 {
            if self.focused() == Some(n) {
                return;
            }
            self.key(Named::Tab, Modifiers::empty());
        }
        panic!("control {n} never got the focus");
    }
}
