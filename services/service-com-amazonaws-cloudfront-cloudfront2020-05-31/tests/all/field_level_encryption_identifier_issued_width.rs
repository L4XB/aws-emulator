// SPDX-License-Identifier: CC0-1.0

//! The WIDTH an identifier of this service's mint is written at is where the NAMESPACE LETTER
//! decides which of the two sentences a field-level encryption not-found code carries, end to
//! end over HTTP.
//!
//! The rule under test: an operation addressed by a field-level encryption `Id` reports the
//! identifier it cannot READ ("Id format is invalid") for every value that could never be an
//! identifier CloudFront issued for its kind — a value written under a namespace letter this
//! service issues identifiers under that is not written exactly the way the addressed kind's own
//! identifiers are issued: the identifier alphabet (digits and uppercase letters, no separator and
//! no lower case) at the width every identifier of this mint is issued at. Every other value is
//! carried through to the STORE — the kind's own letter at the
//! issued width, any width under a letter no kind of this service issues an identifier under, and
//! every value whose first character is no namespace letter of this mint, lower-cased values
//! included — and the record the store
//! holds none under is the record reported ABSENT.
//! These routes model one not-found code and no argument error
//! (`smithy_query(query="operation",operation="GetFieldLevelEncryptionConfig,GetFieldLevelEncryptionProfile,GetFieldLevelEncryptionProfileConfig")`
//! reports the kind's not-found error and `AccessDenied` and nothing else), so the message is
//! the whole of what a caller can tell them apart by.
//!
//! The rows are PAIRS that isolate the discriminator one dimension at a time, with everything
//! else held fixed:
//!
//! * the WIDTH, at the boundary: the issued width under the addressed kind's own namespace letter
//!   — the absent record, since which identifier of that form was ever issued is a property of
//!   the store — against one character short of it and one character past it, neither a width any
//!   identifier of these kinds is written at under that letter and both therefore unreadable;
//! * the same three widths with the body LOWER-CASED, which leaves every one of them opening
//!   under no namespace letter of this mint — so none of them claims a namespace for the route to
//!   read, and all
//!   three are resolved against the store;
//! * the NAMESPACE LETTER at the issued width: the kind's own and a letter no kind of this
//!   service mints under — both the absent record — against the sibling kind's and the one every
//!   other CloudFront entity id is drawn from, both unreadable, since at the issued width a
//!   letter another kind issues under makes the value that kind's identifier; a leading digit
//!   names no kind either;
//! * and the same letters at TWICE the issued width — the kind's own, the sibling kind's and the
//!   one every other CloudFront entity id is drawn from each the identifier reported
//!   unreadable, since no identifier of any kind of this mint is written that wide, while a letter
//!   this service mints nothing under and a leading digit still name no kind and are resolved
//!   against the store.
//!
//! The issued width and the namespace letters are read off identifiers this emulator really
//! issued, so no width and no letter here is written out by hand. The harness is the one
//! `field_level_encryption_identifier_width_and_namespace.rs` publishes ([`Kind`], [`seed`],
//! [`address`], [`assert_refusal`], [`UNREADABLE_IDENTIFIER`]), reused rather than copied, and
//! both resource kinds are driven through every operation addressed by one of their identifiers.

use crate::distribution_lifecycle::emulator;
use crate::field_level_encryption_config_lifecycle::get_config;
use crate::field_level_encryption_identifier_width_and_namespace::{
    address, assert_refusal, could_be_issued_for_the_kind, namespace_letter_of, seed, Kind,
    Seeded, UNREADABLE_IDENTIFIER,
};
use crate::field_level_encryption_profile_lifecycle::get_profile;

/// A body of `width` characters of the identifier alphabet, cycling its digits and uppercase
/// letters so no body is one this emulator ever minted.
fn body(width: usize) -> String {
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"
        .chars()
        .cycle()
        .take(width)
        .collect()
}

/// One row: the case, the identifier submitted, and whether the route must report the
/// identifier UNREADABLE rather than the record absent.
struct Row {
    case: String,
    id: String,
    unreadable: bool,
}

/// The rows for `kind`, derived from the identifier this emulator issued for it: the widths
/// either side of the issued one, each in the alphabet and lower-cased, and the namespace
/// letters at the issued width and at another.
fn rows(kind: Kind, seeded: &Seeded) -> Vec<Row> {
    let minted = seeded.minted(kind);
    let letter = namespace_letter_of(minted);
    let issued = minted.len();
    let sibling = match kind {
        Kind::Config => Kind::Profile,
        Kind::Profile => Kind::Config,
    };
    let sibling_letter = namespace_letter_of(seeded.minted(sibling));

    let mut rows: Vec<Row> = Vec::new();
    // The WIDTH boundary under the kind's own letter, and the same bodies lower-cased.
    for (label, width) in [
        ("one character short of the issued width", issued - 1),
        ("the issued width", issued),
        ("one character past the issued width", issued + 1),
    ] {
        let written = format!("{letter}{}", body(width - 1));
        rows.push(Row {
            case: format!("{label} in the identifier alphabet"),
            unreadable: !could_be_issued_for_the_kind(&written, minted),
            id: written.clone(),
        });
        let lower_cased = written.to_lowercase();
        rows.push(Row {
            case: format!("{label} in lower case"),
            unreadable: !could_be_issued_for_the_kind(&lower_cased, minted),
            id: lower_cased,
        });
    }
    // The NAMESPACE LETTER, at the issued width and at one no identifier is issued at.
    for (label, opening) in [
        ("the addressed kind's own namespace letter", letter),
        ("the sibling kind's namespace letter", sibling_letter),
        ("the namespace every other CloudFront entity id is drawn from", 'E'),
        ("a namespace letter no kind of this service mints", 'W'),
        ("a leading digit", '7'),
    ] {
        let at_the_issued_width = format!("{opening}{}", body(issued - 1));
        rows.push(Row {
            case: format!("{label} at the issued width"),
            unreadable: !could_be_issued_for_the_kind(&at_the_issued_width, minted),
            id: at_the_issued_width,
        });
        let at_twice_the_issued_width = format!("{opening}{}", body(issued * 2 - 1));
        rows.push(Row {
            case: format!("{label} at twice the issued width"),
            unreadable: !could_be_issued_for_the_kind(&at_twice_the_issued_width, minted),
            id: at_twice_the_issued_width,
        });
    }
    for row in &rows {
        assert_ne!(
            row.id, minted,
            "case {:?}: the submitted identifier must not be the one the store holds",
            row.case
        );
    }
    rows
}

/// RULE: whether a value could be an identifier CloudFront issued for the addressed kind — the
/// kind's own namespace letter over a body of the identifier alphabet at the issued width, or no
/// namespace letter of this mint at all — decides which
/// of the one not-found code's two sentences every operation addressed by a field-level
/// encryption identifier answers.
#[tokio::test]
async fn the_issued_width_decides_which_sentence_an_unresolved_identifier_earns() {
    let router = emulator();
    let seeded = seed(&router).await;

    for kind in [Kind::Config, Kind::Profile] {
        for row in rows(kind, &seeded) {
            for (operation, answer) in address(&router, kind, &row.id, &seeded).await {
                let case = format!("{operation} with {} ({:?})", row.case, row.id);
                // The configuration's RESOURCE read reads no form at all, so it reports the
                // record absent for every value — which is what its own suite states; the
                // routes that read a form follow the rule above.
                let expected = if row.unreadable && operation != "GetFieldLevelEncryption" {
                    UNREADABLE_IDENTIFIER
                } else {
                    kind.absent()
                };
                assert_refusal(&answer, &case, kind.code(), expected);
            }
        }
    }

    // Every refusal above answered an identifier rather than a store this suite broke: both
    // seeded records are still served at their own identifiers.
    let config = get_config(&router, &seeded.config_id).await;
    assert_eq!(
        config.status, 200,
        "case the seeded configuration: expected it to survive every refusal, got {} with {}",
        config.status, config.raw
    );
    let profile = get_profile(&router, &seeded.profile_id).await;
    assert_eq!(
        profile.status, 200,
        "case the seeded profile: expected it to survive every refusal, got {} with {}",
        profile.status, profile.raw
    );
}
