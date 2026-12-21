// SPDX-License-Identifier: CC0-1.0

//! The MUTABLE state of a license asset group, over the wire: what
//! `UpdateLicenseAssetGroup` writes is what the next `GetLicenseAssetGroup` reports,
//! and what the group carries for a member no write ever set is still reported.
//!
//! Two rules are under test, each asserted over a table of inputs rather than over one
//! recorded case:
//!
//! * a list member AWS always reports is always reported: a group that carries no
//!   `Properties` is read back with an EMPTY list, not with the member missing;
//! * a read of a resource reports what the last accepted write persisted, member for
//!   member — the renamed `Name`, the new `Description`, the `Properties` list
//!   replaced wholesale and the `Status` — while a member the update left out keeps
//!   its stored value, and a refused update changes nothing at all.
//!
//! Every assertion is about STORED state: each response is checked against what an
//! earlier call persisted, never against a value this file hands the service and reads
//! straight back out of the same response.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name
/// (`smithy_query(query="service_info")` reports `AWSLicenseManager`).
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// The status a created license asset group carries, one of the modelled
/// `LicenseAssetGroupStatus` values
/// (`smithy_query(query="shape",shape="LicenseAssetGroupStatus")`).
const STATUS_ACTIVE: &str = "ACTIVE";

/// The other status an update may set, the second of the two the update's own `Status`
/// member documents
/// (`smithy_query(query="doc",shape="UpdateLicenseAssetGroupRequest",member="Status")`).
const STATUS_DISABLED: &str = "DISABLED";

/// The terminal status of the same enum, which belongs to the delete rather than to
/// the update.
const STATUS_DELETED: &str = "DELETED";

/// How this service refuses a `LicenseAssetGroupArn` that resolves to no stored group.
const INVALID_GROUP_ARN_MESSAGE: &str = "Invalid LicenseAssetGroup Arn.";

/// The fixed text of the refusal of an update that would change the group's usage
/// dimensions; the dimensions the stored group allows follow it.
const USAGE_DIMENSION_PREFIX: &str =
    "Not allowed to change Usage Dimension for existing Product. Only allowed dimensions: ";

/// How this service refuses an update that would change the group's association.
const ASSOCIATION_MESSAGE: &str =
    "LicenseAssetGroup AssociatedLicenseAssetRulesetARNs cannot be updated.";

/// The usage dimension every group in this suite is created against.
const DIMENSION: &str = "Instance";

/// One emulator: a single shared engine behind the router, exactly as `core/router`
/// assembles it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_licensemanager_awslicensemanager::EmulatedService::new(engine),
    );
    router
}

/// Send one awsJson1_1 request and return its status and body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{REGION}/license-manager/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation}: response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of a failure body: the last segment of awsJson's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"))
}

/// The `Message` of a failure body.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("<no Message in {body}>"))
}

/// One instance rule matching `value` on `key`: the smallest rule body a ruleset can
/// carry.
fn rule(key: &str, value: &str) -> Value {
    json!({
        "RuleStatement": {
            "InstanceRuleStatement": {
                "MatchingRuleStatement": {
                    "KeyToMatch": key,
                    "Constraint": "Equals",
                    "ValueToMatch": [value],
                }
            }
        }
    })
}

/// Create one ruleset named `name` and return the ARN the service minted.
async fn create_ruleset(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, response) = call(
        router,
        "CreateLicenseAssetRuleset",
        &json!({
            "Name": name,
            "Rules": [rule("InstanceType", "t3.micro")],
            "ClientToken": format!("token-ruleset-{name}"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLicenseAssetRuleset({name}) to succeed, got {status} \
         {response}"
    );
    response["LicenseAssetRulesetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no LicenseAssetRulesetArn in {response}"))
        .to_string()
}

/// Create one group against `ruleset_arns`, carrying `properties` when the case states
/// any, and return the ARN the service minted.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    ruleset_arns: &[String],
    properties: Option<Value>,
) -> String {
    let mut body = json!({
        "Name": name,
        "Description": format!("the {name} group"),
        "LicenseAssetGroupConfigurations": [{"UsageDimension": DIMENSION}],
        "AssociatedLicenseAssetRulesetARNs": ruleset_arns,
        "ClientToken": format!("token-group-{name}"),
    });
    if let Some(properties) = properties {
        body["Properties"] = properties;
    }
    let (status, response) = call(router, "CreateLicenseAssetGroup", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLicenseAssetGroup({name}) to succeed, got {status} \
         {response}"
    );
    response["LicenseAssetGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no LicenseAssetGroupArn in {response}"))
        .to_string()
}

/// `GetLicenseAssetGroup` for `arn`.
async fn get_group(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GetLicenseAssetGroup",
        &json!({"LicenseAssetGroupArn": arn}),
    )
    .await
}

/// The stored group `arn` names, as its read reports it.
async fn read_group(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) = get_group(router, arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetLicenseAssetGroup to succeed, got {status} {response}"
    );
    response["LicenseAssetGroup"].clone()
}

/// `UpdateLicenseAssetGroup` for `arn` with `body` merged over the members every
/// accepted update has to carry.
async fn update_group(
    router: &MultiServiceRouter,
    arn: &str,
    client_token: &str,
    ruleset_arns: &[String],
    changes: &[(&str, Value)],
) -> (u16, Value) {
    let mut body = json!({
        "LicenseAssetGroupArn": arn,
        "AssociatedLicenseAssetRulesetARNs": ruleset_arns,
        "ClientToken": client_token,
    });
    for (member, value) in changes {
        body[*member] = value.clone();
    }
    call(router, "UpdateLicenseAssetGroup", &body).await
}

/// A group reports its `Properties` as a list whatever the create carried: the member
/// is present for every group, and empty for one that carries none.
///
/// The table spans what the rule generalises over: a create that omits the member, one
/// that carries the empty list, and ones that carry one and several properties.
#[tokio::test]
async fn a_group_reports_its_properties_as_a_list_whatever_the_create_carried() {
    let cases: [(&str, Option<Value>, Value); 4] = [
        ("no Properties member at all", None, json!([])),
        ("an empty Properties list", Some(json!([])), json!([])),
        (
            "one property",
            Some(json!([{"Key": "owner", "Value": "platform"}])),
            json!([{"Key": "owner", "Value": "platform"}]),
        ),
        (
            "three properties",
            Some(json!([
                {"Key": "owner", "Value": "platform"},
                {"Key": "cost-center", "Value": "1234"},
                {"Key": "tier", "Value": "gold"},
            ])),
            json!([
                {"Key": "owner", "Value": "platform"},
                {"Key": "cost-center", "Value": "1234"},
                {"Key": "tier", "Value": "gold"},
            ]),
        ),
    ];

    for (case, carried, expected) in cases {
        let router = emulator();
        let ruleset = create_ruleset(&router, case, "ruleset").await;
        let group = create_group(
            &router,
            case,
            "group",
            std::slice::from_ref(&ruleset),
            carried,
        )
        .await;

        let read = read_group(&router, case, &group).await;
        assert_eq!(
            read["Properties"], expected,
            "case {case:?}: expected the group's properties as a list, got {read}"
        );
    }
}

/// One case of the accepted-update table: the members the update carries and what the
/// read must report for each member afterwards.
struct AcceptedCase {
    /// What the case is called in a failure message.
    case: &'static str,
    /// The members the update carries, beside the ARN, the association and the token.
    changes: Vec<(&'static str, Value)>,
    /// What the read must report once the update is accepted, member by member.
    expected: Vec<(&'static str, Value)>,
}

/// An accepted update is what the next read reports, member for member — and a member
/// the update leaves out keeps the value the create stored.
///
/// The table spans what the rule generalises over: WHICH members one update carries
/// (one at a time, then all of them), and what kind of change each is — a rename, a new
/// description, a `Properties` list that adds a key, changes a value and drops a key,
/// and a status move.
#[tokio::test]
async fn an_accepted_update_is_what_the_next_read_reports() {
    let created_properties = json!([
        {"Key": "owner", "Value": "platform"},
        {"Key": "cost-center", "Value": "1234"},
    ]);
    let cases = [
        AcceptedCase {
            case: "a rename alone",
            changes: vec![("Name", json!("renamed"))],
            expected: vec![
                ("Name", json!("renamed")),
                ("Description", json!("the group group")),
                ("Properties", created_properties.clone()),
                ("Status", json!(STATUS_ACTIVE)),
            ],
        },
        AcceptedCase {
            case: "a new description alone",
            changes: vec![("Description", json!("paused for the quarter"))],
            expected: vec![
                ("Name", json!("group")),
                ("Description", json!("paused for the quarter")),
                ("Properties", created_properties.clone()),
            ],
        },
        AcceptedCase {
            case: "properties replaced wholesale",
            changes: vec![(
                "Properties",
                json!([
                    {"Key": "cost-center", "Value": "5678"},
                    {"Key": "tier", "Value": "gold"},
                ]),
            )],
            expected: vec![
                ("Name", json!("group")),
                (
                    "Properties",
                    json!([
                        {"Key": "cost-center", "Value": "5678"},
                        {"Key": "tier", "Value": "gold"},
                    ]),
                ),
            ],
        },
        AcceptedCase {
            case: "properties emptied",
            changes: vec![("Properties", json!([]))],
            expected: vec![("Properties", json!([]))],
        },
        AcceptedCase {
            case: "the status disabled alone",
            changes: vec![("Status", json!(STATUS_DISABLED))],
            expected: vec![
                ("Status", json!(STATUS_DISABLED)),
                ("Name", json!("group")),
                ("Properties", created_properties.clone()),
            ],
        },
        AcceptedCase {
            case: "every member at once",
            changes: vec![
                ("Name", json!("renamed-again")),
                ("Description", json!("tracks the paused fleet")),
                (
                    "Properties",
                    json!([{"Key": "owner", "Value": "finance"}]),
                ),
                ("Status", json!(STATUS_DISABLED)),
                (
                    "LicenseAssetGroupConfigurations",
                    json!([{"UsageDimension": DIMENSION}]),
                ),
            ],
            expected: vec![
                ("Name", json!("renamed-again")),
                ("Description", json!("tracks the paused fleet")),
                ("Properties", json!([{"Key": "owner", "Value": "finance"}])),
                ("Status", json!(STATUS_DISABLED)),
                (
                    "LicenseAssetGroupConfigurations",
                    json!([{"UsageDimension": DIMENSION}]),
                ),
            ],
        },
    ];

    for AcceptedCase {
        case,
        changes,
        expected,
    } in cases
    {
        let router = emulator();
        let ruleset = create_ruleset(&router, case, "ruleset").await;
        let group = create_group(
            &router,
            case,
            "group",
            std::slice::from_ref(&ruleset),
            Some(created_properties.clone()),
        )
        .await;

        let (status, response) = update_group(
            &router,
            &group,
            &format!("token-update-{case}"),
            std::slice::from_ref(&ruleset),
            &changes,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be accepted, got {status} {response}"
        );
        assert_eq!(
            response["LicenseAssetGroupArn"].as_str(),
            Some(group.as_str()),
            "case {case:?}: expected the update to answer the group's own ARN, got {response}"
        );

        let read = read_group(&router, case, &group).await;
        for (member, value) in expected {
            assert_eq!(
                read[member], value,
                "case {case:?}: expected {member} to be {value} after the update, got {read}"
            );
        }
        // The identity never moves: the read answers under the ARN the create minted.
        assert_eq!(
            read["LicenseAssetGroupArn"].as_str(),
            Some(group.as_str()),
            "case {case:?}: expected the group's own ARN on the read, got {read}"
        );
        // The status the update answered is the status the read reports.
        assert_eq!(
            response["Status"], read["Status"],
            "case {case:?}: expected the update's status to be the one the read reports, got \
             {response} and {read}"
        );
    }
}

/// One case of the refused-update table: what the update carries, and the sentence the
/// refusal states.
struct RefusedCase {
    /// What the case is called in a failure message.
    case: &'static str,
    /// Whether the case replaces the association the group was created with.
    reassociate: bool,
    /// The members the update carries beside the ARN, the association and the token.
    changes: Vec<(&'static str, Value)>,
    /// The wire error code the refusal carries.
    code: &'static str,
    /// The sentence the refusal states.
    message: String,
}

/// An update this service refuses changes NOTHING: the group is read back exactly as it
/// was, whichever rule the request broke.
///
/// The table spans the rules an update is judged by — the usage dimensions a group was
/// created against (changed, added, dropped), the rulesets it is associated with
/// (replaced, extended, emptied) and the one modelled status the update does not take.
#[tokio::test]
async fn a_refused_update_changes_nothing() {
    let cases = [
        RefusedCase {
            case: "another usage dimension",
            reassociate: false,
            changes: vec![(
                "LicenseAssetGroupConfigurations",
                json!([{"UsageDimension": "vCPU"}]),
            )],
            code: "ValidationException",
            message: format!("{USAGE_DIMENSION_PREFIX}{DIMENSION}"),
        },
        RefusedCase {
            case: "one usage dimension added beside the stored one",
            reassociate: false,
            changes: vec![(
                "LicenseAssetGroupConfigurations",
                json!([{"UsageDimension": DIMENSION}, {"UsageDimension": "vCPU"}]),
            )],
            code: "ValidationException",
            message: format!("{USAGE_DIMENSION_PREFIX}{DIMENSION}"),
        },
        RefusedCase {
            case: "the configurations emptied",
            reassociate: false,
            changes: vec![("LicenseAssetGroupConfigurations", json!([]))],
            code: "ValidationException",
            message: format!("{USAGE_DIMENSION_PREFIX}{DIMENSION}"),
        },
        RefusedCase {
            case: "another ruleset in place of the stored one",
            reassociate: true,
            changes: Vec::new(),
            code: "ValidationException",
            message: ASSOCIATION_MESSAGE.to_string(),
        },
        RefusedCase {
            case: "the terminal status of the enum",
            reassociate: false,
            changes: vec![("Status", json!(STATUS_DELETED))],
            code: "InvalidParameterValueException",
            message: format!("Invalid parameter value {STATUS_DELETED} for status"),
        },
    ];

    for RefusedCase {
        case,
        reassociate,
        changes,
        code,
        message,
    } in cases
    {
        let router = emulator();
        let stored_ruleset = create_ruleset(&router, case, "stored").await;
        let other_ruleset = create_ruleset(&router, case, "other").await;
        let group = create_group(
            &router,
            case,
            "group",
            std::slice::from_ref(&stored_ruleset),
            Some(json!([{"Key": "owner", "Value": "platform"}])),
        )
        .await;
        let before = read_group(&router, case, &group).await;

        let association = if reassociate {
            vec![other_ruleset.clone()]
        } else {
            vec![stored_ruleset.clone()]
        };
        // Every refused case also carries a rename, so a refusal that wrote the members
        // it did accept would show up in the read below.
        let mut carried = vec![("Name", json!("renamed-by-a-refused-update"))];
        carried.extend(changes);
        let (status, response) = update_group(
            &router,
            &group,
            &format!("token-refused-{case}"),
            &association,
            &carried,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the update to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            code,
            "case {case:?}: expected the modelled {code}, got {response}"
        );
        assert_eq!(
            error_message(&response),
            message,
            "case {case:?}: expected the refusal sentence {message:?}, got {response}"
        );

        let after = read_group(&router, case, &group).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused update to leave the group exactly as it was"
        );
    }
}

/// Repeating a group's own configurations and association in another ORDER is no
/// change at all: the rule is about the set each member states, not about the order a
/// request happened to list it in.
#[tokio::test]
async fn an_update_repeating_the_stored_configuration_in_another_order_is_accepted() {
    let case = "reordered configuration";
    let router = emulator();
    let first = create_ruleset(&router, case, "first").await;
    let second = create_ruleset(&router, case, "second").await;
    let group = create_group(
        &router,
        case,
        "group",
        &[first.clone(), second.clone()],
        None,
    )
    .await;

    let (status, response) = update_group(
        &router,
        &group,
        "token-reordered",
        &[second.clone(), first.clone()],
        &[("Name", json!("reordered"))],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the reordered association to be accepted, got {status} \
         {response}"
    );

    let read = read_group(&router, case, &group).await;
    assert_eq!(
        read["Name"].as_str(),
        Some("reordered"),
        "case {case:?}: expected the rename to be persisted, got {read}"
    );
    assert_eq!(
        read["AssociatedLicenseAssetRulesetARNs"],
        json!([second, first]),
        "case {case:?}: expected the association the accepted update wrote, got {read}"
    );
}

/// The repeat of an accepted update applies nothing a second time: one `ClientToken`,
/// one change. A later update under another token is applied.
#[tokio::test]
async fn a_repeated_update_applies_nothing_a_second_time() {
    let case = "idempotent update";
    let router = emulator();
    let ruleset = create_ruleset(&router, case, "ruleset").await;
    let group = create_group(
        &router,
        case,
        "group",
        std::slice::from_ref(&ruleset),
        None,
    )
    .await;

    let (status, _) = update_group(
        &router,
        &group,
        "token-once",
        std::slice::from_ref(&ruleset),
        &[("Name", json!("first-rename")), ("Status", json!(STATUS_DISABLED))],
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: the first update is accepted");

    // The same token again, carrying different members: the record it already wrote
    // stands.
    let (status, response) = update_group(
        &router,
        &group,
        "token-once",
        std::slice::from_ref(&ruleset),
        &[("Name", json!("second-rename")), ("Status", json!(STATUS_ACTIVE))],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the repeat to be accepted, got {status} {response}"
    );
    assert_eq!(
        response["Status"].as_str(),
        Some(STATUS_DISABLED),
        "case {case:?}: expected the repeat to report the status already stored, got {response}"
    );

    let read = read_group(&router, case, &group).await;
    assert_eq!(
        read["Name"].as_str(),
        Some("first-rename"),
        "case {case:?}: expected the repeat to have written nothing, got {read}"
    );
    assert_eq!(
        read["Status"].as_str(),
        Some(STATUS_DISABLED),
        "case {case:?}: expected the repeat to have written nothing, got {read}"
    );

    // A new token is a new update, and it is applied.
    let (status, response) = update_group(
        &router,
        &group,
        "token-twice",
        std::slice::from_ref(&ruleset),
        &[("Name", json!("second-rename")), ("Status", json!(STATUS_ACTIVE))],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the second update to be accepted, got {status} {response}"
    );
    let read = read_group(&router, case, &group).await;
    assert_eq!(
        read["Name"].as_str(),
        Some("second-rename"),
        "case {case:?}: expected the second update to be persisted, got {read}"
    );
    assert_eq!(
        read["Status"].as_str(),
        Some(STATUS_ACTIVE),
        "case {case:?}: expected the second update to be persisted, got {read}"
    );
}

/// An update of a `LicenseAssetGroupArn` that resolves to no stored group — one never
/// created, or one a delete removed — is refused in the sentence this service states
/// for an unresolvable group ARN, and nothing is stored under it.
#[tokio::test]
async fn an_update_of_a_group_that_does_not_exist_is_refused() {
    let case = "unresolvable group";
    let router = emulator();
    let ruleset = create_ruleset(&router, case, "ruleset").await;
    let deleted = create_group(
        &router,
        case,
        "deleted",
        std::slice::from_ref(&ruleset),
        None,
    )
    .await;
    let (status, _) = call(
        &router,
        "DeleteLicenseAssetGroup",
        &json!({"LicenseAssetGroupArn": deleted}),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: the group deletes for the setup");

    // A well-formed group ARN of this service that no create ever minted: only the
    // STORE can tell it apart from one that was minted.
    let never_created = deleted.replace(
        deleted.rsplit(':').next().unwrap_or_default(),
        &"0".repeat(32),
    );

    for (what, arn) in [
        ("a group that was deleted", deleted.clone()),
        ("a group that never existed", never_created),
    ] {
        let (status, response) = update_group(
            &router,
            &arn,
            &format!("token-{what}"),
            std::slice::from_ref(&ruleset),
            &[("Name", json!("renamed"))],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the update of {what} to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException for {what}, got {response}"
        );
        assert_eq!(
            error_message(&response),
            INVALID_GROUP_ARN_MESSAGE,
            "case {case:?}: expected the unresolvable-group sentence for {what}, got {response}"
        );

        let (status, response) = get_group(&router, &arn).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the refused update of {what} to have stored nothing, got \
             {status} {response}"
        );
    }
}

/// Create one group whose `LicenseAssetGroupConfigurations` are exactly
/// `configurations`, and return the ARN the service minted.
async fn create_group_with_configurations(
    router: &MultiServiceRouter,
    case: &str,
    ruleset_arns: &[String],
    configurations: Value,
) -> String {
    let (status, response) = call(
        router,
        "CreateLicenseAssetGroup",
        &json!({
            "Name": "group",
            "LicenseAssetGroupConfigurations": configurations,
            "AssociatedLicenseAssetRulesetARNs": ruleset_arns,
            "ClientToken": format!("token-group-{case}"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLicenseAssetGroup to succeed, got {status} {response}"
    );
    response["LicenseAssetGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no LicenseAssetGroupArn in {response}"))
        .to_string()
}

/// The refusal of an update that would change a group's usage dimensions names the
/// dimensions the STORED group allows, after the fixed sentence about the existing
/// product — so the caller can resubmit with a dimension set the group takes.
///
/// The table spans what the rule generalises over: HOW MANY dimensions the stored group
/// holds (one, two, three), their values (dimensions the recorded case did not carry),
/// a stored list that repeats one dimension and one that carries a configuration with
/// no dimension at all, and — in every row — a REQUESTED dimension set the message must
/// not be built from.
#[tokio::test]
async fn the_usage_dimension_refusal_enumerates_the_stored_groups_dimensions() {
    // Each row: the case, the configurations the create carries, the configurations the
    // refused update carries, and the dimensions the refusal must enumerate.
    let cases: [(&str, Value, Value, &str); 5] = [
        (
            "one stored dimension",
            json!([{"UsageDimension": "vCPU"}]),
            json!([{"UsageDimension": "Instance"}]),
            "vCPU",
        ),
        (
            "another single stored dimension",
            json!([{"UsageDimension": "Instance"}]),
            json!([{"UsageDimension": "Core"}]),
            "Instance",
        ),
        (
            "two stored dimensions",
            json!([{"UsageDimension": "vCPU"}, {"UsageDimension": "Instance"}]),
            json!([{"UsageDimension": "vCPU"}]),
            "vCPU, Instance",
        ),
        (
            "three stored dimensions, the update dropping one",
            json!([
                {"UsageDimension": "Core"},
                {"UsageDimension": "Socket"},
                {"UsageDimension": "vCPU"},
            ]),
            json!([{"UsageDimension": "Core"}, {"UsageDimension": "Socket"}]),
            "Core, Socket, vCPU",
        ),
        (
            "a stored dimension repeated beside a configuration carrying none",
            json!([{"UsageDimension": "vCPU"}, {}, {"UsageDimension": "vCPU"}]),
            json!([{"UsageDimension": "Instance"}]),
            "vCPU",
        ),
    ];

    for (case, created, requested, allowed) in cases {
        let router = emulator();
        let ruleset = create_ruleset(&router, case, "ruleset").await;
        let group = create_group_with_configurations(
            &router,
            case,
            std::slice::from_ref(&ruleset),
            created.clone(),
        )
        .await;

        let (status, response) = update_group(
            &router,
            &group,
            &format!("token-update-{case}"),
            std::slice::from_ref(&ruleset),
            &[("LicenseAssetGroupConfigurations", requested)],
        )
        .await;

        assert_eq!(
            status, 400,
            "case {case:?}: expected the dimension change to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("{USAGE_DIMENSION_PREFIX}{allowed}"),
            "case {case:?}: expected the stored group's dimensions enumerated after the fixed \
             sentence, got {}",
            error_message(&response)
        );

        // The enumeration is the STORED set: nothing the refused request carried leaks
        // into it, and the stored configurations are untouched.
        let read = read_group(&router, case, &group).await;
        assert_eq!(
            read["LicenseAssetGroupConfigurations"], created,
            "case {case:?}: expected the refused update to have changed nothing, got {read}"
        );
    }
}

/// One case of the empty-association table: where the empty list arrives and what else
/// the request carries beside it.
struct EmptyAssociationCase {
    /// What the case is called in a failure message.
    case: &'static str,
    /// Whether the empty list arrives on the create rather than on the update.
    on_create: bool,
    /// The members the request carries beside the association.
    extra: Vec<(&'static str, Value)>,
}

/// The constraint report a list member carried EMPTY earns, over the collection the
/// request carried: `AssociatedLicenseAssetRulesetARNs` names at least one ruleset on
/// every call that carries it, and the member's own floor is stated in the envelope a
/// constraint is reported in.
///
/// The table spans both operations the member is `@required` on and what else the
/// request carries beside it, so the report is the member's and not one call's.
#[tokio::test]
async fn an_empty_ruleset_association_earns_the_member_length_constraint_report() {
    // The member's lowerCamel path, the empty list as a clause quotes one, and the
    // floor the service holds the member to.
    let expected = "1 validation error detected: Value '[]' at \
                    'associatedLicenseAssetRulesetARNs' failed to satisfy constraint: Member \
                    must have length greater than or equal to 1";

    let cases = [
        EmptyAssociationCase {
            case: "an update carrying nothing else",
            on_create: false,
            extra: Vec::new(),
        },
        EmptyAssociationCase {
            case: "an update renaming the group",
            on_create: false,
            extra: vec![("Name", json!("renamed"))],
        },
        EmptyAssociationCase {
            case: "an update repeating the stored configurations",
            on_create: false,
            extra: vec![(
                "LicenseAssetGroupConfigurations",
                json!([{"UsageDimension": DIMENSION}]),
            )],
        },
        EmptyAssociationCase {
            case: "a create of a new group",
            on_create: true,
            extra: Vec::new(),
        },
    ];

    for EmptyAssociationCase {
        case,
        on_create,
        extra,
    } in cases
    {
        let router = emulator();
        let ruleset = create_ruleset(&router, case, "ruleset").await;
        let group = create_group(
            &router,
            case,
            "group",
            std::slice::from_ref(&ruleset),
            None,
        )
        .await;

        let (status, response) = if on_create {
            call(
                &router,
                "CreateLicenseAssetGroup",
                &json!({
                    "Name": "empty-association",
                    "LicenseAssetGroupConfigurations": [{"UsageDimension": DIMENSION}],
                    "AssociatedLicenseAssetRulesetARNs": [],
                    "ClientToken": format!("token-create-{case}"),
                }),
            )
            .await
        } else {
            update_group(
                &router,
                &group,
                &format!("token-update-{case}"),
                &[],
                &extra,
            )
            .await
        };

        assert_eq!(
            status, 400,
            "case {case:?}: expected the empty association to be refused, got {status} \
             {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {response}"
        );
        assert_eq!(
            error_message(&response),
            expected,
            "case {case:?}: expected the member's own length-floor report, got {}",
            error_message(&response)
        );

        // The refused call stored nothing and changed nothing: the group still names the
        // ruleset the create associated it with.
        let read = read_group(&router, case, &group).await;
        assert_eq!(
            read["AssociatedLicenseAssetRulesetARNs"],
            json!([ruleset]),
            "case {case:?}: expected the refused call to have changed nothing, got {read}"
        );
    }
}
