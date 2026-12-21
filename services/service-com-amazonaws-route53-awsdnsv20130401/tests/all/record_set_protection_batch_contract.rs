// SPDX-License-Identifier: CC0-1.0

//! What a BATCH of record-set protections is answered with: the refusal a batch with failing
//! entries carries, the bounds the request document is held to, the page the listing serves,
//! and the interlock a protection puts on deleting the hosted zone that holds it.
//!
//! Four rules are pinned here, each over a TABLE spanning what it generalises over rather
//! than the one request that exposed it:
//!
//! * a batch with failing entries is refused WHOLE, with a sentence whose only variable part
//!   is how many of the requested changes failed, and one `Errors` entry per failing entry
//!   naming the record it was about and the fixed reason it failed;
//! * a request outside the published batch bounds is refused from the DOCUMENT — an empty
//!   `Protections` element is the incomplete document, naming the element the schema expects
//!   inside it, and a batch past the hundred-entry maximum names that maximum and the count
//!   the request carried;
//! * the listing serves at most the documented three hundred protections per page, whether
//!   `MaxResults` is absent, at that maximum or past it, and a `NextToken` resumes the
//!   listing wherever the request also names a start position;
//! * a hosted zone that still holds a protection cannot be deleted, and the identical delete
//!   succeeds once the protections are gone.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! record-set suites use, so what is asserted is the HTTP/restXml behaviour a client sees.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, create_zone_ok, router, Reply};

/// The one input error this service's model declares for an input it cannot use.
const INVALID_INPUT: &str = "InvalidInput";

/// The most entries one create or delete batch may carry: "You can specify up to 100
/// protections in one request" (`CreateResourceRecordSetProtections`).
const MAX_ENTRIES: usize = 100;

/// The most protections one page of the listing carries: "If you don't specify a value, or if
/// you specify a value greater than 300, Route 53 returns up to 300 protections"
/// (`ListResourceRecordSetProtectionsRequest$MaxResults`).
const PAGE_CAP: usize = 300;

/// `CreateResourceRecordSetProtections` with the `Protections` element spelled verbatim, so a
/// test can send a batch the SDK's own validation would never build.
async fn create_batch(router: &MultiServiceRouter, zone_id: &str, protections: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrsetprotection"),
        &format!(
            "<CreateResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">{protections}\
             </CreateResourceRecordSetProtectionsRequest>"
        ),
    )
    .await
}

/// `DeleteResourceRecordSetProtections`, the mirror of [`create_batch`].
async fn delete_batch(router: &MultiServiceRouter, zone_id: &str, protections: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrsetprotection/delete"),
        &format!(
            "<DeleteResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">{protections}\
             </DeleteResourceRecordSetProtectionsRequest>"
        ),
    )
    .await
}

/// The `<Protections>` element holding one `ResourceRecordSetProtectionConfig` per pair.
fn config_batch(pairs: &[(String, &str)]) -> String {
    let entries: String = pairs
        .iter()
        .map(|(name, rr_type)| {
            format!(
                "<ResourceRecordSetProtectionConfig><RecordName>{name}</RecordName>\
                 <RecordType>{rr_type}</RecordType></ResourceRecordSetProtectionConfig>"
            )
        })
        .collect();
    format!("<Protections>{entries}</Protections>")
}

/// The `<Protections>` element holding one `ResourceRecordSetProtectionKey` per pair.
fn key_batch(pairs: &[(String, &str)]) -> String {
    let entries: String = pairs
        .iter()
        .map(|(name, rr_type)| {
            format!(
                "<ResourceRecordSetProtectionKey><RecordName>{name}</RecordName>\
                 <RecordType>{rr_type}</RecordType></ResourceRecordSetProtectionKey>"
            )
        })
        .collect();
    format!("<Protections>{entries}</Protections>")
}

/// The `Error/Message` of a refusal.
fn message_of(reply: &Reply, case: &str) -> String {
    reply
        .first("Error/Message")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the refusal must carry an Error/Message; body {}",
                reply.body
            )
        })
        .to_string()
}

/// Assert the status and the wire error code of a reply.
fn assert_refused(reply: &Reply, case: &str, status: u16, code: &str) {
    assert_eq!(
        (reply.status, reply.error_code()),
        (status, code),
        "case {case:?}: expected {status} {code}, got {} {:?}; body {}",
        reply.status,
        reply.error_code(),
        reply.body
    );
}

/// The apex of the zone each test below protects record sets in.
const APEX: &str = "batched.example.com";

/// A name of that zone, numbered so a table can name as many as it needs.
fn subdomain(index: usize) -> String {
    format!("p{index:04}.{APEX}")
}

// ---------------------------------------------------------------------------
// The refusal a batch with failing entries carries
// ---------------------------------------------------------------------------

/// The reason an entry the zone already protects fails with, as `ProtectionError$Code` and
/// `ProtectionError$Message` state it: fixed text, since the entry's own `RecordName` and
/// `RecordType` already name the record it was about.
const ALREADY_EXISTS: (&str, &str) = (
    "ProtectionAlreadyExists",
    "A protection already exists for this record",
);

/// The reason an entry the zone holds no protection for fails with — the delete's mirror.
const NOT_FOUND: (&str, &str) = ("ProtectionNotFound", "No protection exists for this record");

#[tokio::test]
async fn a_batch_refusal_states_how_many_changes_failed_and_why_each_one_did() {
    let router = router();
    let zone = create_zone_ok(&router, APEX, "batch-contract-refusals").await;

    // Two protections the zone already holds, so a later batch can fail on one, on both, or
    // on neither.
    let held: Vec<(String, &str)> = vec![(subdomain(1), "MX"), (subdomain(2), "A")];
    let seeded = create_batch(&router, &zone, &config_batch(&held)).await;
    assert_eq!(
        seeded.status, 200,
        "seeding the protections: expected 200, got {} with body {}",
        seeded.status, seeded.body
    );

    // Each row: the batch, the refusal it earns, and the failing entries it must name.
    struct Row {
        case: &'static str,
        delete: bool,
        pairs: Vec<(String, &'static str)>,
        status: u16,
        code: &'static str,
        /// `(RecordName, RecordType, Code, Message)` of every entry the refusal names.
        failed: Vec<(String, &'static str, (&'static str, &'static str))>,
    }

    let rows = vec![
        Row {
            case: "a create where one entry of two already exists",
            delete: false,
            pairs: vec![(subdomain(1), "MX"), (subdomain(9), "TXT")],
            status: 400,
            code: "InvalidResourceRecordSetProtectionBatch",
            failed: vec![(subdomain(1), "MX", ALREADY_EXISTS)],
        },
        Row {
            case: "a create where both entries already exist",
            delete: false,
            pairs: vec![(subdomain(1), "MX"), (subdomain(2), "A")],
            status: 409,
            code: "ProtectionAlreadyExists",
            failed: vec![
                (subdomain(1), "MX", ALREADY_EXISTS),
                (subdomain(2), "A", ALREADY_EXISTS),
            ],
        },
        Row {
            case: "a delete where one entry of two is not held",
            delete: true,
            pairs: vec![(subdomain(1), "MX"), (subdomain(9), "TXT")],
            status: 400,
            code: "InvalidResourceRecordSetProtectionBatch",
            failed: vec![(subdomain(9), "TXT", NOT_FOUND)],
        },
        Row {
            case: "a delete where neither entry is held",
            delete: true,
            pairs: vec![(subdomain(8), "AAAA"), (subdomain(9), "TXT")],
            status: 400,
            code: "InvalidResourceRecordSetProtectionBatch",
            failed: vec![
                (subdomain(8), "AAAA", NOT_FOUND),
                (subdomain(9), "TXT", NOT_FOUND),
            ],
        },
    ];

    for row in &rows {
        let body = if row.delete {
            key_batch(&row.pairs)
        } else {
            config_batch(&row.pairs)
        };
        let reply = if row.delete {
            delete_batch(&router, &zone, &body).await
        } else {
            create_batch(&router, &zone, &body).await
        };
        assert_refused(&reply, row.case, row.status, row.code);

        // The sentence: how many of the requested changes failed, and nothing else.
        let expected = format!(
            "{} of the requested RRSet protection changes failed",
            row.failed.len()
        );
        let got = message_of(&reply, row.case);
        assert_eq!(
            got, expected,
            "case {:?}: expected the message {expected:?}, got {got:?}",
            row.case
        );

        // One entry per failing entry, each naming its record and the fixed reason.
        //
        // The entries are read at `Errors/member/...` because that is where this emulator's
        // restXml ERROR renderer puts the items of a list reached from an error shape: it
        // bakes no `@xmlName` for them (vendor/smithy-macros), so a service crate cannot name
        // the element `ResourceRecordSetProtectionConfig`'s sibling `ProtectionError` the way
        // the model does for a list in an OUTPUT. What this suite pins is the contract a
        // client reads — the entries, their codes and their sentences — rather than that
        // element name, which the renderer owns.
        let names = reply.all("Errors/member/RecordName");
        let types = reply.all("Errors/member/RecordType");
        let codes = reply.all("Errors/member/Code");
        let messages = reply.all("Errors/member/Message");
        let reported: Vec<(String, String, String, String)> = names
            .iter()
            .zip(&types)
            .zip(&codes)
            .zip(&messages)
            .map(|(((name, rr_type), code), message)| {
                (
                    (*name).to_string(),
                    (*rr_type).to_string(),
                    (*code).to_string(),
                    (*message).to_string(),
                )
            })
            .collect();
        let want: Vec<(String, String, String, String)> = row
            .failed
            .iter()
            .map(|(name, rr_type, (code, message))| {
                (
                    name.clone(),
                    (*rr_type).to_string(),
                    (*code).to_string(),
                    (*message).to_string(),
                )
            })
            .collect();
        assert_eq!(
            reported, want,
            "case {:?}: the refusal must name each failing entry and its reason; body {}",
            row.case, reply.body
        );
    }

    // A refused batch changes nothing: the zone still holds exactly the two protections the
    // seeding created.
    let listed = call(
        &router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection"),
        "",
    )
    .await;
    assert_eq!(
        listed.all("ResourceRecordSetProtection/RecordName").len(),
        held.len(),
        "every refused batch must leave the zone's protections as they were; body {}",
        listed.body
    );
}

// ---------------------------------------------------------------------------
// The bounds the request document is held to
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_batch_outside_the_published_bounds_is_refused_from_the_document() {
    let router = router();
    let zone = create_zone_ok(&router, APEX, "batch-contract-bounds").await;

    // An EMPTY `Protections` element, in both the spellings a document can carry it in and on
    // both operations, is the incomplete document: the refusal names the element the schema
    // expects inside it.
    for (case, body, expected_element, delete) in [
        (
            "an empty create batch",
            "<Protections></Protections>".to_string(),
            "ResourceRecordSetProtectionConfig",
            false,
        ),
        (
            "a self-closed create batch",
            "<Protections/>".to_string(),
            "ResourceRecordSetProtectionConfig",
            false,
        ),
        (
            "an empty delete batch",
            "<Protections></Protections>".to_string(),
            "ResourceRecordSetProtectionKey",
            true,
        ),
        (
            "a self-closed delete batch",
            "<Protections/>".to_string(),
            "ResourceRecordSetProtectionKey",
            true,
        ),
    ] {
        let reply = if delete {
            delete_batch(&router, &zone, &body).await
        } else {
            create_batch(&router, &zone, &body).await
        };
        assert_refused(&reply, case, 400, INVALID_INPUT);
        let got = message_of(&reply, case);
        assert!(
            got.starts_with("Invalid XML ;")
                && got.contains("The content of element 'Protections' is not complete.")
                && got.contains(expected_element),
            "case {case:?}: the refusal must be the incomplete-document one naming \
             {expected_element}, got {got:?}"
        );
    }

    // A batch PAST the published maximum names that maximum and the count the request
    // carried; the maximum itself is served.
    let over: Vec<(String, &str)> = (0..=MAX_ENTRIES).map(|index| (subdomain(index), "A")).collect();
    for (case, delete) in [("a create of 101 entries", false), ("a delete of 101 entries", true)] {
        let body = if delete {
            key_batch(&over)
        } else {
            config_batch(&over)
        };
        let reply = if delete {
            delete_batch(&router, &zone, &body).await
        } else {
            create_batch(&router, &zone, &body).await
        };
        assert_refused(&reply, case, 400, INVALID_INPUT);
        let expected = format!(
            "A request may contain at most {MAX_ENTRIES} protections; {} were provided.",
            over.len()
        );
        let got = message_of(&reply, case);
        assert_eq!(
            got, expected,
            "case {case:?}: expected the message {expected:?}, got {got:?}"
        );
    }

    // The controls: one entry and the maximum are both served, and the delete of the same
    // batch takes them away again.
    for (case, pairs) in [
        ("one entry", over[..1].to_vec()),
        ("the published maximum", over[..MAX_ENTRIES].to_vec()),
    ] {
        let created = create_batch(&router, &zone, &config_batch(&pairs)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: a batch within the bounds is served, got {} with body {}",
            created.status, created.body
        );
        let removed = delete_batch(&router, &zone, &key_batch(&pairs)).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: the delete of that batch is served, got {} with body {}",
            removed.status, removed.body
        );
    }
}

// ---------------------------------------------------------------------------
// The page the listing serves, and where a token resumes it
// ---------------------------------------------------------------------------

/// Create `count` protections in `zone`, in batches of the published maximum.
async fn seed_protections(router: &MultiServiceRouter, zone: &str, count: usize) {
    let mut created = 0;
    while created < count {
        let batch: Vec<(String, &str)> = (created..(created + MAX_ENTRIES).min(count))
            .map(|index| (subdomain(index), "A"))
            .collect();
        let reply = create_batch(router, zone, &config_batch(&batch)).await;
        assert_eq!(
            reply.status, 200,
            "seeding protections {created}..: expected 200, got {} with body {}",
            reply.status, reply.body
        );
        created += batch.len();
    }
}

/// One page of the listing: the protections it carries and the token it hands back.
async fn page(router: &MultiServiceRouter, case: &str, zone: &str, query: &str) -> (Vec<String>, Option<String>) {
    let reply = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection{query}"),
        "",
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ListResourceRecordSetProtections, got {} with body {}",
        reply.status, reply.body
    );
    (
        reply
            .all("ResourceRecordSetProtection/RecordName")
            .into_iter()
            .map(str::to_string)
            .collect(),
        reply.first("NextToken").map(str::to_string),
    )
}

#[tokio::test]
async fn a_page_holds_at_most_the_documented_maximum_and_a_token_resumes_the_listing() {
    let router = router();
    let zone = create_zone_ok(&router, APEX, "batch-contract-paging").await;
    // One past the page cap, so every row below has a remainder to page into.
    let total = PAGE_CAP + 1;
    seed_protections(&router, &zone, total).await;

    // `MaxResults` absent, at the maximum and past it all serve the maximum; a value below it
    // is honoured; and each page hands back the token for the rest.
    for (case, query, expected) in [
        ("MaxResults absent", String::new(), PAGE_CAP),
        ("MaxResults at the maximum", format!("?maxresults={PAGE_CAP}"), PAGE_CAP),
        ("MaxResults past the maximum", format!("?maxresults={}", PAGE_CAP + 1), PAGE_CAP),
        ("MaxResults below the maximum", "?maxresults=7".to_string(), 7),
        ("the smallest page", "?maxresults=1".to_string(), 1),
    ] {
        let (first, token) = page(&router, case, &zone, &query).await;
        assert_eq!(
            first.len(),
            expected,
            "case {case:?}: expected a page of {expected} protections, got {}",
            first.len()
        );
        let token = token.unwrap_or_else(|| {
            panic!("case {case:?}: a page that left protections out must hand back a token")
        });
        // The token resumes where the page stopped, so the whole listing is the page plus
        // what the token's page carries.
        let (next, _) = page(&router, case, &zone, &format!("?nexttoken={token}")).await;
        assert_eq!(
            next.len(),
            (total - expected).min(PAGE_CAP),
            "case {case:?}: the token's page must carry the protections the first one left \
             out, got {}",
            next.len()
        );
        assert_eq!(
            next.first().map(String::as_str),
            Some(token.split(':').next().unwrap_or_default()),
            "case {case:?}: the token's page must begin at the protection the token names"
        );
    }

    // "If you specify NextToken, Route 53 ignores StartRecordName" and "If you specify
    // NextToken, Route 53 ignores StartRecordType": a request carrying both is the token's
    // page, not a refusal.
    let (whole, token) = page(&router, "the first page", &zone, "?maxresults=5").await;
    let token = token.expect("the first page leaves protections out");
    for (case, query) in [
        ("a token with a start name", format!("?nexttoken={token}&name={}", subdomain(0))),
        (
            "a token with a start name and type",
            format!("?nexttoken={token}&name={}&type=TXT", subdomain(0)),
        ),
        (
            "a token with a start name the listing is already past",
            format!("?nexttoken={token}&name={}", subdomain(total - 1)),
        ),
    ] {
        let (resumed, _) = page(&router, case, &zone, &query).await;
        assert_eq!(
            resumed.first().map(String::as_str),
            Some(token.split(':').next().unwrap_or_default()),
            "case {case:?}: the page must resume at the token and ignore the start position, \
             got {:?}",
            resumed.first()
        );
        assert!(
            !resumed.is_empty() && resumed[0] != whole[0],
            "case {case:?}: the token's page must not start the listing over, got {:?}",
            resumed.first()
        );
    }
}

// ---------------------------------------------------------------------------
// The interlock a protection puts on deleting the zone
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_zone_that_still_holds_a_protection_cannot_be_deleted() {
    // "You can't delete a hosted zone that has protections. To delete the hosted zone, first
    // delete all of its protections by using DeleteResourceRecordSetProtections." The rows
    // span what a zone can hold: a protection on a name that has no record set at all, one on
    // the zone apex, and several at once — and each zone is deleted once its protections are.
    let rows: Vec<(&str, Vec<(String, &str)>)> = vec![
        (
            "one protection on a name with no record set",
            vec![(subdomain(1), "A")],
        ),
        ("one protection on the zone apex", vec![(APEX.to_string(), "TXT")]),
        (
            "three protections at once",
            vec![(subdomain(2), "A"), (subdomain(3), "MX"), (subdomain(4), "TXT")],
        ),
    ];

    for (index, (case, pairs)) in rows.iter().enumerate() {
        let router = router();
        let zone = create_zone_ok(&router, APEX, &format!("batch-contract-zone-{index}")).await;
        let created = create_batch(&router, &zone, &config_batch(pairs)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: seeding the protections: expected 200, got {} with body {}",
            created.status, created.body
        );

        // Every protection but the last still holds the zone back, so the delete is refused
        // until none is left.
        for held in (1..=pairs.len()).rev() {
            let refused = call(&router, "DELETE", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
            assert_refused(&refused, case, 400, "HostedZoneInUse");
            let expected = format!(
                "Hosted Zone HostedZoneId:{zone} has resource record set protections. All \
                 resource record set protections need to be deleted \
                 (DeleteResourceRecordSetProtections) before deleting hosted zone."
            );
            let got = message_of(&refused, case);
            assert_eq!(
                got, expected,
                "case {case:?}: expected the message {expected:?}, got {got:?}"
            );

            // Both the zone and its protections survive the refusal.
            let read = call(&router, "GET", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the refused delete must leave the zone, got {} with body {}",
                read.status, read.body
            );
            let listed = call(
                &router,
                "GET",
                &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection"),
                "",
            )
            .await;
            assert_eq!(
                listed.all("ResourceRecordSetProtection/RecordName").len(),
                held,
                "case {case:?}: the refused delete must leave every protection; body {}",
                listed.body
            );

            // Lift one and go round again; the last turn leaves the zone with none.
            let removed = delete_batch(&router, &zone, &key_batch(&pairs[held - 1..held])).await;
            assert_eq!(
                removed.status, 200,
                "case {case:?}: expected 200 from DeleteResourceRecordSetProtections, got {} \
                 with body {}",
                removed.status, removed.body
            );
        }

        // With the protections gone the identical delete succeeds.
        let deleted = call(&router, "DELETE", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: once the protections are gone the delete is served, got {} with \
             body {}",
            deleted.status, deleted.body
        );
        let gone = call(&router, "GET", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: the deleted zone must be gone, got {} with body {}",
            gone.status, gone.body
        );
    }
}
