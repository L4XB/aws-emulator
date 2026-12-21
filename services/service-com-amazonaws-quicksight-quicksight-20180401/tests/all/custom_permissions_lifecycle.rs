// SPDX-License-Identifier: CC0-1.0

//! Custom permissions profiles: the create and the read that reports it, end to end
//! over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so what is asserted is what a QuickSight SDK client would see:
//! the route, the status, and a body the handler computed from the shared store.
//!
//! The rule under test: a custom permissions profile is identified by
//! `(AwsAccountId, CustomPermissionsName)`; `CreateCustomPermissions` persists the
//! profile the request describes under that name and reports the ARN it is known by,
//! and `DescribeCustomPermissions` answers from that same record — its ARN, its name,
//! the capabilities the create submitted and the governance configuration it carried,
//! with a member the create did not submit absent rather than invented. A name the
//! account already holds is refused as an existing resource and leaves the profile
//! holding it untouched, and a name the account holds no profile under is a miss. The
//! record is the ACCOUNT's, held under its name, so the region a later call is signed
//! for does not select it — the ARN the create reported is the one every read reports.
//!
//! So the rows below vary what the rule generalises over — the name's form and length,
//! which capabilities are set and to which state, whether a governance configuration is
//! carried, the tags, the account and the signed region — rather than re-running one
//! recorded call.

use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};
use serde_json::{json, Value};

use super::data_source_data_set_lifecycle::Harness;
use super::resource_tags::list_tags;

/// The account most rows use.
const ACCOUNT: &str = "000000000000";
/// A second, unrelated 12-digit account id, for the rows about account keying.
const OTHER_ACCOUNT: &str = "210987654321";
/// The region the harness signs for unless a row says otherwise; it is the region in
/// every ARN below.
const REGION: &str = "us-west-2";
/// A second region, so a row shows the profile's ARN is scoped to the region the request
/// was signed for rather than to a fixed one.
const OTHER_REGION: &str = "eu-central-1";

/// The longest `CustomPermissionsName` the model admits.
/// Source: smithy_query(query="shape", shape="CustomPermissionsName") — len 1..64.
const MAX_NAME_LEN: usize = 64;

/// The bytes a `CustomPermissionsName` is percent-encoded over when it goes into the URI
/// path label `DescribeCustomPermissions` addresses.
///
/// The name admits `+` (pattern `^[a-zA-Z0-9+=,.@_-]+$`), which a URI reads as a space in
/// a form-encoded context, so it is escaped the way an AWS SDK client escapes a label.
/// Source: smithy_query(query="shape", shape="CustomPermissionsName").
const NAME_LABEL: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'%')
    .add(b'/')
    .add(b'?')
    .add(b'#')
    .add(b'+');

/// The ARN a profile created under `(region, account, name)` carries:
/// `arn:aws:quicksight:<region>:<account>:custompermissions/<CustomPermissionsName>`.
fn custom_permissions_arn(region: &str, account: &str, name: &str) -> String {
    format!("arn:aws:quicksight:{region}:{account}:custompermissions/{name}")
}

/// `CreateCustomPermissions`: `POST /accounts/{AwsAccountId}/custom-permissions`.
/// Source: smithy_query(query="operation", operation="CreateCustomPermissions").
async fn create_custom_permissions(
    harness: &Harness,
    region: &str,
    account: &str,
    body: Value,
) -> (u16, Value) {
    harness
        .call_in_region(
            region,
            "POST",
            &format!("/accounts/{account}/custom-permissions"),
            Some(body),
        )
        .await
}

/// `DescribeCustomPermissions`:
/// `GET /accounts/{AwsAccountId}/custom-permissions/{CustomPermissionsName}`.
/// Source: smithy_query(query="operation", operation="DescribeCustomPermissions").
async fn describe_custom_permissions(
    harness: &Harness,
    region: &str,
    account: &str,
    name: &str,
) -> (u16, Value) {
    harness
        .call_in_region(
            region,
            "GET",
            &format!(
                "/accounts/{account}/custom-permissions/{}",
                utf8_percent_encode(name, NAME_LABEL)
            ),
            None,
        )
        .await
}

/// One row of the create-then-read table: what the request carries, and where.
struct Row {
    /// The case label every assertion names.
    case: &'static str,
    region: &'static str,
    account: &'static str,
    name: String,
    /// The `Capabilities` the create submits, or `None` for a create that submits none.
    capabilities: Option<Value>,
    /// The `Governance` the create submits, or `None` for a create that submits none.
    governance: Option<Value>,
    /// The `Tags` the create submits, or `None` for a create that submits none.
    tags: Option<Value>,
}

/// The rows: the name's form and length, which capabilities are set and to which state,
/// whether governance is carried, the tags, the account and the signed region.
///
/// Capability member names are the model's own
/// (smithy_query(query="shape", shape="Capabilities")), their values the members of
/// `CapabilityState` (`ALLOW`, `DENY`), and a governance entry is a
/// `GovernanceCategoryName` mapped to a member of `DefaultCategoryEffect`
/// (`DENY_BY_DEFAULT`) — the `AI` category its documentation names.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain name, with no capabilities and no governance",
            region: REGION,
            account: ACCOUNT,
            name: "analyst-profile".to_string(),
            capabilities: None,
            governance: None,
            tags: None,
        },
        Row {
            case: "every separator the name pattern admits, with both capability states",
            region: REGION,
            account: ACCOUNT,
            name: "ops+team=east,v1.2@dept_a-b".to_string(),
            capabilities: Some(json!({
                "ExportToCsv": "DENY",
                "ExportToExcel": "ALLOW",
                "PrintReports": "DENY",
            })),
            governance: None,
            tags: Some(json!([{ "Key": "team", "Value": "ops" }])),
        },
        Row {
            case: "the shortest name the model admits, governed",
            region: REGION,
            account: ACCOUNT,
            name: "a".to_string(),
            capabilities: Some(json!({ "Dashboard": "ALLOW" })),
            governance: Some(json!({ "DefaultCategoryEffects": { "AI": "DENY_BY_DEFAULT" } })),
            tags: None,
        },
        Row {
            case: "the longest name the model admits, governed with no capabilities",
            region: REGION,
            account: ACCOUNT,
            name: "p".repeat(MAX_NAME_LEN),
            capabilities: None,
            governance: Some(json!({ "DefaultCategoryEffects": { "AI": "DENY_BY_DEFAULT" } })),
            tags: None,
        },
        Row {
            case: "another account's profile of a name the first account also holds",
            region: REGION,
            account: OTHER_ACCOUNT,
            name: "analyst-profile".to_string(),
            capabilities: Some(json!({ "Analysis": "DENY" })),
            governance: None,
            tags: Some(json!([
                { "Key": "cost-centre", "Value": "4711" },
                { "Key": "env", "Value": "prod" },
            ])),
        },
        Row {
            case: "a profile created from another region",
            region: OTHER_REGION,
            account: ACCOUNT,
            name: "eu.reporting".to_string(),
            capabilities: Some(json!({ "ExportToPdf": "ALLOW" })),
            governance: Some(json!({ "DefaultCategoryEffects": { "AI": "DENY_BY_DEFAULT" } })),
            tags: None,
        },
    ]
}

/// The request body a row submits.
fn create_body(row: &Row) -> Value {
    let mut body = json!({ "CustomPermissionsName": row.name });
    if let Some(capabilities) = &row.capabilities {
        body["Capabilities"] = capabilities.clone();
    }
    if let Some(governance) = &row.governance {
        body["Governance"] = governance.clone();
    }
    if let Some(tags) = &row.tags {
        body["Tags"] = tags.clone();
    }
    body
}

#[tokio::test]
async fn a_created_profile_is_persisted_and_reported_by_the_read() {
    let harness = Harness::new();

    for row in rows() {
        let case = row.case;
        let expected_arn = custom_permissions_arn(row.region, row.account, &row.name);

        let (status, body) =
            create_custom_permissions(&harness, row.region, row.account, create_body(&row)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["Arn"],
            json!(expected_arn),
            "case {case:?}: expected Arn {expected_arn:?}, got {body}"
        );
        assert_eq!(
            body["Status"],
            json!(200),
            "case {case:?}: the created profile is reported with the call's status, got {body}"
        );
        assert!(
            body["RequestId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: the create reported no RequestId: {body}"
        );

        let (status, body) =
            describe_custom_permissions(&harness, row.region, row.account, &row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read expected 200, got {status} with {body}"
        );
        let profile = &body["CustomPermissions"];
        assert_eq!(
            profile["Arn"],
            json!(expected_arn),
            "case {case:?}: expected the read to report Arn {expected_arn:?}, got {body}"
        );
        assert_eq!(
            profile["CustomPermissionsName"],
            json!(row.name),
            "case {case:?}: expected the read to report the name it was created under, got {body}"
        );
        // A member the create did not submit is absent from the profile rather than
        // filled in: the model gives `Capabilities` and `Governance` no defaults.
        assert_eq!(
            profile["Capabilities"],
            row.capabilities.clone().unwrap_or(Value::Null),
            "case {case:?}: expected the capabilities the create submitted, got {body}"
        );
        assert_eq!(
            profile["Governance"],
            row.governance.clone().unwrap_or(Value::Null),
            "case {case:?}: expected the governance the create submitted, got {body}"
        );

        // The read changes nothing a later caller sees: the same address answers with
        // the same profile the second time.
        let (repeat_status, repeat_body) =
            describe_custom_permissions(&harness, row.region, row.account, &row.name).await;
        assert_eq!(
            (repeat_status, &repeat_body["CustomPermissions"]),
            (status, &body["CustomPermissions"]),
            "case {case:?}: a second read must report the same profile, got {repeat_status} \
             with {repeat_body}"
        );

        // The profile is the account's, held under its name: a read signed for another
        // region reaches the same record and reports the ARN it was created with.
        let other_region = if row.region == REGION {
            OTHER_REGION
        } else {
            REGION
        };
        let (crossed_status, crossed_body) =
            describe_custom_permissions(&harness, other_region, row.account, &row.name).await;
        assert_eq!(
            (crossed_status, &crossed_body["CustomPermissions"]),
            (status, &body["CustomPermissions"]),
            "case {case:?}: a read signed for {other_region} must report the same profile, got \
             {crossed_status} with {crossed_body}"
        );
    }
}

#[tokio::test]
async fn the_tags_a_create_submitted_are_the_profiles_tags() {
    let harness = Harness::new();

    for row in rows() {
        let case = row.case;
        let arn = custom_permissions_arn(row.region, row.account, &row.name);
        let (status, body) =
            create_custom_permissions(&harness, row.region, row.account, create_body(&row)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create expected 200, got {status} with {body}"
        );

        let (status, body) = list_tags(&harness, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the tag read of {arn:?} expected 200, got {status} with {body}"
        );
        match &row.tags {
            // The list the create carried, in that order.
            Some(tags) => assert_eq!(
                &body["Tags"], tags,
                "case {case:?}: expected the tags the create submitted {tags}, got {body}"
            ),
            // A profile carrying no tags exists and has none, which is an empty list.
            None => assert_eq!(
                body["Tags"],
                json!([]),
                "case {case:?}: a profile created with no tags reports an empty Tags list, \
                 got {body}"
            ),
        }
    }
}

#[tokio::test]
async fn a_name_the_account_already_holds_is_refused_and_keeps_the_held_profile() {
    let harness = Harness::new();

    for row in rows() {
        let case = row.case;
        let expected_arn = custom_permissions_arn(row.region, row.account, &row.name);
        let (status, body) =
            create_custom_permissions(&harness, row.region, row.account, create_body(&row)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first create expected 200, got {status} with {body}"
        );

        // A second create of the same name in the same account, describing a DIFFERENT
        // profile, so the refusal can be told apart from an overwrite.
        let (status, body) = create_custom_permissions(
            &harness,
            row.region,
            row.account,
            json!({
                "CustomPermissionsName": row.name,
                "Capabilities": { "ShareDashboards": "DENY" },
            }),
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: re-creating the profile expected 409, got {status} with {body}"
        );
        assert_eq!(
            body["__type"],
            json!("ResourceExistsException"),
            "case {case:?}: expected ResourceExistsException, got {body}"
        );
        let expected_message = format!("CustomPermissions {expected_arn} already exists");
        assert_eq!(
            body["Message"],
            json!(expected_message),
            "case {case:?}: expected Message {expected_message:?}, got {body}"
        );

        // The refused create wrote nothing: the profile the name holds is still the one
        // the first create persisted.
        let (status, body) =
            describe_custom_permissions(&harness, row.region, row.account, &row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read after the refusal expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["CustomPermissions"]["Capabilities"],
            row.capabilities.clone().unwrap_or(Value::Null),
            "case {case:?}: the refused create must not have changed the held profile, got {body}"
        );
    }
}

#[tokio::test]
async fn a_name_the_account_holds_no_profile_under_is_not_found() {
    let harness = Harness::new();

    // One profile exists, so the misses below are about the name addressed rather than
    // about an empty store.
    let (status, body) = create_custom_permissions(
        &harness,
        REGION,
        ACCOUNT,
        json!({ "CustomPermissionsName": "analyst-profile" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "fixture: the create expected 200, got {status} with {body}"
    );

    // Rows: a name nothing was created under, the held name in another account, a name
    // differing from the held one only in case, and the name forms the pattern admits.
    let rows: Vec<(&str, &str, &str, String)> = vec![
        ("a name nothing created", REGION, ACCOUNT, "nobody".to_string()),
        (
            "the held name in another account",
            REGION,
            OTHER_ACCOUNT,
            "analyst-profile".to_string(),
        ),
        (
            "a name differing only in case from the held one",
            REGION,
            ACCOUNT,
            "Analyst-Profile".to_string(),
        ),
        (
            "a name holding every separator the pattern admits",
            REGION,
            ACCOUNT,
            "ops+team=east,v1.2@dept_a-b".to_string(),
        ),
        (
            "the shortest name the model admits",
            REGION,
            ACCOUNT,
            "a".to_string(),
        ),
        (
            "the longest name the model admits",
            REGION,
            ACCOUNT,
            "p".repeat(MAX_NAME_LEN),
        ),
    ];

    for (case, region, account, name) in rows {
        let (status, body) = describe_custom_permissions(&harness, region, account, &name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the read expected 404, got {status} with {body}"
        );
        assert_eq!(
            body["__type"],
            json!("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {body}"
        );
        let expected_message = format!(
            "CustomPermissions {} is not found",
            custom_permissions_arn(region, account, &name)
        );
        assert_eq!(
            body["Message"],
            json!(expected_message),
            "case {case:?}: expected Message {expected_message:?}, got {body}"
        );
        // The model's `ExceptionResourceType` enum has no member for this resource, so
        // the refusal reports none.
        // Source: smithy_query(query="shape", shape="ExceptionResourceType").
        assert_eq!(
            body["ResourceType"],
            Value::Null,
            "case {case:?}: the enum declares no member for a profile, got {body}"
        );
    }
}
