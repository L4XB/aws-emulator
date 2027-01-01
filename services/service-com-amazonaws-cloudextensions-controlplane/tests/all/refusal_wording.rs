// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the refusals it answers, over the wire.
//!
//! Three rules, each asserted over a table that spans what it generalises over rather than
//! over the one recorded request:
//!
//! 1. the `message` of a modelled error is the short, fixed summary AWS words that error
//!    CLASS with — the same text for every instance of the class, whatever the operation and
//!    whatever the resource — and the details are in the members the shape names for them
//!    (`resourceType`/`identifier`, `conflict`, `reason`/`errors`);
//! 2. a constraint the model declares on a member the request NAMES is refused with the
//!    modelled `ValidationException` carrying the `@required` `reason` and one
//!    `fieldConstraint` naming the member's dotted path, the bound in this service's own
//!    notation and the value the constraint evaluated — the length for a `len` bound, the
//!    value itself for a `regexp` one;
//! 3. a constraint the member shape INSIDE a collection declares is reported at the
//!    COLLECTION member, quoting the collection the request carried and listing every bound
//!    that shape declares.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, duplicate_value, emulator, error_code, error_message,
    field_constraint, id_of, tag_map, uri_label, PARAMETERS_EXTENSION, SECRETS_EXTENSION,
};

/// The summary every `ResourceNotFoundException` of this service carries.
const NOT_FOUND_SUMMARY: &str = "Resource cannot be found";

/// The summary every `ConflictException` carries.
const CONFLICT_SUMMARY: &str = "Conflicting request";

/// The summary every `ValidationException` carries.
const VALIDATION_SUMMARY: &str = "Invalid request";

/// The `reason` a field-level `ValidationException` classifies itself with.
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// One request refused as not found, and the resource the refusal names.
struct NotFound {
    case: &'static str,
    method: &'static str,
    uri: String,
    /// The `resourceType` the refusal names, the resource as this API addresses it.
    resource_type: &'static str,
    /// The `identifier` it echoes: "The identifier that was used in the lookup."
    identifier: String,
}

/// RULE 1, for the not-found class: every instance carries the one fixed summary, and the
/// resource it is about is in `resourceType` and `identifier`.
///
/// The rows span the operations that answer it, the resource classes it names (a profile, an
/// entry, a catalog extension), the read/write split, and both spellings an identifier may
/// take (an id this store minted, and a name).
#[tokio::test]
async fn every_not_found_carries_the_same_summary_and_names_the_resource() {
    let router = emulator();
    let profile = create_profile(&router, "refusal-wording").await;
    let profile_id = id_of(&profile);

    let rows = [
        NotFound {
            case: "a profile read by a name no profile holds",
            method: "GET",
            uri: "/profiles/absent-profile".to_string(),
            resource_type: "Profile",
            identifier: "absent-profile".to_string(),
        },
        NotFound {
            case: "a profile read by an id this store never minted",
            method: "GET",
            uri: "/profiles/aaaaaaaaaaaa0000bbbb".to_string(),
            resource_type: "Profile",
            identifier: "aaaaaaaaaaaa0000bbbb".to_string(),
        },
        NotFound {
            case: "a profile update",
            method: "PATCH",
            uri: "/profiles/absent-profile".to_string(),
            resource_type: "Profile",
            identifier: "absent-profile".to_string(),
        },
        NotFound {
            case: "a profile delete",
            method: "DELETE",
            uri: "/profiles/absent-profile".to_string(),
            resource_type: "Profile",
            identifier: "absent-profile".to_string(),
        },
        NotFound {
            case: "an entry of a profile that does exist",
            method: "GET",
            uri: format!("/profiles/{profile_id}/entries/absent-entry"),
            resource_type: "Entry",
            identifier: "absent-entry".to_string(),
        },
        NotFound {
            case: "an entry update",
            method: "PATCH",
            uri: format!("/profiles/{profile_id}/entries/absent-entry"),
            resource_type: "Entry",
            identifier: "absent-entry".to_string(),
        },
        NotFound {
            case: "an entry delete",
            method: "DELETE",
            uri: format!("/profiles/{profile_id}/entries/absent-entry"),
            resource_type: "Entry",
            identifier: "absent-entry".to_string(),
        },
        NotFound {
            case: "an extension the catalog does not publish",
            method: "GET",
            uri: "/extensions/vendor:absent".to_string(),
            resource_type: "Extension",
            identifier: "vendor:absent".to_string(),
        },
    ];

    for NotFound {
        case,
        method,
        uri,
        resource_type,
        identifier,
    } in rows
    {
        let body = (method == "PATCH").then(|| json!({ "description": "anything" }));
        let (status, refused) = call(&router, method, &uri, body.as_ref()).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            NOT_FOUND_SUMMARY,
            "case {case:?}: the summary is the same for every instance, got {refused}"
        );
        assert_eq!(
            refused["resourceType"],
            json!(resource_type),
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            refused["identifier"],
            json!(identifier),
            "case {case:?}: the refusal echoes the identifier looked up, got {refused}"
        );
    }
}

/// RULE 1, for the conflict class: the summary is fixed and the detail is in `conflict`.
///
/// The rows span the two resources whose names must be unique — a profile within its account
/// and an entry within its profile.
#[tokio::test]
async fn every_conflict_carries_the_same_summary_and_names_the_field() {
    let router = emulator();
    let held = create_profile(&router, "taken-name").await;
    let (status, refused) = call(
        &router,
        "POST",
        "/profiles",
        Some(&json!({ "name": "taken-name" })),
    )
    .await;
    assert_eq!(status, 409, "expected 409, got {status} {refused}");
    assert_eq!(error_code(&refused), "ConflictException", "got {refused}");
    assert_eq!(error_message(&refused), CONFLICT_SUMMARY, "got {refused}");
    assert_eq!(
        duplicate_value(&refused),
        Some((
            "name".to_string(),
            "taken-name".to_string(),
            id_of(&held),
        )),
        "the conflict names the field, the value and the resource holding it, got {refused}"
    );

    let profile = create_profile(&router, "entry-names").await;
    let profile_id = id_of(&profile);
    let (created, first) = create_entry(
        &router,
        &profile_id,
        SECRETS_EXTENSION,
        json!({ "name": "one-entry" }),
    )
    .await;
    assert_eq!(created, 201, "create the first entry: got {first}");
    let (status, refused) = create_entry(
        &router,
        &profile_id,
        PARAMETERS_EXTENSION,
        json!({ "name": "one-entry" }),
    )
    .await;
    assert_eq!(status, 409, "expected 409, got {status} {refused}");
    assert_eq!(error_message(&refused), CONFLICT_SUMMARY, "got {refused}");
    assert_eq!(
        duplicate_value(&refused),
        Some((
            "name".to_string(),
            "one-entry".to_string(),
            id_of(&first),
        )),
        "got {refused}"
    );
}

/// One request refused for a member it names, and what the refusal says about that member.
struct FieldCase {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The dotted path the refusal names, "with nested members joined by dots".
    field: &'static str,
    /// The bound as this service writes it.
    constraint: String,
    /// The value the constraint evaluated: the LENGTH for a `len` bound, the value itself
    /// for a `regexp` one, and nothing for a member whose value a refusal withholds.
    value: Option<String>,
}

/// RULE 2: a constraint on a member the request names is the modelled `ValidationException`,
/// with the summary, the `@required` reason, and one `fieldConstraint` for the member.
///
/// The rows span the constraint classes the model states (`@length` under and over its
/// bounds, `@pattern`, `@range`), the member kinds that carry them (a URI label, a query
/// parameter, a body member, a member nested inside a structure), the operations that take
/// them, and a member whose value the refusal withholds.
#[tokio::test]
async fn a_named_members_constraint_is_the_modelled_validation_exception() {
    let router = emulator();
    let profile = create_profile(&router, "field-rules").await;
    let profile_id = id_of(&profile);
    let (created, entry) = create_entry(&router, &profile_id, SECRETS_EXTENSION, json!({})).await;
    assert_eq!(created, 201, "an entry to address an update to: got {entry}");
    let entry_id = id_of(&entry);
    let role_pattern =
        r"regexp(^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$)";
    let identifier_pattern = r"regexp(^([a-z0-9]{10,63}|[a-z][a-z0-9]+([_-][a-z0-9]+)*)$)";

    let rows = [
        FieldCase {
            case: "a description one character past the update's bound",
            method: "PATCH",
            uri: format!("/profiles/{profile_id}"),
            body: Some(json!({ "description": "d".repeat(257) })),
            field: "description",
            constraint: "len(1,256)".to_string(),
            value: Some("257".to_string()),
        },
        FieldCase {
            case: "a description exactly at the create's bound, one character past it",
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({ "name": "other-profile", "description": "d".repeat(257) })),
            field: "description",
            constraint: "len(1,256)".to_string(),
            value: Some("257".to_string()),
        },
        FieldCase {
            case: "a name one character short of the create's minimum",
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({ "name": "a" })),
            field: "name",
            constraint: "len(2,32)".to_string(),
            value: Some("1".to_string()),
        },
        FieldCase {
            case: "a name outside the name production",
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({ "name": "Not_A_Name" })),
            field: "name",
            constraint: r"regexp(^[a-z][a-z0-9]+([_-][a-z0-9]+)*$)".to_string(),
            value: Some("Not_A_Name".to_string()),
        },
        FieldCase {
            case: "an execution role that is not an IAM role ARN",
            method: "POST",
            uri: format!("/profiles/{profile_id}/entries"),
            body: Some(json!({
                "extensionIdentifier": SECRETS_EXTENSION,
                "executionRole": "arn:aws:iam::000000000000:user/not-a-role",
            })),
            field: "executionRole",
            constraint: role_pattern.to_string(),
            value: Some("arn:aws:iam::000000000000:user/not-a-role".to_string()),
        },
        FieldCase {
            case: "the same role grammar on the clearable member an entry update takes",
            method: "PATCH",
            uri: format!("/profiles/{profile_id}/entries/{entry_id}"),
            body: Some(json!({
                "executionRole": "arn:aws:iam::000000000000:user/not-a-role",
            })),
            field: "executionRole",
            constraint: role_pattern.to_string(),
            value: Some("arn:aws:iam::000000000000:user/not-a-role".to_string()),
        },
        FieldCase {
            case: "an entry name outside the name production, on an update",
            method: "PATCH",
            uri: format!("/profiles/{profile_id}/entries/{entry_id}"),
            body: Some(json!({ "name": "Not_A_Name" })),
            field: "name",
            constraint: r"regexp(^[a-z][a-z0-9]+([_-][a-z0-9]+)*$)".to_string(),
            value: Some("Not_A_Name".to_string()),
        },
        FieldCase {
            case: "a profile default role that is not an IAM role ARN, nested in a structure",
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({
                "name": "nested-member",
                "extensionDefaults": { "executionRole": "arn:aws:s3:::a-bucket-not-a-role" },
            })),
            field: "extensionDefaults.executionRole",
            constraint: role_pattern.to_string(),
            value: Some("arn:aws:s3:::a-bucket-not-a-role".to_string()),
        },
        FieldCase {
            case: "an identifier label outside the identifier production",
            method: "DELETE",
            uri: "/profiles/Not%20An%20Identifier".to_string(),
            body: None,
            field: "identifier",
            constraint: identifier_pattern.to_string(),
            value: Some("Not An Identifier".to_string()),
        },
        FieldCase {
            case: "an identifier label past the identifier's length",
            method: "GET",
            uri: format!("/profiles/{}", "a".repeat(1012)),
            body: None,
            field: "identifier",
            constraint: "len(1,1011)".to_string(),
            value: Some("1012".to_string()),
        },
        FieldCase {
            case: "a page size below the range the model declares",
            method: "GET",
            uri: "/profiles?maxResults=0".to_string(),
            body: None,
            field: "maxResults",
            constraint: "between(1,100)".to_string(),
            value: Some("0".to_string()),
        },
        FieldCase {
            case: "a page size above that range",
            method: "GET",
            uri: "/extensions?maxResults=101".to_string(),
            body: None,
            field: "maxResults",
            constraint: "between(1,100)".to_string(),
            value: Some("101".to_string()),
        },
        FieldCase {
            case: "a continuation token outside the token alphabet",
            method: "GET",
            uri: "/extensions?nextToken=not%20a%20token".to_string(),
            body: None,
            field: "nextToken",
            // A token is DECODED rather than measured, so a character its encoding does not
            // write is named as that character class.
            constraint: "base64Character".to_string(),
            // A token tells the caller nothing it does not already hold, so the refusal
            // names the member and the requirement and echoes no value.
            value: None,
        },
        FieldCase {
            case: "a version selector that is no version prefix",
            method: "POST",
            uri: format!("/profiles/{profile_id}/entries"),
            body: Some(json!({
                "extensionIdentifier": SECRETS_EXTENSION,
                "versionPolicy": { "versionSelector": "latest" },
            })),
            field: "versionPolicy.versionSelector",
            constraint: r"regexp(^(0|[1-9]\d{0,7})(\.[xX*](\.[xX*])?|\.(0|[1-9]\d{0,7})(\.([xX*]|0|[1-9]\d{0,7}))?)?$)".to_string(),
            value: Some("latest".to_string()),
        },
        FieldCase {
            case: "an extension version that is no semantic version",
            method: "GET",
            uri: format!("/extensions/{SECRETS_EXTENSION}?version=2"),
            body: None,
            field: "extensionVersion",
            constraint: r"regexp(^(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})$)"
                .to_string(),
            value: Some("2".to_string()),
        },
    ];

    for FieldCase {
        case,
        method,
        uri,
        body,
        field,
        constraint,
        value,
    } in rows
    {
        let (status, refused) = call(&router, method, &uri, body.as_ref()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            VALIDATION_SUMMARY,
            "case {case:?}: the summary is the same for every instance, got {refused}"
        );
        assert_eq!(
            refused["reason"],
            json!(FIELD_VALIDATION_FAILED),
            "case {case:?}: the reason is @required on the shape, got {refused}"
        );
        assert_eq!(
            field_constraint(&refused),
            Some((field.to_string(), constraint.clone())),
            "case {case:?}: got {refused}"
        );
        let reported = refused["errors"][0]["fieldConstraint"]["value"].clone();
        assert_eq!(
            reported,
            value.map_or(Value::Null, Value::String),
            "case {case:?}: got {refused}"
        );
    }
}

/// A value the clearable members admit as the sentinel that REMOVES what is stored, which
/// the bound a refusal states (`len(1,256)`, the description's own) does not itself admit.
#[tokio::test]
async fn the_clearable_members_admit_the_empty_string() {
    let router = emulator();
    let created = create_profile(&router, "clearing-profile").await;
    let profile_id = id_of(&created);
    let (status, updated) = call(
        &router,
        "PATCH",
        &format!("/profiles/{profile_id}"),
        Some(&json!({ "description": "something to remove" })),
    )
    .await;
    assert_eq!(status, 200, "set the description: got {updated}");

    for (case, body) in [
        (
            "the description cleared",
            json!({ "description": "" }),
        ),
        (
            "the default role cleared",
            json!({ "extensionDefaults": { "executionRole": "" } }),
        ),
    ] {
        let (status, answer) = call(
            &router,
            "PATCH",
            &format!("/profiles/{profile_id}"),
            Some(&body),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the empty string removes the value, got {status} {answer}"
        );
    }

    let (_, read) = call(&router, "GET", &format!("/profiles/{profile_id}"), None).await;
    assert_eq!(
        read["description"],
        Value::Null,
        "the cleared description is gone, got {read}"
    );
}

/// One request carrying a collection whose entries break a bound, and the report it earns.
struct CollectionCase {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The whole report, which names the COLLECTION member rather than the entry.
    report: String,
}

/// RULE 3: a constraint the member shape inside a collection declares is reported at the
/// collection member, quoting the collection and listing every bound that shape declares.
///
/// The rows span the collection kinds (a map's values, a map's keys, a list's elements),
/// both the member the model names and the member the resource-tagging layer in front of
/// this service names, and the operations that carry them.
#[tokio::test]
async fn a_collections_entry_is_reported_at_the_collection_member() {
    let router = emulator();
    let profile = create_profile(&router, "collection-reports").await;
    let profile_id = id_of(&profile);
    let long_value = "v".repeat(257);
    let long_key = "k".repeat(129);
    let tag_value_bounds = "[Member must have length less than or equal to 256, Member must \
                            have length greater than or equal to 0]";
    let tag_key_bounds = "[Member must have length less than or equal to 128, Member must have \
                          length greater than or equal to 1]";

    let rows = [
        CollectionCase {
            case: "a tag value one character past the bound, on a create",
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({ "name": "tagged-profile", "tags": tag_map(&[("env", &long_value)]) })),
            report: format!(
                "1 validation error detected: Value '{{env={long_value}}}' at 'tags' failed to \
                 satisfy constraint: Map value must satisfy constraint: {tag_value_bounds}"
            ),
        },
        CollectionCase {
            case: "a tag key one character past the bound, on a create",
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({ "name": "tagged-profile", "tags": tag_map(&[(&long_key, "v")]) })),
            report: format!(
                "1 validation error detected: Value '{{{long_key}=v}}' at 'tags' failed to \
                 satisfy constraint: Map keys must satisfy constraint: {tag_key_bounds}"
            ),
        },
        CollectionCase {
            case: "a tag value past the bound, on an entry create",
            method: "POST",
            uri: format!("/profiles/{profile_id}/entries"),
            body: Some(json!({
                "extensionIdentifier": SECRETS_EXTENSION,
                "tags": tag_map(&[("env", &long_value)]),
            })),
            report: format!(
                "1 validation error detected: Value '{{env={long_value}}}' at 'tags' failed to \
                 satisfy constraint: Map value must satisfy constraint: {tag_value_bounds}"
            ),
        },
        CollectionCase {
            case: "a tag key named for removal, past the bound",
            method: "DELETE",
            uri: format!(
                "/tags/{}?tagKeys={long_key}",
                uri_label(&format!(
                    "arn:aws:cloudextensions:us-west-2:000000000000:profiles/{profile_id}"
                ))
            ),
            body: None,
            report: format!(
                "1 validation error detected: Value '[{long_key}]' at 'removedTagKeys' failed \
                 to satisfy constraint: Member must satisfy constraint: {tag_key_bounds}"
            ),
        },
    ];

    for CollectionCase {
        case,
        method,
        uri,
        body,
        report,
    } in rows
    {
        let (status, refused) = call(&router, method, &uri, body.as_ref()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {case:?}: the tagging layer's own class, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            report,
            "case {case:?}: got {refused}"
        );
    }

    // Nothing was stored for any of them: a refused create leaves no profile behind.
    let (_, listed) = call(&router, "GET", "/profiles", None).await;
    let names: Vec<&str> = listed["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        names,
        vec!["collection-reports"],
        "a refused create stores nothing, got {listed}"
    );
}
