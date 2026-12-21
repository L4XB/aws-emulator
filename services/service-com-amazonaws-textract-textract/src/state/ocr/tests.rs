// SPDX-License-Identifier: CC0-1.0

//! The unit tests of [`super`]: what one reading of a page is chosen over another by, the
//! ceiling on the naming one request may do, and how a line's marks fall into its words.

use super::*;

/// One reading of a page, credited with `named_ink` of the `page_ink` the page carries
/// and agreeing with the characters it named at `agreement`.
fn reading(named_ink: f32, page_ink: f32, agreement: f32) -> PageRead {
    PageRead {
        text: String::new(),
        score_total: agreement,
        score_count: 1,
        named_ink,
        page_ink,
        lines: Vec::new(),
        rotation: 0.0,
    }
}

/// A reading is credited with at most the share of a page's ink that naming every mark of
/// it perfectly accounts for, and a turn goes unread exactly where no reading of it could
/// have stood in place of the reading taken as submitted.
///
/// Both directions, because the saving rests on the equivalence: where the reading as
/// submitted stands high enough that the turn is skipped, even the strongest reading
/// there can be does NOT describe the page better, and where it does not stand that high
/// the turn is read — and a reading that really is better does stand in its place.
///
/// The rows span what the rule turns on: how much of the page's ink the reading taken as
/// submitted accounted for, and which turn is weighed against it.
#[test]
fn a_turn_goes_unread_exactly_where_no_reading_of_it_could_stand_in_its_place() {
    // The ink the page carries, and a reading credited with far more of it than any
    // reading can be: the same ink is the page's once however many marks were read from
    // it, so the share reported is the ceiling rather than what the sum came to. It is
    // therefore the strongest reading of this page there can be.
    let page_ink = 400.0f32;
    let strongest = reading(3.0 * page_ink, page_ink, 1.0);
    assert!(
        (strongest.strength() - MOST_PAGE_INK_A_READING_NAMES).abs() < f32::EPSILON,
        "case a reading credited three times over: the share reported is the most a \
             reading can account for ({MOST_PAGE_INK_A_READING_NAMES}), got {}",
        strongest.strength()
    );
    for (case, share) in [
        ("read as well as a reading can be", 1.0f32),
        ("read a hair under that", 0.98),
        ("read poorly", 0.2),
    ] {
        let upright = reading(share * MOST_PAGE_INK_A_READING_NAMES * page_ink, page_ink, 1.0);
        for turns in 1..4u8 {
            let gain = turn_gain(turns);
            let unread =
                upright.strength() * (1.0 + gain) >= MOST_PAGE_INK_A_READING_NAMES;
            assert_eq!(
                !unread,
                strongest.describes_better(&upright, gain),
                "case {case:?}, turn {turns}: a turn goes unread exactly where no \
                     reading of it could stand in place of the upright reading, which \
                     stands at {} of the {MOST_PAGE_INK_A_READING_NAMES} a reading can \
                     account for",
                upright.strength()
            );
        }
    }
}

/// The naming one request may do is bounded whatever the page: the budget admits exactly
/// [`MAX_NAMINGS_PER_PAGE`] namings, wherever in the reading they happen, and then says
/// the page is too large rather than letting the readings, the runs and the pieces of a
/// run multiply the work between them.
#[test]
fn the_naming_one_request_may_do_is_bounded() {
    let budget = Budget::new();
    for spent in 0..MAX_NAMINGS_PER_PAGE {
        assert!(
            budget.spend().is_ok(),
            "case naming {spent}: a request may name {MAX_NAMINGS_PER_PAGE} marks"
        );
    }
    let refused = budget.spend().expect_err("the budget must run out");
    let Unreadable::TooLarge(message) = &refused else {
        panic!("case the budget is spent: the page must be refused as too large, got {refused:?}");
    };
    assert!(
        message.contains(&MAX_NAMINGS_PER_PAGE.to_string()),
        "case the budget is spent: the refusal must name the ceiling it is, got {message:?}"
    );
    assert!(
        budget.spend().is_err(),
        "case past the budget: it stays spent"
    );
}

/// A set of namings charged AT ONCE costs the budget exactly what charging them one at a time
/// costs, and a set past what is left is refused with the same reason one naming past it is.
///
/// What it is FOR: the marks of a page are named side by side ([`named_together`]), and a step
/// that names a set of them charges the whole set before it names any of it
/// ([`Budget::spend_all`]). A page therefore costs the same count of namings — and is admitted
/// or refused on the same count — however its marks were shared out.
#[test]
fn a_set_of_namings_charged_at_once_costs_what_it_costs_one_at_a_time() {
    // The rows span what the rule generalises over: how many namings one step charges for,
    // from the single mark upwards, and a set that is the whole of what the budget admits.
    for set in [1usize, 2, 17, 500, MAX_NAMINGS_PER_PAGE] {
        let together = Budget::new();
        assert!(
            together.spend_all(set).is_ok(),
            "case a set of {set}: a request may name {MAX_NAMINGS_PER_PAGE} marks"
        );
        let one_at_a_time = Budget::new();
        for spent in 0..set {
            assert!(
                one_at_a_time.spend().is_ok(),
                "case a set of {set}, naming {spent}: the same namings one at a time"
            );
        }
        assert_eq!(
            together.left.load(::std::sync::atomic::Ordering::Acquire),
            one_at_a_time
                .left
                .load(::std::sync::atomic::Ordering::Acquire),
            "case a set of {set}: charging the set at once must cost what charging it one at a \
             time costs"
        );
    }

    // A set larger than what the budget admits is refused, and refused as the page too large
    // to read that one naming past the ceiling is refused as — and it takes nothing off the
    // budget, so the namings a step could not make are not charged for either.
    let budget = Budget::new();
    let refused = budget
        .spend_all(MAX_NAMINGS_PER_PAGE + 1)
        .expect_err("a set past the ceiling must be refused");
    let Unreadable::TooLarge(message) = &refused else {
        panic!("case a set past the ceiling: the page must be refused as too large, got {refused:?}");
    };
    assert!(
        message.contains(&MAX_NAMINGS_PER_PAGE.to_string()),
        "case a set past the ceiling: the refusal must name the ceiling it is, got {message:?}"
    );
    assert_eq!(
        budget.left.load(::std::sync::atomic::Ordering::Acquire),
        MAX_NAMINGS_PER_PAGE,
        "case a set past the ceiling: a set that was refused costs the budget nothing"
    );
}

/// The side of one glyph cell of the 8x8 font these tests draw with.
const CELL: usize = glyphs::FONT_CELL;

/// The columns of the font's cell that `ch` puts ink in.
fn glyph_extent(ch: char) -> (usize, usize) {
    let rows = font8x8::legacy::BASIC_LEGACY[ch as usize];
    let mut first = CELL;
    let mut last = 0usize;
    for bits in &rows {
        for bit in 0..CELL {
            if bits & (1 << bit) != 0 {
                first = first.min(bit);
                last = last.max(bit);
            }
        }
    }
    (first, last)
}

/// The marks of a line drawn PROPORTIONALLY: each letter takes the width of its own
/// ink, and the space between two words is narrower than a letter.
fn proportional(line: &str, scale: usize, letter_gap: usize, word_gap: usize) -> Vec<GlyphBox> {
    let mut out = Vec::new();
    let mut x = 0usize;
    for (index, word) in line.split(' ').enumerate() {
        if index > 0 {
            x += word_gap;
        }
        for (letter, ch) in word.chars().enumerate() {
            if letter > 0 {
                x += letter_gap;
            }
            let (first, last) = glyph_extent(ch);
            let width = (last + 1 - first) * scale;
            out.push(GlyphBox {
                x0: x,
                x1: x + width - 1,
                y0: 0,
                y1: CELL * scale,
            });
            x += width;
        }
    }
    out
}

/// The marks of a line drawn MONOSPACED: every character in a cell of one width, where
/// the gaps a letter's own ink leaves inside its cell are as wide as a space's.
fn monospaced(line: &str, scale: usize) -> Vec<GlyphBox> {
    line.chars()
        .enumerate()
        .filter(|(_, ch)| *ch != ' ')
        .map(|(column, ch)| {
            let (first, last) = glyph_extent(ch);
            GlyphBox {
                x0: (column * CELL + first) * scale,
                x1: (column * CELL + last) * scale + scale - 1,
                y0: 0,
                y1: CELL * scale,
            }
        })
        .collect()
}

/// How the separators read one line's marks: one entry per pair of neighbours.
fn separations(glyphs: &[GlyphBox]) -> Vec<Separation> {
    let median_width = median(glyphs.iter().map(GlyphBox::width)).unwrap_or(1.0);
    let gaps: Vec<usize> = glyphs
        .windows(2)
        .map(|pair| pair[1].x0.saturating_sub(pair[0].x1 + 1))
        .collect();
    let steps: Vec<usize> = glyphs
        .windows(2)
        .map(|pair| pair[1].x0.saturating_sub(pair[0].x0))
        .collect();
    let separators = Separators::of(glyphs, &gaps, &steps, median_width);
    glyphs
        .windows(2)
        .map(|pair| separators.between(&pair[0], &pair[1]))
        .collect()
}

/// What `line`'s own spaces separate its marks into.
fn drawn(line: &str) -> Vec<Separation> {
    let mut out = Vec::new();
    for (index, word) in line.split(' ').enumerate() {
        if index > 0 {
            out.push(Separation::Word);
        }
        out.extend((1..word.chars().count()).map(|_| Separation::None));
    }
    out
}

/// The marks of a line are separated into the words the line was drawn from, whether it
/// sets its letters in cells of one width or advances each letter by its own width, and
/// at every size it is drawn at.
#[test]
fn a_lines_marks_are_separated_into_the_words_it_was_drawn_from() {
    let labelled = "Account Number: 48213";
    let capitals = "SIMPARITY LEDGER";
    let cases: Vec<(&str, &str, Vec<GlyphBox>)> = vec![
        (
            "proportional, drawn small",
            labelled,
            proportional(labelled, 1, 1, 4),
        ),
        ("proportional", labelled, proportional(labelled, 2, 1, 7)),
        (
            "proportional, drawn large with wide letter spacing",
            labelled,
            proportional(labelled, 4, 4, 22),
        ),
        (
            "proportional capitals, whose widths hardly differ",
            capitals,
            proportional(capitals, 2, 1, 7),
        ),
        (
            "monospaced, drawn small",
            labelled,
            monospaced(labelled, 1),
        ),
        ("monospaced", labelled, monospaced(labelled, 3)),
        ("monospaced capitals", capitals, monospaced(capitals, 2)),
    ];
    for (case, line, glyphs) in cases {
        assert_eq!(
            separations(&glyphs),
            drawn(line),
            "case {case:?}: the marks of {line:?} must be separated into its own words"
        );
    }
}
