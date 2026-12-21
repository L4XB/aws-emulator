// SPDX-License-Identifier: CC0-1.0

//! The two refusal sentences this service states across PLANES, asserted where each plane's
//! operations meet: the precondition every resource-policy edit carries, and the absence of
//! the resource a tagging call addresses.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the `{resourceArn}` path label, the
//! `expectedRevisionId` query member and the error envelopes are exercised exactly as a
//! client sees them. The harness, the bot setup and the per-operation calls are the other
//! suites', reused rather than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * EVERY operation that takes `expectedRevisionId` — the policy's replace and delete, and
//!   the statement plane's append and delete — states ONE precondition sentence when the
//!   revision the request names is not the revision the policy is at, whichever plane's edits
//!   took it there; the sentence interpolates the `expectedRevisionId` and the `resourceArn`
//!   the REQUEST carried and discloses nothing of the stored policy, the refused call leaves
//!   the document and the revision where they were, and the same operation at the revision
//!   the policy IS at is served.
//! * a call of the TAGGING plane addressing a resource this control plane does not hold
//!   states the tagging plane's own sentence — the tagging call could not be performed —
//!   which is NOT the read-failure sentence a read of that same absent resource states.
//!
//! The tables span what the rules generalise over: the kind of resource a policy is attached
//! to, the revision an edit names (below the current one, above it, and both bounds the
//! modelled `RevisionId` allows), which operation the request is of, and the shape of the
//! identifier a tagging call names for a resource that was never created.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;

use crate::bot_aliases::describe_alias;
use crate::bot_lifecycle::{create_bot, create_body, emulator, error_code, member, text};
use crate::resource_policies::{delete_policy, update_policy};
use crate::resource_policy_statements::{
    bot_alias_arn, bot_arn, create_statement, delete_statement, describe_policy,
    precondition_sentence, statement,
};
use crate::resource_tags::{list_tags, tag};

/// How many statement appends the setup makes, and so the revision the policy is at when the
/// refusals are asserted. It is deliberately a revision whose digit appears in none of the
/// revisions the refused edits name, so "the stored revision is not disclosed" can be
/// asserted on the sentence directly rather than only through its template.
const APPENDS: u32 = 3;

/// Revisions an edit may name that the policy is not at, with the policy at [`APPENDS`]: one
/// below it, one above it, and the smallest and the largest value the modelled `RevisionId`
/// can carry (`smithy_query(query="shape",shape="RevisionId")`: @length 1..5, @pattern
/// `^[0-9]+$`).
const STALE_REVISIONS: [&str; 5] = ["1", "2", "4", "0", "99999"];

/// The sentence a call of the TAGGING plane states for a resource this control plane does not
/// hold: wholly fixed text, with no variable part at all — the tagging operation could not be
/// performed on the resource. Written here rather than read off the implementation, so the
/// wire contract is what the assertions compare against.
const TAGGING_NOT_FOUND_SENTENCE: &str =
    "Cannot perform tagging operation on resource since it does not exist";

/// The sentence a READ of a bot-scoped resource this service does not hold states, which is
/// what a tagging call must NOT answer.
const READ_NOT_FOUND_SENTENCE: &str = "Failed to retrieve resource since it does not exist";

/// Identifiers of a bot alias that no create ever minted, spanning the shape the modelled
/// `BotAliasId` allows (`smithy_query(query="shape",shape="BotAliasId")`: @length 10..10,
/// @pattern `^(\bTSTALIASID\b|[0-9a-zA-Z]+)$`): the ten characters as letters, as digits, in
/// upper case and in both cases at once.
const NEVER_CREATED_ALIASES: [&str; 4] = ["NeverMade1", "0000000000", "ZZZZZZZZZZ", "aB9cD8eF7g"];

/// A resource-based policy document a replace may carry.
fn policy_document(principal: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowRecognition",
            "Effect": "Allow",
            "Principal": { "AWS": principal },
            "Action": "lex:RecognizeText",
        }],
    })
}

/// The `Sid` of every statement the policy a read reports holds, in the order the document
/// carries them.
fn statement_ids(body: &Value) -> Vec<String> {
    let document: Value = serde_json::from_str(&text(body, "policy")).unwrap_or(Value::Null);
    document["Statement"]
        .as_array()
        .map(|statements| {
            statements
                .iter()
                .map(|statement| statement["Sid"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn every_edit_naming_a_revision_the_policy_is_not_at_states_the_one_precondition_sentence() {
    let router = emulator();
    let bot_id = create_bot(
        &router,
        &create_body("SharedPreconditionBot", 300, json!({})),
    )
    .await;
    let role = format!(
        "arn:aws:iam::{}:role/lex-caller",
        ::emulator_server::emulator_account_id()
    );

    // Both kinds of resource a Lex V2 resource policy can be attached to.
    for (resource_case, resource_arn) in [
        ("a bot", bot_arn(&bot_id)),
        (
            "the alias Amazon Lex keeps for testing it",
            bot_alias_arn(&bot_id, state::TEST_BOT_ALIAS_ID),
        ),
    ] {
        // The policy is created, and its revision advanced, by the STATEMENT plane alone: the
        // precondition the POLICY plane's own edits carry is checked against the same
        // revision, whichever plane's edits took the policy to it.
        let appended: Vec<String> = (1..=APPENDS).map(|nth| format!("Appended{nth}")).collect();
        for statement_id in &appended {
            let (status, body) = create_statement(
                &router,
                &resource_arn,
                &statement(
                    statement_id,
                    "Allow",
                    json!([{ "arn": role }]),
                    json!(["lex:DescribeBot"]),
                ),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {resource_case:?}: the setup append must be served, got {status} {body:?}"
            );
        }
        let current = APPENDS.to_string();

        for stale in STALE_REVISIONS {
            let answers = [
                (
                    "UpdateResourcePolicy",
                    update_policy(
                        &router,
                        &resource_arn,
                        &policy_document(&role),
                        Some(stale),
                    )
                    .await,
                ),
                (
                    "DeleteResourcePolicy",
                    delete_policy(&router, &resource_arn, Some(stale)).await,
                ),
                (
                    "CreateResourcePolicyStatement",
                    create_statement(
                        &router,
                        &resource_arn,
                        &statement(
                            "Refused",
                            "Deny",
                            json!([{ "service": "lambda.amazonaws.com" }]),
                            json!(["lex:DeleteBot"]),
                        ),
                        Some(stale),
                    )
                    .await,
                ),
                (
                    "DeleteResourcePolicyStatement",
                    delete_statement(&router, &resource_arn, &appended[0], Some(stale)).await,
                ),
            ];
            for (operation, (status, body)) in answers {
                let case = format!("{operation} at revision {stale} on {resource_case}");
                let message = text(&body, "message");
                assert_eq!(
                    (status, error_code(&body), message.as_str()),
                    (
                        412,
                        "PreconditionFailedException",
                        precondition_sentence(stale, &resource_arn).as_str()
                    ),
                    "case {case:?}: expected the service's precondition sentence, got {status} \
                     {body:?}"
                );
                // Nothing of the STORED policy reaches the sentence: with the `resourceArn`
                // the request carried elided, the revision the store holds appears nowhere.
                let elided = message.replace(resource_arn.as_str(), "<resourceArn>");
                assert!(
                    !elided.contains(current.as_str()),
                    "case {case:?}: the refusal must not disclose the stored revision \
                     {current:?}, got {message:?}"
                );
            }

            // The refused edits changed nothing: the policy still holds the statements the
            // appends put in it, at the revision they took it to.
            let (status, read) = describe_policy(&router, &resource_arn).await;
            assert_eq!(
                (status, text(&read, "revisionId")),
                (200, current.clone()),
                "case {resource_case:?}/{stale:?}: a refused edit leaves the revision where it \
                 was, got {status} {read:?}"
            );
            assert_eq!(
                statement_ids(&read),
                appended,
                "case {resource_case:?}/{stale:?}: a refused edit leaves the statements where \
                 they were, got {read:?}"
            );
        }

        // And the same operations at the revision the policy IS at are served: what the gate
        // refuses is the mismatch, not the member.
        let (status, body) =
            delete_statement(&router, &resource_arn, &appended[0], Some(&current)).await;
        assert_eq!(
            status, 204,
            "case {resource_case:?}: the statement delete at the current revision must be \
             served, got {status} {body:?}"
        );
        let minted = (APPENDS + 1).to_string();
        let (status, body) = delete_policy(&router, &resource_arn, Some(&minted)).await;
        assert_eq!(
            status, 204,
            "case {resource_case:?}: the policy delete at the revision that edit minted must be \
             served, got {status} {body:?}"
        );
    }
}

#[tokio::test]
async fn a_tagging_call_states_the_tagging_sentence_where_a_read_states_the_read_one() {
    let router = emulator();
    let bot_id = create_bot(&router, &create_body("TaggingSentenceBot", 300, json!({}))).await;

    // One tag the bot really carries, so the read below says what the refusals wrote rather
    // than only that the bot carries nothing.
    let (status, body) = tag(&router, &bot_arn(&bot_id), &json!({ "owner": "ops" })).await;
    assert_eq!(
        status, 200,
        "the setup tag on the bot must be served, got {status} {body:?}"
    );

    for alias_id in NEVER_CREATED_ALIASES {
        // The READ of an alias no create minted states this service's read-failure sentence.
        let (status, read) = describe_alias(&router, &bot_id, alias_id).await;
        let read_message = text(&read, "message");
        assert_eq!(
            (status, error_code(&read), read_message.as_str()),
            (404, "ResourceNotFoundException", READ_NOT_FOUND_SENTENCE),
            "case {alias_id:?}: expected the read-failure sentence, got {status} {read:?}"
        );

        // A TAGGING call addressing that same absent alias states the tagging plane's own
        // sentence instead: the tagging operation could not be performed on it.
        let resource_arn = bot_alias_arn(&bot_id, alias_id);
        for (operation, (status, body)) in [
            (
                "TagResource",
                tag(&router, &resource_arn, &json!({ "release": "r1" })).await,
            ),
            ("ListTagsForResource", list_tags(&router, &resource_arn).await),
        ] {
            let message = text(&body, "message");
            assert_eq!(
                (status, error_code(&body), message.as_str()),
                (404, "ResourceNotFoundException", TAGGING_NOT_FOUND_SENTENCE),
                "case {alias_id:?}: {operation} must state the tagging plane's sentence, got \
                 {status} {body:?}"
            );
            assert_ne!(
                message, read_message,
                "case {alias_id:?}: {operation} must not state the read-failure sentence, got \
                 {message:?}"
            );
        }
    }

    // Nothing a refused tagging call carried was recorded, and addressing an alias minted
    // none: the bot still carries exactly the tag the setup put on it, and every alias named
    // above is still absent.
    let (status, tags) = list_tags(&router, &bot_arn(&bot_id)).await;
    assert_eq!(
        status, 200,
        "the created bot's tags must still be readable, got {status} {tags:?}"
    );
    assert_eq!(
        member(&tags, "tags"),
        json!({ "owner": "ops" }),
        "the refused tagging calls recorded nothing on the bot, got {tags:?}"
    );
    for alias_id in NEVER_CREATED_ALIASES {
        let (status, read) = describe_alias(&router, &bot_id, alias_id).await;
        assert_eq!(
            status, 404,
            "case {alias_id:?}: addressing an alias must not mint one, got {status} {read:?}"
        );
    }
}
