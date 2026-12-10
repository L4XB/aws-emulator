// SPDX-License-Identifier: CC0-1.0

//! WHICH face of the bank two characters are told apart in: the cuts
//! [`super::cuts_of_one_face`] hands the pair comparison.
//!
//! The rule under test, over a table of pairs rather than one: the ink of two cuts from two
//! different faces differs by the faces' own letterforms as much as by the two characters, so
//! which of two characters a mark is can only be asked of ONE face — and the face to ask is the
//! one whose cut the mark's own ink agreed with, since that is the face standing nearest the
//! page's own rendering. Taking whichever of the two faces the bank happens to number lower asks
//! a face that may draw the two characters as nearly the same ink, which the smallest rasters of
//! the bank do: it then reports that the two are hardly drawn apart at all, and the reading is
//! settled by whatever the whole of either grid happened to agree on.
//!
//! The rows differ along what the rule generalises over: which of the two characters agreed
//! better, which face each of them was read from, and whether either was read from a face at
//! all.
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/compared_in_one_face.rs`, which is the
//! module it is declared as; it is reached through a `#[path]` override only because the tooling
//! that added it could create a file but not rename one. Rename it and drop the override on the
//! next touch of this module.

use super::*;

/// A candidate for `ch`, agreeing with a mark at `score` and read from `face`.
fn candidate(ch: char, score: f32, face: Option<usize>) -> Candidate {
    let held = bank()
        .iter()
        .position(|glyph| glyph.ch == ch)
        .expect("the bank holds every printable ASCII character");
    Candidate {
        ch,
        held,
        score,
        face,
        only_class: false,
    }
}

/// The face a cut belongs to: which of the faces of `ch` is the very cut `cut` is.
fn face_of(ch: char, cut: &Mark) -> Option<usize> {
    bank()
        .iter()
        .find(|glyph| glyph.ch == ch)
        .and_then(|glyph| {
            glyph
                .faces
                .iter()
                .find(|held| std::ptr::eq(&held.ink, cut))
                .map(|held| held.face)
        })
}

/// Two faces of the bank that draw both an `8` and a `9`, as the bank numbers them: the lowest
/// and the highest, so a comparison that asks for the face either character was read from and
/// one that asks for whichever face comes first can be told apart.
fn two_faces() -> (usize, usize) {
    let draws_both = |face: usize| {
        ['8', '9'].iter().all(|ch| {
            bank()
                .iter()
                .find(|glyph| glyph.ch == *ch)
                .is_some_and(|glyph| glyph.faces.iter().any(|cut| cut.face == face))
        })
    };
    let faces: Vec<usize> = bank()
        .iter()
        .find(|glyph| glyph.ch == '8')
        .expect("the bank holds an 8")
        .faces
        .iter()
        .map(|cut| cut.face)
        .filter(|face| draws_both(*face))
        .collect();
    (
        *faces.first().expect("a face draws both"),
        *faces.last().expect("a face draws both"),
    )
}

/// One row of the table: what the case is, how well each of the two characters agreed with the
/// mark and which face each was read from, and the face the pair must be compared in.
struct Case {
    name: &'static str,
    ours: (f32, Option<usize>),
    theirs: (f32, Option<usize>),
    wanted: usize,
}

/// A pair is compared in the face whose cut the mark's ink agreed with BEST, whichever of the
/// two characters that was and whichever way round the pair is asked about.
#[test]
fn a_pair_is_told_apart_in_the_face_its_ink_agreed_with() {
    let (lowest, highest) = two_faces();
    assert_ne!(
        lowest, highest,
        "the bank must hold an 8 and a 9 in more than one face for this rule to be asserted"
    );
    let cases: [Case; 5] = [
        Case {
            name: "the first character agreed better, from the highest face",
            ours: (0.90, Some(highest)),
            theirs: (0.80, Some(lowest)),
            wanted: highest,
        },
        Case {
            name: "the second character agreed better, from the highest face",
            ours: (0.80, Some(lowest)),
            theirs: (0.90, Some(highest)),
            wanted: highest,
        },
        Case {
            name: "the first character agreed better, from the lowest face",
            ours: (0.90, Some(lowest)),
            theirs: (0.80, Some(highest)),
            wanted: lowest,
        },
        Case {
            name: "only the second character was read from a face",
            ours: (0.90, None),
            theirs: (0.80, Some(highest)),
            wanted: highest,
        },
        Case {
            name: "neither was read from a face, so the bank's own order decides",
            ours: (0.90, None),
            theirs: (0.80, None),
            wanted: lowest,
        },
    ];
    for case in cases {
        let Case {
            name,
            ours,
            theirs,
            wanted,
        } = case;
        let (one, other) = (
            candidate('8', ours.0, ours.1),
            candidate('9', theirs.0, theirs.1),
        );
        let (cut_one, cut_other) =
            cuts_of_one_face(&one, &other).expect("a face of the bank draws both characters");
        assert_eq!(
            face_of('8', cut_one),
            Some(wanted),
            "case {name:?}: the pair is compared in face {wanted}, got the 8 of {:?}",
            face_of('8', cut_one)
        );
        assert_eq!(
            face_of('9', cut_other),
            Some(wanted),
            "case {name:?}: both cuts come from that one face, got the 9 of {:?}",
            face_of('9', cut_other)
        );
        // Asked the other way round, the same pair is compared in the same face: which of two
        // characters a mark is cannot depend on which of them the comparison asks about first.
        let (back_one, back_other) =
            cuts_of_one_face(&other, &one).expect("a face of the bank draws both characters");
        assert!(
            std::ptr::eq(back_one, cut_other) && std::ptr::eq(back_other, cut_one),
            "case {name:?}: the pair asked the other way round is compared in face {wanted} \
             too, got the 9 of {:?} and the 8 of {:?}",
            face_of('9', back_one),
            face_of('8', back_other)
        );
    }
}
