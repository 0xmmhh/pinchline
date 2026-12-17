//! Cursor following and scroll anchoring. All offsets are applied immediately.
use gpui::{ScrollHandle, point, px};

pub fn scroll_to(handle: &ScrollHandle, offset: f32) {
    handle.set_offset(point(handle.offset().x, px(offset)));
}

/// Where the cursor line should sit: inside the middle band of the viewport.
/// Returns the scroll offset (GPUI convention: 0 at the top, negative as
/// content moves up) that brings `line_top..line_top+line_h` (content
/// coordinates) inside the band, or `current` if it already is.
pub fn follow_offset(
    current: f32,
    line_top: f32,
    line_h: f32,
    viewport_h: f32,
    content_max: f32,
    band: f32,
) -> f32 {
    let margin = viewport_h * band;
    let screen_top = line_top + current;
    let target = if screen_top < margin {
        margin - line_top
    } else if screen_top + line_h > viewport_h - margin {
        viewport_h - margin - line_h - line_top
    } else {
        current
    };
    target.clamp(-content_max.max(0.), 0.)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_keeps_the_cursor_in_the_band() {
        // Viewport 800, band 25% => cursor must sit within 200..600.
        // Already inside: no change.
        assert_eq!(follow_offset(0., 300., 20., 800., 5000., 0.25), 0.);
        // Below the band: scroll so its bottom lands at 600.
        assert_eq!(follow_offset(0., 900., 20., 800., 5000., 0.25), -320.);
        // Above the band while scrolled: bring its top to 200.
        assert_eq!(follow_offset(-1000., 1100., 20., 800., 5000., 0.25), -900.);
        // Never past the top or the end.
        assert_eq!(follow_offset(-100., 10., 20., 800., 5000., 0.25), 0.);
        assert_eq!(follow_offset(0., 5700., 20., 800., 5000., 0.25), -5000.);
    }
}
