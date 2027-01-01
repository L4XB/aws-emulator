// SPDX-License-Identifier: CC0-1.0

//! What a record of an assume NAMES: the IAM identity the call acted on, and — for a mint
//! that continues a role chain — the transitive session tags it came in with.
//!
//! RULE 1: a record of a served call names the resources that call ACTS ON, which for this
//! service is the IAM identity its parameters address by ARN, typed by the kind that ARN
//! names. `Resource$ResourceName` is what a `LookupEvents` filter on `ResourceName` (or
//! `ResourceType`) selects a record by, so a client auditing "who assumed this role" reaches
//! these calls through the role, and reaches no call that names no identity.
//!
//! RULE 2: a mint that CONTINUES a role chain reports the transitive session tags it
//! INHERITED from the session that made the call, as `requestParameters.incomingTransitiveTags`
//! — a map of each inherited tag's key to its value. "If you used temporary credentials to
//! perform this operation, the new session inherits any transitive session tags from the
//! calling session" (`AssumeRoleRequest$Tags`) and "if you set a tag key as transitive, the
//! corresponding key and value passes to subsequent sessions in a role chain"
//! (`AssumeRoleRequest$TransitiveTagKeys`), so that set is a fact about the CALLING session:
//! no member of the request carries it, and the record is the only place a reader of event
//! history learns it. A call whose credential carries no transitive tag — a long-term key, or
//! a session that marked no key transitive — reports no such member at all.
//!
//! The table spans what the rules generalise over: which role each assume named (so the
//! records are told apart by the identity they name), how far down a chain a session is (a
//! first hop, a hop chained off it, and a hop chained off THAT one), whether the caller is a
//! session or a long-term key, whether a session tag was marked transitive, and a REPORTING
//! call that addresses no identity at all.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator serves
//! with; the records are read back out of the SHARED log in the engine the service was built
//! from — the one store CloudTrail's `LookupEvents` reads, whose own filtering by
//! `ResourceName` and `ResourceType` is pinned by that service's own suites.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::session_audit_records::{at, records_of};
use super::sts_sessions::{call, emulator, seed_role, trust_policy, emulator_account, LONG_TERM_KEY};

/// The session tag the first hop marks TRANSITIVE, which every later hop of the chain
/// therefore comes in with.
const CARRIED_KEY: &str = "project";
const CARRIED_VALUE: &str = "simparity";

/// The session tag the first hop does NOT mark transitive, which no later hop comes in with.
const KEPT_KEY: &str = "team";
const KEPT_VALUE: &str = "core";

/// The type CloudFormation names an IAM role by, which is what a record of an assume types
/// the role it acted on as.
const ROLE_TYPE: &str = "AWS::IAM::Role";

/// One assume, answering the access key id of the session it minted.
async fn assume(
    router: &MultiServiceRouter,
    caller_key: &str,
    role_arn: &str,
    session_name: &str,
    extra: &[(&str, &str)],
) -> String {
    let mut params = vec![
        ("RoleArn", role_arn.to_string()),
        ("RoleSessionName", session_name.to_string()),
    ];
    for (name, value) in extra {
        params.push((name, (*value).to_string()));
    }
    let (status, body) = call(router, caller_key, "AssumeRole", &params).await;
    assert_eq!(
        status, 200,
        "setup: AssumeRole({session_name:?}) must succeed, got {status}: {body}"
    );
    super::sts_sessions::element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("setup: AssumeRole({session_name:?}) answers an AccessKeyId"))
}

/// The record of the assume that named `session_name`.
fn record_naming(records: &[Value], session_name: &str) -> Value {
    records
        .iter()
        .find(|record| {
            at(record, "/requestParameters/roleSessionName").as_deref() == Some(session_name)
        })
        .unwrap_or_else(|| panic!("no AssumeRole record for session {session_name:?}: {records:?}"))
        .clone()
}

/// The resource entry a record carries for the role `role_arn`.
fn role_resource(role_arn: &str) -> Value {
    json!([{
        "accountId": emulator_account(),
        "type": ROLE_TYPE,
        "ARN": role_arn,
    }])
}

#[tokio::test]
async fn a_record_names_the_role_assumed_and_the_tags_the_chain_carried_in() {
    let (router, engine) = emulator();
    let trust = trust_policy(&["sts:AssumeRole", "sts:TagSession", "sts:SetSourceIdentity"]);
    let (first, _) = seed_role(
        &engine,
        "AROASEEDEDFIRSTROLE1",
        "chain-first",
        "/",
        Some(&trust),
        Some(43_200),
    );
    let (second, _) = seed_role(
        &engine,
        "AROASEEDEDSECONDROL1",
        "chain-second",
        "/",
        Some(&trust),
        Some(43_200),
    );

    // The chain: a first hop carrying one transitive and one non-transitive tag, a hop
    // chained off it onto the OTHER role, a further hop chained off THAT one back onto the
    // first role, and a control assume made with the long-term key — which belongs to no
    // session and so comes in with nothing.
    let identified = assume(
        &router,
        LONG_TERM_KEY,
        &first,
        "identified",
        &[
            ("Tags.member.1.Key", CARRIED_KEY),
            ("Tags.member.1.Value", CARRIED_VALUE),
            ("Tags.member.2.Key", KEPT_KEY),
            ("Tags.member.2.Value", KEPT_VALUE),
            ("TransitiveTagKeys.member.1", CARRIED_KEY),
        ],
    )
    .await;
    let chained = assume(&router, &identified, &second, "chained", &[]).await;
    let _rechained = assume(&router, &chained, &first, "rechained", &[]).await;
    let _control = assume(&router, LONG_TERM_KEY, &second, "control", &[]).await;
    let (status, reported) = call(&router, LONG_TERM_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "setup: GetCallerIdentity must succeed, got {status}: {reported}"
    );

    let assumes = records_of(&engine, "AssumeRole");
    assert_eq!(
        assumes.len(),
        4,
        "four assumes were served, got {assumes:?}"
    );
    // (case, the session, the role its assume named, the tags it came in with)
    for (case, session_name, role_arn, incoming) in [
        (
            "the first hop, made with a long-term key",
            "identified",
            first.as_str(),
            None,
        ),
        (
            "the hop chained off it, onto the other role",
            "chained",
            second.as_str(),
            Some(json!({ CARRIED_KEY: CARRIED_VALUE })),
        ),
        (
            "the hop chained off that one, back onto the first role",
            "rechained",
            first.as_str(),
            Some(json!({ CARRIED_KEY: CARRIED_VALUE })),
        ),
        (
            "the control, which chains nothing",
            "control",
            second.as_str(),
            None,
        ),
    ] {
        let record = record_naming(&assumes, session_name);
        assert_eq!(
            record.get("resources"),
            Some(&role_resource(role_arn)),
            "case {case:?}: the record names the role the session was assumed of, got {record}"
        );
        assert_eq!(
            record.pointer("/requestParameters/incomingTransitiveTags"),
            incoming.as_ref(),
            "case {case:?}: expected incomingTransitiveTags {incoming:?}, got {record}"
        );
    }

    // A call that addresses no IAM identity names no resource, so no resource lookup reaches
    // it: the member is absent rather than an empty list.
    let reads = records_of(&engine, "GetCallerIdentity");
    assert_eq!(reads.len(), 1, "one read was served, got {reads:?}");
    assert_eq!(
        reads[0].get("resources"),
        None,
        "a call naming no identity names no resource, got {}",
        reads[0]
    );

    // The tag that was NOT marked transitive is carried into nothing: it is on the record of
    // the hop that SET it, and in no later hop's record at all.
    let setting = record_naming(&assumes, "identified");
    assert_eq!(
        setting.pointer("/requestParameters/tags"),
        Some(&json!([
            { "key": CARRIED_KEY, "value": CARRIED_VALUE },
            { "key": KEPT_KEY, "value": KEPT_VALUE },
        ])),
        "the first hop's record lists the tags it set, got {setting}"
    );
    for session_name in ["chained", "rechained", "control"] {
        let record = record_naming(&assumes, session_name);
        assert!(
            !record.to_string().contains(KEPT_VALUE),
            "session {session_name:?}: a tag no key marked transitive is carried into no hop, \
             got {record}"
        );
    }
}
