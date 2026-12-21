// SPDX-License-Identifier: CC0-1.0

//! WHO may change a hosted zone's resource record sets, and protect them, driven end to end
//! over the real wire path (a restXml request through the multi-service router into the
//! mounted service), so what is asserted is what a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: a request that changes a hosted zone's resource record sets, or
//! creates, deletes or reports their protections, is authorized against the identity-based IAM
//! policies in force on the principal its credentials name — the action
//! `route53:<OperationName>`, the resource the HOSTED ZONE's own ARN
//! (`arn:aws:route53:::hostedzone/<id>`), and the condition context what the request's batch
//! materialises: the normalized record names it names, the record types it names and the
//! change actions it asks for. The decision is taken for the batch as a WHOLE and before
//! anything is read or written, so a batch carrying one entry the grant does not cover is
//! refused with `AccessDenied` (HTTP 403) and applies none of its entries.
//!
//! The role, its inline policy and the session live in the IAM and STS stores of the SAME
//! shared engine — the stores those services' own handlers write — so the documents under test
//! are the ones `iam:PutRolePolicy` stores and the principal a refusal blames is the one
//! `sts:GetCallerIdentity` answers for the key the request signed with.
//!
//! The tables span what the rule generalises over: the condition key a grant is scoped by
//! (record names, record types, change actions, and none at all), the spelling of the record
//! name a request carries (the grant's own and a mixed-case one), the batch (one entry the
//! grant covers, two where only one is covered, two where both are), the change action
//! (`CREATE`, `UPSERT`, `DELETE`), the zone the grant names (the one addressed and another of
//! the same account) and the operation (the change, both protection batches and the protection
//! listing).

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, call_as, change_batch_body, create_zone_ok, Reply};

/// The access key id of the assumed-role session every scoped row signs with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLEROUTE5301";

/// The role that session is assumed from, and the session's own name.
const ROLE: &str = "zone-record-writer";
const SESSION: &str = "zone-session";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The wire error code and status an authorization refusal carries. Route 53's model declares
/// the shape for no operation, so both are written out here rather than read off the service.
const ACCESS_DENIED: &str = "AccessDenied";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The apex of the zone the rows act in, and of the second zone a grant does NOT name.
const APEX: &str = "scoped.example.com";
const OTHER_APEX: &str = "elsewhere.example.com";

/// A router serving Route 53 beside the IAM and STS services over ONE shared engine, so the
/// policies and the session the cases seed are the ones those services hold.
///
/// Request authentication is off because these requests carry a credential id rather than a
/// real signature: what is under test is WHICH principal the key id speaks for, not the
/// signature over the bytes.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// The principal ARN the seeded session speaks for — what a refusal must name.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        ::engine::emulator_account_id()
    )
}

/// The ARN the account holds the role under, which is the identity whose policies an
/// assumed-role session's request is judged on.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE}", ::engine::emulator_account_id())
}

/// The ARN a hosted zone is identified by in a policy, written out here rather than read off
/// the service so the table pins the layout the model states
/// ("`aws:SourceArn: arn:aws:route53:::hostedzone/hosted zone ID`").
fn zone_arn(zone_id: &str) -> String {
    format!("arn:aws:route53:::hostedzone/{zone_id}")
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let account = ::engine::emulator_account_id();
    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the shared engine must carry IAM");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLEROUTE53ZONE1".to_string(),
            arn: role_arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    let vend = sts::NewSession {
        role_arn: Some(role_arn.clone()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn),
                account: account.to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the shared engine must carry STS");
    store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
        .expect("the session is recorded");
}

/// Put `document` in force on the role as its one inline policy, as `iam:PutRolePolicy` does.
fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: &Value) {
    let store = iam::service_state(&**engine).expect("the shared engine must carry IAM");
    let mut store = store.lock();
    let policies = store
        .role_inline_policies
        .entry(iam::name_key(ROLE))
        .or_default();
    policies.insert(
        iam::name_key("scoped"),
        iam::InlinePolicy {
            policy_name: "scoped".to_string(),
            policy_document: document.to_string(),
        },
    );
}

/// The emulator every row starts from: Route 53 beside IAM and STS, with the role and its
/// session recorded, `policy` in force on the role, and two hosted zones of the same account
/// created by the ACCOUNT's own credential (which no IAM policy bounds).
async fn given_zones(policy: &Value) -> (MultiServiceRouter, String, String) {
    let (router, engine) = emulator();
    given_session(&engine);
    let zone = create_zone_ok(&router, APEX, "scoped-zone").await;
    let other = create_zone_ok(&router, OTHER_APEX, "other-zone").await;
    // The policy is written with the zone ids the creates minted, so a row scoped to one zone
    // names the zone it addresses rather than a value written out here.
    let rendered: Value = serde_json::from_str(
        &policy
            .to_string()
            .replace("<zone>", &zone_arn(&zone))
            .replace("<other-zone>", &zone_arn(&other)),
    )
    .expect("the policy document is JSON");
    given_role_policy(&engine, &rendered);
    (router, zone, other)
}

/// A `<Change>` element over one record set, carrying `value` as its record data.
fn change_element(action: &str, name: &str, rr_type: &str, value: &str) -> String {
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name>\
         <Type>{rr_type}</Type><TTL>300</TTL><ResourceRecords>\
         <ResourceRecord><Value>{value}</Value></ResourceRecord>\
         </ResourceRecords></ResourceRecordSet></Change>"
    )
}

/// `ChangeResourceRecordSets` for a batch of `(action, name, type)` entries, signed with
/// `access_key_id`.
async fn submit_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    zone_id: &str,
    batch: &[(&str, &str, &str)],
) -> Reply {
    let changes: String = batch
        .iter()
        .map(|(action, name, rr_type)| change_element(action, name, rr_type, SUBMITTED_VALUE))
        .collect();
    call_as(
        router,
        access_key_id,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&changes, None),
    )
    .await
}

/// Everything the zone holds its record sets as, read back through `ListResourceRecordSets`
/// with the ACCOUNT's own credential — so what a refused call left behind is read by a caller
/// no policy bounds. The whole listing is the snapshot, record DATA included, so a change that
/// only rewrites a value a set already stands at still shows.
async fn record_sets(router: &MultiServiceRouter, zone_id: &str) -> String {
    let reply = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "listing the record sets of {zone_id}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
    reply.body
}

/// Assert `reply` is the authorization refusal, naming the principal the credential speaks
/// for, the action the request asked for and the zone it addressed.
fn assert_refused(case: &str, reply: &Reply, operation: &str, zone_id: &str) {
    assert_eq!(
        reply.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        ACCESS_DENIED,
        "case {case:?}: expected the {ACCESS_DENIED} code, got {}",
        reply.body
    );
    let action = format!("route53:{operation}");
    let expected = format!(
        "User: {} is not authorized to perform: {action} on resource: {} because no \
         identity-based policy allows the {action} action",
        session_arn(),
        zone_arn(zone_id)
    );
    assert_eq!(
        reply.first("Error/Message"),
        Some(expected.as_str()),
        "case {case:?}: expected IAM's refusal sentence, got {}",
        reply.body
    );
}

/// A grant of one action list over one zone ARN, under `condition` (none when it is null).
fn grant(actions: Value, resource: &str, condition: Value) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Action": actions,
        "Resource": resource,
    });
    if !condition.is_null() {
        statement["Condition"] = json!({"ForAllValues:StringEquals": condition});
    }
    json!({"Version": "2012-10-17", "Statement": [statement]})
}

// ---------------------------------------------------------------------------
// Rule 1: a change batch is judged as a whole, against the grant's conditions
// ---------------------------------------------------------------------------

/// One row of the change-batch table.
struct ChangeRow {
    case: &'static str,
    /// The condition the grant of `route53:ChangeResourceRecordSets` carries, or `Value::Null`
    /// for a grant with none.
    condition: fn() -> Value,
    /// The batch the session submits, as `(action, name, type)` entries.
    batch: &'static [(&'static str, &'static str, &'static str)],
    /// Whether the batch must be applied.
    accepted: bool,
}

/// The record set the rows that exercise `UPSERT` and `DELETE` act on, created by the account
/// before the session's own batch, so those actions name a set that already exists.
const EXISTING: (&str, &str, &str) = ("CREATE", "scoped.scoped.example.com", "TXT");

/// The record data the ACCOUNT's own seed writes, and the data the SESSION's batch writes —
/// different, so an `UPSERT` of a set the seed already created changes what the zone holds and
/// an applied batch is told apart from a refused one.
const SEEDED_VALUE: &str = "\"seeded by the account\"";
const SUBMITTED_VALUE: &str = "\"submitted by the session\"";

#[tokio::test]
async fn a_change_batch_is_authorized_as_a_whole_against_the_grant() {
    // The rows differ along the condition key the grant is scoped by, the spelling of the
    // name the request carries, the number of entries the batch names and the action each
    // asks for.
    let rows: &[ChangeRow] = &[
        ChangeRow {
            case: "the granted name, carried in mixed case",
            condition: || {
                json!({
                    "route53:ChangeResourceRecordSetsNormalizedRecordNames":
                        ["scoped.scoped.example.com"],
                    "route53:ChangeResourceRecordSetsRecordTypes": ["TXT"],
                })
            },
            batch: &[("CREATE", "Scoped.Scoped.Example.COM", "TXT")],
            accepted: true,
        },
        ChangeRow {
            case: "a batch that also names another record set",
            condition: || {
                json!({
                    "route53:ChangeResourceRecordSetsNormalizedRecordNames":
                        ["scoped.scoped.example.com"],
                    "route53:ChangeResourceRecordSetsRecordTypes": ["TXT"],
                })
            },
            batch: &[
                ("CREATE", "scoped.scoped.example.com", "TXT"),
                ("CREATE", "other.scoped.example.com", "TXT"),
            ],
            accepted: false,
        },
        ChangeRow {
            case: "a grant naming both record sets",
            condition: || {
                json!({
                    "route53:ChangeResourceRecordSetsNormalizedRecordNames":
                        ["scoped.scoped.example.com", "other.scoped.example.com"],
                    "route53:ChangeResourceRecordSetsRecordTypes": ["TXT"],
                })
            },
            batch: &[
                ("CREATE", "scoped.scoped.example.com", "TXT"),
                ("CREATE", "other.scoped.example.com", "TXT"),
            ],
            accepted: true,
        },
        ChangeRow {
            case: "a type the grant does not name",
            condition: || {
                json!({"route53:ChangeResourceRecordSetsRecordTypes": ["TXT"]})
            },
            batch: &[("CREATE", "a.scoped.example.com", "A")],
            accepted: false,
        },
        ChangeRow {
            case: "an upsert under a grant limited to creating",
            condition: || {
                json!({"route53:ChangeResourceRecordSetsActions": ["CREATE"]})
            },
            batch: &[("UPSERT", "scoped.scoped.example.com", "TXT")],
            accepted: false,
        },
        ChangeRow {
            case: "an upsert under a grant that adds it",
            condition: || {
                json!({"route53:ChangeResourceRecordSetsActions": ["CREATE", "UPSERT"]})
            },
            batch: &[("UPSERT", "scoped.scoped.example.com", "TXT")],
            accepted: true,
        },
        ChangeRow {
            case: "a delete under that same grant",
            condition: || {
                json!({"route53:ChangeResourceRecordSetsActions": ["CREATE", "UPSERT"]})
            },
            batch: &[("DELETE", "scoped.scoped.example.com", "TXT")],
            accepted: false,
        },
        ChangeRow {
            case: "a grant carrying no condition at all",
            condition: || Value::Null,
            batch: &[("CREATE", "any.scoped.example.com", "TXT")],
            accepted: true,
        },
    ];

    for row in rows {
        let policy = grant(
            json!("route53:ChangeResourceRecordSets"),
            "<zone>",
            (row.condition)(),
        );
        let (router, zone, _other) = given_zones(&policy).await;
        // A row whose batch UPSERTs or DELETEs names a record set that already exists, which
        // the ACCOUNT creates first — the gate is about the session's own call.
        let acts_on_existing = row.batch.iter().any(|(action, _, _)| *action != "CREATE");
        if acts_on_existing {
            let created = call(
                &router,
                "POST",
                &format!("/2013-04-01/hostedzone/{zone}/rrset"),
                &change_batch_body(
                    &change_element(EXISTING.0, EXISTING.1, EXISTING.2, SEEDED_VALUE),
                    None,
                ),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {:?}: the account's own create must be applied, got {} with body {}",
                row.case, created.status, created.body
            );
        }
        let before = record_sets(&router, &zone).await;
        let reply = submit_as(&router, SESSION_KEY_ID, &zone, row.batch).await;
        let after = record_sets(&router, &zone).await;
        if row.accepted {
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected the batch to be applied, got {} with body {}",
                row.case, reply.status, reply.body
            );
            assert_ne!(
                before, after,
                "case {:?}: an applied batch must change the zone's record sets",
                row.case
            );
        } else {
            assert_refused(row.case, &reply, "ChangeResourceRecordSets", &zone);
            assert_eq!(
                before, after,
                "case {:?}: a refused batch must apply nothing",
                row.case
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 2: the resource judged against is the hosted zone the request addresses
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_grant_on_one_zone_covers_that_zone_alone() {
    let policy = grant(
        json!(["route53:ChangeResourceRecordSets", "route53:CreateResourceRecordSetProtections",
               "route53:ListResourceRecordSetProtections"]),
        "<zone>",
        Value::Null,
    );
    let (router, zone, other) = given_zones(&policy).await;

    // The granted zone answers each of the three operations.
    let applied = submit_as(
        &router,
        SESSION_KEY_ID,
        &zone,
        &[("CREATE", "one.scoped.example.com", "TXT")],
    )
    .await;
    assert_eq!(
        applied.status, 200,
        "case \"the granted zone, a change\": expected 200, got {} with body {}",
        applied.status, applied.body
    );
    let protected = create_protections_as(
        &router,
        SESSION_KEY_ID,
        &zone,
        &[("one.scoped.example.com", "TXT")],
    )
    .await;
    assert_eq!(
        protected.status, 200,
        "case \"the granted zone, a protection\": expected 200, got {} with body {}",
        protected.status, protected.body
    );
    let listed = list_protections_as(&router, SESSION_KEY_ID, &zone).await;
    assert_eq!(
        listed.status, 200,
        "case \"the granted zone, the protection listing\": expected 200, got {} with body {}",
        listed.status, listed.body
    );
    assert_eq!(
        listed.all("ResourceRecordSetProtection/RecordName"),
        vec!["one.scoped.example.com."],
        "case \"the granted zone, the protection listing\": expected the protection it holds, \
         got {}",
        listed.body
    );

    // Another zone of the SAME account answers none of them, and is left without a
    // protection.
    let refused_change = submit_as(
        &router,
        SESSION_KEY_ID,
        &other,
        &[("CREATE", "one.elsewhere.example.com", "TXT")],
    )
    .await;
    assert_refused(
        "another zone, a change",
        &refused_change,
        "ChangeResourceRecordSets",
        &other,
    );
    let refused_create = create_protections_as(
        &router,
        SESSION_KEY_ID,
        &other,
        &[("one.elsewhere.example.com", "TXT")],
    )
    .await;
    assert_refused(
        "another zone, a protection",
        &refused_create,
        "CreateResourceRecordSetProtections",
        &other,
    );
    let refused_list = list_protections_as(&router, SESSION_KEY_ID, &other).await;
    assert_refused(
        "another zone, the protection listing",
        &refused_list,
        "ListResourceRecordSetProtections",
        &other,
    );
    assert!(
        protections(&router, &other).await.is_empty(),
        "case \"another zone\": a refused create must leave it without a protection"
    );
    assert!(
        !record_sets(&router, &other)
            .await
            .contains("one.elsewhere.example.com"),
        "case \"another zone\": a refused change must apply nothing"
    );
}

// ---------------------------------------------------------------------------
// Rule 3: a protection batch is judged as a whole, against the grant's condition
// ---------------------------------------------------------------------------

/// One row of the protection-batch table.
struct ProtectionRow {
    case: &'static str,
    /// The record types the grant names, or `None` for a grant with no condition.
    types: Option<&'static [&'static str]>,
    /// The `(name, type)` entries the batch carries.
    batch: &'static [(&'static str, &'static str)],
    accepted: bool,
}

#[tokio::test]
async fn a_protection_batch_is_authorized_as_a_whole_against_the_grant() {
    // The rows differ along the types the grant names, the types the batch carries and the
    // number of entries in it.
    let rows: &[ProtectionRow] = &[
        ProtectionRow {
            case: "a type-only batch the grant names",
            types: Some(&["TXT"]),
            batch: &[("one.scoped.example.com", "TXT")],
            accepted: true,
        },
        ProtectionRow {
            case: "a batch that adds a type the grant does not name",
            types: Some(&["TXT"]),
            batch: &[
                ("one.scoped.example.com", "TXT"),
                ("mail.scoped.example.com", "MX"),
            ],
            accepted: false,
        },
        ProtectionRow {
            case: "a grant naming both types",
            types: Some(&["TXT", "MX"]),
            batch: &[
                ("one.scoped.example.com", "TXT"),
                ("mail.scoped.example.com", "MX"),
            ],
            accepted: true,
        },
        ProtectionRow {
            case: "a grant carrying no condition at all",
            types: None,
            batch: &[("mail.scoped.example.com", "MX")],
            accepted: true,
        },
    ];

    for row in rows {
        let condition = match row.types {
            Some(types) => json!({"route53:ChangeResourceRecordSetsRecordTypes": types}),
            None => Value::Null,
        };
        let policy = grant(
            json!("route53:CreateResourceRecordSetProtections"),
            "<zone>",
            condition,
        );
        let (router, zone, _other) = given_zones(&policy).await;
        let reply = create_protections_as(&router, SESSION_KEY_ID, &zone, row.batch).await;
        let held = protections(&router, &zone).await;
        if row.accepted {
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected the batch to be created, got {} with body {}",
                row.case, reply.status, reply.body
            );
            assert_eq!(
                held.len(),
                row.batch.len(),
                "case {:?}: expected {} protection(s), got {held:?}",
                row.case,
                row.batch.len()
            );
        } else {
            assert_refused(
                row.case,
                &reply,
                "CreateResourceRecordSetProtections",
                &zone,
            );
            assert!(
                held.is_empty(),
                "case {:?}: a refused batch must create nothing, got {held:?}",
                row.case
            );
        }
    }
}

/// `CreateResourceRecordSetProtections` for a batch of `(name, type)` entries, signed with
/// `access_key_id`.
async fn create_protections_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    zone_id: &str,
    batch: &[(&str, &str)],
) -> Reply {
    let entries: String = batch
        .iter()
        .map(|(name, rr_type)| {
            format!(
                "<ResourceRecordSetProtectionConfig><RecordName>{name}</RecordName>\
                 <RecordType>{rr_type}</RecordType></ResourceRecordSetProtectionConfig>"
            )
        })
        .collect();
    call_as(
        router,
        access_key_id,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrsetprotection"),
        &format!(
            "<CreateResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <Protections>{entries}</Protections>\
             </CreateResourceRecordSetProtectionsRequest>"
        ),
    )
    .await
}

/// `ListResourceRecordSetProtections`, signed with `access_key_id`.
async fn list_protections_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    zone_id: &str,
) -> Reply {
    call_as(
        router,
        access_key_id,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrsetprotection"),
        "",
    )
    .await
}

/// Every `(name, type)` pair the zone holds a protection for, read back with the ACCOUNT's own
/// credential — so what a refused call left behind is read by a caller no policy bounds.
async fn protections(router: &MultiServiceRouter, zone_id: &str) -> Vec<(String, String)> {
    let reply = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrsetprotection"),
        "",
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "listing the protections of {zone_id}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
    let names = reply.all("ResourceRecordSetProtection/RecordName");
    let types = reply.all("ResourceRecordSetProtection/RecordType");
    names
        .into_iter()
        .zip(types)
        .map(|(name, rr_type)| (name.to_string(), rr_type.to_string()))
        .collect()
}
