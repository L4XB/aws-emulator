// SPDX-License-Identifier: CC0-1.0

//! The REMEDIATION path a record-set protection puts in front of deleting its hosted zone,
//! driven end to end.
//!
//! THE RULE: while a hosted zone holds any resource-record-set protection, `DeleteHostedZone`
//! is refused (400, `HostedZoneInUse`, the sentence naming the zone the request addressed) and
//! changes NOTHING — "You can't delete a hosted zone that has protections. To delete the hosted
//! zone, first delete all of its protections by using `DeleteResourceRecordSetProtections`"
//! (`CreateResourceRecordSetProtections`). Because the refusal leaves the zone, its protections
//! and its record sets exactly as they were, every step of the path the sentence points at
//! stays reachable on the SAME zone: the protections delete, the listing reports none, a repeat
//! delete is the per-entry batch refusal, the change the protection used to reject now applies,
//! the record sets come out, and only then does the zone itself delete.
//!
//! The sibling suites pin the refusal and the batch envelopes one operation at a time
//! ([`crate::record_set_protection_batch_contract`], [`crate::record_set_protections`]); what is
//! pinned HERE is that the refusal is non-destructive, so the whole documented sequence after it
//! is served rather than answered against a zone the refused call had already taken.
//!
//! The rows differ along what the rule generalises over: how many protections the zone holds,
//! whether the protected name is the zone apex or a subdomain, which record type is protected,
//! and which change action writes the formerly protected record set once the protection is
//! lifted. Every row drives real HTTP requests through the router over the harness this test
//! binary shares ([`crate::hosted_zone_records`]).

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_features_envelope::canonical_name;
use crate::hosted_zone_records::{
    call, change_batch_body, change_element, create_zone_ok, router, RecordRow, Reply,
};

/// The apex of the zone every row below builds its lifecycle on.
const APEX: &str = "lifecycle.example.com";

/// The refusal a zone that still holds a protection answers a delete with.
const IN_USE: (u16, &str) = (400, "HostedZoneInUse");

/// The refusal a batch with failing entries answers with.
const BATCH_REFUSAL: (u16, &str) = (400, "InvalidResourceRecordSetProtectionBatch");

/// The `ProtectionError$Code` and `$Message` of an entry the zone holds no protection for.
const NOT_FOUND: (&str, &str) = ("ProtectionNotFound", "No protection exists for this record");

/// "PENDING — … the initial status of all change batch requests" (`GetChange`).
const PENDING: &str = "PENDING";

/// One lifecycle: the protections the zone is given, the record set written once they are
/// lifted, and the action that writes it.
struct Row {
    case: &'static str,
    /// The (name, type) pairs protected. The FIRST pair is the one `record` names, so the
    /// change below is the one the protection rejects and then serves.
    protections: &'static [(&'static str, &'static str)],
    record: RecordRow,
    action: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "one protection on the zone apex, the set then created",
        protections: &[(APEX, "A")],
        record: RecordRow {
            name: APEX,
            rr_type: "A",
            ttl: 300,
            values: &["192.0.2.1"],
        },
        action: "CREATE",
    },
    Row {
        case: "one protection on a subdomain, the set then upserted",
        protections: &[("www.lifecycle.example.com", "A")],
        record: RecordRow {
            name: "www.lifecycle.example.com",
            rr_type: "A",
            ttl: 60,
            values: &["192.0.2.10", "192.0.2.11"],
        },
        action: "UPSERT",
    },
    Row {
        case: "three protections at once, the protected TXT set then created",
        protections: &[
            ("txt.lifecycle.example.com", "TXT"),
            ("mail.lifecycle.example.com", "MX"),
            ("api.eu.lifecycle.example.com", "AAAA"),
        ],
        record: RecordRow {
            name: "txt.lifecycle.example.com",
            rr_type: "TXT",
            ttl: 900,
            values: &["\"pinned by the platform team\""],
        },
        action: "CREATE",
    },
];

/// The `<Protections>` element of a create batch.
fn config_batch(pairs: &[(&str, &str)]) -> String {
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

/// The `<Protections>` element of a delete batch.
fn key_batch(pairs: &[(&str, &str)]) -> String {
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

/// `CreateResourceRecordSetProtections` for one batch of pairs.
async fn create_protections(
    router: &MultiServiceRouter,
    zone: &str,
    pairs: &[(&str, &str)],
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection"),
        &format!(
            "<CreateResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">{}\
             </CreateResourceRecordSetProtectionsRequest>",
            config_batch(pairs)
        ),
    )
    .await
}

/// `DeleteResourceRecordSetProtections` for one batch of pairs.
async fn delete_protections(
    router: &MultiServiceRouter,
    zone: &str,
    pairs: &[(&str, &str)],
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection/delete"),
        &format!(
            "<DeleteResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">{}\
             </DeleteResourceRecordSetProtectionsRequest>",
            key_batch(pairs)
        ),
    )
    .await
}

/// `ListResourceRecordSetProtections` for one zone.
async fn list_protections(router: &MultiServiceRouter, zone: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection"),
        "",
    )
    .await
}

/// `ChangeResourceRecordSets` carrying one change over one record set.
async fn submit_change(
    router: &MultiServiceRouter,
    zone: &str,
    action: &str,
    record: &RecordRow,
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone}/rrset"),
        &change_batch_body(&change_element(action, record), None),
    )
    .await
}

/// Assert a reply's status and wire error code together.
fn assert_refused(reply: &Reply, case: &str, step: &str, expected: (u16, &str)) {
    assert_eq!(
        (reply.status, reply.error_code()),
        expected,
        "case {case:?} at {step}: expected {} {}, got {} {:?}; body {}",
        expected.0,
        expected.1,
        reply.status,
        reply.error_code(),
        reply.body
    );
}

/// Assert a reply was served with `expected`.
fn assert_served(reply: &Reply, case: &str, step: &str, expected: u16) {
    assert_eq!(
        reply.status, expected,
        "case {case:?} at {step}: expected {expected}, got {} with body {}",
        reply.status, reply.body
    );
}

#[tokio::test]
async fn a_protection_refuses_the_zone_delete_without_changing_anything_it_holds() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // A router per row, so one row's zone cannot be read by the next.
        let router = router();
        let zone = create_zone_ok(&router, APEX, &format!("lifecycle-{index}")).await;

        let created = create_protections(&router, &zone, row.protections).await;
        assert_served(&created, case, "CreateResourceRecordSetProtections", 200);

        // The protection rejects the change the row will later make: that is the state the
        // refused delete has to leave standing.
        let rejected = submit_change(&router, &zone, row.action, &row.record).await;
        assert_refused(&rejected, case, "the protected change", (400, "InvalidChangeBatch"));

        // The delete is refused, naming the zone the request addressed.
        let refused = call(&router, "DELETE", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
        assert_refused(&refused, case, "DeleteHostedZone", IN_USE);
        let expected_message = format!(
            "Hosted Zone HostedZoneId:{zone} has resource record set protections. All resource \
             record set protections need to be deleted (DeleteResourceRecordSetProtections) \
             before deleting hosted zone."
        );
        let got_message = refused.first("Error/Message").unwrap_or_default();
        assert_eq!(
            got_message, expected_message,
            "case {case:?}: expected the message {expected_message:?}, got {got_message:?}"
        );
        // A refusal is not a change: the refused delete submits none.
        assert_eq!(
            refused.first("ChangeInfo/Id"),
            None,
            "case {case:?}: a refused delete reports no ChangeInfo, got {:?}; body {}",
            refused.first("ChangeInfo/Id"),
            refused.body
        );

        // Nothing it holds moved: the zone still reads, and it still holds every protection.
        let read = call(&router, "GET", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
        assert_served(&read, case, "GetHostedZone after the refusal", 200);
        assert_eq!(
            read.first("HostedZone/Name").map(str::to_string),
            Some(canonical_name(APEX)),
            "case {case:?}: the refused delete leaves the zone it refused to delete; body {}",
            read.body
        );
        let listed = list_protections(&router, &zone).await;
        assert_served(&listed, case, "ListResourceRecordSetProtections", 200);
        let held: Vec<&str> = listed.all("ResourceRecordSetProtection/RecordName");
        let mut expected_held: Vec<String> = row
            .protections
            .iter()
            .map(|(name, _)| canonical_name(name))
            .collect();
        expected_held.sort();
        let mut got_held: Vec<String> = held.iter().map(|name| (*name).to_string()).collect();
        got_held.sort();
        assert_eq!(
            got_held, expected_held,
            "case {case:?}: the refused delete leaves every protection, expected \
             {expected_held:?}, got {got_held:?}; body {}",
            listed.body
        );
        // And the change the protection rejects is still rejected, by the same protection.
        let still_rejected = submit_change(&router, &zone, row.action, &row.record).await;
        assert_refused(
            &still_rejected,
            case,
            "the protected change after the refusal",
            (400, "InvalidChangeBatch"),
        );
    }
}

#[tokio::test]
async fn the_documented_remediation_path_is_served_after_the_refused_delete() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = router();
        let zone = create_zone_ok(&router, APEX, &format!("remediation-{index}")).await;

        let created = create_protections(&router, &zone, row.protections).await;
        assert_served(&created, case, "CreateResourceRecordSetProtections", 200);
        let refused = call(&router, "DELETE", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
        assert_refused(&refused, case, "DeleteHostedZone", IN_USE);

        // Step one of the sentence the refusal points at: lift the protections.
        let lifted = delete_protections(&router, &zone, row.protections).await;
        assert_served(&lifted, case, "DeleteResourceRecordSetProtections", 200);

        // The listing is a listing of NONE, not a not-found: the zone is still there to read.
        let listed = list_protections(&router, &zone).await;
        assert_served(&listed, case, "ListResourceRecordSetProtections", 200);
        assert_eq!(
            listed.all("ResourceRecordSetProtection/RecordName"),
            Vec::<&str>::new(),
            "case {case:?}: every protection is gone; body {}",
            listed.body
        );
        assert!(
            listed.body.contains("ResourceRecordSetProtections"),
            "case {case:?}: the listing still reports its container element; body {}",
            listed.body
        );

        // Lifting them again is the per-entry batch refusal, one entry per pair asked for.
        let again = delete_protections(&router, &zone, row.protections).await;
        assert_refused(&again, case, "the repeated delete", BATCH_REFUSAL);
        let expected_message = format!(
            "{} of the requested RRSet protection changes failed",
            row.protections.len()
        );
        let got_message = again.first("Error/Message").unwrap_or_default();
        assert_eq!(
            got_message, expected_message,
            "case {case:?}: expected the message {expected_message:?}, got {got_message:?}"
        );
        assert_eq!(
            again.all("Errors/ProtectionError/RecordName"),
            row.protections
                .iter()
                .map(|(name, _)| canonical_name(name))
                .collect::<Vec<_>>(),
            "case {case:?}: the refusal names every entry it failed on; body {}",
            again.body
        );
        assert_eq!(
            again.all("Errors/ProtectionError/Code"),
            vec![NOT_FOUND.0; row.protections.len()],
            "case {case:?}: an entry the zone holds no protection for fails as {}; body {}",
            NOT_FOUND.0,
            again.body
        );
        assert_eq!(
            again.all("Errors/ProtectionError/Message"),
            vec![NOT_FOUND.1; row.protections.len()],
            "case {case:?}: each failing entry carries its reason; body {}",
            again.body
        );

        // The change the protection rejected now applies, and is accepted in the initial
        // status every change batch is accepted in.
        let applied = submit_change(&router, &zone, row.action, &row.record).await;
        assert_served(&applied, case, "the formerly protected change", 200);
        assert_eq!(
            applied.first("ChangeInfo/Status"),
            Some(PENDING),
            "case {case:?}: an accepted change is {PENDING}, got {:?}; body {}",
            applied.first("ChangeInfo/Status"),
            applied.body
        );
        assert!(
            applied
                .first("ChangeInfo/Id")
                .is_some_and(|id| !id.is_empty()),
            "case {case:?}: an accepted change carries its id; body {}",
            applied.body
        );
        assert!(
            applied.first("ChangeInfo/SubmittedAt").is_some(),
            "case {case:?}: an accepted change carries when it was submitted; body {}",
            applied.body
        );
        // The record set the change wrote is in the zone.
        let records = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzone/{zone}/rrset"),
            "",
        )
        .await;
        assert_served(&records, case, "ListResourceRecordSets", 200);
        assert!(
            records
                .all("ResourceRecordSet/Name")
                .contains(&canonical_name(row.record.name).as_str()),
            "case {case:?}: the written record set is in the zone; body {}",
            records.body
        );

        // Teardown: the records come out, and only then does the zone itself.
        let removed = submit_change(&router, &zone, "DELETE", &row.record).await;
        assert_served(&removed, case, "the teardown record deletion", 200);
        let deleted = call(&router, "DELETE", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
        assert_served(&deleted, case, "the teardown DeleteHostedZone", 200);
        assert_eq!(
            deleted.first("ChangeInfo/Status"),
            Some(PENDING),
            "case {case:?}: the accepted delete is {PENDING}, got {:?}; body {}",
            deleted.first("ChangeInfo/Status"),
            deleted.body
        );
        let gone = call(&router, "GET", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
        assert_refused(&gone, case, "the read after the delete", (404, "NoSuchHostedZone"));
    }
}
