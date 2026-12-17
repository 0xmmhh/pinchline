//! Measure native layout bounds for floating controls.
use gpui::{Bounds, Pixels, canvas, prelude::*};
use std::cell::Cell;
use std::rc::Rc;
/// Where an element was last laid out (window coordinates).
pub type Spot = Rc<Cell<Option<Bounds<Pixels>>>>;

/// An invisible layer over its (relative) parent that records the parent's
/// bounds into `spot` on every layout.
pub fn probe(spot: &Spot) -> impl IntoElement {
    let spot = spot.clone();
    canvas(move |bounds, _, _| spot.set(Some(bounds)), |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}
