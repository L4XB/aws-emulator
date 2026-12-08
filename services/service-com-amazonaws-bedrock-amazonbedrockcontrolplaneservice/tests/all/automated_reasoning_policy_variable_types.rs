// SPDX-License-Identifier: CC0-1.0

//! The TYPE of an Automated Reasoning policy's variable, end to end over
//! `CreateAutomatedReasoningPolicy` and `UpdateAutomatedReasoningPolicy`.
//!
//! The rule under test: **a variable's `type` has to name a type the policy DEFINES — one of
//! Amazon Bedrock's built-in primitives, or a custom type the definition's own `types` declare
//! — and a definition naming anything else is refused with the modelled `ValidationException`
//! (HTTP 400) before the policy is written.** A variable's type is what a rule over it
//! constrains, so a definition carrying one that resolves to nothing is no formal logic at all:
//! the policy would validate every response it was asked about, and the hash the create
//! answers would pin a definition Amazon Bedrock never accepted.
//!
//! The built-in names are the ones
//! `smithy_query(query="doc",shape="AutomatedReasoningPolicyDefinitionVariable",member="type")`
//! lists — "Valid types include bool, int, real, enum, and custom types that you can provide" —
//! read beside the other spellings of the same primitives, and a name is matched without regard
//! to case, since `AutomatedReasoningPolicyDefinitionTypeName` admits either case for one name.
//! The member's own `@pattern` admits any identifier, so the rule is semantic and this is where
//! it is pinned.
//!
//! The rows differ along what the rule generalises over: which spelling and which case the
//! type is written in, whether it is a built-in or a custom type, whether the definition
//! declares any custom types at all, which variable of several carries the offending type, and
//! whether the definition reaches the service through the create or through the update.

use serde_json::{json, Value};

use crate::support::{emulator, label, Reply};

/// The modelled refusal a definition naming a type the policy does not define is answered
/// with: HTTP 400 and the `ValidationException` the operation declares.
const REFUSED_STATUS: u16 = 400;
const REFUSED_CODE: &str = "ValidationException";

/// One policy definition carrying `variables` and, where the row declares them, the custom
/// `types` those variables may name. A rule id is `^[A-Z][0-9A-Z]{11}$`.
fn definition(types: Vec<Value>, variables: Vec<(&str, &str)>) -> Value {
    let variables: Vec<Value> = variables
        .into_iter()
        .map(|(name, named_type)| {
            json!({
                "name": name,
                "type": named_type,
                "description": format!("what {name} stands for"),
            })
        })
        .collect();
    json!({
        "version": "1",
        "types": types,
        "variables": variables,
        "rules": [{"id": "ARPOLICYRULE", "expression": "isRaining"}],
    })
}

/// The one custom type a row declares, under `name`.
fn custom_type(name: &str) -> Value {
    json!({
        "name": name,
        "description": "the weather a claim is about",
        "values": [{"value": "Rain"}, {"value": "Sun"}],
    })
}

async fn create(emu: &crate::support::Emulator, name: &str, definition: Value) -> Reply {
    emu.call(
        "POST",
        "/automated-reasoning-policies",
        Some(json!({"name": name, "policyDefinition": definition})),
    )
    .await
}

/// The rows the rule is read over: the definition, and whether the service defines every type
/// its variables name.
fn rows() -> Vec<(&'static str, Value, bool)> {
    vec![
        // Each documented built-in primitive, in the lower case the documentation writes it
        // in: every one of them resolves.
        (
            "the documented built-in primitives, lower case",
            definition(
                vec![],
                vec![
                    ("isRaining", "bool"),
                    ("count", "int"),
                    ("ratio", "real"),
                ],
            ),
            true,
        ),
        // The same primitives in the OTHER cases a type name may be written in, and under the
        // longer spellings of the same primitives: one name, however it is spelled.
        (
            "the same primitives upper-cased and long-spelled",
            definition(
                vec![],
                vec![
                    ("isRaining", "BOOL"),
                    ("alsoRaining", "Boolean"),
                    ("count", "INTEGER"),
                    ("amount", "Number"),
                ],
            ),
            true,
        ),
        // A custom type the definition DECLARES resolves, beside a built-in — the mixed case
        // a real policy is written in.
        (
            "a declared custom type beside a built-in",
            definition(
                vec![custom_type("Weather")],
                vec![("isRaining", "bool"), ("observed", "Weather")],
            ),
            true,
        ),
        // A definition with no variables at all defines every type its variables name, there
        // being none: the rule is over the variables, not over the types.
        (
            "no variables at all",
            definition(vec![custom_type("Weather")], vec![]),
            true,
        ),
        // A name that is no primitive and no declared type resolves to nothing — the case the
        // refusal exists for, with the definition declaring no custom types at all.
        (
            "a name that is no primitive, no custom type declared",
            definition(vec![], vec![("isRaining", "STRING")]),
            false,
        ),
        // The same, where the definition DOES declare a custom type and the variable names
        // another one: declaring types is not what makes a name resolve.
        (
            "a custom type the definition does not declare",
            definition(
                vec![custom_type("Weather")],
                vec![("observed", "Climate")],
            ),
            false,
        ),
        // The offending variable is the LAST of several, every one before it resolving: the
        // whole definition is read rather than its first variable.
        (
            "the last of several variables names no type",
            definition(
                vec![custom_type("Weather")],
                vec![
                    ("isRaining", "bool"),
                    ("observed", "Weather"),
                    ("note", "Text"),
                ],
            ),
            false,
        ),
    ]
}

/// `CreateAutomatedReasoningPolicy` mints the policy exactly for the definitions whose every
/// variable names a type the policy defines, and refuses the rest with the modelled
/// `ValidationException` — writing nothing, which the listing shows.
#[tokio::test]
async fn a_create_admits_a_definition_whose_variable_types_resolve() {
    let emu = emulator();
    let mut minted = 0;
    for (index, (case, declared, resolves)) in rows().into_iter().enumerate() {
        let name = format!("variable-types-{index}");
        let reply = create(&emu, &name, declared).await;
        if resolves {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the definition to be admitted, got {} with {:?}",
                reply.status, reply.body
            );
            minted += 1;
            continue;
        }
        assert_eq!(
            reply.status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS} for a type the policy does not \
             define, got {} with {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some(REFUSED_CODE),
            "case {case:?}: expected the modelled {REFUSED_CODE}, got {:?}",
            reply.error
        );
        // The message names the VARIABLE whose type did not resolve, in double quotes, and
        // nothing else of the request.
        let message = reply.text("message");
        let offending = ["isRaining", "observed", "note"]
            .into_iter()
            .find(|variable| message.contains(&format!("\"{variable}\"")));
        assert!(
            offending.is_some(),
            "case {case:?}: expected the refusal to name the offending variable in quotes, got \
             {message:?}"
        );
        assert!(
            message.ends_with("uses a type that is not defined."),
            "case {case:?}: expected the refusal to say the type is not defined, got {message:?}"
        );
    }

    // A refused create wrote nothing: the account holds exactly the policies the admitted
    // rows minted.
    let listed = emu.call("GET", "/automated-reasoning-policies", None).await;
    assert_eq!(
        listed.status, 200,
        "case \"the listing\": expected HTTP 200, got {} with {:?}",
        listed.status, listed.body
    );
    let held = listed
        .get("automatedReasoningPolicySummaries")
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        held, minted,
        "case \"the listing\": expected only the admitted definitions to have been minted, got \
         {:?}",
        listed.body
    );
}

/// `UpdateAutomatedReasoningPolicy` is held to the same rule, and a refused update leaves the
/// draft exactly as it was — the definition hash included.
#[tokio::test]
async fn an_update_is_held_to_the_same_rule_and_leaves_a_refused_draft_alone() {
    let emu = emulator();
    let created = create(
        &emu,
        "variable-types-updated",
        definition(
            vec![custom_type("Weather")],
            vec![("isRaining", "bool"), ("observed", "Weather")],
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case \"the policy to update\": expected HTTP 200, got {} with {:?}",
        created.status, created.body
    );
    let policy_arn = created.text("policyArn");
    let hash = created.text("definitionHash");

    for (case, declared, resolves) in rows() {
        let reply = emu
            .call(
                "PATCH",
                &format!("/automated-reasoning-policies/{}", label(&policy_arn)),
                Some(json!({"policyDefinition": declared})),
            )
            .await;
        if resolves {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the update to be admitted, got {} with {:?}",
                reply.status, reply.body
            );
            continue;
        }
        assert_eq!(
            reply.status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS} from the update, got {} with {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some(REFUSED_CODE),
            "case {case:?}: expected the modelled {REFUSED_CODE}, got {:?}",
            reply.error
        );
    }

    // The last ADMITTED row is what the draft carries, and a refused update after it changed
    // nothing: the draft's hash is the one that admitted definition hashes to, which is the
    // hash a freshly created policy carrying it reports.
    let read = emu
        .call(
            "GET",
            &format!("/automated-reasoning-policies/{}", label(&policy_arn)),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case \"the draft after the refusals\": expected HTTP 200, got {} with {:?}",
        read.status, read.body
    );
    let twin = create(
        &emu,
        "variable-types-twin",
        definition(vec![custom_type("Weather")], vec![]),
    )
    .await;
    assert_eq!(
        twin.status, 200,
        "case \"the twin policy\": expected HTTP 200, got {} with {:?}",
        twin.status, twin.body
    );
    assert_eq!(
        read.text("definitionHash"),
        twin.text("definitionHash"),
        "case \"the draft after the refusals\": expected the draft to carry the last admitted \
         definition, got {:?}",
        read.body
    );
    assert_ne!(
        read.text("definitionHash"),
        hash,
        "case \"the draft after the refusals\": expected the admitted updates to have moved the \
         draft off the definition it was created with, got {:?}",
        read.body
    );
}
