// SPDX-License-Identifier: CC0-1.0

//! The READ a client makes right after deleting an entity set, end to end over the
//! wire on both entity-set families: `DeleteThreatEntitySet` / `DeleteTrustedEntitySet`
//! followed immediately by `GetThreatEntitySet` / `GetTrustedEntitySet`.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization and the handlers are exercised together.
//!
//! The rule under test, asserted over a TABLE rather than over one call: a delete of
//! an entity set takes the resource away when the call is served, so the id it named
//! resolves to nothing from the NEXT call — the read is refused as the missing resource
//! it now is, HTTP 404 under the modelled `ResourceNotFoundException` with the family's
//! one fixed sentence ([`crate::set_delete_terminality::assert_entity_set_absent`]),
//! and no member of a set is reported. Nothing is waited out here: a read that still
//! answered 200 is the defect, because a client confirming a deletion by reading the id
//! back would conclude the set is still there.
//!
//! The rows differ along everything the rule generalises over: the family, the status
//! the set held when the delete arrived (settled in use, settled unused, and the
//! transitional status a create opens), the `*EntitySetFormat` the create stored
//! (members of `ThreatEntitySetFormat`, which the trusted family models identically —
//! `smithy_query(shape="ThreatEntitySetFormat")`), the S3 URL form of the `Location`,
//! whether the caller activated the set, whether it carried an `ExpectedBucketOwner`,
//! the number of tags, the size of the `Name` (both ends of the modelled `len 1..300`)
//! and whether the detector still holds a live sibling of the same family.
//!
//! `entity_set_delete_observability.rs` owns what the calls BESIDE the read answer
//! afterwards and `entity_set_delete_window.rs` that no later read disagrees — and it
//! owns the two families' wire harness (its `Family` and `FAMILIES`),
//! which this suite drives rather than keeping a copy of; this suite owns the one call
//! a deletion waiter makes first.

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, new_router};
use crate::entity_set_delete_window::FAMILIES;
use crate::set_delete_terminality::{assert_entity_set_absent, ABSENT_SET_ID};
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    ENTITY_SET_ACTIVATING, ENTITY_SET_ACTIVE, ENTITY_SET_INACTIVE,
};

/// The output members a successful entity-set read reports, none of which a refused
/// read may carry (`smithy_query(operation="GetThreatEntitySet")`).
const SET_MEMBERS: [&str; 6] = ["name", "format", "location", "status", "createdAt", "updatedAt"];

// Both entity-set families are driven through the one wire harness
// `entity_set_delete_window.rs` owns (`Family`, `FAMILIES`) — the collection segment
// under `/detector/{DetectorId}` and the member its create reports the minted id in —
// so the two suites cannot drift on how either family is called.

/// What the set is driven to before its delete arrives.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BeforeDelete {
    /// Nothing: the delete arrives while the create's own transition is still running.
    CreateTransition,
    /// The status the create settles on is waited out first.
    Settled,
}

/// One case: the create body, what the set is driven to before the delete, and whether
/// the detector keeps a live sibling of the same family.
struct Row {
    case: &'static str,
    create: Value,
    before_delete: BeforeDelete,
    /// Only the threat family may hold a sibling: "at any given time, you can have
    /// only one trusted entity set"
    /// (`smithy_query(query="doc",shape="CreateTrustedEntitySet")`).
    with_live_sibling: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a set in use, deleted once its create settled",
            create: json!({
                "name": "read_after_delete-1",
                "format": "TXT",
                "location": "s3://guardduty-lists/after-delete/list.txt",
                "activate": true,
                "tags": {"team": "secops"},
            }),
            before_delete: BeforeDelete::Settled,
            with_live_sibling: false,
        },
        Row {
            case: "a set stored unused, with a bucket owner, two tags and the longest name",
            create: json!({
                "name": "r".repeat(300),
                "format": "FIRE_EYE",
                "location": "https://guardduty-lists.s3.us-west-2.amazonaws.com/after-delete/f.csv",
                "activate": false,
                "expectedBucketOwner": "123456789012",
                "tags": {"team": "secops", "env": "test"},
            }),
            before_delete: BeforeDelete::Settled,
            with_live_sibling: false,
        },
        Row {
            case: "a set deleted mid-activation, named by a single character",
            create: json!({
                "name": "r",
                "format": "OTX_CSV",
                "location": "https://s3.amazonaws.com/guardduty-lists/after-delete/deep/o.csv",
                "activate": true,
            }),
            before_delete: BeforeDelete::CreateTransition,
            with_live_sibling: false,
        },
        Row {
            case: "a set deleted out from under a live sibling",
            create: json!({
                "name": "read_after_delete-4",
                "format": "STIX",
                "location": "s3://guardduty-lists/after-delete/s.stix",
                "activate": false,
            }),
            before_delete: BeforeDelete::Settled,
            with_live_sibling: true,
        },
    ]
}

/// The name the sibling row's live set carries, so a read of it is recognisable.
const SIBLING_NAME: &str = "read_after_delete-sibling";

/// The statuses the set may report when the delete arrives. A row that deletes while
/// the create's own transition is still running tolerates the settled status too: that
/// transition is owed [`ENTITY_SET_ACTIVATING`] -> [`ENTITY_SET_ACTIVE`] a short span
/// later, and on a loaded machine the clock may have settled it before this read lands.
/// What the rule under test is about is the refusal AFTER the delete, not which status
/// the delete arrived at.
fn statuses_at_delete(row: &Row) -> &'static [&'static str] {
    let settled = if row.create["activate"] == json!(true) {
        ENTITY_SET_ACTIVE
    } else {
        ENTITY_SET_INACTIVE
    };
    match row.before_delete {
        BeforeDelete::CreateTransition => {
            if settled == ENTITY_SET_ACTIVE {
                &[ENTITY_SET_ACTIVATING, ENTITY_SET_ACTIVE]
            } else {
                &[ENTITY_SET_INACTIVE]
            }
        }
        BeforeDelete::Settled => {
            if settled == ENTITY_SET_ACTIVE {
                &[ENTITY_SET_ACTIVE]
            } else {
                &[ENTITY_SET_INACTIVE]
            }
        }
    }
}

/// The settled status a row's create ends on, which a `Settled` row is waited out to.
fn settled_status(row: &Row) -> &'static str {
    if row.create["activate"] == json!(true) {
        ENTITY_SET_ACTIVE
    } else {
        ENTITY_SET_INACTIVE
    }
}

// ---------------------------------------------------------------------------
// The rule: the read right after the delete is the missing-resource refusal.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_read_right_after_an_entity_set_delete_is_refused_as_a_missing_resource() {
    for family in &FAMILIES {
        for row in rows() {
            if row.with_live_sibling && family.segment == "trustedentityset" {
                // The trusted family holds one set at a time, so it has no sibling row.
                continue;
            }
            let case = format!("{}: {}", family.case, row.case);
            let case = case.as_str();
            // One store per row, so what a read reports is this row's work.
            let router = new_router();
            let detector_id = enabled_detector(&router).await;

            let sibling = if row.with_live_sibling {
                Some(
                    family
                        .create(
                            &router,
                            &detector_id,
                            json!({
                                "name": SIBLING_NAME,
                                "format": "TXT",
                                "location": "s3://guardduty-lists/after-delete/sibling.txt",
                                "activate": false,
                            }),
                            case,
                        )
                        .await,
                )
            } else {
                None
            };

            let set_id = family
                .create(&router, &detector_id, row.create.clone(), case)
                .await;
            if row.before_delete == BeforeDelete::Settled {
                family
                    .read_until_status(&router, &detector_id, &set_id, settled_status(&row), case)
                    .await;
            }

            // The set really is there, in a status this row's create can be in: what
            // the read answers below is about the delete and not about a create that
            // never landed.
            let (status, before) = family.get(&router, &detector_id, &set_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the created set must read back, got {status} {before:?}"
            );
            let want = statuses_at_delete(&row);
            let reported = before["status"].as_str().unwrap_or_default();
            assert!(
                want.contains(&reported),
                "case {case:?}: expected the delete to arrive at one of {want:?}, got {before:?}"
            );

            let (status, body) = call(
                &router,
                "DELETE",
                &family.resource(&detector_id, &set_id),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
            );

            // The rule: the very next read of that id is the missing-resource refusal,
            // and it reports no member of an entity set.
            let (status, body) = family.get(&router, &detector_id, &set_id).await;
            assert_entity_set_absent(
                &format!("{case}: the read right after the delete"),
                status,
                &body,
                &set_id,
            );
            for member in SET_MEMBERS {
                assert!(
                    body.get(member).is_none(),
                    "case {case:?}: the refused read must report no {member}, got {body:?}"
                );
            }

            // The refusal is a LOOKUP, not a constant: an id of the same form no create
            // ever minted earns it under this same detector, while the live sibling the
            // detector does hold still reads back with what its own create stored.
            let (status, body) = family.get(&router, &detector_id, ABSENT_SET_ID).await;
            assert_entity_set_absent(
                &format!("{case}: an id no create minted"),
                status,
                &body,
                ABSENT_SET_ID,
            );
            if let Some(sibling) = &sibling {
                let (status, body) = family.get(&router, &detector_id, sibling).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the live sibling must still read back, got {status} {body:?}"
                );
                assert_eq!(
                    body["name"].as_str().unwrap_or_default(),
                    SIBLING_NAME,
                    "case {case:?}: expected the sibling's stored name, got {body:?}"
                );
            }
        }
    }
}
