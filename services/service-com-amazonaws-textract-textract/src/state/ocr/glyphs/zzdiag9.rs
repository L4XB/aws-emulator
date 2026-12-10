// SPDX-License-Identifier: CC0-1.0

//! What a mark's ink is MADE OF, as [`super::shape_of`] counts it: the strokes it falls into
//! and the counters those strokes enclose.
//!
//! The rule under test, over a table of inks laid out here rather than off a page: a counter is
//! ground the character's own STROKES enclose, so ground that is closed only where the
//! anti-aliased EDGES of two strokes meet — the tail of a figure that ran into its own bowl at
//! the size the page was drawn at, a waist a resampling pinched shut — is not a counter of the
//! character the mark draws. The counts are what the comparison charges a character for ink a
//! mark carries that it is not drawn with ([`super::Shape::gained_over`]), so a counter the
//! page's own rendering closed, charged as the character's own, reads a figure as the figure
//! drawn around one counter more.
//!
//! The rows differ along what the rule generalises over: how strongly the ink that closes the
//! ground is drawn (a solid stroke, a stroke's own anti-aliased edge, the halo two strokes
//! leave between them), how much ink the mark carries at all (a page drawn light and one drawn
//! bold), and how many counters and strokes the ink falls into.
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/counted_ink.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added
//! it could create a file but not rename one. Rename it and drop the override on the next touch
//! of this module.

use super::*;

/// The side of the square of ink each case below is laid out on.
const SIDE: usize = 16;

/// One ink laid out by hand: a ring of ink, drawn at `stroke` strength, with a gap in its left
/// side the rendering closed at `closure` strength.
///
/// A ring is the simplest ink there is that encloses a counter, and the gap is where the two
/// strokes of the pair meet: at `closure` of nothing the ring is open and encloses no counter at
/// all, at a stroke's full strength the ring is one stroke around one counter, and in between it
/// is the merge a page's own rendering leaves.
fn ring(stroke: f32, closure: f32) -> impl Fn(isize, isize) -> f32 {
    move |x, y| {
        if !(0..SIDE as isize).contains(&x) || !(0..SIDE as isize).contains(&y) {
            return 0.0;
        }
        let (x, y) = (x as usize, y as usize);
        let inside = (3..=12).contains(&x) && (3..=12).contains(&y);
        if !inside {
            return 0.0;
        }
        let ring = x <= 4 || x >= 11 || y <= 4 || y >= 11;
        if !ring {
            return 0.0;
        }
        // The gap: two rows of the ring's left side, which the rendering closed at `closure`.
        if x <= 4 && (7..=8).contains(&y) {
            return closure;
        }
        stroke
    }
}

/// A counter is counted as the character's own only where the ink that closes it is a STROKE.
#[test]
fn a_counter_closed_by_the_edge_of_a_stroke_is_not_the_characters_own() {
    // (what the case is, how much ink the ring carries, how much ink closed its gap,
    //  whether the ink encloses ground at all, whether that counter is the character's own)
    //
    // The ink is the share of a solid stroke a pixel carries, as the page's own ink is
    // measured: a page drawn light carries no solid stroke anywhere, and the ink around its
    // counters is still its strokes.
    let cases: [(&str, f32, f32, bool, bool); 6] = [
        ("a solid ring", 1.0, 1.0, true, true),
        ("a ring drawn light, closed by its own stroke", 0.8, 0.8, true, true),
        ("a ring closed at half the strength of its stroke", 0.8, 0.57, true, true),
        // The halo two strokes leave between them: ink the floor tells from ground, and far
        // short of the stroke either of them is drawn with.
        ("a ring closed by the halo of its strokes", 1.0, 0.4, true, false),
        ("a ring drawn bold, closed by that halo", 0.9, 0.45, true, false),
        // Nothing closes it at all, so there is no counter to count either way.
        ("an open ring", 1.0, 0.0, false, false),
    ];
    for (case, drawn, closure, encloses, own) in cases {
        let ink = ring(drawn, closure);
        let shape = shape_of(&ink, (0, SIDE - 1, 0, SIDE - 1));
        assert_eq!(
            shape.firm_holes > 0,
            own,
            "case {case:?}: a counter is the character's own where a STROKE closes it, so this \
             ink closes {} of its own; it was counted with {} firm of {} counters",
            if own { "one" } else { "none" },
            shape.firm_holes,
            shape.holes
        );
        // Whatever closed it, ground the ink encloses at all is still counted: what the firm
        // count settles is whose counter it is, not whether the ground is enclosed.
        assert_eq!(
            shape.holes > 0,
            encloses,
            "case {case:?}: ground the ink encloses is enclosed however weakly it was closed, \
             got {} counters",
            shape.holes
        );
        assert!(
            shape.firm_holes <= shape.holes,
            "case {case:?}: a counter closed by a stroke is one of the counters the ink \
             encloses, got {} firm of {}",
            shape.firm_holes,
            shape.holes
        );
    }
}

/// A character is charged for a counter the mark closes only where that counter is the mark's
/// own: the one the page's rendering closed costs it nothing, while the ink of a stroke still
/// costs in full.
#[test]
fn only_a_counter_of_the_marks_own_is_charged_against_a_character() {
    let drawn_around_none = Shape {
        strokes: 1,
        holes: 0,
        firm_holes: 0,
    };
    let own = Shape {
        strokes: 1,
        holes: 1,
        firm_holes: 1,
    };
    let closed_by_the_rendering = Shape {
        strokes: 1,
        holes: 1,
        firm_holes: 0,
    };
    let two_strokes = Shape {
        strokes: 2,
        holes: 0,
        firm_holes: 0,
    };
    assert!(
        own.gained_over(&drawn_around_none) > 0.0,
        "a counter the mark's own strokes close is ink the character cannot account for, got {}",
        own.gained_over(&drawn_around_none)
    );
    assert_eq!(
        closed_by_the_rendering.gained_over(&drawn_around_none),
        0.0,
        "a counter the page's rendering closed is no ink of the mark's own, so the character \
         drawn around none is not charged for it, got {}",
        closed_by_the_rendering.gained_over(&drawn_around_none)
    );
    assert!(
        two_strokes.gained_over(&drawn_around_none) > 0.0,
        "a STROKE the mark carries and the character is not drawn with is ink, and is charged \
         in full, got {}",
        two_strokes.gained_over(&drawn_around_none)
    );
    // A counter the CHARACTER is drawn around and the mark does not close is unchanged by any
    // of this: it is detail the page's rendering can take away, and costs half.
    assert!(
        drawn_around_none.lost_against(&own) > 0.0,
        "a counter the character is drawn around and the mark does not close is still counted, \
         got {}",
        drawn_around_none.lost_against(&own)
    );
}
