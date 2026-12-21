// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Lex Models V2 resource-policy STATEMENT slice:
//! `CreateResourcePolicyStatement` and `DeleteResourcePolicyStatement`, read back through
//! `DescribeResourcePolicy`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the `{resourceArn}` path label, the modelled
//! constraints and the error envelopes are exercised exactly as a client sees them. The
//! harness and the bot setup are the other suites', reused rather than copied.
//!
//! THE RULE UNDER TEST: a statement call edits the resource policy of the bot or bot alias its
//! `resourceArn` names — adding its statement to the policy the resource carries, or creating
//! that policy when it carries none — and every edit mints the next revision of it, which is
//! the token `expectedRevisionId` names. A statement is identified within the policy by its
//! `statementId`, which is the `Sid` of the statement the document holds: a name the policy
//! already holds is refused, a delete removes exactly the statement its name addresses, and a
//! delete of the LAST statement leaves the resource carrying no policy at all. A statement
//! call refused for a stale `expectedRevisionId`, or for a `statementId` the policy does not
//! hold, states the service's sentence for that refusal, interpolating only values the
//! REQUEST carried.
//!
//! The tables span what the rule generalises over: the KIND of resource the policy is attached
//! to (a bot and the alias Amazon Lex keeps for testing it), the kind of principal a statement
//! names (an IAM principal by ARN, an Amazon Web Services service), the number of actions and
//! principals one statement carries (one, several), the effect it states (`Allow`, `Deny`), and
//! the revision an edit names (none, the one the policy is at, one it has moved past).

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, create_bot, create_body, emulator, error_code, member, text};

/// The Region the suite's credential scope names, and so the Region the ARNs it builds carry
/// (`crate::bot_lifecycle::AUTHORIZATION`).
const REGION: &str = "us-east-1";

/// The ARN of a bot: `arn:aws:lex:<region>:<account>:bot/<botId>`.
pub(crate) fn bot_arn(bot_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:bot/{bot_id}",
        ::emulator_server::emulator_account_id()
    )
}

/// The ARN of one alias of one bot.
pub(crate) fn bot_alias_arn(bot_id: &str, bot_alias_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:bot-alias/{bot_id}/{bot_alias_id}",
        ::emulator_server::emulator_account_id()
    )
}

/// An ARN percent-encoded into an `@httpLabel` the way an SDK encodes a label value.
fn label(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// `DescribeResourcePolicy`: `GET /policy/{resourceArn}`.
pub(crate) async fn describe_policy(
    router: &MultiServiceRouter,
    resource_arn: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/policy/{}", label(resource_arn)),
        None,
    )
    .await
}

/// `CreateResourcePolicyStatement`: `POST /policy/{resourceArn}/statements`.
pub(crate) async fn create_statement(
    router: &MultiServiceRouter,
    resource_arn: &str,
    body: &Value,
    expected_revision_id: Option<&str>,
) -> (u16, Value) {
    let uri = match expected_revision_id {
        None => format!("/policy/{}/statements", label(resource_arn)),
        Some(revision) => format!(
            "/policy/{}/statements?expectedRevisionId={revision}",
            label(resource_arn)
        ),
    };
    call(router, "POST", &uri, Some(body.clone())).await
}

/// `DeleteResourcePolicyStatement`:
/// `DELETE /policy/{resourceArn}/statements/{statementId}`.
pub(crate) async fn delete_statement(
    router: &MultiServiceRouter,
    resource_arn: &str,
    statement_id: &str,
    expected_revision_id: Option<&str>,
) -> (u16, Value) {
    let uri = match expected_revision_id {
        None => format!("/policy/{}/statements/{statement_id}", label(resource_arn)),
        Some(revision) => format!(
            "/policy/{}/statements/{statement_id}?expectedRevisionId={revision}",
            label(resource_arn)
        ),
    };
    call(router, "DELETE", &uri, None).await
}

/// The statement body a create sends: who is allowed or denied which actions.
pub(crate) fn statement(
    statement_id: &str,
    effect: &str,
    principal: Value,
    action: Value,
) -> Value {
    json!({
        "statementId": statement_id,
        "effect": effect,
        "principal": principal,
        "action": action,
    })
}

/// The policy document a read reports, parsed back into JSON.
fn document(body: &Value) -> Value {
    serde_json::from_str(&text(body, "policy")).unwrap_or(Value::Null)
}

/// The statement the document holds under `statement_id`, or `Null` when it holds none.
fn held(document: &Value, statement_id: &str) -> Value {
    document["Statement"]
        .as_array()
        .and_then(|statements| {
            statements
                .iter()
                .find(|statement| statement["Sid"] == json!(statement_id))
        })
        .cloned()
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn statements_build_the_policy_up_and_dissolve_it_again() {
    let router = emulator();
    let bot_id = create_bot(&router, &create_body("PolicyStatementBot", 300, json!({}))).await;
    let role = format!(
        "arn:aws:iam::{}:role/lex-caller",
        ::emulator_server::emulator_account_id()
    );

    // Each kind of resource a Lex V2 resource policy can be attached to, built up and
    // dissolved on its own: the two carry their own policies and their own revisions.
    let resources = [
        ("a bot", bot_arn(&bot_id)),
        (
            "the alias Amazon Lex keeps for testing it",
            bot_alias_arn(&bot_id, state::TEST_BOT_ALIAS_ID),
        ),
    ];

    for (resource_case, resource_arn) in &resources {
        // A fresh resource carries no policy at all.
        let (status, body) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {resource_case:?}: a fresh resource must carry no policy, got {status} \
             {body:?}"
        );
        assert_eq!(
            text(&body, "message"),
            format!(
                "There is no policy for resourceArn {resource_arn}. Create a resource-based \
                 policy and try your request again."
            ),
            "case {resource_case:?}: expected the no-policy sentence, got {body:?}"
        );

        // (case, the statement, the revision the policy is at once it is added)
        let rows: Vec<(&str, Value, &str)> = vec![
            (
                "an allow of one action to one IAM principal",
                statement(
                    "allowOneAction",
                    "Allow",
                    json!([{ "arn": role }]),
                    json!(["lex:DescribeBot"]),
                ),
                "1",
            ),
            (
                "an allow of several actions to several principals",
                statement(
                    "allowSeveralActions",
                    "Allow",
                    json!([{ "arn": role }, { "service": "lambda.amazonaws.com" }]),
                    json!(["lex:ListBotLocales", "lex:ListIntents"]),
                ),
                "2",
            ),
            (
                "a deny of every action of the service",
                statement(
                    "denyEverything",
                    "Deny",
                    json!([{ "service": "lambda.amazonaws.com" }]),
                    json!(["lex:*"]),
                ),
                "3",
            ),
        ];

        let mut added: Vec<String> = Vec::new();
        for (case, body, revision) in &rows {
            let (status, answered) = create_statement(&router, resource_arn, body, None).await;
            assert_eq!(
                (status, text(&answered, "resourceArn"), text(&answered, "revisionId")),
                (200, resource_arn.to_string(), (*revision).to_string()),
                "case {resource_case:?}/{case:?}: the create must answer the resource and the \
                 revision it minted, got {status} {answered:?}"
            );

            // The document holds one statement per call, each carrying what its call stated
            // and the resource it was attached to.
            let (status, read) = describe_policy(&router, resource_arn).await;
            assert_eq!(
                (status, text(&read, "revisionId")),
                (200, (*revision).to_string()),
                "case {resource_case:?}/{case:?}: the read must report the stored policy, got \
                 {status} {read:?}"
            );
            let document = document(&read);
            let statement_id = text(body, "statementId");
            let stored = held(&document, &statement_id);
            assert_eq!(
                (
                    stored["Effect"].clone(),
                    stored["Resource"].clone(),
                    stored["Action"].clone(),
                ),
                (
                    member(body, "effect"),
                    json!(resource_arn),
                    actions(&member(body, "action")),
                ),
                "case {resource_case:?}/{case:?}: the statement must carry what the call \
                 stated, got {document:?}"
            );
            added.push(statement_id);
        }

        // A name the policy already holds is the conflicting state the create reports, and
        // the policy is left at the revision it had reached.
        let (status, answered) = create_statement(
            &router,
            resource_arn,
            &statement(
                "allowOneAction",
                "Allow",
                json!([{ "arn": role }]),
                json!(["lex:DeleteBot"]),
            ),
            None,
        )
        .await;
        assert_eq!(
            (status, error_code(&answered)),
            (409, "ConflictException"),
            "case {resource_case:?}: a statement id already in the policy must be refused, got \
             {status} {answered:?}"
        );

        // An edit naming a revision the policy has moved past is refused and changes nothing.
        let (status, answered) = delete_statement(&router, resource_arn, "denyEverything", Some("1"))
            .await;
        assert_eq!(
            (status, error_code(&answered)),
            (412, "PreconditionFailedException"),
            "case {resource_case:?}: an edit of a revision the policy has moved past must be \
             refused, got {status} {answered:?}"
        );
        let (_, read) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            text(&read, "revisionId"),
            "3",
            "case {resource_case:?}: the refused edit must have changed nothing, got {read:?}"
        );

        // Each delete removes exactly the statement its name addresses, and the last one
        // leaves the resource carrying no policy at all.
        for (index, statement_id) in added.iter().enumerate() {
            let revision = (4 + index).to_string();
            let (status, answered) =
                delete_statement(&router, resource_arn, statement_id, None).await;
            assert_eq!(
                (status, status == 204),
                (204, true),
                "case {resource_case:?}: deleting {statement_id:?} must be served, got {status} \
                 {answered:?}"
            );
            let (status, read) = describe_policy(&router, resource_arn).await;
            if index + 1 == added.len() {
                assert_eq!(
                    (status, error_code(&read)),
                    (404, "ResourceNotFoundException"),
                    "case {resource_case:?}: the last statement must dissolve the policy, got \
                     {status} {read:?}"
                );
                break;
            }
            let document = document(&read);
            assert_eq!(
                (status, text(&read, "revisionId"), held(&document, statement_id)),
                (200, revision, Value::Null),
                "case {resource_case:?}: only {statement_id:?} must be gone, got {document:?}"
            );
            for still_there in added.iter().skip(index + 1) {
                assert_ne!(
                    held(&document, still_there),
                    Value::Null,
                    "case {resource_case:?}: {still_there:?} must still be in the policy, got \
                     {document:?}"
                );
            }
        }
    }
}

/// The sentence a resource-policy edit is refused with when its `expectedRevisionId` is not
/// the revision the policy is at: fixed text around the `expectedRevisionId` and the
/// `resourceArn` the REQUEST carried, and no other value.
pub(crate) fn precondition_sentence(expected_revision_id: &str, resource_arn: &str) -> String {
    format!(
        "The request failed because the expectedRevisionId {expected_revision_id} in the \
         request for a policy of resource {resource_arn} doesn't match the current \
         revisionId. Remove the expectedRevisionId field, or use the DescribeResourcePolicy \
         operation to retrieve the latest revisionId and try again."
    )
}

/// The sentence a statement delete is refused with when the policy holds no statement under
/// the name it addressed: fixed text around that `statementId` and the `resourceArn`.
fn unknown_statement_sentence(statement_id: &str, resource_arn: &str) -> String {
    format!(
        "The statementId {statement_id} doesn't exist in the policy for resource \
         {resource_arn}. Check the statementId to delete and try your request again."
    )
}

/// RULE: an edit of a resource policy refused because its `expectedRevisionId` is not the
/// revision the policy is at answers the service's precondition sentence, interpolating ONLY
/// the `expectedRevisionId` and the `resourceArn` the request carried — the revision the
/// store holds is not disclosed on the refusal; and a statement delete naming a
/// `statementId` the policy does not hold answers the service's unknown-statement sentence,
/// interpolating only that name and the `resourceArn`.
#[tokio::test]
async fn a_refused_statement_call_states_the_service_s_sentence() {
    let router = emulator();
    let bot_id = create_bot(
        &router,
        &create_body("PolicyStatementWordingBot", 300, json!({})),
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
        // Two accepted appends, so the resource carries a policy and that policy is at
        // revision 2: every revision named below is one it is not at.
        for name in ["first", "second"] {
            let (status, body) = create_statement(
                &router,
                &resource_arn,
                &statement(
                    name,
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

        // The rows differ in the revision the edit names: one the policy has moved past, one
        // it has not reached yet, the largest the modelled `RevisionId` can carry
        // (@length 1..5, @pattern ^[0-9]+$) and the smallest.
        for stale in ["1", "3", "99999", "0"] {
            let answers = [
                (
                    "CreateResourcePolicyStatement",
                    create_statement(
                        &router,
                        &resource_arn,
                        &statement(
                            "appended",
                            "Allow",
                            json!([{ "service": "lambda.amazonaws.com" }]),
                            json!(["lex:*"]),
                        ),
                        Some(stale),
                    )
                    .await,
                ),
                (
                    "DeleteResourcePolicyStatement",
                    delete_statement(&router, &resource_arn, "first", Some(stale)).await,
                ),
            ];
            for (operation, (status, body)) in answers {
                let case = format!("{operation} at revision {stale} on {resource_case}");
                assert_eq!(
                    (status, error_code(&body), text(&body, "message")),
                    (
                        412,
                        "PreconditionFailedException",
                        precondition_sentence(stale, &resource_arn)
                    ),
                    "case {case:?}: expected the service's precondition sentence, got {status} \
                     {body:?}"
                );
            }
        }

        // None of the refused edits changed anything.
        let (status, read) = describe_policy(&router, &resource_arn).await;
        assert_eq!(
            (status, text(&read, "revisionId")),
            (200, "2".to_string()),
            "case {resource_case:?}: the refused edits must have changed nothing, got {status} \
             {read:?}"
        );

        // The rows differ in the shape of the name the delete addresses, across the modelled
        // `Name` (@length 1..100, @pattern ^([0-9a-zA-Z][_-]?){1,100}$): the shortest it can
        // be, names carrying each separator the pattern allows, and the longest.
        let longest = "s".repeat(100);
        for statement_id in ["a", "missing_statement", "Statement-9", longest.as_str()] {
            let (status, body) = delete_statement(&router, &resource_arn, statement_id, None).await;
            assert_eq!(
                (status, error_code(&body), text(&body, "message")),
                (
                    404,
                    "ResourceNotFoundException",
                    unknown_statement_sentence(statement_id, &resource_arn)
                ),
                "case {resource_case:?}/{statement_id:?}: expected the service's \
                 unknown-statement sentence, got {status} {body:?}"
            );
        }
    }
}

/// The `Action` element a statement carries for the actions a call listed: one action is
/// written as that action, several as the list of them.
fn actions(action: &Value) -> Value {
    match action.as_array() {
        Some(values) if values.len() == 1 => values[0].clone(),
        _ => action.clone(),
    }
}

#[tokio::test]
async fn a_statement_call_naming_no_resource_or_no_statement_is_refused() {
    let router = emulator();
    let bot_id = create_bot(&router, &create_body("PolicyStatementRefusalBot", 300, json!({}))).await;
    let bot = bot_arn(&bot_id);
    let role = format!(
        "arn:aws:iam::{}:role/lex-caller",
        ::emulator_server::emulator_account_id()
    );
    let grant = statement(
        "grant",
        "Allow",
        json!([{ "arn": role }]),
        json!(["lex:DescribeBot"]),
    );

    // An ARN naming no resource of this control plane carries no policy to edit.
    let rows: Vec<(&str, String)> = vec![
        ("a bot that was never created", bot_arn("NOSUCHBOT1")),
        (
            "an alias that was never created",
            bot_alias_arn(&bot_id, "NEVERMADE1"),
        ),
        ("a value that is not an ARN", "not-an-arn".to_string()),
    ];
    for (case, resource_arn) in &rows {
        let (status, body) = create_statement(&router, resource_arn, &grant, None).await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: the create must report the resource it cannot find, got {status} \
             {body:?}"
        );
        let (status, body) = delete_statement(&router, resource_arn, "grant", None).await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: the delete must report it too, got {status} {body:?}"
        );
    }

    // A principal that names neither a service nor an IAM principal, and one that names both,
    // are outside the rule the modelled shape documents.
    for (case, principal) in [
        ("a principal naming neither", json!([{}])),
        (
            "a principal naming both",
            json!([{ "arn": role, "service": "lambda.amazonaws.com" }]),
        ),
    ] {
        let (status, body) = create_statement(
            &router,
            &bot,
            &statement("grant", "Allow", principal, json!(["lex:DescribeBot"])),
            None,
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {case:?}: the statement must be refused, got {status} {body:?}"
        );
    }

    // A delete on a resource whose policy holds no statement under that name removes nothing.
    let (status, body) = delete_statement(&router, &bot, "grant", None).await;
    assert_eq!(
        (status, error_code(&body)),
        (404, "ResourceNotFoundException"),
        "a delete before any statement exists must be refused, got {status} {body:?}"
    );
    let (status, body) = create_statement(&router, &bot, &grant, None).await;
    assert_eq!(status, 200, "the grant must be served, got {status} {body:?}");
    let (status, body) = delete_statement(&router, &bot, "neverAdded", None).await;
    assert_eq!(
        (status, error_code(&body), text(&body, "message")),
        (
            404,
            "ResourceNotFoundException",
            unknown_statement_sentence("neverAdded", &bot)
        ),
        "a statement name the policy does not hold must be refused, got {status} {body:?}"
    );
    let (status, read) = describe_policy(&router, &bot).await;
    assert_eq!(
        (status, text(&read, "revisionId"), held(&document(&read), "grant").is_null()),
        (200, "1".to_string(), false),
        "the refused deletes must have changed nothing, got {status} {read:?}"
    );
}
