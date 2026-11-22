//! Wheel input for widgets that act on the wheel themselves: zoom, value
//! steps, a canvas that pans. (Scrolling a box needs none of this: a
//! [`scroller`](crate::scroller) handles the wheel already.)
//!
//! **Never act once per wheel event.** A plain mouse sends one event per
//! notch, but a hi-res wheel (Logitech HID++, e.g. the G502 X) sends 8, each
//! an eighth of a notch (`axis_value120` 15), and a touchpad sends a stream
//! of small `Pixels` deltas. A handler that zooms a fixed step per event
//! zooms 8x per notch on a hi-res wheel. TheHopper, BatoMidi and BatoEdit
//! all shipped that bug. Scale by the event's size instead:
//!
//! ```ignore
//! use bato_kit::wheel;
//!
//! // a multiplicative zoom: 1.25x per notch, fractions of a notch included
//! Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
//!     let k = wheel::zoom_factor(*delta, 1.25);   // 1.0 for nothing
//!     if k != 1.0 { zoom *= k }
//! }
//!
//! // something that moves in whole steps (row height in px, a list index):
//! // keep a `wheel::Steps` in the widget state, it carries the fraction
//! let n = st.steps.take(wheel::notches(*delta) * 2.0);  // 2 px per notch
//! if n != 0 { row_h += n as f32 }
//! ```
//!
//! Units: a notch is `Lines { y: ±1 }` (iced: positive = wheel up / away
//! from the user); a touchpad's `Pixels` are raw axis units, which Chromium
//! scales by [`CHROMIUM_TOUCHPAD_GAIN`](crate::scroller::CHROMIUM_TOUCHPAD_GAIN) (12 px, `BATO_TOUCHPAD_GAIN`
//! overrides it like it does in the scroller) against its
//! [`PX_PER_NOTCH`] (120 px) notch.

use iced::mouse::ScrollDelta;
use scroll_physics::PX_PER_NOTCH;

use crate::scroller::touchpad_gain;

/// Wheel notches in one event, `(x, y)`, positive = wheel up (y) or left
/// (x), iced's sign. Fractional for hi-res wheels and touchpads; `(0, 0)`
/// for a touchpad's gesture end.
pub fn notches_xy(delta: ScrollDelta) -> (f32, f32) {
    match delta {
        ScrollDelta::Lines { x, y } => (x, y),
        ScrollDelta::Pixels { x, y } => {
            let k = touchpad_gain() / PX_PER_NOTCH;
            (x * k, y * k)
        }
    }
}

/// Vertical wheel notches in one event, positive = wheel up (away from the
/// user). See [`notches_xy`].
pub fn notches(delta: ScrollDelta) -> f32 {
    notches_xy(delta).1
}

/// The browser's `deltaY` of one event in px (positive = wheel down), for
/// code ported from a React `onWheel` handler: 120 per notch.
pub fn delta_y(delta: ScrollDelta) -> f32 {
    -notches(delta) * PX_PER_NOTCH
}

/// The zoom factor of one event for a zoom of `per_notch` per notch (wheel
/// up multiplies by it, down divides): `per_notch ^ notches`. Eight hi-res
/// events multiply to exactly one notch's factor. 1.0 for a zero delta.
pub fn zoom_factor(delta: ScrollDelta, per_notch: f32) -> f32 {
    per_notch.powf(notches(delta))
}

/// Whole steps out of fractional wheel input, for things that only move in
/// whole units. Keep one per widget; [`take`](Self::take) carries what is
/// left of a step to the next event, so eight eighths make one step instead
/// of rounding away to nothing (or each counting as a whole one).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Steps {
    carry: f32,
}

impl Steps {
    /// Add `amount` (in steps, e.g. `notches(delta) * 2.0` for 2 per notch)
    /// and return the whole steps now due, signed. A reversal drops the
    /// carry first, so turning the wheel back responds at once.
    pub fn take(&mut self, amount: f32) -> i32 {
        if amount == 0.0 {
            return 0;
        }
        if self.carry != 0.0 && (self.carry > 0.0) != (amount > 0.0) {
            self.carry = 0.0;
        }
        let total = self.carry + amount;
        // a hair under a whole step after eight eighths is still one
        let whole = (total + total.signum() * 1e-4).trunc();
        self.carry = total - whole;
        whole as i32
    }

    /// Forget the carried fraction (the gesture moved elsewhere).
    pub fn reset(&mut self) {
        self.carry = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ScrollDelta::{Lines, Pixels};

    const UP: ScrollDelta = Lines { x: 0.0, y: 1.0 };
    const EIGHTH_UP: ScrollDelta = Lines { x: 0.0, y: 0.125 };

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn notches_from_every_device() {
        assert_eq!(notches(UP), 1.0);
        assert_eq!(notches(Lines { x: 0.0, y: -0.125 }), -0.125);
        // 10 touchpad axis units x 12 px = one 120 px notch
        assert!(close(notches(Pixels { x: 0.0, y: 10.0 }), 1.0));
        assert_eq!(notches(Pixels { x: 0.0, y: 0.0 }), 0.0);
        assert_eq!(notches_xy(Lines { x: -1.0, y: 0.0 }), (-1.0, 0.0));
        assert_eq!(delta_y(UP), -120.0);
        assert_eq!(delta_y(Lines { x: 0.0, y: -0.125 }), 15.0);
    }

    #[test]
    fn a_hi_res_notch_zooms_like_a_plain_one() {
        assert!(close(zoom_factor(UP, 1.25), 1.25));
        assert!(close(zoom_factor(Lines { x: 0.0, y: -1.0 }, 1.25), 0.8));
        let eight: f32 = (0..8).map(|_| zoom_factor(EIGHTH_UP, 1.25)).product();
        assert!(close(eight, 1.25), "not 1.25^8");
        assert_eq!(zoom_factor(Pixels { x: 0.0, y: 0.0 }, 1.25), 1.0);
    }

    #[test]
    fn steps_carry_fractions_and_reset_on_reversal() {
        let mut s = Steps::default();
        // 2 steps per notch, as eight hi-res events: 2 in all
        let got: i32 = (0..8).map(|_| s.take(notches(EIGHTH_UP) * 2.0)).sum();
        assert_eq!(got, 2);
        // a plain notch
        assert_eq!(s.take(notches(UP) * 2.0), 2);
        // three quarters, then a reversal: the carry does not eat it
        assert_eq!(s.take(0.75), 0);
        assert_eq!(s.take(-1.0), -1);
        assert_eq!(s.take(0.0), 0);
        s.reset();
        assert_eq!(s.take(-0.5), 0);
        assert_eq!(s.take(-0.5), -1);
    }
}
