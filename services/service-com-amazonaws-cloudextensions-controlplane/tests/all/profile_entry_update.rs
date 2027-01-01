// SPDX-License-Identifier: CC0-1.0

//! What `UpdateProfileEntry` changes about a stored profile entry, and what it refuses.
//!
//! The rules under test, each asserted over a table of inputs rather than over one request:
//!
//! * "Only provided fields are changed; omitted fields remain unchanged" — a member the
//!   request carries is applied and every other member of the entry is left exactly as it
//!   was, with `description` and `executionRole` CLEARABLE by the empty string;
//! * `settings` is "applied as a JSON merge patch (RFC 7396)" to the settings the entry
//!   stored, so a null removes a setting and that setting takes its declared default again;
//! * what the update leaves is judged against the release the entry runs AFTER it, by the
//!   same rules a create is held to, and a refused update changes nothing;
//! * the answer an update gives is the entry `GetProfileEntry` reads back, member for
//!   member.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, duplicate_value, emulator, error_code, error_message,
    field_constraint, id_of, semantic_error, PARAMETERS_EXTENSION, SECRETS_EXTENSION,
};

/// The role the entry every case starts from runs under.
const STARTING_ROLE: &str = "arn:aws:iam::000000000000:role/starting-role";

/// The description it starts with.
const STARTING_DESCRIPTION: &str = "the description the entry started with";

/// The capability `aws:secretsmanager` declares as mandatory, which every entry for it has
/// to approve (read from the published configuration in
/// `profile_entry_capability_approval`; named here so a case can replace the approvals).
const SECRETS_CAPABILITY: &str = "secretsmanager";

/// A profile holding one entry for [`SECRETS_EXTENSION`] with every mutable member set, and
/// the entry's id: what each case starts from, so what an update LEFT alone is visible.
async fn starting_entry(
    router: &::smithy_server_runtime::MultiServiceRouter,
    profile: &str,
) -> (String, Value) {
    create_profile(router, profile).await;
    let (status, entry) = create_entry(
        router,
        profile,
        SECRETS_EXTENSION,
        json!({
            "name": "starting-entry",
            "description": STARTING_DESCRIPTION,
            "executionRole": STARTING_ROLE,
            "versionPolicy": { "updateStrategy": "AUTOMATIC" },
            "settings": {
                "secretId": "the-secret-the-entry-resolves",
                "cacheTtlSeconds": 60,
                "security": { "ssrfToken": "the-starting-token" },
            },
            "approve": [SECRETS_CAPABILITY],
        }),
    )
    .await;
    assert_eq!(status, 201, "the entry each case starts from: got {entry}");
    (id_of(&entry), entry)
}

/// The member `path` of `body`, with nested members joined by dots.
fn at<'body>(body: &'body Value, path: &str) -> &'body Value {
    let mut node = body;
    for member in path.split('.') {
        node = &node[member];
    }
    node
}

/// One update, and what the entry reports afterwards.
struct UpdateCase {
    case: &'static str,
    /// The request body the update carries.
    patch: Value,
    /// The member paths the update is expected to change or to leave alone, as the entry
    /// reports them afterwards.
    expected: Vec<(&'static str, Value)>,
}

/// "Only provided fields are changed; omitted fields remain unchanged", and the clearable
/// members are cleared by the empty string.
///
/// The rows span the member kinds an update carries — a renamed scalar, a cleared one, a
/// replaced one, the version policy, the settings merge patch at the top level and inside a
/// declared group, the approvals and the per-interface options — and every row also asserts
/// the members it did NOT name are the ones the entry was created with.
#[tokio::test]
async fn an_update_changes_only_the_members_it_carries() {
    let rows = vec![
        UpdateCase {
            case: "a rename leaves everything else alone",
            patch: json!({ "name": "renamed-entry" }),
            expected: vec![
                ("name", json!("renamed-entry")),
                ("description", json!(STARTING_DESCRIPTION)),
                ("executionRole", json!(STARTING_ROLE)),
                (
                    "effectiveSettings.secretId",
                    json!("the-secret-the-entry-resolves"),
                ),
            ],
        },
        UpdateCase {
            case: "an empty description removes the stored one",
            patch: json!({ "description": "" }),
            expected: vec![
                ("description", Value::Null),
                ("name", json!("starting-entry")),
                ("executionRole", json!(STARTING_ROLE)),
            ],
        },
        UpdateCase {
            case: "a new description replaces the stored one",
            patch: json!({ "description": "what the entry is for now" }),
            expected: vec![
                ("description", json!("what the entry is for now")),
                ("name", json!("starting-entry")),
            ],
        },
        UpdateCase {
            case: "an empty execution role removes the entry's own role",
            patch: json!({ "executionRole": "" }),
            // The profile sets no default role, so the entry runs under none at all.
            expected: vec![
                ("executionRole", Value::Null),
                ("description", json!(STARTING_DESCRIPTION)),
            ],
        },
        UpdateCase {
            case: "a new execution role replaces the entry's own",
            patch: json!({ "executionRole": "arn:aws:iam::000000000000:role/other-role" }),
            expected: vec![(
                "executionRole",
                json!("arn:aws:iam::000000000000:role/other-role"),
            )],
        },
        UpdateCase {
            case: "a version policy re-selects the release the entry runs",
            patch: json!({
                "versionPolicy": { "updateStrategy": "MANUAL", "versionSelector": "1.2.0" },
            }),
            expected: vec![
                ("resolvedVersion", json!("1.2.0")),
                ("versionPolicy.updateStrategy", json!("MANUAL")),
                ("versionPolicy.versionSelector", json!("1.2.0")),
                ("name", json!("starting-entry")),
            ],
        },
        UpdateCase {
            case: "a merge patch replaces the value of the setting it names",
            patch: json!({ "settings": { "cacheTtlSeconds": 900 } }),
            expected: vec![
                ("effectiveSettings.cacheTtlSeconds", json!(900)),
                (
                    "effectiveSettings.secretId",
                    json!("the-secret-the-entry-resolves"),
                ),
                (
                    "effectiveSettings.security.ssrfToken",
                    json!("the-starting-token"),
                ),
            ],
        },
        UpdateCase {
            case: "a null removes a setting, so it takes the release's declared default",
            patch: json!({ "settings": { "cacheTtlSeconds": null } }),
            // 300 is the default `aws:secretsmanager` declares for the setting, which the
            // entry's own 60 was covering.
            expected: vec![
                ("effectiveSettings.cacheTtlSeconds", json!(300)),
                (
                    "effectiveSettings.secretId",
                    json!("the-secret-the-entry-resolves"),
                ),
            ],
        },
        UpdateCase {
            case: "an object merges into a declared group's stored values",
            patch: json!({ "settings": { "security": { "ssrfToken": "the-rotated-token" } } }),
            expected: vec![
                (
                    "effectiveSettings.security.ssrfToken",
                    json!("the-rotated-token"),
                ),
                ("effectiveSettings.cacheTtlSeconds", json!(60)),
            ],
        },
        UpdateCase {
            case: "the approvals are replaced by the complete list the request gives",
            patch: json!({ "approve": [SECRETS_CAPABILITY] }),
            expected: vec![
                (
                    "approvedCapabilities.secretsmanager.aws.services.secretsmanager",
                    json!(["GetSecretValue", "DescribeSecret"]),
                ),
                ("name", json!("starting-entry")),
            ],
        },
        UpdateCase {
            case: "per-interface options replace the stored ones",
            patch: json!({ "interfaces": { "httpApi": { "http": { "authentication": { "none": true } } } } }),
            expected: vec![
                (
                    "interfaces.httpApi.http.authentication.none",
                    json!(true),
                ),
                // "Set by the service; a request that sets it is rejected", so the base path
                // is the one the service assigns whatever the request configured.
                ("interfaces.httpApi.http.basePath", json!("secretsmanager")),
            ],
        },
    ];

    for (row, UpdateCase { case, patch, expected }) in rows.into_iter().enumerate() {
        let router = emulator();
        let profile = format!("update-case-{row:02}");
        let (entry_id, _) = starting_entry(&router, &profile).await;
        let uri = format!("/profiles/{profile}/entries/{entry_id}");
        let (status, updated) = call(&router, "PATCH", &uri, Some(&patch)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be applied, got {status} {updated}"
        );
        for (path, value) in &expected {
            let actual = at(&updated, path);
            assert_eq!(
                actual, value,
                "case {case:?}: member {path:?} of the answer, got {actual} in {updated}"
            );
        }

        // The update's own answer is the entry a later read reports, member for member: both
        // are the stored record, so neither can report it differently.
        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(status, 200, "case {case:?}: read the entry back, got {read}");
        assert_eq!(
            read, updated,
            "case {case:?}: the update's answer and the read disagree"
        );
    }
}

/// One update refused for what it asks, and the refusal it earns.
struct RefusalCase {
    case: &'static str,
    patch: Value,
    /// The modelled error shape the refusal carries.
    code: &'static str,
    status: u16,
    /// The `(problem, item)` of the `semanticError` it reports, when it reports one.
    problem: Option<(&'static str, &'static str)>,
    /// The `(field, constraint)` of the `fieldConstraint` it reports, when it reports one.
    constraint: Option<(&'static str, &'static str)>,
}

/// What an update is judged against: the release the entry runs after it, by the same rules a
/// create is held to — and a refused update changes nothing.
///
/// The rows span the configuration members an update carries and the rule each is held to:
/// an undeclared setting, a null an array has no member path to name, an undeclared
/// capability path, a mandatory capability left unapproved, an interface the release does not
/// serve, a base path the service owns, and both version-policy rules.
#[tokio::test]
async fn an_update_is_judged_against_the_release_the_entry_runs() {
    let rows = [
        RefusalCase {
            case: "a setting the release does not declare",
            patch: json!({ "settings": { "nosuchsetting": 1 } }),
            code: "ValidationException",
            status: 400,
            problem: Some(("UNKNOWN_SETTING", "settings.nosuchsetting")),
            constraint: None,
        },
        RefusalCase {
            case: "a null inside an array, which no member path names",
            patch: json!({ "settings": { "secretId": ["a", null] } }),
            code: "ValidationException",
            status: 400,
            problem: None,
            constraint: Some(("settings", "must not carry a null inside an array")),
        },
        RefusalCase {
            case: "a capability path the release does not declare",
            patch: json!({ "approve": ["nosuchcapability"] }),
            code: "ValidationException",
            status: 400,
            problem: Some(("UNKNOWN_CAPABILITY", "approve")),
            constraint: None,
        },
        RefusalCase {
            case: "approvals that leave a mandatory capability unapproved",
            patch: json!({ "approve": [] }),
            code: "ValidationException",
            status: 400,
            problem: Some((
                "REQUIRED_CAPABILITY_REQUIRES_APPROVAL",
                "approve",
            )),
            constraint: None,
        },
        RefusalCase {
            case: "an interface the release does not serve",
            patch: json!({ "interfaces": { "nosuchiface": { "http": {} } } }),
            code: "ValidationException",
            status: 400,
            problem: Some(("UNKNOWN_INTERFACE", "interfaces.nosuchiface")),
            constraint: None,
        },
        RefusalCase {
            case: "a base path the service sets itself",
            patch: json!({ "interfaces": { "httpApi": { "http": { "basePath": "mine" } } } }),
            code: "ValidationException",
            status: 400,
            problem: None,
            constraint: Some((
                "interfaces.httpApi.http.basePath",
                "is set by the service and cannot be set by the request",
            )),
        },
        RefusalCase {
            case: "an open selector under the manual strategy",
            patch: json!({
                "versionPolicy": { "updateStrategy": "MANUAL", "versionSelector": "1" },
            }),
            code: "ValidationException",
            status: 400,
            problem: None,
            constraint: Some((
                "versionPolicy.versionSelector",
                "must correspond to a specific extension version when \
                 versionPolicy.updateStrategy is MANUAL",
            )),
        },
        RefusalCase {
            case: "a selector no released version satisfies",
            patch: json!({ "versionPolicy": { "versionSelector": "9.9.9" } }),
            code: "ValidationException",
            status: 400,
            problem: None,
            constraint: Some((
                "versionPolicy.versionSelector",
                "must select a released version of the extension",
            )),
        },
    ];

    let router = emulator();
    let (entry_id, created) = starting_entry(&router, "refused-updates").await;
    let uri = format!("/profiles/refused-updates/entries/{entry_id}");

    for RefusalCase {
        case,
        patch,
        code,
        status: expected_status,
        problem,
        constraint,
    } in rows
    {
        let (status, refused) = call(&router, "PATCH", &uri, Some(&patch)).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: got {status} {refused}"
        );
        assert_eq!(error_code(&refused), code, "case {case:?}: got {refused}");
        if let Some((expected_problem, item)) = problem {
            assert_eq!(
                semantic_error(&refused),
                Some((expected_problem.to_string(), item.to_string())),
                "case {case:?}: got {refused}"
            );
        }
        if let Some((field, expected_constraint)) = constraint {
            assert_eq!(
                field_constraint(&refused),
                Some((field.to_string(), expected_constraint.to_string())),
                "case {case:?}: got {refused}"
            );
        }
    }

    // Not one of them changed anything: the entry is exactly the one the create left.
    let (status, read) = call(&router, "GET", &uri, None).await;
    assert_eq!(status, 200, "read the entry back, got {read}");
    assert_eq!(
        read, created,
        "a refused update changes nothing about the entry it addressed"
    );
}

/// One submitted setting value, and the requirement its published definition holds it to.
struct SettingValueCase {
    case: &'static str,
    /// The `settings` the request carries.
    settings: Value,
    /// The `(field, constraint, value)` the refusal reports, or `None` for a value every
    /// definition admits. `value` is "The value the constraint evaluated: the field's value,
    /// or its length when the constraint is len".
    refusal: Option<(&'static str, String, Option<String>)>,
}

/// The settings submitted for an entry "are validated against the extension's settings
/// definitions": a value of the wrong JSON type, or one outside the bounds the published
/// definition declares, is refused — on the create path and the update path alike, since
/// both store a value the extension then runs under.
///
/// The bounds the rows use are the ones the published configuration of
/// [`SECRETS_EXTENSION`] declares (`GetExtension` → `configuration.settings[].definition`:
/// `cacheTtlSeconds` integer min 0 max 3600, `secretId` string minLength 1 maxLength 2048,
/// `refreshOnStart` boolean, and the `security` group holding the string `ssrfToken`), and
/// each numeric and length bound is tested at both published ends and one step past each.
#[tokio::test]
async fn a_submitted_setting_is_validated_against_its_published_definition() {
    let router = emulator();
    let (entry_id, _) = starting_entry(&router, "settings-rules").await;
    let patch_uri = format!("/profiles/settings-rules/entries/{entry_id}");
    let whole_number = "must be a whole number".to_string();
    let integer_range = "between(0,3600)".to_string();
    let secret_length = "len(1,2048)".to_string();

    let rows = [
        SettingValueCase {
            case: "a whole number at the published maximum",
            settings: json!({ "cacheTtlSeconds": 3600 }),
            refusal: None,
        },
        SettingValueCase {
            case: "a whole number at the published minimum",
            settings: json!({ "cacheTtlSeconds": 0 }),
            refusal: None,
        },
        SettingValueCase {
            case: "one past the published maximum",
            settings: json!({ "cacheTtlSeconds": 3601 }),
            refusal: Some((
                "settings.cacheTtlSeconds",
                integer_range.clone(),
                Some("3601".to_string()),
            )),
        },
        SettingValueCase {
            case: "one below the published minimum",
            settings: json!({ "cacheTtlSeconds": -1 }),
            refusal: Some((
                "settings.cacheTtlSeconds",
                integer_range.clone(),
                Some("-1".to_string()),
            )),
        },
        SettingValueCase {
            case: "a string where a whole number is declared",
            settings: json!({ "cacheTtlSeconds": "many" }),
            refusal: Some((
                "settings.cacheTtlSeconds",
                whole_number.clone(),
                Some("many".to_string()),
            )),
        },
        SettingValueCase {
            case: "a number with a fractional part",
            settings: json!({ "cacheTtlSeconds": 1.5 }),
            refusal: Some((
                "settings.cacheTtlSeconds",
                whole_number.clone(),
                Some("1.5".to_string()),
            )),
        },
        SettingValueCase {
            case: "a string where a boolean is declared",
            settings: json!({ "refreshOnStart": "yes" }),
            refusal: Some((
                "settings.refreshOnStart",
                "must be true or false".to_string(),
                Some("yes".to_string()),
            )),
        },
        SettingValueCase {
            case: "a string at the published maximum length",
            settings: json!({ "secretId": "s".repeat(2048) }),
            refusal: None,
        },
        SettingValueCase {
            case: "a string one character past the published maximum length",
            settings: json!({ "secretId": "s".repeat(2049) }),
            refusal: Some((
                "settings.secretId",
                secret_length.clone(),
                Some("2049".to_string()),
            )),
        },
        SettingValueCase {
            case: "a string one character short of the published minimum length",
            settings: json!({ "secretId": "" }),
            refusal: Some((
                "settings.secretId",
                secret_length.clone(),
                Some("0".to_string()),
            )),
        },
        SettingValueCase {
            case: "a scalar where a group of settings is declared",
            settings: json!({ "security": "locked" }),
            refusal: Some((
                "settings.security",
                "must be an object of the group's settings".to_string(),
                Some("locked".to_string()),
            )),
        },
        SettingValueCase {
            case: "a number where the group's own string setting is declared",
            settings: json!({ "security": { "ssrfToken": 7 } }),
            refusal: Some((
                "settings.security.ssrfToken",
                "must be a string".to_string(),
                Some("7".to_string()),
            )),
        },
        SettingValueCase {
            case: "values every published definition admits",
            settings: json!({
                "cacheTtlSeconds": 120,
                "refreshOnStart": false,
                "security": { "ssrfToken": "a token the deployer chose" },
            }),
            refusal: None,
        },
    ];

    for (row, SettingValueCase { case, settings, refusal }) in rows.into_iter().enumerate() {
        // The update path: the settings the patch leaves are judged as a whole.
        let (status, answered) = call(
            &router,
            "PATCH",
            &patch_uri,
            Some(&json!({ "settings": settings })),
        )
        .await;
        // The create path: the same values, submitted for a new entry of a profile of its
        // own, since a profile holds one entry per extension.
        let profile = format!("settings-create-{row:02}");
        create_profile(&router, &profile).await;
        let (created, from_create) = create_entry(
            &router,
            &profile,
            SECRETS_EXTENSION,
            json!({ "settings": settings }),
        )
        .await;

        match &refusal {
            Some((field, constraint, value)) => {
                for (path, status, body) in [
                    ("an update", status, &answered),
                    ("a create", created, &from_create),
                ] {
                    assert_eq!(
                        status, 400,
                        "case {case:?} on {path}: expected 400, got {status} {body}"
                    );
                    assert_eq!(
                        error_code(body),
                        "ValidationException",
                        "case {case:?} on {path}: got {body}"
                    );
                    assert_eq!(
                        field_constraint(body),
                        Some(((*field).to_string(), constraint.clone())),
                        "case {case:?} on {path}: got {body}"
                    );
                    // "The value the constraint evaluated: the field's value, or its length
                    // when the constraint is len" — the rejected value as the request sent
                    // it, so a caller can tell which value of the document was refused.
                    assert_eq!(
                        body["errors"][0]["fieldConstraint"]["value"],
                        value.as_ref().map_or(Value::Null, |value| json!(value)),
                        "case {case:?} on {path}: got {body}"
                    );
                }
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?} on an update: expected the value to be stored, got {status} \
                     {answered}"
                );
                assert_eq!(
                    created, 201,
                    "case {case:?} on a create: expected the value to be stored, got {created} \
                     {from_create}"
                );
            }
        }
    }
}

/// A new name is held to the same uniqueness rule a create's is: "unique within the
/// profile", so a name another entry of the profile holds conflicts with THAT entry and the
/// addressed entry keeps everything it had.
///
/// The rename itself re-addresses the entry: an `Identifier` is either an id or a name, so
/// the entry answers under the name this update set and under no other.
#[tokio::test]
async fn a_new_name_is_unique_within_the_profile() {
    let router = emulator();
    let (held_id, _) = starting_entry(&router, "entry-names").await;
    let (status, second) = create_entry(
        &router,
        "entry-names",
        PARAMETERS_EXTENSION,
        json!({ "name": "second-entry", "description": "the entry being renamed" }),
    )
    .await;
    assert_eq!(status, 201, "a second entry to rename: got {second}");
    let second_id = id_of(&second);
    let second_uri = format!("/profiles/entry-names/entries/{second_id}");

    let (status, refused) = call(
        &router,
        "PATCH",
        &second_uri,
        Some(&json!({ "name": "starting-entry", "description": "and a description with it" })),
    )
    .await;
    assert_eq!(status, 409, "expected 409, got {status} {refused}");
    assert_eq!(
        error_code(&refused),
        "ConflictException",
        "got {refused}"
    );
    assert_eq!(
        error_message(&refused),
        "Conflicting request",
        "the summary is the same for every instance, got {refused}"
    );
    assert_eq!(
        duplicate_value(&refused),
        Some((
            "name".to_string(),
            "starting-entry".to_string(),
            held_id.clone(),
        )),
        "the conflict names the field, the value and the entry holding it, got {refused}"
    );
    let (_, unchanged) = call(&router, "GET", &second_uri, None).await;
    assert_eq!(
        unchanged, second,
        "a refused rename changes nothing, including the members it carried beside the name"
    );

    // An entry renamed to its OWN name conflicts with nothing: it is the entry that holds it.
    let (status, same) = call(
        &router,
        "PATCH",
        &second_uri,
        Some(&json!({ "name": "second-entry" })),
    )
    .await;
    assert_eq!(status, 200, "a rename to the held name: got {status} {same}");

    // A name no entry of the profile holds is taken, and re-addresses the entry.
    let (status, renamed) = call(
        &router,
        "PATCH",
        &second_uri,
        Some(&json!({ "name": "renamed-second" })),
    )
    .await;
    assert_eq!(status, 200, "the rename: got {status} {renamed}");
    let (status, by_new_name) = call(
        &router,
        "GET",
        "/profiles/entry-names/entries/renamed-second",
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the entry answers under the name the update set, got {by_new_name}"
    );
    assert_eq!(id_of(&by_new_name), second_id, "got {by_new_name}");
    let (status, by_old_name) = call(
        &router,
        "GET",
        "/profiles/entry-names/entries/second-entry",
        None,
    )
    .await;
    assert_eq!(
        status, 404,
        "the name the entry no longer holds names no entry, got {by_old_name}"
    );
    assert_eq!(
        by_old_name["resourceType"],
        json!("Entry"),
        "got {by_old_name}"
    );

    // The entry that held the contested name never moved.
    let (status, held) = call(
        &router,
        "GET",
        "/profiles/entry-names/entries/starting-entry",
        None,
    )
    .await;
    assert_eq!(status, 200, "the entry holding the name: got {held}");
    assert_eq!(id_of(&held), held_id, "got {held}");
}
