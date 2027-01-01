// SPDX-License-Identifier: CC0-1.0

//! The `Principal` element of a statement a permission grant installs on an event bus,
//! end to end over the wire (`awsJson1_1`, `POST /` with `X-Amz-Target:
//! AWSEvents.<Operation>`) through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: in a resource-policy statement this service ASSEMBLES from a
//! grant's members, the value the request supplied as `Principal` is carried VERBATIM — a
//! 12-digit account id as that bare id under the `AWS` principal type, the wildcard as the
//! untyped scalar the policy language writes "every principal" as. `PutPermission$Principal`
//! is "The 12-digit Amazon Web Services account ID that you are permitting to put events to
//! your default event bus. Specify \"*\" to permit any account", modelled
//! `@length(min: 1, max: 12)` with `@pattern ^(\d{12}|\*)$`
//! (`smithy_query(query="shape", shape="Principal")`), a length that cannot even express an
//! ARN — so the only value a grant can carry into the statement is the one it named. The
//! rendering is a fixed point: the document a client reads back and submits again whole
//! stores the same bytes, so a policy diff reports no drift.
//!
//! The rows span the class rather than the one recorded case: the account id varies (an
//! account other than this one, this emulator's own, one carrying leading zeros, and the
//! smallest and largest id the modelled pattern admits), the wildcard appears bare and with
//! the organization condition the documentation presents, every row is read back through
//! BOTH readers that report a bus policy (`DescribeEventBus` and the `ListEventBuses`
//! listing), and the rendering is asserted as a fixed point through a read-modify-write.
//! The sibling suites state the neighbouring halves: `bus_permission_regrant_principal.rs`
//! the replacement a held statement id addresses among neighbouring statements,
//! `bus_permission_grant_lifecycle.rs` the whole life of a grant, and
//! `bus_policy_principal_is_a_modelled_value.rs` the FORM every principal of the whole
//! document takes.

use serde_json::{json, Value};

use crate::api_destination_update::{emulator, events};

/// The region the shared call helper signs for, so the bus ARN a statement names can be
/// composed here rather than read from the implementation.
const REGION: &str = "us-west-2";

/// `Principal`'s modelled `@pattern ^(\d{12}|\*)$`, from
/// `smithy_query(query="shape", shape="Principal")`: the wildcard is the only value that
/// is not a 12-digit account id.
const WILDCARD: &str = "*";

/// The one action an event bus's resource policy grants.
const PUT_EVENTS_ACTION: &str = "events:PutEvents";

/// This emulator's account id — the account every ARN it mints names.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// `arn:aws:events:<region>:<account>:event-bus/<name>`, composed here.
fn event_bus_arn(name: &str) -> String {
    format!("arn:aws:events:{REGION}:{}:event-bus/{name}", account())
}

/// The `Principal` element a grant of `principal` installs: the wildcard as the bare string,
/// an account id as that id itself under the `AWS` principal type.
fn expected_principal(principal: &str) -> Value {
    if principal == WILDCARD {
        json!(WILDCARD)
    } else {
        json!({ "AWS": principal })
    }
}

/// One grant row: the `Principal` the request carries, and the element the installed
/// statement must report for it.
struct Row {
    case: &'static str,
    sid: &'static str,
    principal: String,
    condition: Option<Value>,
}

fn rows() -> Vec<Row> {
    let named = |case: &'static str, sid: &'static str, principal: &str| Row {
        case,
        sid,
        principal: principal.to_string(),
        condition: None,
    };
    vec![
        named("an account other than this one", "Other", "111122223333"),
        named("this emulator's own account", "Own", account()),
        named(
            "an account id carrying leading zeros",
            "LeadingZeros",
            "000123456789",
        ),
        named(
            "the smallest account id the pattern admits",
            "SmallestId",
            "000000000000",
        ),
        named(
            "the largest account id the pattern admits",
            "LargestId",
            "999999999999",
        ),
        Row {
            case: "every account there is, the wildcard",
            sid: "Everyone",
            principal: WILDCARD.to_string(),
            condition: None,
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
        },
    ]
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

/// RULE: the statement a grant installs carries the `Principal` the request supplied — the
/// bare account id under `AWS`, the wildcard as the scalar — through either reader of the
/// bus policy.
#[tokio::test]
async fn a_granted_account_principal_is_written_as_the_id_the_grant_named() {
    let router = emulator();
    let bus = "principal-form";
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

        let expected = expected_principal(&row.principal);
        // BOTH readers that report a bus policy report the same document, so the spelling
        // is a property of the stored statement rather than of one read path.
        for reader in ["DescribeEventBus", "ListEventBuses"] {
            let held = statements(&router, row.case, reader, bus).await;
            let statement = statement_of(row.case, &held, row.sid);
            assert_eq!(
                statement["Principal"], expected,
                "case {:?}: {reader} must report Principal {expected}, got {statement}",
                row.case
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
        }

        // The document itself states the value the grant carried, so a client grepping the
        // policy text for the account it granted finds it and finds no ARN this service
        // composed for it.
        if row.principal != WILDCARD {
            let document = policy_document(&router, row.case, "DescribeEventBus", bus).await;
            assert!(
                document.contains(&format!("\"AWS\":\"{}\"", row.principal)),
                "case {:?}: expected the granted account id in the reported policy, got \
                 {document}",
                row.case
            );
            assert!(
                !document.contains(&format!("arn:aws:iam::{}:root", row.principal)),
                "case {:?}: the reported policy must carry no ARN composed from the granted \
                 account id, got {document}",
                row.case
            );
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
        let expected = expected_principal(&row.principal);
        assert_eq!(
            statement["Principal"], expected,
            "case {:?}: expected Principal {expected} after every grant, got {statement}",
            row.case
        );
    }
}

/// RULE, as a fixed point: the principal a reader reports is what a re-grant under the same
/// statement id reports again, and submitting the document that was read back whole installs
/// the same bytes — so a reconciler finds the account id it granted and reports no drift.
#[tokio::test]
async fn the_reported_account_principal_survives_a_read_modify_write() {
    for (case, principal) in [
        ("an account other than this one", "210987654321"),
        ("this emulator's own account", account()),
        ("an account id carrying leading zeros", "000123456789"),
        ("every account there is", WILDCARD),
    ] {
        let router = emulator();
        let bus = "principal-round-trip";
        create_bus(&router, bus).await;

        let sid = "RoundTrip";
        grant(&router, case, bus, sid, principal, None).await;

        // What a reconciler compares: the principals the policy names.
        let granted: Vec<Value> = statements(&router, case, "DescribeEventBus", bus)
            .await
            .iter()
            .map(|statement| statement["Principal"].clone())
            .collect();
        assert_eq!(
            granted,
            vec![expected_principal(principal)],
            "case {case:?}: expected the granted principal among the policy's principals, got \
             {granted:?}"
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
            expected_principal(principal),
            "case {case:?}: expected the granted principal after the re-put, got {:?}",
            held[0]
        );
    }
}
