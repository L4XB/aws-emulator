// SPDX-License-Identifier: CC0-1.0

//! The `Principal` element of a statement a permission grant installs on an event bus, end
//! to end over the wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`)
//! through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: in a resource-policy statement this service ASSEMBLES from a
//! grant's own members, a whole account named by its bare id is written under the `AWS`
//! principal type as THAT BARE ID — the value the request supplied, carried verbatim —
//! while the wildcard,
//! which names every principal there is rather than an account, stays the bare string the
//! policy language writes it as. `PutPermission$Principal` is "The 12-digit Amazon Web
//! Services account ID that you are permitting to put events to your default event bus.
//! Specify \"*\" to permit any account", with `@length(min: 1, max: 12)` and
//! `@pattern ^(\d{12}|\*)$` (`smithy_query(query="shape",shape="Principal")`), so those are
//! the two values the member can ever carry — and a length of 12 cannot express an ARN.
//!
//! The rows span what the rule generalises over — which account id the grant names (another
//! account, this emulator's own, an id carrying leading zeros, the smallest and the largest
//! id the modelled pattern admits) and the wildcard both bare and carrying the organization
//! condition the documentation presents — and each row is read back through BOTH readers
//! that report a bus policy (`DescribeEventBus` and the `ListEventBuses` listing), so the
//! spelling is a property of the stored statement rather than of one read path.
//!
//! The rendering is also asserted as a FIXED POINT: the document a client reads back and
//! submits again whole installs the same bytes and a reconciler comparing
//! `Statement[].Principal.AWS` across reads reports no drift.

use serde_json::{json, Value};

use crate::api_destination_update::{emulator, events};

/// The region the shared call helper signs for, so the bus ARN a statement names can be
/// composed here rather than read from the implementation.
const REGION: &str = "us-west-2";

/// The only value of `Principal` that is not a 12-digit account id, per its modelled
/// `@pattern ^(\d{12}|\*)$` (`smithy_query(query="shape", shape="Principal")`).
const WILDCARD: &str = "*";

/// The one action an event bus's resource policy grants
/// (`smithy_query(query="doc",shape="PutPermissionRequest",member="Action")`).
const PUT_EVENTS_ACTION: &str = "events:PutEvents";

/// This emulator's account id — the account every ARN it mints names.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// `arn:aws:events:<region>:<account>:event-bus/<name>`, composed here.
fn event_bus_arn(name: &str) -> String {
    format!("arn:aws:events:{REGION}:{}:event-bus/{name}", account())
}

/// The `Principal` element a grant of a named account installs: the bare account id the
/// request supplied, under the `AWS` principal type.
fn named_account_principal(account_id: &str) -> Value {
    json!({ "AWS": account_id })
}

/// One grant row: the `Principal` the request carries, and the element the installed
/// statement must report for it.
struct Row {
    case: &'static str,
    sid: &'static str,
    principal: String,
    condition: Option<Value>,
    expected: Value,
}

fn rows() -> Vec<Row> {
    // A named account: the statement names that account by the id the grant carried.
    let named = |case: &'static str, sid: &'static str, principal: String| Row {
        case,
        sid,
        expected: named_account_principal(&principal),
        principal,
        condition: None,
    };
    vec![
        named(
            "an account other than this one",
            "Other",
            "111122223333".to_string(),
        ),
        named("this emulator's own account", "Own", account().to_string()),
        named(
            "an account id carrying leading zeros",
            "LeadingZeros",
            "000123456789".to_string(),
        ),
        named(
            "the smallest account id the pattern admits",
            "SmallestId",
            "000000000000".to_string(),
        ),
        named(
            "the largest account id the pattern admits",
            "LargestId",
            "999999999999".to_string(),
        ),
        Row {
            case: "every account there is, the wildcard",
            sid: "Everyone",
            principal: WILDCARD.to_string(),
            condition: None,
            // The policy language writes "every principal" as the bare string.
            expected: json!(WILDCARD),
        },
        Row {
            case: "every account of one organization, the wildcard with a condition",
            sid: "OneOrganization",
            principal: WILDCARD.to_string(),
            condition: Some(json!({
                "Type": "StringEquals",
                "Key": "aws:PrincipalOrgID",
                "Value": "o-1234567890",
            })),
            expected: json!(WILDCARD),
        },
    ]
}

/// A bus the account holds, created with no configuration at all.
async fn create_bus(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    let (status, body) = events(router, "CreateEventBus", &json!({ "Name": name })).await;
    assert_eq!(status, 200, "CreateEventBus {name} answered {status} {body}");
}

/// Install one grant, which must be accepted.
async fn grant(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bus: &str,
    sid: &str,
    principal: &str,
    condition: Option<&Value>,
) {
    let mut request = json!({
        "EventBusName": bus,
        "StatementId": sid,
        "Action": PUT_EVENTS_ACTION,
        "Principal": principal,
    });
    if let Some(condition) = condition {
        request["Condition"] = condition.clone();
    }
    let (status, body) = events(router, "PutPermission", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutPermission answered {status} {body}"
    );
}

/// The policy document `reader` reports for `bus`, as it reports it.
async fn policy_document(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    reader: &str,
    bus: &str,
) -> String {
    let (status, body) = match reader {
        "DescribeEventBus" => events(router, reader, &json!({ "Name": bus })).await,
        _ => events(router, reader, &json!({ "NamePrefix": bus })).await,
    };
    assert_eq!(
        status, 200,
        "case {case:?}: {reader} answered {status} {body}"
    );
    let document = match reader {
        "DescribeEventBus" => body.get("Policy").cloned().unwrap_or(Value::Null),
        _ => body["EventBuses"]
            .as_array()
            .and_then(|listed| {
                listed
                    .iter()
                    .find(|entry| entry["Name"] == json!(bus))
                    .map(|entry| entry.get("Policy").cloned().unwrap_or(Value::Null))
            })
            .unwrap_or(Value::Null),
    };
    document
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {reader} reports no policy document for {bus}: {document}")
        })
        .to_string()
}

/// The statements of the policy `reader` reports for `bus`, or a panic naming the case.
async fn statements(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    reader: &str,
    bus: &str,
) -> Vec<Value> {
    let text = policy_document(router, case, reader, bus).await;
    let parsed: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("case {case:?}: {reader} reports {text:?} ({error})"));
    parsed["Statement"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: {reader} reports no Statement in {text:?}"))
        .clone()
}

/// The statement carrying `sid` among `held`, or a panic naming the case.
fn statement_of<'a>(case: &str, held: &'a [Value], sid: &str) -> &'a Value {
    held.iter()
        .find(|statement| statement["Sid"] == json!(sid))
        .unwrap_or_else(|| panic!("case {case:?}: no statement {sid:?} among {held:?}"))
}

/// RULE: a grant naming an account installs a statement whose `Principal.AWS` is the account
/// id the grant carried; a grant naming the wildcard installs the bare wildcard.
#[tokio::test]
async fn a_granted_account_is_written_as_the_id_the_grant_named() {
    let router = emulator();
    let bus = "canonical-principal";
    create_bus(&router, bus).await;

    for row in rows() {
        grant(
            &router,
            row.case,
            bus,
            row.sid,
            &row.principal,
            row.condition.as_ref(),
        )
        .await;

        // BOTH readers that report a bus policy report the same document, so the spelling
        // is a property of the stored statement rather than of one read path.
        for reader in ["DescribeEventBus", "ListEventBuses"] {
            let held = statements(&router, row.case, reader, bus).await;
            let statement = statement_of(row.case, &held, row.sid);
            assert_eq!(
                statement["Principal"], row.expected,
                "case {:?}: {reader} must report Principal {}, got {statement}",
                row.case, row.expected
            );
            assert_eq!(
                statement["Effect"],
                json!("Allow"),
                "case {:?}: {reader} must report a grant as an allow, got {statement}",
                row.case
            );
            assert_eq!(
                statement["Action"],
                json!(PUT_EVENTS_ACTION),
                "case {:?}: {reader} must report the granted action, got {statement}",
                row.case
            );
            assert_eq!(
                statement["Resource"],
                json!(event_bus_arn(bus)),
                "case {:?}: {reader} must report the bus ARN as the Resource, got {statement}",
                row.case
            );
            // An account is named by the id the request supplied: no ARN composed from it
            // appears in the document.
            if row.principal != WILDCARD {
                assert!(
                    !statement.to_string().contains("arn:aws:iam::"),
                    "case {:?}: {reader} must state the bare account id rather than an ARN \
                     composed from it, got {statement}",
                    row.case
                );
            }
        }
    }

    // Every row's statement is still installed, each under its own id: a later grant
    // rewrites no earlier statement's principal.
    let held = statements(&router, "every grant installed", "DescribeEventBus", bus).await;
    assert_eq!(
        held.len(),
        rows().len(),
        "expected one statement per grant, got {held:?}"
    );
    for row in rows() {
        let statement = statement_of(row.case, &held, row.sid);
        assert_eq!(
            statement["Principal"], row.expected,
            "case {:?}: expected Principal {} after every grant, got {statement}",
            row.case, row.expected
        );
    }
}

/// RULE, over the read path a revocation leaves behind: removing ANOTHER statement leaves
/// every surviving grant's principal in the same spelling, so a client that reads the policy
/// after a revocation still finds the id of each account that is still granted.
#[tokio::test]
async fn a_surviving_grant_keeps_the_spelling_after_another_is_revoked() {
    let router = emulator();
    let bus = "canonical-principal-after-revocation";
    create_bus(&router, bus).await;

    // (the statement id, the principal granted) — two named accounts and the wildcard, so the
    // revocation happens among statements of both forms.
    let installed: [(&str, &str); 3] = [
        ("Revoked", "111122223333"),
        ("Survivor", "000123456789"),
        ("Everyone", WILDCARD),
    ];
    for (sid, principal) in installed {
        grant(&router, "before the revocation", bus, sid, principal, None).await;
    }

    let (status, body) = events(
        &router,
        "RemovePermission",
        &json!({ "EventBusName": bus, "StatementId": "Revoked" }),
    )
    .await;
    assert_eq!(status, 200, "RemovePermission answered {status} {body}");

    for reader in ["DescribeEventBus", "ListEventBuses"] {
        let held = statements(&router, "after the revocation", reader, bus).await;
        let sids: Vec<&str> = held
            .iter()
            .map(|statement| statement["Sid"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            sids,
            vec!["Survivor", "Everyone"],
            "case {:?}: expected only the surviving statements, got {held:?}",
            "after the revocation"
        );
        assert_eq!(
            statement_of("after the revocation", &held, "Survivor")["Principal"],
            named_account_principal("000123456789"),
            "case {:?}: {reader} must still report the surviving account, got {held:?}",
            "after the revocation"
        );
        assert_eq!(
            statement_of("after the revocation", &held, "Everyone")["Principal"],
            json!(WILDCARD),
            "case {:?}: {reader} must still report the bare wildcard, got {held:?}",
            "after the revocation"
        );
    }
}

/// RULE, as a fixed point: the account principal a reader reports is what a re-grant under
/// the same statement id reports again, and submitting the document that was read back whole
/// installs the same bytes — so a reconciler finds the account's id again and reports
/// no drift.
#[tokio::test]
async fn the_reported_account_principal_survives_a_read_modify_write() {
    for (case, principal) in [
        ("an account other than this one", "210987654321"),
        ("this emulator's own account", account()),
        ("an account id carrying leading zeros", "000123456789"),
    ] {
        let router = emulator();
        let bus = "canonical-principal-round-trip";
        create_bus(&router, bus).await;

        let sid = "RoundTrip";
        grant(&router, case, bus, sid, principal, None).await;

        // What a reconciler compares: the account principals the policy names.
        let granted: Vec<Value> = statements(&router, case, "DescribeEventBus", bus)
            .await
            .iter()
            .map(|statement| statement["Principal"]["AWS"].clone())
            .collect();
        assert_eq!(
            granted,
            vec![json!(principal)],
            "case {case:?}: expected the granted account id among the \
             policy's principals, got {granted:?}"
        );

        // The SAME grant again, under the same id: the statement is replaced, and what it is
        // replaced by is the same document — so the spelling does not drift between grants.
        let document = policy_document(&router, case, "DescribeEventBus", bus).await;
        grant(&router, case, bus, sid, principal, None).await;
        let again = policy_document(&router, case, "DescribeEventBus", bus).await;
        assert_eq!(
            again, document,
            "case {case:?}: regranting must report the same document, got {again}"
        );

        // The document a client READ, submitted back whole: the statement it carries is the
        // one it read, so the re-put stores the same bytes.
        let (status, body) = events(
            &router,
            "PutPermission",
            &json!({ "EventBusName": bus, "Policy": document.clone() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: re-putting the reported document answered {status} {body}"
        );
        let held = statements(&router, case, "DescribeEventBus", bus).await;
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected the one statement the document carried, got {held:?}"
        );
        assert_eq!(
            held[0]["Principal"],
            named_account_principal(principal),
            "case {case:?}: expected the granted account id after the re-put, got {:?}",
            held[0]
        );
    }
}
