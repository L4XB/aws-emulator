// SPDX-License-Identifier: CC0-1.0

//! The whole life of an event bus's permission grants, end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the real
//! `MultiServiceRouter`: grant, re-grant under a held statement id, revoke every grant at
//! once, grant again.
//!
//! The RULE asserted here: the statement `PutPermission` assembles from a grant's own members
//! carries the value the REQUEST supplied as `Principal`, verbatim — a 12-digit account id as
//! that bare id under the `AWS` principal
//! type, and the
//! wildcard as the untyped scalar the policy language writes
//! "every principal" as — whatever else happens to the policy around it.
//! `PutPermission$Principal` is "The 12-digit Amazon Web Services account ID that you are
//! permitting to put events to your default event bus. Specify \"*\" to permit any account to
//! put events to your default event bus", with `@pattern ^(\d{12}|\*)$`
//! (`smithy_query(query="shape",shape="Principal")`), so those are the only two values the
//! member can carry and the only two a statement can state.
//!
//! The rows span what the rule generalises over — which account id the grant names (another
//! account, this emulator's own, an id carrying leading zeros, the smallest and the largest
//! id the pattern admits) and the wildcard, bare and carrying the organization condition the
//! documentation presents — and each row is driven through the whole sequence, so the rule is
//! asserted on a fresh grant, on a grant that REPLACED one, and on a grant installed after
//! every statement was revoked.
//!
//! The sibling suites state the neighbouring halves: `bus_permission_principal_form.rs` and
//! `bus_permission_account_principal_canonical_form.rs` what each READER reports for one
//! grant, `bus_permission_regrant_principal.rs` the replacement among neighbouring
//! statements, and `event_bus_configuration.rs` the policy supplied as one whole document.
//! What is new here is the leg no other suite drives: revoking every statement at once and
//! granting again afterwards.

use serde_json::{json, Map, Value};

use crate::api_destination_update::{emulator, events};

/// The one action an event bus's resource policy grants
/// (`smithy_query(query="doc",shape="PutPermissionRequest",member="Action")`).
const PUT_EVENTS_ACTION: &str = "events:PutEvents";

/// The only value of `Principal` that is not a 12-digit account id, per its modelled
/// `@pattern ^(\d{12}|\*)$`.
const WILDCARD: &str = "*";

/// The region the shared call helper signs for, so the bus ARN a statement names can be
/// composed here rather than read from the implementation.
const REGION: &str = "us-west-2";

/// The statement id every row grants, re-grants and grants again under.
const SID: &str = "lifecycle";

/// `arn:aws:events:<region>:<account>:event-bus/<name>`, composed here.
fn event_bus_arn(name: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:event-bus/{name}",
        engine::emulator_account_id()
    )
}

/// The `Principal` element a grant of `principal` must install: the wildcard as the bare
/// string, every account id as that bare id under the `AWS` principal type.
fn expected_principal(principal: &str) -> Value {
    if principal == WILDCARD {
        json!(WILDCARD)
    } else {
        json!({ "AWS": principal })
    }
}

/// The IAM condition block a `Condition` renders as: `{<Type>: {<Key>: <Value>}}`, assembled
/// here from the members the request carried.
fn condition_block(condition: &Value) -> Value {
    let mut inner = Map::new();
    inner.insert(
        condition["Key"].as_str().unwrap_or_default().to_string(),
        condition["Value"].clone(),
    );
    let mut outer = Map::new();
    outer.insert(
        condition["Type"].as_str().unwrap_or_default().to_string(),
        Value::Object(inner),
    );
    Value::Object(outer)
}

/// One row: the principal the first grant carries, the principal the re-grant replaces it
/// with, and the condition the first grant carries.
struct Row {
    case: &'static str,
    first: String,
    second: String,
    condition: Option<Value>,
}

fn rows() -> Vec<Row> {
    let pair = |case: &'static str, first: &str, second: &str| Row {
        case,
        first: first.to_string(),
        second: second.to_string(),
        condition: None,
    };
    vec![
        pair(
            "two accounts other than this one",
            "111122223333",
            "444455556666",
        ),
        pair(
            "replaced by this emulator's own account",
            "111122223333",
            engine::emulator_account_id(),
        ),
        pair(
            "an id carrying leading zeros replaced by the smallest id the pattern admits",
            "000123456789",
            "000000000000",
        ),
        pair(
            "the largest id the pattern admits replacing an account id",
            "210987654321",
            "999999999999",
        ),
        pair(
            "an account replaced by every account",
            "111122223333",
            WILDCARD,
        ),
        pair(
            "every account replaced by an account",
            WILDCARD,
            "111122223333",
        ),
        Row {
            case: "every account of one organization, replaced by one account",
            first: WILDCARD.to_string(),
            second: "111122223333".to_string(),
            condition: Some(json!({
                "Type": "StringEquals",
                "Key": "aws:PrincipalOrgID",
                "Value": "o-1234567890",
            })),
        },
    ]
}

/// Install one grant, which must be accepted.
async fn grant(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bus: &str,
    principal: &str,
    condition: Option<&Value>,
) {
    let mut request = json!({
        "EventBusName": bus,
        "StatementId": SID,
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

/// The `Policy` member `DescribeEventBus` reports for `bus`, absent as `None`.
async fn reported_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bus: &str,
) -> Option<String> {
    let (status, body) = events(router, "DescribeEventBus", &json!({ "Name": bus })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeEventBus answered {status} {body}"
    );
    body.get("Policy")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The statements of the policy `DescribeEventBus` reports for `bus`.
async fn statements(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bus: &str,
) -> Vec<Value> {
    let text = reported_policy(router, case, bus)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the granted bus reports no Policy at all"));
    let parsed: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("case {case:?}: the Policy is not JSON ({error}): {text}"));
    parsed["Statement"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the Policy carries no Statement: {text}"))
        .clone()
}

/// Assert the one statement `bus` holds is the grant of `principal` the row installed: the
/// principal as the request supplied it, beside the members a grant always states.
async fn assert_one_grant(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bus: &str,
    principal: &str,
    condition: Option<&Value>,
) {
    let held = statements(router, case, bus).await;
    assert_eq!(
        held.len(),
        1,
        "case {case:?}: expected the one statement the grant installed, got {held:?}"
    );
    let statement = &held[0];
    assert_eq!(
        statement["Sid"],
        json!(SID),
        "case {case:?}: expected the granted statement id, got {statement}"
    );
    assert_eq!(
        statement["Principal"],
        expected_principal(principal),
        "case {case:?}: expected Principal {}, got {statement}",
        expected_principal(principal)
    );
    assert_eq!(
        statement["Effect"],
        json!("Allow"),
        "case {case:?}: a grant allows, got {statement}"
    );
    assert_eq!(
        statement["Action"],
        json!(PUT_EVENTS_ACTION),
        "case {case:?}: expected the granted action, got {statement}"
    );
    assert_eq!(
        statement["Resource"],
        json!(event_bus_arn(bus)),
        "case {case:?}: expected the bus ARN as the Resource, got {statement}"
    );
    // "The Condition is a JSON string which must contain Type, Key, and Value fields", which
    // the statement states as the IAM condition block `{<Type>: {<Key>: <Value>}}`.
    let expected_condition = condition.map_or(Value::Null, condition_block);
    assert_eq!(
        statement.get("Condition").cloned().unwrap_or(Value::Null),
        expected_condition,
        "case {case:?}: expected Condition {expected_condition}, got {statement}"
    );
}

/// RULE: every grant of the sequence reports the principal its own request supplied — the
/// first grant, the grant that replaced it under the same statement id, and the grant
/// installed after every statement was revoked.
#[tokio::test]
async fn a_grants_principal_is_what_its_request_supplied_through_the_whole_lifecycle() {
    for row in rows() {
        let case = row.case;
        let router = emulator();
        let bus = "grant-lifecycle";
        let (status, created) = events(&router, "CreateEventBus", &json!({ "Name": bus })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateEventBus answered {status} {created}"
        );
        assert_eq!(
            reported_policy(&router, case, bus).await,
            None,
            "case {case:?}: a bus no grant has reached reports no Policy"
        );

        // The first grant.
        grant(&router, case, bus, &row.first, row.condition.as_ref()).await;
        assert_one_grant(&router, case, bus, &row.first, row.condition.as_ref()).await;

        // The SAME statement id, another principal: one statement is replaced in place and
        // what it carries is the replacing request's own principal.
        grant(&router, case, bus, &row.second, None).await;
        assert_one_grant(&router, case, bus, &row.second, None).await;

        // Every grant at once: the bus is back to carrying no policy, and the revocation is
        // idempotent.
        for attempt in 1..=2 {
            let (status, body) = events(
                &router,
                "RemovePermission",
                &json!({ "EventBusName": bus, "RemoveAllPermissions": true }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?} attempt {attempt}: RemovePermission answered {status} {body}"
            );
            assert_eq!(
                reported_policy(&router, case, bus).await,
                None,
                "case {case:?} attempt {attempt}: a bus whose every grant was revoked reports \
                 no Policy"
            );
        }

        // A fresh grant after the revocation: the policy holds that one statement, stating
        // the principal that request supplied.
        grant(&router, case, bus, &row.first, None).await;
        assert_one_grant(&router, case, bus, &row.first, None).await;
    }
}
