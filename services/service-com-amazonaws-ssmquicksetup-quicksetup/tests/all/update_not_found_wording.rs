// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the not-found sentence each UPDATE of this service states.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! The rule under test: this service words `ResourceNotFoundException` per OPERATION, so
//! the sentence a 404 carries belongs to the error class of the operation stating it and
//! names the identifiers THAT operation's request carried. Concretely:
//!
//! * `UpdateConfigurationManager` (PUT /configurationManager/{ManagerArn}) states the
//!   fixed text `Configuration manager with specified arn: ` and ` is not found.` around
//!   the ARN its route carried;
//! * `UpdateConfigurationDefinition` (PUT /configurationDefinition/{ManagerArn}/{Id})
//!   addresses one DEFINITION, so it states the fixed text
//!   `Provided quick setup definition id `, ` for a manager arn: ` and
//!   ` could not be found.` around BOTH labels — whichever of the two failed to resolve,
//!   since either way no definition is stored under the pair;
//! * every other route that resolves a configuration-manager ARN keeps the sentence of its
//!   own class, which the rows at the end require of the manager's read and delete and of
//!   `ListConfigurations` (`tests/all/manager_not_found_message.rs` holds that one).
//!
//! The rows span what the rule generalises over: the identifiers the sentences render. The
//! `Id` label is modelled `^[a-z0-9-]{1,20}$` and the `ManagerArn` label
//! `^arn:aws:ssm-quicksetup:([^:]+):(\d{12}):configuration-manager/<uuid>$`
//! (`smithy_query(query="operation", operation="UpdateConfigurationDefinition")`), so the
//! ids below take that pattern's shortest and longest values and its hyphen-and-digit
//! extremes, and the ARNs differ in the uuid — including its hex case, which the pattern
//! admits — because no uuid, account or Region of one run is part of any template. The
//! ARN's Region segment is unbounded (`[^:]+`), so one row takes an ARN past this crate's
//! echo bound (`tests/all/not_found_message_echo_bound.rs` holds that rule) to show the new
//! template bounds what it renders too.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::reserved_tag_keys::{call, create_ok, emulator, error_code, error_message, seeded};

/// Percent-encode a value for use as one `@httpLabel` path segment, which is what an SDK
/// does: a non-greedy label may carry neither a raw `/` nor any byte outside the
/// unreserved set.
fn label(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// The sentence `UpdateConfigurationManager` must answer with for `arn` — written out here
/// rather than read from the crate, so the test pins the text itself.
fn expected_manager_update_message(arn: &str) -> String {
    format!("Configuration manager with specified arn: {arn} is not found.")
}

/// The sentence `UpdateConfigurationDefinition` must answer with for the `{ManagerArn}/{Id}`
/// pair it was given — written out here rather than read from the crate.
fn expected_definition_update_message(arn: &str, id: &str) -> String {
    format!("Provided quick setup definition id {id} for a manager arn: {arn} could not be found.")
}

/// The sentence every other route that resolves a configuration-manager ARN states for an
/// absent one, which the rows at the end require those routes still answer.
fn expected_manager_message(arn: &str) -> String {
    format!("Quick setup manager with arn: {arn} could not be found.")
}

/// `PUT /configurationManager/{ManagerArn}` carrying one renamed member.
async fn update_manager(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "PUT",
        &format!("/configurationManager/{}", label(arn)),
        Some(&json!({ "Name": "renamed" })),
    )
    .await
}

/// `PUT /configurationDefinition/{ManagerArn}/{Id}` carrying one member.
async fn update_definition(router: &MultiServiceRouter, arn: &str, id: &str) -> (u16, Value) {
    call(
        router,
        "PUT",
        &format!(
            "/configurationDefinition/{}/{}",
            label(arn),
            label(id)
        ),
        Some(&json!({ "TypeVersion": "LATEST" })),
    )
    .await
}

/// Assert one refusal: the modelled 404, the modelled error shape, and exactly `expected`
/// under the member the modelled shape names.
fn assert_refusal(case: &str, expected: &str, status: u16, answer: &Value) {
    assert_eq!(
        status, 404,
        "case {case:?}: expected the modelled 404, got {status} / {answer:?}"
    );
    let code = error_code(answer);
    assert_eq!(
        code, "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {code:?} in {answer:?}"
    );
    let actual = error_message(answer);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
    assert_eq!(
        answer.get("Message").and_then(Value::as_str),
        Some(expected),
        "case {case:?}: expected the sentence under `Message`, got {answer:?}"
    );
}

/// A well-formed `ManagerArn` of this account and this endpoint's Region whose uuid is
/// `uuid`, so a row can choose the identifier the sentence renders while staying inside the
/// modelled pattern.
fn arn_of(uuid: &str) -> String {
    format!("arn:aws:ssm-quicksetup:us-west-2:000000000000:configuration-manager/{uuid}")
}

/// Well-formed manager ARNs no create minted, differing only in the uuid — including its
/// hex case, which the modelled pattern admits — because the uuid is no part of either
/// sentence: it must come back exactly as it was sent.
fn unknown_manager_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "a lower-case hex uuid",
            arn_of("11111111-2222-3333-4444-555555555555"),
        ),
        (
            "an all-zero uuid",
            arn_of("00000000-0000-4000-8000-000000000000"),
        ),
        (
            "an upper-case hex uuid",
            arn_of("ABCDEF01-2345-6789-ABCD-EF0123456789"),
        ),
        (
            "a mixed-case hex uuid",
            arn_of("aBcDeF01-2345-6789-aBcD-eF0123456789"),
        ),
    ]
}

/// Definition ids the modelled `Id` pattern `^[a-z0-9-]{1,20}$` admits, spanning its
/// length bounds and the characters it allows: the shortest value, a digit-only one, one of
/// exactly twenty characters, one that is nothing but the hyphen the pattern permits, and a
/// mixed one.
const DEFINITION_IDS: &[(&str, &str)] = &[
    ("the shortest id the pattern admits", "a"),
    ("a digit-only id", "0123456789"),
    ("an id of exactly twenty characters", "release-2024-rollout"),
    ("an id of hyphens alone", "---"),
    ("a mixed id", "cfg-7b-2"),
];

/// Each update states the sentence of its OWN error class for an ARN naming no stored
/// manager: the manager update names the ARN its route carried, and the definition update
/// names both of its labels even though it is the enclosing manager that is absent.
#[tokio::test]
async fn each_update_states_its_own_sentence_for_an_absent_manager() {
    let router = emulator();
    // A manager that exists, so every refusal below is about the identifiers the request
    // carried rather than about an empty store.
    let live = create_ok(&router, "a live manager", &seeded()).await;

    for (arn_case, arn) in unknown_manager_arns() {
        let case = format!("UpdateConfigurationManager on {arn_case}");
        let (status, answer) = update_manager(&router, &arn).await;
        assert_refusal(
            &case,
            &expected_manager_update_message(&arn),
            status,
            &answer,
        );

        for (id_case, id) in DEFINITION_IDS {
            let case = format!("UpdateConfigurationDefinition on {arn_case} with {id_case}");
            let (status, answer) = update_definition(&router, &arn, id).await;
            assert_refusal(
                &case,
                &expected_definition_update_message(&arn, id),
                status,
                &answer,
            );
        }
    }

    // The live manager is still served through the same route, so the refusals above were
    // about the ARNs they named.
    let (status, answer) = update_manager(&router, &live).await;
    assert_eq!(
        status, 200,
        "a stored manager must take the same update, got {status} / {answer:?}"
    );
}

/// The definition update states that same sentence when the MANAGER resolves and the id
/// names no definition of it: the resource the route addresses is the definition, so the
/// sentence is the one of that operation's class either way — and it renders the ARN of the
/// manager that does exist, taken from the request.
#[tokio::test]
async fn the_definition_update_states_its_sentence_for_an_absent_definition() {
    let router = emulator();
    let live = create_ok(&router, "a live manager", &seeded()).await;

    for (id_case, id) in DEFINITION_IDS {
        let case = format!("UpdateConfigurationDefinition under a live manager with {id_case}");
        let (status, answer) = update_definition(&router, &live, id).await;
        assert_refusal(
            &case,
            &expected_definition_update_message(&live, id),
            status,
            &answer,
        );
    }

    // Positive control: the definition the create stored takes the very same update, so the
    // refusals above were about the ids they named.
    let (status, answer) = call(
        &router,
        "GET",
        &format!("/configurationManager/{}", label(&live)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the live manager must be readable, got {status} / {answer:?}"
    );
    let stored_id = answer["ConfigurationDefinitions"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a definition with an Id, got {answer:?}"))
        .to_string();
    let (status, answer) = update_definition(&router, &live, &stored_id).await;
    assert_eq!(
        status, 200,
        "case {stored_id:?}: a stored definition must take the update, got {status} / \
         {answer:?}"
    );
}

/// The two updates' sentences are their own: the routes that READ and DELETE the very same
/// manager, and the listing that resolves the same ARN from its body, keep the sentence of
/// their own class for each of the same ARNs.
#[tokio::test]
async fn the_other_routes_keep_their_own_sentence_for_the_same_arn() {
    let router = emulator();

    for (arn_case, arn) in unknown_manager_arns() {
        let manager = format!("/configurationManager/{}", label(&arn));
        let expected = expected_manager_message(&arn);
        for (operation, (status, answer)) in [
            (
                "GetConfigurationManager",
                call(&router, "GET", &manager, None).await,
            ),
            (
                "DeleteConfigurationManager",
                call(&router, "DELETE", &manager, None).await,
            ),
            (
                "ListConfigurations",
                call(
                    &router,
                    "POST",
                    "/listConfigurations",
                    Some(&json!({ "ManagerArn": &arn })),
                )
                .await,
            ),
        ] {
            let case = format!("{operation} on {arn_case}");
            assert_refusal(&case, &expected, status, &answer);
        }
    }
}

/// The definition update's sentence renders the ARN the request carried only as far as this
/// crate's echo bound, the way every refusal this service words does: the `ManagerArn`
/// pattern leaves its Region segment unbounded, so an ARN past the bound comes back elided
/// rather than whole.
#[tokio::test]
async fn the_definition_update_bounds_the_arn_it_renders() {
    let router = emulator();
    // Source: the bound the crate states for exactly this (`MAX_ECHOED_VALUE` in
    // `src/state.rs`), written out here rather than read from the crate.
    const MAX_ECHOED: usize = 256;
    let oversized = format!(
        "arn:aws:ssm-quicksetup:{}:000000000000:configuration-manager/\
         00000000-0000-4000-8000-000000000000",
        "a".repeat(1_024)
    );
    assert!(
        oversized.len() > MAX_ECHOED,
        "the fixture must be past the echo bound, got {} bytes",
        oversized.len()
    );

    let case = "UpdateConfigurationDefinition on an ARN past the echo bound";
    let (status, answer) = update_definition(&router, &oversized, "cfg-1").await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the modelled 404, got {status} / {answer:?}"
    );
    let actual = error_message(&answer);
    let expected = expected_definition_update_message(
        &format!("{}... [{} bytes]", &oversized[..MAX_ECHOED], oversized.len()),
        "cfg-1",
    );
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
}
