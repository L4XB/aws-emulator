// SPDX-License-Identifier: CC0-1.0

//! A constraint one of a MAP's VALUES broke, and the member AppConfig states it at.
//!
//! RULE: a constraint a model declares on a map's VALUE shape is reported at the MAP MEMBER,
//! stating that shape's WHOLE declared constraint set nested inside `Map value must satisfy
//! constraint: [ … ]` and quoting the map the request carried — so one offending map is ONE
//! validation error however many of its entries, or of one entry's constraints, were broken.
//! A map the model marks `@sensitive` is quoted nowhere: its clause names the member and the
//! requirement alone, because quoting the map there would disclose exactly what the mark
//! withholds.
//!
//! The map a clause quotes is the one the REQUEST carried whichever requirement was broken,
//! so the clause about a map member's OWN `@length` quotes it the same way rather than a
//! count of its entries, which is no value a caller sent — and a marked map's entries are
//! quoted in that clause no more than in the grouped one.
//!
//! The rows span what the rule generalises over: which map and which operation carries it,
//! whether the model MARKS that map, which bound of the value shape the entry broke (the
//! ceiling, the floor), how many entries of one map broke a constraint, and a map's clause
//! stated beside another member's. Every bound is the model's own, read with `smithy_query`
//! and named per row.

use serde_json::{json, Map, Value};

use crate::appconfig_workflow::{json_call, router, Answer};

/// `smithy_query(query="shape", shape="DynamicParameterMap")`: the map `StartDeployment`
/// carries its dynamic extension parameters in is `@sensitive`, and its values target
/// `StringWithLengthBetween1And2048`.
const DYNAMIC_VALUE_SET: &str = "[Member must have length less than or equal to 2048, \
                                 Member must have length greater than or equal to 1]";

/// `smithy_query(query="shape", shape="TagMap")`: an unmarked map whose values target
/// `TagValue`, `@length` 0..256.
const TAG_VALUE_SET: &str = "[Member must have length less than or equal to 256, \
                             Member must have length greater than or equal to 0]";

/// `smithy_query(query="shape", shape="ParameterValueMap")`: an unmarked map whose values
/// target the same shape the dynamic parameters' do.
const PARAMETER_VALUE_SET: &str = DYNAMIC_VALUE_SET;

/// The clause a grouped refusal states at `member`, quoting `map` when the model does not
/// mark it and nothing at all when it does.
fn clause(member: &str, map: Option<&str>, value_set: &str) -> String {
    let stated_value = match map {
        Some(map) => format!("Value '{map}' at"),
        None => "Value at".to_string(),
    };
    format!("{stated_value} '{member}' failed to satisfy constraint: Map value must satisfy constraint: {value_set}")
}

/// One request breaking a constraint of a map's values, and the whole message its refusal
/// must state.
struct Grouped {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
    message: String,
}

/// A value exactly `length` characters long: the filler a row sends for a value past its
/// bound.
fn filler(length: usize) -> String {
    "v".repeat(length)
}

/// Every constraint a map's values break is stated at the map member, over the value
/// shape's whole set, once per offending map.
#[tokio::test]
async fn a_map_values_constraint_is_stated_at_the_map_member() {
    let router = router();
    let deployments = "/applications/app/environments/env/deployments".to_string();
    // The body a `StartDeployment` row carries beside its dynamic parameters: the three
    // members the operation requires, each inside its own constraints, so a row is refused
    // for the map alone.
    let deployment_body = |dynamic: Value| {
        json!({
            "DeploymentStrategyId": "AppConfig.AllAtOnce",
            "ConfigurationProfileId": "abcd123",
            "ConfigurationVersion": "1",
            "DynamicExtensionParameters": dynamic,
        })
    };
    let past_the_ceiling = filler(2049);
    let over_long_tag = filler(257);

    let rows: Vec<Grouped> = vec![
        Grouped {
            case: "a marked map whose value is past its ceiling",
            method: "POST",
            uri: deployments.clone(),
            body: deployment_body(json!({ "ext#limit": past_the_ceiling })),
            message: format!(
                "1 validation error detected: {}",
                clause("dynamicExtensionParameters", None, DYNAMIC_VALUE_SET)
            ),
        },
        Grouped {
            case: "a marked map whose value is under its floor",
            method: "POST",
            uri: deployments.clone(),
            body: deployment_body(json!({ "ext#limit": "" })),
            message: format!(
                "1 validation error detected: {}",
                clause("dynamicExtensionParameters", None, DYNAMIC_VALUE_SET)
            ),
        },
        Grouped {
            case: "two entries of one marked map, which is still one validation error",
            method: "POST",
            uri: deployments.clone(),
            body: deployment_body(json!({
                "ext#limit": past_the_ceiling,
                "ext#floor": "",
            })),
            message: format!(
                "1 validation error detected: {}",
                clause("dynamicExtensionParameters", None, DYNAMIC_VALUE_SET)
            ),
        },
        Grouped {
            case: "an unmarked map, whose clause quotes the map the request carried",
            method: "POST",
            uri: "/applications".to_string(),
            body: json!({ "Name": "grouped", "Tags": { "team": over_long_tag } }),
            message: format!(
                "1 validation error detected: {}",
                clause(
                    "tags",
                    Some(&format!("{{team={over_long_tag}}}")),
                    TAG_VALUE_SET
                )
            ),
        },
        Grouped {
            case: "an unmarked map on another operation",
            method: "POST",
            uri: "/extensionassociations".to_string(),
            body: json!({
                "ExtensionIdentifier": "ext",
                "ResourceIdentifier": "arn:aws:appconfig:us-east-1:000000000000:application/abcd123",
                "Parameters": { "limit": past_the_ceiling },
            }),
            message: format!(
                "1 validation error detected: {}",
                clause(
                    "parameters",
                    Some(&format!("{{limit={past_the_ceiling}}}")),
                    PARAMETER_VALUE_SET
                )
            ),
        },
        Grouped {
            case: "a map's clause beside another member's, which is two validation errors",
            method: "POST",
            uri: deployments,
            body: json!({
                "DeploymentStrategyId": "AppConfig.AllAtOnce",
                "ConfigurationProfileId": "abcd123",
                "ConfigurationVersion": "1",
                "Description": filler(1025),
                "DynamicExtensionParameters": { "ext#limit": past_the_ceiling },
            }),
            message: format!(
                "2 validation errors detected: Value '{}' at 'description' failed to satisfy \
                 constraint: Member must have length less than or equal to 1024; {}",
                filler(1025),
                clause("dynamicExtensionParameters", None, DYNAMIC_VALUE_SET)
            ),
        },
    ];

    for row in &rows {
        let answer = json_call(&router, row.method, &row.uri, &row.body).await;
        let case = row.case;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {:?}",
            answer.error_code()
        );
        let actual = message_of(&answer)
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert_eq!(
            actual, row.message,
            "case {case:?}: expected the message {:?}, got {actual:?}",
            row.message
        );
    }
}

/// `count` entries, keyed so that the keys sort in the order the body writes them: the
/// rendering a clause must quote is then the same whichever order the map is read back in.
/// Returns the map's wire form and that rendering.
fn numbered_map(prefix: &str, count: usize) -> (Value, String) {
    let pairs: Vec<(String, String)> = (1..=count)
        .map(|index| (format!("{prefix}{index:02}"), format!("v{index:02}")))
        .collect();
    let object: Map<String, Value> = pairs
        .iter()
        .map(|(key, value)| (key.clone(), Value::from(value.as_str())))
        .collect();
    let rendered: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    (Value::Object(object), format!("{{{}}}", rendered.join(", ")))
}

/// RULE: a clause about a MAP member quotes the map the request carried, rendered from its
/// entries — the same value its grouped map-value clause quotes — including where the
/// requirement broken is the map's OWN `@length`.
///
/// The rows span what the rule generalises over: which map and which operation carries it,
/// which bound of its own length it breaks and how many entries it holds. Every bound is the
/// model's own (`smithy_query(query="shape", shape="ParameterValueMap,TagMap")`: `@length`
/// 0..10 and 0..50), spelled out per row rather than read off the implementation. A map the
/// model MARKS is the next test's.
#[tokio::test]
async fn a_map_members_own_length_clause_quotes_the_map() {
    let router = router();
    let (eleven_parameters, eleven_rendered) = numbered_map("p", 11);
    let (fifty_one_tags, fifty_one_rendered) = numbered_map("t", 51);

    let rows: Vec<Grouped> = vec![
        Grouped {
            case: "a parameter map one entry past its maximum of 10",
            method: "POST",
            uri: "/extensionassociations".to_string(),
            body: json!({
                "ExtensionIdentifier": "ext",
                "ResourceIdentifier": "arn:aws:appconfig:us-east-1:000000000000:application/abcd123",
                "Parameters": eleven_parameters.clone(),
            }),
            message: format!(
                "1 validation error detected: Value '{eleven_rendered}' at 'parameters' failed \
                 to satisfy constraint: Member must have length less than or equal to 10"
            ),
        },
        Grouped {
            case: "the same map on the operation that updates an association",
            method: "PATCH",
            uri: "/extensionassociations/abcd123".to_string(),
            body: json!({ "Parameters": eleven_parameters }),
            message: format!(
                "1 validation error detected: Value '{eleven_rendered}' at 'parameters' failed \
                 to satisfy constraint: Member must have length less than or equal to 10"
            ),
        },
        Grouped {
            case: "a tag map one entry past its maximum of 50",
            method: "POST",
            uri: "/applications".to_string(),
            body: json!({ "Name": "quoted-map", "Tags": fifty_one_tags }),
            message: format!(
                "1 validation error detected: Value '{fifty_one_rendered}' at 'tags' failed to \
                 satisfy constraint: Member must have length less than or equal to 50"
            ),
        },
    ];

    for row in &rows {
        let answer = json_call(&router, row.method, &row.uri, &row.body).await;
        let case = row.case;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {:?}",
            answer.error_code()
        );
        let actual = message_of(&answer)
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert_eq!(
            actual, row.message,
            "case {case:?}: expected the message {:?}, got {actual:?}",
            row.message
        );
        // The map a clause states is the one the request carried, not a summary of its size.
        assert!(
            !actual.contains("entries"),
            "case {case:?}: a clause states the map, not a count of its entries, got {actual:?}"
        );
    }
}

/// RULE: the entries of a map the model marks `@sensitive` are quoted NOWHERE, including in
/// the clause about that map's own `@length` — the requirement and the member are stated, the
/// map is not.
///
/// The rows are both ends of that map's own bound (`smithy_query(query="shape",
/// shape="DynamicParameterMap")`: `@length` 1..10, and `@sensitive`), since a clause about
/// either end is one that would otherwise quote the map.
#[tokio::test]
async fn a_marked_maps_entries_are_quoted_in_no_length_clause() {
    let router = router();
    let (eleven_dynamic, eleven_rendered) = numbered_map("d", 11);
    let deployment_body = |dynamic: Value| {
        json!({
            "DeploymentStrategyId": "AppConfig.AllAtOnce",
            "ConfigurationProfileId": "abcd123",
            "ConfigurationVersion": "1",
            "DynamicExtensionParameters": dynamic,
        })
    };

    // (case, the request body, the requirement the clause must state)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "one entry past the maximum of 10",
            deployment_body(eleven_dynamic),
            "Member must have length less than or equal to 10",
        ),
        (
            "one entry below the minimum of 1",
            deployment_body(json!({})),
            "Member must have length greater than or equal to 1",
        ),
    ];

    for (case, body, requirement) in &rows {
        let answer = json_call(
            &router,
            "POST",
            "/applications/app/environments/env/deployments",
            body,
        )
        .await;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let actual = message_of(&answer)
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert!(
            actual.contains(&format!(
                "at 'dynamicExtensionParameters' failed to satisfy constraint: {requirement}"
            )),
            "case {case:?}: expected the clause to name the member and state {requirement:?}, \
             got {actual:?}"
        );
        let rendered = String::from_utf8_lossy(&answer.body).to_string();
        assert!(
            !rendered.contains(&eleven_rendered) && !rendered.contains("d01"),
            "case {case:?}: a marked map's entries must be quoted nowhere in the refusal, got \
             {rendered:?}"
        );
    }
}

/// A marked map's value never reaches the refusal, whichever member of the request carried
/// it: the clause states the member and the requirement, and the submitted bytes appear
/// nowhere in the body.
#[tokio::test]
async fn a_marked_maps_value_is_never_quoted() {
    let router = router();
    let secret = filler(2049);
    let answer = json_call(
        &router,
        "POST",
        "/applications/app/environments/env/deployments",
        &json!({
            "DeploymentStrategyId": "AppConfig.AllAtOnce",
            "ConfigurationProfileId": "abcd123",
            "ConfigurationVersion": "1",
            "DynamicExtensionParameters": { "ext#limit": secret },
        }),
    )
    .await;
    assert_eq!(
        answer.status,
        400,
        "expected the modelled refusal's 400, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    let body = String::from_utf8_lossy(&answer.body).to_string();
    assert!(
        !body.contains(&secret[..64]),
        "a marked map's value must not be quoted anywhere in the refusal, got {body:?}"
    );
}

/// The refusal's message, in the member this service's model declares for it.
fn message_of(answer: &Answer) -> Option<String> {
    answer.string("Message")
}
