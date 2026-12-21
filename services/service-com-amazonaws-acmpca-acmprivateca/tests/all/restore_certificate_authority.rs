// SPDX-License-Identifier: CC0-1.0

//! Deleting a private CA and restoring it, driven over the wire through the same router
//! the emulator boots.
//!
//! The rules under test:
//!
//! * `DeleteCertificateAuthority` moves a CA that is in a deletable status to DELETED and
//!   assigns it the restoration period the request asked for (30 days by default), except
//!   for a CA deleted in CREATING or FAILED, which gets none.
//! * `RestoreCertificateAuthority` undoes a pending deletion: a CA still inside its
//!   restoration period goes back to the status it held before the delete and stops
//!   reporting a restoration window; a CA with no pending deletion is left exactly as it
//!   is and the call still succeeds; a CA deleted with no assigned restoration period
//!   cannot be restored; a CA whose restoration period has run out is permanently deleted
//!   and so is found by nobody.
//! * A CA waiting out that restoration period takes no write to what it holds: every such
//!   write is refused with `InvalidStateException` and the restore sentence, so the restore
//!   hands the CA back with everything it carried when it was deleted. The last section of
//!   this file tables that rule over every write of this crate that a soft-deleted CA
//!   refuses, each with the holding it writes.
//!
//! The statuses no implemented operation moves a CA into (EXPIRED, FAILED, and a CREATING
//! CA that has not settled yet) are seeded straight into the store the handlers share;
//! every assertion then goes over the wire.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::ops::types::CERTIFICATE_AUTHORITY_STATUS_VALUES;
use service_com_amazonaws_acmpca_acmprivateca::state::{
    CertificateAuthorityRecord, DEFAULT_PERMANENT_DELETION_TIME_IN_DAYS, ONE_DAY,
    POLICY_ALLOWED_ACTIONS, STATUS_ACTIVE, STATUS_CREATING, STATUS_DELETED, STATUS_DISABLED,
    STATUS_EXPIRED, STATUS_PENDING_CERTIFICATE, USAGE_MODE_SERVICE_AFFILIATED,
};

use crate::private_ca_lifecycle::{
    active_ca, root_ca_request, string, wait_for_the_clock, Emulator, ACCOUNT, REGION,
};
use crate::resource_policy::error_message;

/// How far a reported `RestorableUntil` may sit from the instant this test computes, in
/// seconds: the window is assigned from the server's clock, not the test's.
const CLOCK_SLACK_SECONDS: f64 = 300.0;

/// Create a CA and let its creation settle, so it sits in `PENDING_CERTIFICATE`.
async fn pending_ca(emulator: &Emulator, common_name: &str) -> String {
    let created = emulator
        .ok(
            common_name,
            "CreateCertificateAuthority",
            &root_ca_request(common_name),
        )
        .await;
    let arn = string(&created, "CertificateAuthorityArn", common_name);
    wait_for_the_clock();
    arn
}

/// Edit the stored record of `arn` the way an operation's handler would.
fn with_ca<R>(
    emulator: &Emulator,
    arn: &str,
    edit: impl FnOnce(&mut CertificateAuthorityRecord) -> R,
) -> R {
    let state = emulator.state();
    let mut state = state.lock();
    let record = state
        .certificate_authorities
        .get_mut(arn)
        .unwrap_or_else(|| panic!("the certificate authority {arn:?} is in the store"));
    edit(record)
}

/// Put `arn` into `status` with no pending deletion, pushing the CREATING ->
/// PENDING_CERTIFICATE transition the clock owes out of reach so the seeded status is the
/// one a reader observes.
fn set_status(emulator: &Emulator, arn: &str, status: &str) {
    with_ca(emulator, arn, |record| {
        record.status = status.to_string();
        record.settles_at = SystemTime::now() + ONE_DAY;
        record.status_before_deletion = None;
        record.restorable_until = None;
    });
}

/// Move the end of `arn`'s restoration period to `ago` before now, which is how a window
/// that has run out is reached without waiting days for it.
///
/// `pub(crate)` so a sibling suite that needs a CA whose window has closed reaches the ONE
/// edit for it rather than hand-rolling the store write again.
pub(crate) fn expire_restoration_period(emulator: &Emulator, arn: &str, ago: Duration) {
    with_ca(emulator, arn, |record| {
        record.restorable_until = Some(SystemTime::now() - ago);
    });
}

/// The `CertificateAuthority` structure `DescribeCertificateAuthority` reports.
async fn described(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let answer = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    answer["CertificateAuthority"].clone()
}

/// A numeric member (an awsJson1_1 timestamp is epoch seconds), or a panic naming the
/// case.
fn number(value: &Value, member: &str, case: &str) -> f64 {
    value
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: no numeric {member:?} in {value:?}"))
}

/// Now, in epoch seconds.
fn epoch_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64()
}

/// A delete, with the restoration period the request names (none means the default).
async fn delete(emulator: &Emulator, case: &str, arn: &str, days: Option<i32>) -> Value {
    let mut body = json!({"CertificateAuthorityArn": arn});
    if let Some(days) = days {
        body["PermanentDeletionTimeInDays"] = json!(days);
    }
    emulator
        .ok(case, "DeleteCertificateAuthority", &body)
        .await
}

/// A deleted CA inside its restoration period goes back to the status it held before the
/// delete, and stops reporting a restoration window.
///
/// The rows differ along the status the CA was deleted from and along the length of the
/// restoration period, including both published bounds of
/// `PermanentDeletionTimeInDays` ("anywhere from 7 to 30 days, with 30 being the
/// default") and a request that names none at all.
#[tokio::test]
async fn a_deleted_ca_is_restored_to_the_status_it_held_before_the_delete() {
    let emulator = Emulator::new();

    let rows: &[(&str, &str, Option<i32>, i32)] = &[
        (
            "waiting for its certificate, no period named",
            STATUS_PENDING_CERTIFICATE,
            None,
            DEFAULT_PERMANENT_DELETION_TIME_IN_DAYS,
        ),
        (
            "waiting for its certificate, the shortest period",
            STATUS_PENDING_CERTIFICATE,
            Some(7),
            7,
        ),
        (
            "waiting for its certificate, the longest period",
            STATUS_PENDING_CERTIFICATE,
            Some(30),
            30,
        ),
        ("disabled, a mid-range period", "DISABLED", Some(14), 14),
        ("expired, the shortest period", "EXPIRED", Some(7), 7),
    ];

    for (case, deleted_from, days, window_days) in rows {
        let arn = pending_ca(&emulator, &format!("restore-{case}")).await;
        if *deleted_from != STATUS_PENDING_CERTIFICATE {
            set_status(&emulator, &arn, deleted_from);
        }

        delete(&emulator, case, &arn, *days).await;

        let deleted = described(&emulator, case, &arn).await;
        assert_eq!(
            string(&deleted, "Status", case),
            STATUS_DELETED,
            "case {case:?}: a deleted CA reads DELETED, got {deleted:?}"
        );
        let restorable_until = number(&deleted, "RestorableUntil", case);
        let expected = epoch_now() + f64::from(window_days * 86_400);
        assert!(
            (restorable_until - expected).abs() < CLOCK_SLACK_SECONDS,
            "case {case:?}: expected a restoration window ending near {expected} \
             ({window_days} days out), got {restorable_until}"
        );

        emulator
            .ok(
                case,
                "RestoreCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
            )
            .await;

        let restored = described(&emulator, case, &arn).await;
        assert_eq!(
            &string(&restored, "Status", case),
            deleted_from,
            "case {case:?}: expected the restored CA to read {deleted_from}, got {restored:?}"
        );
        assert!(
            restored.get("RestorableUntil").is_none(),
            "case {case:?}: a restored CA is no longer deleted, so it reports no \
             RestorableUntil, got {restored:?}"
        );

        // And it is deletable again, from the status it was restored to.
        delete(&emulator, &format!("{case}: deleted again"), &arn, *days).await;
        let redeleted = described(&emulator, case, &arn).await;
        assert_eq!(
            string(&redeleted, "Status", case),
            STATUS_DELETED,
            "case {case:?}: a restored CA can be deleted again, got {redeleted:?}"
        );
    }
}

/// A restore of a CA with no pending deletion succeeds and changes nothing: there is no
/// deletion to undo, so neither the status nor the instant it last changed moves.
///
/// The rows are `CertificateAuthorityStatus`'s whole catalog
/// (`ops::types::CERTIFICATE_AUTHORITY_STATUS_VALUES`, the model's own member list) minus
/// DELETED, so a status added to the model cannot slip past this table.
#[tokio::test]
async fn a_restore_of_a_ca_with_no_pending_deletion_changes_nothing() {
    let emulator = Emulator::new();

    for status in CERTIFICATE_AUTHORITY_STATUS_VALUES
        .iter()
        .filter(|status| **status != STATUS_DELETED)
    {
        let case = format!("a CA in {status}");
        let arn = pending_ca(&emulator, &format!("no-op-{status}")).await;
        set_status(&emulator, &arn, status);

        let before = described(&emulator, &case, &arn).await;
        emulator
            .ok(
                &case,
                "RestoreCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
            )
            .await;
        let after = described(&emulator, &case, &arn).await;

        assert_eq!(
            &string(&after, "Status", &case),
            status,
            "case {case:?}: the status is untouched, got {after:?}"
        );
        assert_eq!(
            number(&after, "LastStateChangeAt", &case),
            number(&before, "LastStateChangeAt", &case),
            "case {case:?}: nothing changed state, so LastStateChangeAt stands still, got \
             {after:?}"
        );
        assert!(
            after.get("RestorableUntil").is_none(),
            "case {case:?}: a CA that was never deleted reports no RestorableUntil, got \
             {after:?}"
        );
    }

    // The same, for the two statuses an implemented operation reaches on its own: a CA
    // whose creation has not settled yet, and one that has taken its certificate.
    let created = emulator
        .ok(
            "a freshly created CA",
            "CreateCertificateAuthority",
            &root_ca_request("no-op-fresh"),
        )
        .await;
    let creating = string(&created, "CertificateAuthorityArn", "a freshly created CA");
    emulator
        .ok(
            "a freshly created CA",
            "RestoreCertificateAuthority",
            &json!({"CertificateAuthorityArn": creating}),
        )
        .await;
    let fresh = described(&emulator, "a freshly created CA", &creating).await;
    let fresh_status = string(&fresh, "Status", "a freshly created CA");
    assert!(
        fresh_status == STATUS_CREATING || fresh_status == STATUS_PENDING_CERTIFICATE,
        "case {:?}: a created CA is CREATING until the clock settles it, got {fresh_status:?}",
        "a freshly created CA"
    );

    let (active, _) = active_ca(&emulator, "no-op-active").await;
    emulator
        .ok(
            "an active CA",
            "RestoreCertificateAuthority",
            &json!({"CertificateAuthorityArn": active}),
        )
        .await;
    assert_eq!(
        string(
            &described(&emulator, "an active CA", &active).await,
            "Status",
            "an active CA"
        ),
        STATUS_ACTIVE,
        "case {:?}: an active CA stays active across a restore",
        "an active CA"
    );
}

/// "A private CA deleted in the CREATING or FAILED state has no assigned restoration
/// period and cannot be restored." (`DeleteCertificateAuthority` docs): the delete
/// succeeds, the CA reports no restoration window, and the restore is refused.
#[tokio::test]
async fn a_ca_deleted_with_no_assigned_restoration_period_cannot_be_restored() {
    let emulator = Emulator::new();

    for status in [STATUS_CREATING, "FAILED"] {
        let case = format!("deleted in {status}");
        let arn = pending_ca(&emulator, &format!("no-period-{status}")).await;
        set_status(&emulator, &arn, status);

        // The period the request names makes no difference: this CA is assigned none.
        delete(&emulator, &case, &arn, Some(7)).await;

        let deleted = described(&emulator, &case, &arn).await;
        assert_eq!(
            string(&deleted, "Status", &case),
            STATUS_DELETED,
            "case {case:?}: the CA is deleted, got {deleted:?}"
        );
        assert!(
            deleted.get("RestorableUntil").is_none(),
            "case {case:?}: no restoration period is assigned, so none is reported, got \
             {deleted:?}"
        );

        emulator
            .refused(
                &case,
                "RestoreCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
                "InvalidStateException",
            )
            .await;

        let after = described(&emulator, &case, &arn).await;
        assert_eq!(
            string(&after, "Status", &case),
            STATUS_DELETED,
            "case {case:?}: the refused restore leaves the CA deleted, got {after:?}"
        );
    }
}

/// "You cannot restore a CA after the restoration period has ended"
/// (`RestoreCertificateAuthority` docs): past that instant the CA is permanently deleted,
/// so it is found by nobody — not by a restore and not by a read.
///
/// The rows walk the far side of the window: just past it, and well past it.
#[tokio::test]
async fn a_deleted_ca_past_its_restoration_period_is_gone_for_good() {
    let emulator = Emulator::new();

    let rows: &[(&str, Duration)] = &[
        ("the window ended a second ago", Duration::from_secs(1)),
        ("the window ended a day ago", ONE_DAY),
        (
            "the whole default window has run out",
            ONE_DAY * DEFAULT_PERMANENT_DELETION_TIME_IN_DAYS.unsigned_abs(),
        ),
    ];

    for (case, ago) in rows {
        let arn = pending_ca(&emulator, &format!("expired-{}", ago.as_secs())).await;
        delete(&emulator, case, &arn, Some(7)).await;
        expire_restoration_period(&emulator, &arn, *ago);

        emulator
            .refused(
                case,
                "RestoreCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
                "ResourceNotFoundException",
            )
            .await;

        // Permanently deleted, not merely unrestorable: the CA is gone for every reader.
        emulator
            .refused(
                &format!("{case}: and then described"),
                "DescribeCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
                "ResourceNotFoundException",
            )
            .await;
    }
}

// --- what the restoration window holds --------------------------------------------------

/// What Amazon Web Services Private CA answers a write to what a soft-deleted CA holds,
/// spelled out here rather than read off the service's own constant so a re-authored
/// sentence fails this suite.
const DELETED_STATE_MESSAGE: &str =
    "The certificate authority is in the DELETED state and must be restored to complete \
     this action.";

/// The service affiliation the CAs below are created with, which is what gives the
/// association pair somebody to authorize ("associates an Amazon Web Services resource with
/// a service-affiliated private certificate authority (CA), authorizing the affiliated
/// Amazon Web Services service to use the CA to issue certificates for that resource",
/// `CreateCertificateAuthorityAssociation` docs).
const AFFILIATION_CODE: &str = "ACM";

/// The tag every CA below is given while it is live, so a refused tag write is observably a
/// write that did not happen.
const SEEDED_TAG: (&str, &str) = ("owner", "platform");

/// The tag a `TagCertificateAuthority` adds once the CA is restored.
const ADDED_TAG: (&str, &str) = ("stage", "restored");

/// "At this time, the only valid principal is acm.amazonaws.com"
/// (`CreatePermissionRequest$Principal`).
const PRINCIPAL: &str = "acm.amazonaws.com";

/// Every `ActionType` member the model declares, which is what a grant for the renewals a
/// permission exists for names (`smithy_query(query="shape",shape="ActionType")`).
const RENEWAL_ACTIONS: [&str; 3] = ["IssueCertificate", "GetCertificate", "ListPermissions"];

/// An account other than the one this emulator presents, so a second grant for the same
/// principal is a different grant: a permission is keyed by the principal together with the
/// account that assigned it.
const ANOTHER_ACCOUNT: &str = "123456789012";

/// A one-statement resource policy of `arn` granting `action` to the account this emulator
/// presents — the smallest document `PutPolicy` attaches.
fn policy_granting(action: &str, arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "share",
            "Effect": "Allow",
            "Principal": {"AWS": ACCOUNT},
            "Action": format!("acm-pca:{action}"),
            "Resource": arn
        }]
    })
    .to_string()
}

/// The id the CA's ARN ends in, which names the resources below after the CA they belong
/// to: "a resource's certificates are issued by the ONE private CA its affiliated service
/// uses for it", so a resource already associated with another CA is a conflict rather than
/// a second association.
fn ca_id(ca_arn: &str) -> &str {
    ca_arn.split('/').next_back().unwrap_or(ca_arn)
}

/// The resource the CA at `ca_arn` is associated with while it is live.
fn seeded_resource(ca_arn: &str) -> String {
    format!(
        "arn:aws:acm:{REGION}:{ACCOUNT}:certificate/{}",
        ca_id(ca_arn)
    )
}

/// The resource a `CreateCertificateAuthorityAssociation` adds once the CA is restored: a
/// second resource, of another service, so the added association is a new one.
fn added_resource(ca_arn: &str) -> String {
    format!("arn:aws:es:{REGION}:{ACCOUNT}:domain/{}", ca_id(ca_arn))
}

/// What a private CA HOLDS beside its own configuration: its resource-based policy, its tag
/// set, its grant set and the resources it is associated with — the four things this
/// service's writes write to, each read back through the operation that reports it.
///
/// Every collection is kept sorted, so comparing two of these is about WHAT the CA holds
/// and not about the order a listing reports it in; each listing's own order is pinned by
/// that listing's suite.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Holdings {
    /// The policy as `GetPolicy` displays it, or none when the CA carries no policy at all.
    policy: Option<String>,
    /// Each tag as the (key, value) pair it is.
    tags: Vec<(String, String)>,
    /// Each grant by the pair that keys it: the principal, and the account that assigned it.
    grants: Vec<(String, String)>,
    /// The ARN of each associated resource.
    associations: Vec<String>,
}

/// A list member of a response, or an empty list when the response carries none.
fn list_of(answer: &Value, member: &str) -> Vec<Value> {
    answer
        .get(member)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// A string member, or the empty string when the response carries none.
fn optional_string(value: &Value, member: &str) -> String {
    value
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Everything the CA at `arn` holds, read back through the four operations that report it.
///
/// None of these four is a write, so each keeps working while the CA is soft-deleted — all
/// but the grant listing, which is answered about the CA's state because the grants are part
/// of what the restoration window holds ([`holdings_while_deleted`]).
async fn holdings(emulator: &Emulator, case: &str, arn: &str) -> Holdings {
    let listed = emulator
        .ok(case, "ListPermissions", &json!({"CertificateAuthorityArn": arn}))
        .await;
    let mut grants: Vec<(String, String)> = list_of(&listed, "Permissions")
        .iter()
        .map(|grant| {
            (
                string(grant, "Principal", case),
                optional_string(grant, "SourceAccount"),
            )
        })
        .collect();
    grants.sort();

    Holdings {
        grants,
        ..holdings_outside_the_grant_set(emulator, case, arn).await
    }
}

/// The same holdings but the grant set, which the caller supplies: what a CA reports through
/// the three reads that keep working whatever status it is in, with an empty grant set.
async fn holdings_outside_the_grant_set(
    emulator: &Emulator,
    case: &str,
    arn: &str,
) -> Holdings {
    let (status, answered) = emulator.call("GetPolicy", &json!({"ResourceArn": arn})).await;
    let policy = match status {
        200 => Some(string(&answered, "Policy", case)),
        400 => {
            let reported = optional_string(&answered, "__type");
            assert!(
                reported.contains("ResourceNotFoundException"),
                "case {case:?}: a CA carrying no policy has that policy reported as the \
                 absent resource, got {reported:?} ({answered:?})"
            );
            None
        }
        other => panic!("case {case:?}: GetPolicy answered {other} {answered:?}"),
    };

    let listed = emulator
        .ok(case, "ListTags", &json!({"CertificateAuthorityArn": arn}))
        .await;
    let mut tags: Vec<(String, String)> = list_of(&listed, "Tags")
        .iter()
        .map(|tag| (string(tag, "Key", case), optional_string(tag, "Value")))
        .collect();
    tags.sort();

    let listed = emulator
        .ok(
            case,
            "ListCertificateAuthorityAssociations",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let mut associations: Vec<String> = list_of(&listed, "Associations")
        .iter()
        .map(|association| string(association, "AssociatedResourceArn", case))
        .collect();
    associations.sort();

    Holdings {
        policy,
        tags,
        grants: Vec::new(),
        associations,
    }
}

/// What a CA holds once it has been given one of each thing it can hold.
fn seeded_holdings(arn: &str) -> Holdings {
    Holdings {
        policy: Some(policy_granting(POLICY_ALLOWED_ACTIONS[0], arn)),
        tags: vec![(SEEDED_TAG.0.to_string(), SEEDED_TAG.1.to_string())],
        grants: vec![(PRINCIPAL.to_string(), ACCOUNT.to_string())],
        associations: vec![seeded_resource(arn)],
    }
}

/// What a SOFT-DELETED CA still reports of its holdings: its policy, its tag set and the
/// resources it is associated with, read back through the same three reads, with its grant
/// set left empty.
///
/// The grant set is not among them: a deleted CA's grants are part of what the restoration
/// window holds, so the listing of them is refused for the CA's state with the restore
/// sentence, which this requires before reading the rest. What the CA still HOLDS in that set
/// is what the read after the restore shows.
async fn holdings_while_deleted(emulator: &Emulator, case: &str, arn: &str) -> Holdings {
    let answered = emulator
        .refused(
            case,
            "ListPermissions",
            &json!({"CertificateAuthorityArn": arn}),
            "InvalidStateException",
        )
        .await;
    let message = error_message(&answered, case);
    assert_eq!(
        message, DELETED_STATE_MESSAGE,
        "case {case:?}: expected the grant listing of a deleted CA to carry \
         {DELETED_STATE_MESSAGE:?}, got {message:?}"
    );
    Holdings {
        grants: Vec::new(),
        ..holdings_outside_the_grant_set(emulator, case, arn).await
    }
}

/// Give the live CA at `arn` one of each thing a private CA holds: a resource policy, a
/// tag, a grant and an associated resource.
async fn seed_holdings(emulator: &Emulator, case: &str, arn: &str) {
    emulator
        .ok(
            case,
            "PutPolicy",
            &json!({
                "ResourceArn": arn,
                "Policy": policy_granting(POLICY_ALLOWED_ACTIONS[0], arn),
            }),
        )
        .await;
    emulator
        .ok(
            case,
            "TagCertificateAuthority",
            &json!({
                "CertificateAuthorityArn": arn,
                "Tags": [{"Key": SEEDED_TAG.0, "Value": SEEDED_TAG.1}],
            }),
        )
        .await;
    emulator
        .ok(
            case,
            "CreatePermission",
            &json!({
                "CertificateAuthorityArn": arn,
                "Principal": PRINCIPAL,
                "Actions": RENEWAL_ACTIONS,
            }),
        )
        .await;
    emulator
        .ok(
            case,
            "CreateCertificateAuthorityAssociation",
            &json!({
                "CertificateAuthorityArn": arn,
                "AssociatedResourceArn": seeded_resource(arn),
            }),
        )
        .await;
}

/// A service-affiliated private CA created over the wire, named after `label`.
async fn affiliated_ca(emulator: &Emulator, case: &str, label: &str) -> String {
    let mut body = root_ca_request(label);
    body["UsageMode"] = json!(USAGE_MODE_SERVICE_AFFILIATED);
    body["ServiceAffiliation"] = json!({"ServiceAffiliationCode": AFFILIATION_CODE});
    let created = emulator
        .ok(case, "CreateCertificateAuthority", &body)
        .await;
    string(&created, "CertificateAuthorityArn", case)
}

/// One row of the table below: a write a soft-deleted CA refuses, and what that write does
/// to the CA's holdings once the restore makes it acceptable again.
struct DeletedWrite {
    /// The operation under test.
    write: &'static str,
    /// Its request body, for the CA whose ARN is handed in.
    request: fn(&str) -> Value,
    /// What the write does to the holdings it writes, once it is accepted.
    accepted: fn(&mut Holdings, &str),
    /// The status the row's CA is deleted from.
    deleted_from: &'static str,
    /// The restoration period the deletion asks for; none takes the default.
    window: Option<i32>,
}

/// While a private CA waits out its restoration window it takes no write that CHANGES what
/// it holds, so the restore hands it back with everything it carried when it was deleted.
///
/// The rows are every such write of this crate a soft-deleted CA refuses, which is BOTH
/// halves of each pair that writes one of three things a CA holds — its tag set, its grant
/// set and the resources it is associated with — beside the ATTACH of its resource policy, so
/// the removal of what the CA holds is under the rule exactly as the attach of it is. The
/// removal of the resource policy is not among them: `DeletePolicy` states no precondition on
/// the CA's status, and `tests/all/resource_policy_rules.rs` tables it over this same window.
/// The rows differ further along the status the CA is deleted from and the restoration period
/// the deletion opens (`PermanentDeletionTimeInDays` is `@range(7..30)`: both published
/// bounds, beside the absent member the 30-day default covers).
///
/// Each row shows the three things the rule asserts: the write is refused for the CA's
/// state with the restore sentence, it wrote nothing (all four holdings are as they were),
/// and after the restore the very same request is accepted and writes exactly what it says —
/// so the refusal was about the status and nothing else.
#[tokio::test]
async fn the_restoration_window_takes_no_write_to_what_the_deleted_ca_holds() {
    let emulator = Emulator::new();

    let rows: [DeletedWrite; 7] = [
        DeletedWrite {
            write: "PutPolicy",
            request: |arn| {
                json!({
                    "ResourceArn": arn,
                    "Policy": policy_granting(POLICY_ALLOWED_ACTIONS[1], arn),
                })
            },
            // "One policy per CA, so attaching replaces whatever was attached before."
            accepted: |held, arn| {
                held.policy = Some(policy_granting(POLICY_ALLOWED_ACTIONS[1], arn));
            },
            deleted_from: STATUS_PENDING_CERTIFICATE,
            window: None,
        },
        DeletedWrite {
            write: "TagCertificateAuthority",
            request: |arn| {
                json!({
                    "CertificateAuthorityArn": arn,
                    "Tags": [{"Key": ADDED_TAG.0, "Value": ADDED_TAG.1}],
                })
            },
            accepted: |held, _| {
                held.tags
                    .push((ADDED_TAG.0.to_string(), ADDED_TAG.1.to_string()));
                held.tags.sort();
            },
            deleted_from: STATUS_EXPIRED,
            window: Some(30),
        },
        DeletedWrite {
            write: "UntagCertificateAuthority",
            request: |arn| {
                json!({
                    "CertificateAuthorityArn": arn,
                    "Tags": [{"Key": SEEDED_TAG.0, "Value": SEEDED_TAG.1}],
                })
            },
            accepted: |held, _| held.tags.clear(),
            deleted_from: STATUS_PENDING_CERTIFICATE,
            window: Some(7),
        },
        DeletedWrite {
            write: "CreatePermission",
            request: |arn| {
                json!({
                    "CertificateAuthorityArn": arn,
                    "Principal": PRINCIPAL,
                    "SourceAccount": ANOTHER_ACCOUNT,
                    "Actions": RENEWAL_ACTIONS,
                })
            },
            accepted: |held, _| {
                held.grants
                    .push((PRINCIPAL.to_string(), ANOTHER_ACCOUNT.to_string()));
                held.grants.sort();
            },
            deleted_from: STATUS_DISABLED,
            window: Some(30),
        },
        DeletedWrite {
            write: "DeletePermission",
            request: |arn| {
                json!({
                    "CertificateAuthorityArn": arn,
                    "Principal": PRINCIPAL,
                })
            },
            accepted: |held, _| held.grants.clear(),
            deleted_from: STATUS_EXPIRED,
            window: None,
        },
        DeletedWrite {
            write: "CreateCertificateAuthorityAssociation",
            request: |arn| {
                json!({
                    "CertificateAuthorityArn": arn,
                    "AssociatedResourceArn": added_resource(arn),
                })
            },
            accepted: |held, arn| {
                held.associations.push(added_resource(arn));
                held.associations.sort();
            },
            deleted_from: STATUS_PENDING_CERTIFICATE,
            window: Some(30),
        },
        DeletedWrite {
            write: "DeleteCertificateAuthorityAssociation",
            request: |arn| {
                json!({
                    "CertificateAuthorityArn": arn,
                    "AssociatedResourceArn": seeded_resource(arn),
                })
            },
            accepted: |held, _| held.associations.clear(),
            deleted_from: STATUS_DISABLED,
            window: Some(7),
        },
    ];

    // Every CA is created first and then ONE wait settles the transition the clock owes them
    // all, so no row waits again. A row gets its own CA, so each refusal is observed on
    // holdings nothing else touched.
    let mut arns: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        arns.push(affiliated_ca(&emulator, row.write, &format!("held-{index}")).await);
    }
    wait_for_the_clock();

    for (row, arn) in rows.iter().zip(&arns) {
        let case = format!(
            "{} on a CA deleted from {} with {:?} days",
            row.write, row.deleted_from, row.window
        );
        let case = case.as_str();

        // Live, the CA is given one of each thing it can hold, and the four reads report
        // exactly that.
        seed_holdings(&emulator, case, arn).await;
        let held = holdings(&emulator, case, arn).await;
        assert_eq!(
            held,
            seeded_holdings(arn),
            "case {case:?}: the row needs a CA holding one of each thing, got {held:?}"
        );

        // The CA reaches the status the row deletes it from — PENDING_CERTIFICATE is where
        // the clock has already left it, the other two are reached through the store the
        // handlers read — and the deletion is the operation's own, so the restoration window
        // it opens is what makes the CA DELETED and still answerable.
        if row.deleted_from != STATUS_PENDING_CERTIFICATE {
            set_status(&emulator, arn, row.deleted_from);
        }
        delete(&emulator, case, arn, row.window).await;
        let deleted = described(&emulator, case, arn).await;
        assert_eq!(
            string(&deleted, "Status", case),
            STATUS_DELETED,
            "case {case:?}: the row needs a soft-deleted CA, got {deleted:?}"
        );

        // The write is refused for the CA's state, in the one sentence that refusal carries.
        let answered = emulator
            .refused(case, row.write, &(row.request)(arn), "InvalidStateException")
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            message, DELETED_STATE_MESSAGE,
            "case {case:?}: expected {DELETED_STATE_MESSAGE:?}, got {message:?}"
        );

        // And it wrote nothing: the CA still holds everything it was deleted with, as far as a
        // deleted CA reports it — its grant set is read back after the restore below.
        let after_refusal = holdings_while_deleted(&emulator, case, arn).await;
        assert_eq!(
            after_refusal,
            Holdings {
                grants: Vec::new(),
                ..held.clone()
            },
            "case {case:?}: a refused write must leave the CA as it was, got {after_refusal:?}"
        );

        // So the restore hands the CA back with all of it.
        emulator
            .ok(
                case,
                "RestoreCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
            )
            .await;
        let restored = described(&emulator, case, arn).await;
        assert_eq!(
            string(&restored, "Status", case),
            row.deleted_from,
            "case {case:?}: expected the restore to put the CA back into {}, got {restored:?}",
            row.deleted_from
        );
        let after_restore = holdings(&emulator, case, arn).await;
        assert_eq!(
            after_restore, held,
            "case {case:?}: expected the restored CA to hold what it was deleted with, got \
             {after_restore:?}"
        );

        // The refusal was about the status and nothing else: the same request goes through
        // now, and writes exactly what it says.
        emulator.ok(case, row.write, &(row.request)(arn)).await;
        let mut expected = held.clone();
        (row.accepted)(&mut expected, arn);
        let written = holdings(&emulator, case, arn).await;
        assert_eq!(
            written, expected,
            "case {case:?}: expected the accepted write to leave {expected:?}, got {written:?}"
        );
    }
}

// Deletion's own rules — which statuses it is allowed from, the window it opens and the
// refusal outside the modelled 7..30 range — are `DeleteCertificateAuthority`'s, and are
// covered by `tests/all/delete_certificate_authority.rs`. This file keeps to what a
// RESTORE does with the state a deletion left behind.
