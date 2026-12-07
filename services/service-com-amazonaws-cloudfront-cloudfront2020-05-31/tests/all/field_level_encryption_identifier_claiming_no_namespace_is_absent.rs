// SPDX-License-Identifier: CC0-1.0

//! A value submitted where a field-level encryption identifier belongs that claims NO namespace of
//! this service's mint is the record reported ABSENT, whatever characters it is written in, end to
//! end over HTTP.
//!
//! The rule under test: an operation addressed by a field-level encryption `Id` models that kind's
//! ONE not-found code and no argument error
//! (`smithy_query(query="operation",operation="GetFieldLevelEncryptionConfig,\
//! DeleteFieldLevelEncryptionConfig,GetFieldLevelEncryptionProfile,\
//! GetFieldLevelEncryptionProfileConfig")` reports the kind's not-found error and `AccessDenied`
//! and nothing else, over an `Id` that is a plain `string` `@httpLabel` with no `@pattern` and no
//! `@length`), so the MESSAGE is the whole of what tells two conditions apart — and the one thing
//! the submitted value settles is which NAMESPACE of this mint it CLAIMS:
//!
//! * a value that claims none — one opening under a letter no kind of this service issues an
//!   identifier under, under a digit, or under any character the identifier alphabet does not
//!   admit at all — says nothing about which kind could have answered to it, so it is carried
//!   through to the STORE and the record the account holds none of under it is the record reported
//!   ABSENT. WHICH identifier of a kind was ever issued is a property of the store rather than of
//!   the value;
//! * only a value that CLAIMS a namespace the addressed kind does not own — another kind's
//!   namespace letter, or its own letter over a body no identifier of that kind is issued in —
//!   could never have named the addressed record, so the route reports the identifier it cannot
//!   READ.
//!
//! The rows vary what the rule generalises over, so no row is the shape of one recorded request:
//! the CHARACTER CLASSES a value claiming no namespace is written in (lower case around hyphens,
//! around underscores, around dots, a bare word, a minted identifier recased, a minted identifier
//! with only its leading letter recased, a UUID) and its WIDTH (from a single character to far
//! wider than any identifier is issued at), against the contrast rows that DO claim a namespace
//! (another kind's letter at the issued width, the kind's own letter one character past it, and
//! its own letter over a lower-cased body), and both RESOURCE KINDS of this surface through every
//! operation addressed by one of their identifiers.
//!
//! The round trip is the positive control: the configuration this account really holds is read
//! back through its document read, deleted under the version token its create published, and read
//! again — where the same not-found sentence is what says it is gone, so the absent branch is
//! reachable through a resource's own lifecycle and not only through a value nothing ever named.
//!
//! Both sentences are fixed text, so no row may see its own value echoed back. The harness is the
//! one `field_level_encryption_identifier_width_and_namespace.rs` publishes ([`Kind`], [`seed`],
//! [`address`], [`assert_refusal`], [`reads_the_form`]), reused rather than copied, and every
//! width and namespace letter is read off an identifier this emulator really issued.

use crate::distribution_lifecycle::{call, emulator, API_VERSION};
use crate::field_level_encryption_config_lifecycle::{get_config, get_config_document};
use crate::field_level_encryption_identifier_width_and_namespace::{
    address, assert_refusal, namespace_letter_of, reads_the_form, seed, Kind, Seeded,
    UNREADABLE_IDENTIFIER,
};
use crate::field_level_encryption_profile_lifecycle::get_profile;

/// A body of `width` characters of the identifier alphabet, cycling its digits and uppercase
/// letters so no row is a value this emulator ever minted.
fn body(width: usize) -> String {
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"
        .chars()
        .cycle()
        .take(width)
        .collect()
}

/// One row: what it is a case of, the value submitted where an identifier of the addressed kind
/// belongs, and whether it CLAIMS a namespace of this mint the addressed kind does not own.
struct Row {
    case: String,
    id: String,
    claims_another_namespace: bool,
}

/// The values this suite submits where an identifier of `kind` belongs: the ones claiming no
/// namespace of this mint, in the character classes and at the widths a caller writes them in,
/// and the contrast rows that claim one.
fn rows(kind: Kind, seeded: &Seeded) -> Vec<Row> {
    let minted = seeded.minted(kind);
    let letter = namespace_letter_of(minted);
    let issued = minted.len();
    let sibling_letter = namespace_letter_of(seeded.minted(match kind {
        Kind::Config => Kind::Profile,
        Kind::Profile => Kind::Config,
    }));
    let recased_leading_letter = format!(
        "{}{}",
        letter.to_ascii_lowercase(),
        &minted[1..]
    );

    let mut rows = vec![
        Row {
            case: "a lower-case hyphenated name, the shape a caller writes for a resource of its \
                   own"
                .to_string(),
            id: "nonexistent-record-id-000".to_string(),
            claims_another_namespace: false,
        },
        Row {
            case: "a lower-case name around underscores".to_string(),
            id: "no_such_record_000".to_string(),
            claims_another_namespace: false,
        },
        Row {
            case: "a name carrying dots, as a domain name does".to_string(),
            id: "d111111abcdef8.cloudfront.net".to_string(),
            claims_another_namespace: false,
        },
        Row {
            case: "a bare lower-case word".to_string(),
            id: "missing".to_string(),
            claims_another_namespace: false,
        },
        Row {
            case: "a single lower-case character".to_string(),
            id: "c".to_string(),
            claims_another_namespace: false,
        },
        Row {
            case: "the minted identifier recased".to_string(),
            id: minted.to_lowercase(),
            claims_another_namespace: false,
        },
        Row {
            case: "the minted identifier with only its leading letter recased".to_string(),
            id: recased_leading_letter,
            claims_another_namespace: false,
        },
        Row {
            case: "a UUID, the other form CloudFront issues an identifier in".to_string(),
            id: "3f2504e0-4f89-41d3-9a0c-0305e82c3301".to_string(),
            claims_another_namespace: false,
        },
        Row {
            case: "a run of digits far wider than any identifier is issued at".to_string(),
            id: "9".repeat(issued * 3),
            claims_another_namespace: false,
        },
        Row {
            case: "a letter no kind of this service issues an identifier under, over a \
                   lower-cased body"
                .to_string(),
            id: format!("W{}", body(issued - 1).to_lowercase()),
            claims_another_namespace: false,
        },
        // The contrast: a value that CLAIMS a namespace of this mint the addressed kind does not
        // own is the identifier the routes that read the form report they cannot read, so the two
        // branches stay separately decidable.
        Row {
            case: "the sibling kind's namespace letter at the issued width".to_string(),
            id: format!("{sibling_letter}{}", body(issued - 1)),
            claims_another_namespace: true,
        },
        Row {
            case: "the kind's own letter one character past the issued width".to_string(),
            id: format!("{letter}{}", body(issued)),
            claims_another_namespace: true,
        },
        Row {
            case: "the kind's own letter over a lower-cased body of the issued width".to_string(),
            id: format!("{letter}{}", body(issued - 1).to_lowercase()),
            claims_another_namespace: true,
        },
    ];

    // A value of the identifier alphabet under a letter no kind issues one under, at every width:
    // the width settles nothing where no namespace is claimed.
    for (width, width_case) in [
        (1, "a single character"),
        (issued - 1, "one character short of the issued width"),
        (issued, "the issued width"),
        (issued + 1, "one character past the issued width"),
        (issued * 3, "three times the issued width"),
    ] {
        rows.push(Row {
            case: format!(
                "a letter no kind of this service issues an identifier under, over a body of \
                 {width_case}"
            ),
            id: format!("W{}", body(width - 1)),
            claims_another_namespace: false,
        });
    }

    for row in &rows {
        assert_ne!(
            row.id,
            minted,
            "case {:?}: the value submitted must not be the identifier the store holds",
            row.case
        );
    }
    rows
}

/// RULE: every operation addressed by a field-level encryption identifier reports the record that
/// is ABSENT for a value claiming no namespace of this mint — whatever alphabet, case or width it
/// is written in — and the identifier it cannot READ only for one claiming a namespace the
/// addressed kind does not own.
#[tokio::test]
async fn a_value_claiming_no_namespace_of_this_mint_reports_the_absent_record() {
    let router = emulator();
    let seeded = seed(&router).await;

    for kind in [Kind::Config, Kind::Profile] {
        for row in rows(kind, &seeded) {
            for (operation, answer) in address(&router, kind, &row.id, &seeded).await {
                let case = format!("{operation} with {} ({:?})", row.case, row.id);
                // The configuration's RESOURCE read reads no form of the value at all, its own
                // recorded contract, so it reports the record absent for every row.
                let expected = if row.claims_another_namespace && reads_the_form(operation) {
                    UNREADABLE_IDENTIFIER
                } else {
                    kind.absent()
                };
                assert_refusal(&answer, &case, kind.code(), expected);
                // Both sentences are fixed text, so nothing the request carried reaches the wire.
                // Read only of a value long enough for its presence to mean something, since one
                // character of the alphabet occurs in the envelope's element names.
                if row.id.len() >= 8 {
                    assert!(
                        !answer.raw.contains(row.id.as_str()),
                        "case {case}: the refusal echoed {:?} back in {}",
                        row.id,
                        answer.raw
                    );
                }
            }
        }
    }

    // None of those refusals stood between a caller and its own records.
    for (case, answer) in [
        (
            "the seeded configuration",
            get_config(&router, &seeded.config_id).await,
        ),
        (
            "the seeded profile",
            get_profile(&router, &seeded.profile_id).await,
        ),
    ] {
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected it to survive every refusal, got {} with {}",
            answer.status, answer.raw
        );
    }
}

/// The ROUND TRIP the absent sentence reports: a configuration this account really holds is served
/// by its document read, removed under the version token its create published, and then reported
/// by that same read as the configuration that is ABSENT — the sentence a caller's teardown and
/// its create-if-absent both branch on.
#[tokio::test]
async fn a_configuration_deleted_at_its_own_identifier_reads_back_as_absent() {
    let router = emulator();
    let seeded = seed(&router).await;

    let served = get_config_document(&router, &seeded.config_id).await;
    assert_eq!(
        served.status, 200,
        "case the seeded configuration's document: expected HTTP 200, got {} with {}",
        served.status, served.raw
    );

    let deleted = call(
        &router,
        "DELETE",
        &format!("/{API_VERSION}/field-level-encryption/{}", seeded.config_id),
        None,
        Some(seeded.etag(Kind::Config)),
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "case deleting the seeded configuration at its own identifier: expected HTTP 204, got {} \
         with {}",
        deleted.status, deleted.raw
    );

    let gone = get_config_document(&router, &seeded.config_id).await;
    assert_refusal(
        &gone,
        "the deleted configuration's document read",
        Kind::Config.code(),
        Kind::Config.absent(),
    );
}
