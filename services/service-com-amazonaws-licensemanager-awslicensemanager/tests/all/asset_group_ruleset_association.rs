// SPDX-License-Identifier: CC0-1.0

//! The ASSOCIATION between a license asset group and the license asset rulesets it
//! names, over the wire: `CreateLicenseAssetRuleset`, `CreateLicenseAssetGroup`,
//! `GetLicenseAssetGroup`, `DeleteLicenseAssetGroup`, `GetLicenseAssetRuleset` and
//! `DeleteLicenseAssetRuleset`, driven as awsJson1_1 requests (`POST /`,
//! `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same
//! `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: a resource another stored resource still REFERENCES cannot be
//! deleted — a `DeleteLicenseAssetRuleset` naming a ruleset that any stored license
//! asset group lists in its `AssociatedLicenseAssetRulesetARNs` is refused with the
//! modelled `ValidationException`, the ruleset is left exactly as it was and every
//! later read still reports it; once no stored group names it, the same delete is
//! accepted, answers an empty body, and the ruleset is gone. The reference itself is
//! checked in the other direction too: a group naming a ruleset ARN that resolves to no
//! stored ruleset is refused, so no stored group can name a ruleset that does not
//! exist.
//!
//! Every assertion is about STORED state: a response is checked against what an earlier
//! call persisted, never against a value this file hands the service and reads straight
//! back out of the same response.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name
/// (`smithy_query(query="service_info")` reports `AWSLicenseManager`).
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// The canonical account id every emulated ARN carries
/// (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// How License Manager refuses the delete of a ruleset a license asset group still
/// names: entirely fixed text, interpolating neither the ruleset nor the group.
const GROUPED_RULESET_MESSAGE: &str = "LicenseAssetRuleset is currently associated with at least one LicenseAssetGroup and cannot be deleted.";

/// How this service refuses a `LicenseAssetGroupArn` that resolves to no stored group.
const INVALID_GROUP_ARN_MESSAGE: &str = "Invalid LicenseAssetGroup Arn.";

/// How this service refuses a `LicenseAssetRulesetArn` that resolves to no stored
/// ruleset on a read.
const INVALID_RULESET_ARN_MESSAGE: &str = "Invalid LicenseAssetRuleset Arn.";

/// The status a created license asset group carries, one of the modelled
/// `LicenseAssetGroupStatus` values
/// (`smithy_query(query="shape",shape="LicenseAssetGroupStatus")`).
const STATUS_ACTIVE: &str = "ACTIVE";

/// The status a deleted license asset group is answered with, the terminal value of
/// the same enum.
const STATUS_DELETED: &str = "DELETED";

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

/// `CreateLicenseAssetGroup` naming `ruleset_arns`, returning the whole response.
async fn create_group(
    router: &MultiServiceRouter,
    name: &str,
    ruleset_arns: &[String],
) -> (u16, Value) {
    call(
        router,
        "CreateLicenseAssetGroup",
        &json!({
            "Name": name,
            "Description": format!("the {name} group"),
            "LicenseAssetGroupConfigurations": [{"UsageDimension": "Instance"}],
            "AssociatedLicenseAssetRulesetARNs": ruleset_arns,
            "Properties": [{"Key": "owner", "Value": name}],
            "ClientToken": format!("token-group-{name}"),
        }),
    )
    .await
}

/// Create one group naming `ruleset_arns` and return the ARN the service minted.
async fn create_group_ok(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    ruleset_arns: &[String],
) -> String {
    let (status, response) = create_group(router, name, ruleset_arns).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLicenseAssetGroup({name}) to succeed, got {status} \
         {response}"
    );
    assert_eq!(
        response["Status"].as_str(),
        Some(STATUS_ACTIVE),
        "case {case:?}: expected a created group to be {STATUS_ACTIVE}, got {response}"
    );
    response["LicenseAssetGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no LicenseAssetGroupArn in {response}"))
        .to_string()
}

/// `DeleteLicenseAssetRuleset` for `arn`.
async fn delete_ruleset(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "DeleteLicenseAssetRuleset",
        &json!({"LicenseAssetRulesetArn": arn}),
    )
    .await
}

/// `GetLicenseAssetRuleset` for `arn`.
async fn get_ruleset(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GetLicenseAssetRuleset",
        &json!({"LicenseAssetRulesetArn": arn}),
    )
    .await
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

/// `DeleteLicenseAssetGroup` for `arn`.
async fn delete_group(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "DeleteLicenseAssetGroup",
        &json!({"LicenseAssetGroupArn": arn}),
    )
    .await
}

/// One case of the association table: how many rulesets the group names, which of them
/// the case then tries to delete, and how many groups name it.
#[derive(Debug, Clone, Copy)]
struct AssociationCase {
    /// What the case is called in a failure message.
    case: &'static str,
    /// How many rulesets each group is created against.
    rulesets_per_group: usize,
    /// The index, within that list, of the ruleset the case deletes.
    deleted_index: usize,
    /// How many groups name that ruleset.
    groups: usize,
}

/// A ruleset any stored group names cannot be deleted, and the same delete is accepted
/// once the last group naming it is gone.
///
/// The table spans what the rule generalises over: how many rulesets one group holds,
/// WHERE in that list the deleted ruleset sits (first, middle, last) and how many
/// groups hold it — the refusal stands while ANY of them does, so a ruleset held twice
/// takes two group deletes to free.
#[tokio::test]
async fn a_ruleset_a_group_names_cannot_be_deleted_until_no_group_names_it() {
    let cases = [
        AssociationCase {
            case: "one group, the only ruleset it names",
            rulesets_per_group: 1,
            deleted_index: 0,
            groups: 1,
        },
        AssociationCase {
            case: "one group, the first of three rulesets",
            rulesets_per_group: 3,
            deleted_index: 0,
            groups: 1,
        },
        AssociationCase {
            case: "one group, the middle of three rulesets",
            rulesets_per_group: 3,
            deleted_index: 1,
            groups: 1,
        },
        AssociationCase {
            case: "one group, the last of three rulesets",
            rulesets_per_group: 3,
            deleted_index: 2,
            groups: 1,
        },
        AssociationCase {
            case: "two groups, the second ruleset of each",
            rulesets_per_group: 2,
            deleted_index: 1,
            groups: 2,
        },
        AssociationCase {
            case: "three groups, the only ruleset each names",
            rulesets_per_group: 1,
            deleted_index: 0,
            groups: 3,
        },
    ];

    for AssociationCase {
        case,
        rulesets_per_group,
        deleted_index,
        groups,
    } in cases
    {
        let router = emulator();
        let mut ruleset_arns = Vec::new();
        for index in 0..rulesets_per_group {
            ruleset_arns.push(create_ruleset(&router, case, &format!("ruleset-{index}")).await);
        }
        let deleted = ruleset_arns[deleted_index].clone();

        let mut group_arns = Vec::new();
        for index in 0..groups {
            group_arns
                .push(create_group_ok(&router, case, &format!("group-{index}"), &ruleset_arns).await);
        }

        // Every group but the last is dropped one at a time: while ONE still names the
        // ruleset, the delete is refused.
        for (dropped, group_arn) in group_arns.iter().enumerate() {
            let (status, response) = delete_ruleset(&router, &deleted).await;
            assert_eq!(
                status, 400,
                "case {case:?}: with {} group(s) still naming the ruleset, expected the delete to \
                 be refused, got {status} {response}",
                groups - dropped
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {response}"
            );
            assert_eq!(
                error_message(&response),
                GROUPED_RULESET_MESSAGE,
                "case {case:?}: expected the grouped-ruleset sentence, got {response}"
            );

            // The refused delete changed nothing: the ruleset is still readable.
            let (read_status, read) = get_ruleset(&router, &deleted).await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: expected the refused delete to leave the ruleset readable, got \
                 {read_status} {read}"
            );
            assert_eq!(
                read["LicenseAssetRuleset"]["LicenseAssetRulesetArn"].as_str(),
                Some(deleted.as_str()),
                "case {case:?}: expected the stored ruleset back, got {read}"
            );

            let (group_status, group_response) = delete_group(&router, group_arn).await;
            assert_eq!(
                group_status, 200,
                "case {case:?}: expected DeleteLicenseAssetGroup to succeed, got {group_status} \
                 {group_response}"
            );
            assert_eq!(
                group_response["Status"].as_str(),
                Some(STATUS_DELETED),
                "case {case:?}: expected the delete to answer {STATUS_DELETED}, got \
                 {group_response}"
            );
        }

        // With no group naming it any more, the same delete is accepted and the record
        // is gone.
        let (status, response) = delete_ruleset(&router, &deleted).await;
        assert_eq!(
            status, 200,
            "case {case:?}: with no group naming the ruleset, expected the delete to succeed, got \
             {status} {response}"
        );
        assert_eq!(
            response,
            json!({}),
            "case {case:?}: expected an empty body, got {response}"
        );
        let (read_status, read) = get_ruleset(&router, &deleted).await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: expected the deleted ruleset to resolve to nothing, got {read_status} \
             {read}"
        );
        assert_eq!(
            error_message(&read),
            INVALID_RULESET_ARN_MESSAGE,
            "case {case:?}: expected the unresolvable-ruleset sentence, got {read}"
        );

        // The rulesets the group named BESIDE the deleted one were never associated
        // with a surviving group either, so each of them deletes cleanly too.
        for (index, arn) in ruleset_arns.iter().enumerate() {
            if index == deleted_index {
                continue;
            }
            let (status, response) = delete_ruleset(&router, arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected ruleset {index} to delete once no group names it, got \
                 {status} {response}"
            );
        }
    }
}

/// A ruleset no group ever named is deletable straight away: the gate is the
/// association, not the existence of groups.
#[tokio::test]
async fn an_ungrouped_ruleset_is_deletable_while_other_groups_exist() {
    let router = emulator();
    let grouped = create_ruleset(&router, "ungrouped", "grouped-ruleset").await;
    let ungrouped = create_ruleset(&router, "ungrouped", "ungrouped-ruleset").await;
    let _group = create_group_ok(&router, "ungrouped", "holder", std::slice::from_ref(&grouped)).await;

    let (status, response) = delete_ruleset(&router, &ungrouped).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the ruleset no group names to delete, got {status} {response}",
        "ungrouped"
    );

    let (status, response) = delete_ruleset(&router, &grouped).await;
    assert_eq!(
        status, 400,
        "case {:?}: expected the grouped ruleset to stay, got {status} {response}",
        "ungrouped"
    );
    assert_eq!(
        error_message(&response),
        GROUPED_RULESET_MESSAGE,
        "case {:?}: expected the grouped-ruleset sentence, got {response}",
        "ungrouped"
    );
}

/// A group round-trips through `GetLicenseAssetGroup`: every member the create carried
/// is read back off the stored record, and the delete makes the next read resolve
/// nothing.
#[tokio::test]
async fn a_group_round_trips_through_its_read_and_is_gone_after_its_delete() {
    let case = "round trip";
    let router = emulator();
    let first = create_ruleset(&router, case, "first").await;
    let second = create_ruleset(&router, case, "second").await;
    let group = create_group_ok(&router, case, "fleet", &[first.clone(), second.clone()]).await;

    // The ARN the create minted is the handle the read takes: a regional resource ARN
    // of this service, carrying the Region the request was signed for and the
    // unprefixed hex id a license-asset resource is identified by.
    let prefix = format!("arn:aws:license-manager:{REGION}:{ACCOUNT_ID}:license-asset-group:");
    assert!(
        group.strip_prefix(&prefix).is_some_and(|hex| hex.len() == 32
            && hex
                .chars()
                .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character))),
        "case {case:?}: expected a regional license-asset-group ARN, got {group:?}"
    );

    let (status, response) = get_group(&router, &group).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetLicenseAssetGroup to succeed, got {status} {response}"
    );
    let read = &response["LicenseAssetGroup"];
    assert_eq!(
        read["Name"].as_str(),
        Some("fleet"),
        "case {case:?}: expected the stored name, got {response}"
    );
    assert_eq!(
        read["Description"].as_str(),
        Some("the fleet group"),
        "case {case:?}: expected the stored description, got {response}"
    );
    assert_eq!(
        read["Status"].as_str(),
        Some(STATUS_ACTIVE),
        "case {case:?}: expected the stored status, got {response}"
    );
    assert_eq!(
        read["LicenseAssetGroupArn"].as_str(),
        Some(group.as_str()),
        "case {case:?}: expected the group's own ARN, got {response}"
    );
    assert_eq!(
        read["AssociatedLicenseAssetRulesetARNs"],
        json!([first, second]),
        "case {case:?}: expected the rulesets the create associated, in order, got {response}"
    );
    assert_eq!(
        read["LicenseAssetGroupConfigurations"],
        json!([{"UsageDimension": "Instance"}]),
        "case {case:?}: expected the stored configurations, got {response}"
    );
    assert_eq!(
        read["Properties"],
        json!([{"Key": "owner", "Value": "fleet"}]),
        "case {case:?}: expected the stored properties, got {response}"
    );

    let (status, response) = delete_group(&router, &group).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the group delete to succeed, got {status} {response}"
    );

    for (what, status, response) in [
        ("a read of the deleted group", get_group(&router, &group).await),
        (
            "a second delete of the deleted group",
            delete_group(&router, &group).await,
        ),
    ]
    .map(|(what, (status, response))| (what, status, response))
    {
        assert_eq!(
            status, 400,
            "case {case:?}: expected {what} to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected {what} to answer the modelled ValidationException, got \
             {response}"
        );
        assert_eq!(
            error_message(&response),
            INVALID_GROUP_ARN_MESSAGE,
            "case {case:?}: expected {what} to state the unresolvable-group sentence, got \
             {response}"
        );
    }
}

/// A group is never stored naming a ruleset that does not exist: the create is refused
/// whichever position in the list the unresolvable ARN sits at, and nothing is stored.
#[tokio::test]
async fn a_group_naming_a_ruleset_that_does_not_exist_is_refused() {
    let router = emulator();
    let stored = create_ruleset(&router, "referential integrity", "stored").await;
    // A well-formed ruleset ARN of this service that no create ever minted: the id is
    // the 32 hex characters a minted one carries, so only the STORE can tell it apart.
    let unknown = format!(
        "arn:aws:license-manager:{REGION}:{ACCOUNT_ID}:license-asset-ruleset:{}",
        "0".repeat(32)
    );
    let deleted = create_ruleset(&router, "referential integrity", "deleted").await;
    let (status, _) = delete_ruleset(&router, &deleted).await;
    assert_eq!(status, 200, "the ungrouped ruleset deletes for the setup");

    let cases: [(&str, Vec<String>); 4] = [
        ("the only ARN is unknown", vec![unknown.clone()]),
        (
            "the unknown ARN comes first",
            vec![unknown.clone(), stored.clone()],
        ),
        (
            "the unknown ARN comes last",
            vec![stored.clone(), unknown.clone()],
        ),
        (
            "the ARN names a ruleset that was deleted",
            vec![stored.clone(), deleted.clone()],
        ),
    ];

    for (case, arns) in cases {
        let (status, response) = create_group(&router, &format!("group-{case}"), &arns).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "InvalidParameterValueException",
            "case {case:?}: expected the modelled InvalidParameterValueException, got {response}"
        );
        assert_eq!(
            error_message(&response),
            "AssociatedLicenseAssetRulesetARNs contains an invalid ARN.",
            "case {case:?}: expected the invalid-ARN-list sentence, got {response}"
        );
    }

    // Nothing the refused creates named was associated, so the stored ruleset is still
    // free to delete.
    let (status, response) = delete_ruleset(&router, &stored).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected no refused create to have associated the ruleset, got {status} \
         {response}",
        "referential integrity"
    );
}

/// The repeat of an accepted create reports the group that create minted and mints
/// nothing: one `ClientToken`, one group, one association.
#[tokio::test]
async fn a_repeated_create_mints_one_group_and_one_association() {
    let case = "idempotent create";
    let router = emulator();
    let ruleset = create_ruleset(&router, case, "shared").await;
    let first = create_group_ok(&router, case, "repeat", std::slice::from_ref(&ruleset)).await;
    let second = create_group_ok(&router, case, "repeat", std::slice::from_ref(&ruleset)).await;
    assert_eq!(
        first, second,
        "case {case:?}: expected the repeat to report the group the first call minted"
    );

    // One group, so ONE delete frees the ruleset.
    let (status, response) = delete_group(&router, &first).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the group delete to succeed, got {status} {response}"
    );
    let (status, response) = delete_ruleset(&router, &ruleset).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected one delete of one group to free the ruleset, got {status} \
         {response}"
    );
}

/// How many characters the id of a license-asset resource carries. The model publishes
/// no pattern for either identity — `CreateLicenseAssetGroup.LicenseAssetGroupArn` and
/// `CreateLicenseAssetRulesetArn` are plain `String`s
/// (`smithy_query(query="operation",operation="CreateLicenseAssetGroup,CreateLicenseAssetRuleset")`)
/// — so this width, and the absence of a kind prefix before it, are recorded behavior.
const ASSET_ID_HEX_LEN: usize = 32;

/// Whether `id` is the form a license-asset id is minted in: exactly
/// [`ASSET_ID_HEX_LEN`] LOWERCASE hex characters and nothing else — no kind prefix
/// (`lag-`, `lar-`), no hyphen groups, no upper case.
fn is_unprefixed_hex_id(id: &str) -> bool {
    id.len() == ASSET_ID_HEX_LEN
        && id
            .chars()
            .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character))
}

/// The id of a minted license-asset ARN: what follows
/// `arn:aws:license-manager:<signed Region>:<account>:<resource word>:`.
fn minted_id<'a>(case: &str, arn: &'a str, resource_word: &str) -> &'a str {
    let prefix = format!("arn:aws:license-manager:{REGION}:{ACCOUNT_ID}:{resource_word}:");
    arn.strip_prefix(&prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected an ARN starting {prefix:?}, got {arn:?}")
    })
}

/// The identity this service MINTS for a license-asset resource: its own resource word
/// in the ARN's resource segment, then an id of exactly 32 lowercase hex characters
/// with NO kind prefix before it, in the Region the request was signed for and under
/// the canonical account.
///
/// Asserted as the FORM of the identity rather than as one minted value: the rows span
/// both license-asset resources — the ruleset and the group, which the one rule governs
/// — and several mints of each, so every id is a fresh one of that form, no two mints
/// share an id, every minted ARN resolves back through the resource's own read, and the
/// repeat of a create under the same `ClientToken` reports the identity already minted
/// instead of a second one.
#[tokio::test]
async fn a_minted_license_asset_identity_is_an_unprefixed_hex_id_under_its_resource_word() {
    let router = emulator();
    let mut minted: Vec<String> = Vec::new();

    for nth in ["first", "second", "third"] {
        for (case, resource_word, arn) in [
            (
                format!("ruleset {nth}"),
                "license-asset-ruleset",
                create_ruleset(&router, nth, nth).await,
            ),
            (
                format!("group {nth}"),
                "license-asset-group",
                create_group_ok(
                    &router,
                    nth,
                    &format!("group-{nth}"),
                    &[create_ruleset(&router, nth, &format!("for-group-{nth}")).await],
                )
                .await,
            ),
        ] {
            let id = minted_id(&case, &arn, resource_word);
            assert!(
                is_unprefixed_hex_id(id),
                "case {case:?}: expected an id of {ASSET_ID_HEX_LEN} lowercase hex characters \
                 with no kind prefix, got {id:?} (in {arn:?})"
            );
            assert!(
                !minted.contains(&arn),
                "case {case:?}: expected a fresh identity, got {arn:?} a second time"
            );
            minted.push(arn.clone());

            // The identity is a handle, not decoration: the resource's own read resolves
            // it and reports the very same ARN back off the stored record.
            let (status, response) = if resource_word == "license-asset-ruleset" {
                get_ruleset(&router, &arn).await
            } else {
                get_group(&router, &arn).await
            };
            assert_eq!(
                status, 200,
                "case {case:?}: expected the minted ARN to resolve, got {status} {response}"
            );
            let read = if resource_word == "license-asset-ruleset" {
                response["LicenseAssetRuleset"]["LicenseAssetRulesetArn"].as_str()
            } else {
                response["LicenseAssetGroup"]["LicenseAssetGroupArn"].as_str()
            };
            assert_eq!(
                read,
                Some(arn.as_str()),
                "case {case:?}: expected the read to report the minted identity, got {response}"
            );
        }

        // The identity is minted once per `ClientToken`: a repeat of either create
        // reports the resource it already minted rather than a second identity.
        let repeat_ruleset = create_ruleset(&router, nth, nth).await;
        assert!(
            minted.contains(&repeat_ruleset),
            "case {nth:?}: expected the repeated ruleset create to report the identity it \
             minted, got {repeat_ruleset:?}"
        );
        let repeat_group = create_group_ok(
            &router,
            nth,
            &format!("group-{nth}"),
            &[create_ruleset(&router, nth, &format!("for-group-{nth}")).await],
        )
        .await;
        assert!(
            minted.contains(&repeat_group),
            "case {nth:?}: expected the repeated group create to report the identity it minted, \
             got {repeat_group:?}"
        );
    }
}
