//! An Alt that spans a window switch is no lone Alt.
//!
//! The key stage focuses the menu bar on a lone Alt: Alt pressed and released with nothing else
//! between, as Windows does. Alt+Tab fools it in both directions. Leaving, the Alt goes down in
//! Hexcraft and the Tab goes to the system, so the stage sees Alt down and later up with nothing
//! between. Coming back, Alt is still held from the switch when the window gets the focus, and its
//! release is the first key the window sees. Either way the menu bar took the focus with no menu
//! asked for: plain letters then opened menus (I opened Image instead of picking the Eyedropper)
//! and Ctrl+C, Ctrl+X and Ctrl+V went to the bar instead of the document until the next click.
//!
//! Around every change of window focus, and after each modifier change while an Alt held across
//! that change is still down, this inserts a right Alt tap: the key stage reads it as a key
//! between the Alt's press and release (as AltGr's, which types characters), so that Alt never
//! focuses the bar. A real Alt tap pressed and released inside the window still does.

use egui::{Event, Id, Key, Modifiers, RawInput};

/// The two events the key stage reads as another key while Alt is down, and nothing else reads.
fn not_lone(modifiers: Modifiers) -> [Event; 2] {
    let key = |pressed| Event::Key { key: Key::AltRight, physical_key: Some(Key::AltRight), pressed, repeat: false, modifiers };
    [key(true), key(false)]
}

/// The modifiers an event reports, if it reports them.
fn mods_of(event: &Event) -> Option<Modifiers> {
    match event {
        Event::ModifiersChanged(m) | Event::Key { modifiers: m, .. } | Event::PointerButton { modifiers: m, .. } | Event::MouseWheel { modifiers: m, .. } => {
            Some(*m)
        }
        _ => None,
    }
}

/// Rewrites `raw` (see the module). `carried` is whether the input before ended with a focus change
/// whose Alt is undecided or still held: the focus event and the modifiers that follow it can come
/// in different inputs. Returns the same for this input.
pub fn mark(raw: &mut RawInput, carried: bool) -> bool {
    let mut tainted = carried;
    if !tainted && !raw.events.iter().any(|e| matches!(e, Event::WindowFocused(_))) {
        return false;
    }
    let mut out = Vec::with_capacity(raw.events.len() + 4);
    for event in raw.events.drain(..) {
        let focus = matches!(event, Event::WindowFocused(_));
        let mods = mods_of(&event);
        out.push(event);
        if focus {
            tainted = true;
            out.extend(not_lone(Modifiers::NONE));
        } else if tainted && let Some(mods) = mods {
            if mods.alt {
                out.extend(not_lone(mods));
            } else {
                // Alt is up: the next Alt is a press inside the window.
                tainted = false;
            }
        }
    }
    raw.events = out;
    tainted
}

/// [`mark`] with its state kept in `ctx`, once per raw input of the root viewport.
pub fn apply(ctx: &egui::Context, raw: &mut RawInput) {
    let id = Id::unique("hx-alt-across-focus");
    let carried = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let carry = mark(raw, carried);
    ctx.data_mut(|d| d.insert_temp(id, carry));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(events: Vec<Event>) -> RawInput {
        RawInput { events, ..RawInput::default() }
    }

    fn alt(held: bool) -> Event {
        Event::ModifiersChanged(Modifiers { alt: held, ..Modifiers::NONE })
    }

    /// Whether another key comes between the first Alt-held modifier change and the Alt release.
    fn broken(events: &[Event]) -> bool {
        let Some(down) = events.iter().position(|e| matches!(e, Event::ModifiersChanged(m) if m.alt)) else { return true };
        let up = events.iter().skip(down).position(|e| matches!(e, Event::ModifiersChanged(m) if !m.alt)).map_or(events.len(), |at| at + down);
        events[down..up].iter().any(|e| matches!(e, Event::Key { key: Key::AltRight, pressed: true, .. }))
    }

    #[test]
    fn an_alt_held_into_the_window_is_not_lone() {
        // Alt+Tab back: the focus arrives with Alt down, and its release is the next thing seen.
        let mut first = raw(vec![Event::WindowFocused(true), alt(true)]);
        let carry = mark(&mut first, false);
        assert!(carry, "Alt is still held into the next input");
        assert!(broken(&first.events));
        // The focus event alone, with the modifiers in the next input, carries too.
        let mut focus_only = raw(vec![Event::WindowFocused(true)]);
        assert!(mark(&mut focus_only, false), "an undecided Alt is carried");
        let mut second = raw(vec![alt(false)]);
        assert!(!mark(&mut second, carry), "the release ends it");
    }

    #[test]
    fn an_alt_that_left_with_the_window_is_not_lone() {
        // Alt down here, Tab to the system: the focus goes while Alt is held.
        let mut events = raw(vec![alt(true), Event::WindowFocused(false)]);
        mark(&mut events, false);
        let focus = events.events.iter().position(|e| matches!(e, Event::WindowFocused(false))).unwrap_or(0);
        assert!(events.events[focus..].iter().any(|e| matches!(e, Event::Key { key: Key::AltRight, pressed: true, .. })));
    }

    #[test]
    fn a_lone_alt_inside_the_window_is_left_alone() {
        let mut events = raw(vec![alt(true), alt(false)]);
        let before = events.events.len();
        assert!(!mark(&mut events, false));
        assert_eq!(events.events.len(), before, "nothing is added to an Alt tap inside the window");
    }
}
