// SPDX-License-Identifier: CC0-1.0

//! WHICH identities `UpdatePermissions` will hold a Grafana role for, end to end over HTTP.
//!
//! RULE: a constraint this model states only in a member's DOCUMENTATION is enforced by the
//! service that reads it, because the request boundary has no trait to check — so the
//! `SsoId` an `UpdateInstruction` names an identity by must satisfy the form `User$id`
//! documents (an optional ten-hex-character identity-store prefix before a UUID), and a
//! batch carrying one outside it is refused with the modelled `ValidationException` (HTTP
//! 400, `reason` `FIELD_VALIDATION_FAILED`, a `fieldList` naming the member the value
//! arrived in) with NOTHING stored, while every id inside that form is stored and reported
//! back by `ListPermissions`.
//!
//! The rows differ along what the rule generalises over: the hex case of the id and whether
//! it carries the identity-store prefix; which part of the form a refused value breaks (a
//! label, a missing group, a group of the wrong width, a non-hex digit, missing or extra
//! separators, a prefix of the wrong width or outside hex, surrounding text); the size of
//! the value (both published `SsoId` length bounds, which the form is independent of); the
//! action the instruction carries; the identity kind; and WHERE in the batch the refused
//! identity sits.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::{
    service_state, PermissionHolder, SSO_GROUP, SSO_ID_PATTERN, SSO_USER,
};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host every request here names; its first label is the route key this
/// service claims.
const HOST: &str = "grafana.us-east-1.amazonaws.com";

/// The form `User$id` documents for the id of a user or group, written out here
/// independently of the crate so a form the handler widens or narrows fails this suite.
/// Source: `smithy_query(query="shape", shape="User")` — the `id` member's documentation
/// reads "Pattern: `^([0-9a-fA-F]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$`".
const DOCUMENTED_FORM: &str = "^([0-9a-fA-F]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}\
                               -[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$";

/// `SsoId`'s published length bounds, which the request boundary enforces by itself.
/// Source: `smithy_query(query="shape", shape="SsoId")` — `length: {min: 1, max: 47}`.
const ID_MIN_LEN: usize = 1;
const ID_MAX_LEN: usize = 47;

/// The modelled code and `reason` this service refuses a member value with, and the code
/// its request validator refuses a BODY outside the model's own constraints with.
const VALIDATION: &str = "ValidationException";
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";
const BAD_REQUEST: &str = "BadRequestException";

/// Both values of `UserType`, so each row is sent for a user and for a group. Source:
/// `smithy_query(query="shape", shape="UserType")` — `values: ["SSO_USER", "SSO_GROUP"]`.
const EVERY_USER_TYPE: [&str; 2] = [SSO_USER, SSO_GROUP];

/// Both values of `UpdateAction`, so the form is pinned for the instruction that grants a
/// role and the one that takes it away. Source: `smithy_query(query="shape",
/// shape="UpdateAction")` — `values: ["ADD", "REVOKE"]`.
const EVERY_ACTION: [&str; 2] = ["ADD", "REVOKE"];

/// The emulator under test: the router a client talks to, beside the one shared engine its
/// handlers write through, so a case can read the stored records back as persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These cases exercise the service, not SigV4: the requests carry no signature.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    fn reason(&self) -> &str {
        self.body["reason"].as_str().unwrap_or_default()
    }

    /// The `(name, message)` pairs of the refusal's `fieldList`.
    fn field_list(&self) -> Vec<(String, String)> {
        self.body["fieldList"]
            .as_array()
            .map(|fields| {
                fields
                    .iter()
                    .map(|field| {
                        (
                            field["name"].as_str().unwrap_or_default().to_string(),
                            field["message"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The `(userType, id, role)` triples a `ListPermissions` answer reports.
    fn entries(&self) -> Vec<(String, String, String)> {
        self.body["permissions"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| {
                        (
                            entry["user"]["type"].as_str().unwrap_or_default().to_string(),
                            entry["user"]["id"].as_str().unwrap_or_default().to_string(),
                            entry["role"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

async fn call(emulator: &Emulator, method: &str, path: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|document| serde_json::to_vec(&document).expect("serialize the request body"))
        .unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {path} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A workspace to hold permissions.
async fn workspace(emulator: &Emulator) -> String {
    let created = call(
        emulator,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "SERVICE_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the workspace this case needs must be created, got {} with {:?}",
        created.status, created.body
    );
    created.body["workspace"]["id"]
        .as_str()
        .expect("CreateWorkspace answers an id")
        .to_string()
}

/// One `UpdateInstruction`: `action` on `role` for each `(userType, id)` in `users`.
fn instruction(action: &str, role: &str, users: &[(&str, &str)]) -> Value {
    json!({
        "action": action,
        "role": role,
        "users": users
            .iter()
            .map(|(user_type, id)| json!({"id": id, "type": user_type}))
            .collect::<Vec<Value>>(),
    })
}

async fn update(emulator: &Emulator, workspace_id: &str, batch: Vec<Value>) -> Answer {
    call(
        emulator,
        "PATCH",
        &format!("/workspaces/{workspace_id}/permissions"),
        Some(json!({"updateInstructionBatch": batch})),
    )
    .await
}

async fn list(emulator: &Emulator, workspace_id: &str) -> Answer {
    call(
        emulator,
        "GET",
        &format!("/workspaces/{workspace_id}/permissions"),
        None,
    )
    .await
}

/// The permission records the shared store holds for `workspace_id`, as persisted.
fn stored(emulator: &Emulator, workspace_id: &str) -> BTreeMap<PermissionHolder, String> {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let store = state.lock();
    store
        .workspaces
        .get(workspace_id)
        .map(|workspace| workspace.permissions.clone())
        .unwrap_or_default()
}

/// The member the `user`-th identity of the `instruction`-th instruction arrived in, both
/// counted from zero, spelled as a nested list element is: each element contributes a
/// `<1-based index>.member` segment.
fn identity_member(instruction: usize, user: usize) -> String {
    format!(
        "updateInstructionBatch.{}.member.users.{}.member.id",
        instruction + 1,
        user + 1
    )
}

/// (case, the id) — ids OF the documented form: bare and behind the identity-store prefix,
/// in each hex case. The prefixed ones sit on `SsoId`'s published maximum length, which the
/// first test asserts rather than assumes.
fn ids_of_the_documented_form() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a bare UUID in lower-case hex", "4cf4c9e0-1a2b-4c3d-8e9f-0a1b2c3d4e5f"),
        ("a bare UUID in upper-case hex", "4CF4C9E0-1A2B-4C3D-8E9F-0A1B2C3D4E5F"),
        ("a bare UUID in mixed-case hex", "7Bd3A1c2-9F8e-4D7c-B6a5-123456789AbC"),
        ("a bare UUID of decimal digits", "01234567-8901-2345-6789-012345678901"),
        (
            "behind a lower-case identity-store prefix",
            "9f8e7d6c5b-abcdef01-2345-6789-abcd-ef0123456789",
        ),
        (
            "behind an upper-case identity-store prefix",
            "ABCDEF0123-7bd3a1c2-9f8e-4d7c-b6a5-123456789abc",
        ),
        (
            "behind a decimal-digit identity-store prefix",
            "0123456789-11111111-2222-3333-4444-555555555555",
        ),
    ]
}

/// (case, the id) — values INSIDE `SsoId`'s published length and outside the documented
/// form, one per part of the form a value can break.
fn ids_outside_the_documented_form() -> Vec<(&'static str, String)> {
    vec![
        ("a label", "platform-oncall".to_string()),
        ("another label", "finance-readers".to_string()),
        ("a word with no separator at all", "oncall".to_string()),
        (
            "one character, the published minimum length",
            "a".repeat(ID_MIN_LEN),
        ),
        (
            "the published maximum length, but not of the form",
            "a".repeat(ID_MAX_LEN),
        ),
        (
            "a UUID missing its last group",
            "4cf4c9e0-1a2b-4c3d-8e9f".to_string(),
        ),
        (
            "a UUID with a non-hex digit",
            "4cf4c9e0-1a2b-4c3d-8e9f-0a1b2c3d4e5g".to_string(),
        ),
        (
            "a UUID whose first group is one digit short",
            "4cf4c9e-1a2b-4c3d-8e9f-0a1b2c3d4e5f".to_string(),
        ),
        (
            "a UUID whose last group is one digit long",
            "4cf4c9e0-1a2b-4c3d-8e9f-0a1b2c3d4e5ff".to_string(),
        ),
        (
            "a UUID with no separators",
            "4cf4c9e01a2b4c3d8e9f0a1b2c3d4e5f".to_string(),
        ),
        (
            "a UUID with a trailing separator",
            "4cf4c9e0-1a2b-4c3d-8e9f-0a1b2c3d4e5f-".to_string(),
        ),
        (
            "an identity-store prefix of nine characters",
            "9f8e7d6c5-abcdef01-2345-6789-abcd-ef0123456789".to_string(),
        ),
        (
            "an identity-store prefix outside hex",
            "zzzzzzzzzz-abcdef01-2345-6789-abcd-ef0123456789".to_string(),
        ),
        (
            "an identity-store prefix with no separator after it",
            "9f8e7d6c5babcdef01-2345-6789-abcd-ef0123456789".to_string(),
        ),
        (
            "a UUID behind a space",
            " 4cf4c9e0-1a2b-4c3d-8e9f-0a1b2c3d4e5f".to_string(),
        ),
        (
            "a UUID in braces",
            "{4cf4c9e0-1a2b-4c3d-8e9f-0a1b2c3d4e5f}".to_string(),
        ),
    ]
}

/// RULE, from the accepting side: every id OF the documented form is stored and reported
/// back, for either kind of identity.
#[tokio::test]
async fn an_identity_of_the_documented_form_is_stored_and_reported() {
    let emulator = emulator();

    for (case, id) in ids_of_the_documented_form() {
        assert!(
            (ID_MIN_LEN..=ID_MAX_LEN).contains(&id.len()),
            "case {case:?}: the row must sit inside the published length, got {} characters",
            id.len()
        );
        for user_type in EVERY_USER_TYPE {
            // A workspace per row, so each listing reports exactly what this row added.
            let workspace_id = workspace(&emulator).await;
            let applied = update(
                &emulator,
                &workspace_id,
                vec![instruction("ADD", "ADMIN", &[(user_type, id)])],
            )
            .await;
            assert_eq!(
                applied.status, 200,
                "case {case:?} ({user_type}): expected HTTP 200, got {} with {:?}",
                applied.status, applied.body
            );
            assert_eq!(
                applied.body["errors"],
                json!([]),
                "case {case:?} ({user_type}): an applied batch reports no error, got {:?}",
                applied.body
            );
            assert_eq!(
                list(&emulator, &workspace_id).await.entries(),
                vec![(user_type.to_string(), id.to_string(), "ADMIN".to_string())],
                "case {case:?} ({user_type}): the listing must report the stored record, got \
                 {:?}",
                stored(&emulator, &workspace_id)
            );
        }
    }

    // The prefixed form is the longest the documentation admits, and it is exactly the
    // published maximum: the form and the length bound meet there.
    let longest = ids_of_the_documented_form()
        .into_iter()
        .map(|(_, id)| id.len())
        .max()
        .expect("the table is not empty");
    assert_eq!(
        longest, ID_MAX_LEN,
        "the prefixed form sits on SsoId's published maximum, got {longest}"
    );
}

/// RULE, from the refusing side: an id INSIDE the published length and outside the
/// documented form is refused with the modelled `ValidationException` — naming the member
/// it arrived in and quoting the form — and the batch stores nothing.
#[tokio::test]
async fn an_identity_outside_the_documented_form_is_refused_and_stores_nothing() {
    let emulator = emulator();
    let workspace_id = workspace(&emulator).await;

    // A record to be left alone, so a refusal is told apart from an empty workspace.
    let held = "11111111-2222-3333-4444-555555555555";
    let seeded = update(
        &emulator,
        &workspace_id,
        vec![instruction("ADD", "VIEWER", &[(SSO_USER, held)])],
    )
    .await;
    assert_eq!(
        seeded.status, 200,
        "the record this suite keeps must be stored, got {} with {:?}",
        seeded.status, seeded.body
    );
    let kept = stored(&emulator, &workspace_id);

    let expected_member = identity_member(0, 0);
    let expected_message =
        format!("The {expected_member} should satisfy the pattern {DOCUMENTED_FORM}.");
    for (case, id) in ids_outside_the_documented_form() {
        for user_type in EVERY_USER_TYPE {
            for action in EVERY_ACTION {
                let case = format!("{case} ({user_type}, {action})");
                let refused = update(
                    &emulator,
                    &workspace_id,
                    vec![instruction(action, "ADMIN", &[(user_type, id.as_str())])],
                )
                .await;
                assert_eq!(
                    (refused.status, refused.error_code()),
                    (400, VALIDATION),
                    "case {case:?}: expected HTTP 400 {VALIDATION} for id {id:?}, got {} with \
                     {:?}",
                    refused.status,
                    refused.body
                );
                assert_eq!(
                    refused.reason(),
                    FIELD_VALIDATION_FAILED,
                    "case {case:?}: expected reason {FIELD_VALIDATION_FAILED}, got {:?}",
                    refused.body
                );
                assert_eq!(
                    refused.message(),
                    expected_message,
                    "case {case:?}: expected the service's pattern sentence, got {:?}",
                    refused.body
                );
                assert_eq!(
                    refused
                        .field_list()
                        .iter()
                        .map(|(name, _)| name.clone())
                        .collect::<Vec<String>>(),
                    vec![expected_member.clone()],
                    "case {case:?}: the field list names the member that carried the id, got \
                     {:?}",
                    refused.body
                );
                assert_eq!(
                    stored(&emulator, &workspace_id),
                    kept,
                    "case {case:?}: a refused batch must leave the records the workspace held"
                );
            }
        }
    }

    // The refusal is a judgement about the id, not about the operation: the same call with
    // an id of the form is served.
    let granted = update(
        &emulator,
        &workspace_id,
        vec![instruction(
            "ADD",
            "ADMIN",
            &[(SSO_GROUP, "66666666-7777-8888-9999-aaaaaaaaaaaa")],
        )],
    )
    .await;
    assert_eq!(
        granted.status, 200,
        "an id of the documented form is still served, got {} with {:?}",
        granted.status, granted.body
    );
}

/// RULE: the refusal names WHERE the value arrived — the instruction and the identity
/// within it — and the instructions ahead of it are not applied either, so a batch holding
/// one such id stores nothing at all.
#[tokio::test]
async fn the_refusal_names_the_identity_that_broke_the_form() {
    let emulator = emulator();

    // (case, which instruction carries the refused id, which identity within it)
    let rows: [(&str, usize, usize); 4] = [
        ("the first identity of the first instruction", 0, 0),
        ("the last identity of the first instruction", 0, 2),
        ("an identity in the middle of the batch", 1, 1),
        ("the second identity of the last instruction", 2, 1),
    ];
    let outside = "platform-oncall";

    for (case, which_instruction, which_identity) in rows {
        let emulator_workspace = workspace(&emulator).await;
        // Three instructions of three identities each, all of the documented form but the
        // one this row replaces.
        let ids: Vec<Vec<String>> = (0..3)
            .map(|instruction_index| {
                (0..3)
                    .map(|identity_index| {
                        if (instruction_index, identity_index) == (which_instruction, which_identity)
                        {
                            outside.to_string()
                        } else {
                            format!(
                                "{instruction_index:08x}-{identity_index:04x}-3333-4444-555555555555"
                            )
                        }
                    })
                    .collect()
            })
            .collect();
        let batch: Vec<Value> = ids
            .iter()
            .map(|identities| {
                let users: Vec<(&str, &str)> = identities
                    .iter()
                    .map(|id| (SSO_USER, id.as_str()))
                    .collect();
                instruction("ADD", "EDITOR", &users)
            })
            .collect();

        let refused = update(&emulator, &emulator_workspace, batch).await;
        let expected_member = identity_member(which_instruction, which_identity);
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION}, got {} with {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            format!("The {expected_member} should satisfy the pattern {DOCUMENTED_FORM}."),
            "case {case:?}: the sentence must name {expected_member}, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.field_list(),
            vec![(
                expected_member.clone(),
                format!("must satisfy the pattern {DOCUMENTED_FORM}"),
            )],
            "case {case:?}: the field list must name {expected_member}, got {:?}",
            refused.body
        );
        assert!(
            stored(&emulator, &emulator_workspace).is_empty(),
            "case {case:?}: no instruction of a refused batch is applied, got {:?}",
            stored(&emulator, &emulator_workspace)
        );
        assert!(
            list(&emulator, &emulator_workspace)
                .await
                .entries()
                .is_empty(),
            "case {case:?}: the listing must report nothing either, got {:?}",
            stored(&emulator, &emulator_workspace)
        );
    }
}

/// RULE: the LENGTH `SsoId` publishes is the request validator's to enforce — a value past
/// it is refused as a body outside the model's constraints, with that layer's code, rather
/// than by the handler's judgement about the form.
#[tokio::test]
async fn an_identity_past_the_published_length_is_refused_by_the_request_validator() {
    let emulator = emulator();
    let workspace_id = workspace(&emulator).await;

    for (case, id) in [
        ("one character past the maximum", "a".repeat(ID_MAX_LEN + 1)),
        ("far past the maximum", "a".repeat(4 * ID_MAX_LEN)),
    ] {
        let refused = update(
            &emulator,
            &workspace_id,
            vec![instruction("ADD", "ADMIN", &[(SSO_USER, id.as_str())])],
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, BAD_REQUEST),
            "case {case:?}: expected HTTP 400 {BAD_REQUEST}, got {} with {:?}",
            refused.status,
            refused.body
        );
        assert!(
            stored(&emulator, &workspace_id).is_empty(),
            "case {case:?}: a refused batch stores nothing, got {:?}",
            stored(&emulator, &workspace_id)
        );
    }
}

/// RULE: the form the crate enforces is the form the model DOCUMENTS — one statement, which
/// is also the one every refusal quotes.
#[test]
fn the_enforced_form_is_the_documented_one() {
    assert_eq!(
        SSO_ID_PATTERN, DOCUMENTED_FORM,
        "the enforced form must be the one User$id documents, got {SSO_ID_PATTERN:?}"
    );
}

/// RULE, one step on: a `ListPermissions` `nextToken` names the identity a page resumes at,
/// so a token carrying an id outside the documented form is one no listing can have handed
/// out — only an identity of that form is ever stored — and is refused with the modelled
/// `ValidationException`, while the token a listing DID hand out resumes it.
#[tokio::test]
async fn a_resume_token_naming_no_possible_identity_is_refused() {
    let emulator = emulator();
    let workspace_id = workspace(&emulator).await;

    let first = "11111111-2222-3333-4444-555555555555";
    let second = "66666666-7777-8888-9999-aaaaaaaaaaaa";
    let seeded = update(
        &emulator,
        &workspace_id,
        vec![instruction("ADD", "ADMIN", &[(SSO_USER, first), (SSO_USER, second)])],
    )
    .await;
    assert_eq!(
        seeded.status, 200,
        "the two records this case pages over must be stored, got {} with {:?}",
        seeded.status, seeded.body
    );

    // (case, the token sent) — a `UserType` value and the separator, carrying an id no
    // identity could have.
    for (case, token) in [
        ("a user token whose id is a label", format!("{SSO_USER}-platform-oncall")),
        ("a group token whose id is a label", format!("{SSO_GROUP}-finance-readers")),
        ("a token whose id is one character", format!("{SSO_USER}-a")),
        (
            "a token whose id is a UUID missing a group",
            format!("{SSO_USER}-4cf4c9e0-1a2b-4c3d-8e9f"),
        ),
    ] {
        let refused = call(
            &emulator,
            "GET",
            &format!("/workspaces/{workspace_id}/permissions?nextToken={token}"),
            None,
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION} for nextToken {token:?}, got {} with \
             {:?}",
            refused.status,
            refused.body
        );
    }

    // The token the listing issued is served, so the refusal is a judgement about the token.
    let cut = call(
        &emulator,
        "GET",
        &format!("/workspaces/{workspace_id}/permissions?maxResults=1"),
        None,
    )
    .await;
    let token = cut.body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a one-entry page of two leaves a token, got {:?}", cut.body))
        .to_string();
    let resumed = call(
        &emulator,
        "GET",
        &format!("/workspaces/{workspace_id}/permissions?nextToken={token}"),
        None,
    )
    .await;
    assert_eq!(
        resumed.status, 200,
        "the token the listing issued must resume it, got {} with {:?}",
        resumed.status, resumed.body
    );
    assert_eq!(
        resumed.entries(),
        vec![(SSO_USER.to_string(), second.to_string(), "ADMIN".to_string())],
        "the resumed page reports the entry after the one the first page served, got {:?}",
        resumed.body
    );
}
