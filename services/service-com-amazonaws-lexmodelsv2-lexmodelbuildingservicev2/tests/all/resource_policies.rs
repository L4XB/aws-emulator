// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Lex Models V2 resource-policy slice:
//! `CreateResourcePolicy`, `DescribeResourcePolicy`, `UpdateResourcePolicy` and
//! `DeleteResourcePolicy`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket, so the restJson1 routing, the `{resourceArn}` path label, the modelled
//! constraints and the error envelopes are exercised exactly as a client sees them. The
//! harness and the bot setup are the other suites', reused rather than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * a policy is attached to the bot or bot alias the `resourceArn` names, is held at the
//!   revision its edits have taken it to, and is read back off that record — so a create
//!   answers revision `1`, every later read answers the stored document, and a replace
//!   answers the next revision;
//! * the revision is the token an edit names: an edit naming the revision the policy is at
//!   (or naming none) is served, and one naming a revision the policy has moved past is
//!   refused with the slice's precondition sentence — which names the `expectedRevisionId`
//!   and the `resourceArn` of the REQUEST and nothing of the stored policy — and changes
//!   nothing;
//! * a policy exists per RESOURCE: a bot, another bot and an alias of a bot each carry
//!   their own, and deleting one leaves the others where they were;
//! * an operation that requires an attached policy answers the resource that carries none —
//!   before a create and after a delete alike — with the error its model declares;
//! * an `resourceArn` naming no bot or bot alias of this control plane attaches nothing;
//! * a `policy` outside the IAM JSON policy language is refused rather than stored.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, create_bot, create_body, emulator, error_code, member, text};
use crate::resource_policy_statements::precondition_sentence;

/// The Region the suite's credential scope names, and so the Region the ARNs it builds
/// carry (`crate::bot_lifecycle::AUTHORIZATION`).
const REGION: &str = "us-east-1";

/// The ARN of a bot: `arn:aws:lex:<region>:<account>:bot/<botId>`, under the one account
/// this emulator presents (`emulator_server::emulator_account_id`).
fn bot_arn(bot_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:bot/{bot_id}",
        ::emulator_server::emulator_account_id()
    )
}

/// The ARN of one alias of one bot:
/// `arn:aws:lex:<region>:<account>:bot-alias/<botId>/<botAliasId>`.
fn bot_alias_arn(bot_id: &str, bot_alias_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:bot-alias/{bot_id}/{bot_alias_id}",
        ::emulator_server::emulator_account_id()
    )
}

/// The policy routes' URI, `/policy/{resourceArn}`, with the ARN percent-encoded into the
/// label the way an SDK encodes an `@httpLabel` value.
fn policy_uri(resource_arn: &str) -> String {
    format!(
        "/policy/{}",
        ::percent_encoding::utf8_percent_encode(resource_arn, ::percent_encoding::NON_ALPHANUMERIC)
    )
}

/// That URI with the `expectedRevisionId` query member an edit may carry.
fn policy_uri_at_revision(resource_arn: &str, expected_revision_id: Option<&str>) -> String {
    match expected_revision_id {
        None => policy_uri(resource_arn),
        Some(revision) => format!(
            "{}?expectedRevisionId={revision}",
            policy_uri(resource_arn)
        ),
    }
}

/// `CreateResourcePolicy`: `POST /policy/{resourceArn}`.
async fn create_policy(
    router: &MultiServiceRouter,
    resource_arn: &str,
    policy: &Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &policy_uri(resource_arn),
        Some(json!({ "policy": policy.to_string() })),
    )
    .await
}

/// `DescribeResourcePolicy`: `GET /policy/{resourceArn}`.
async fn describe_policy(router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
    call(router, "GET", &policy_uri(resource_arn), None).await
}

/// `UpdateResourcePolicy`: `PUT /policy/{resourceArn}`.
pub(crate) async fn update_policy(
    router: &MultiServiceRouter,
    resource_arn: &str,
    policy: &Value,
    expected_revision_id: Option<&str>,
) -> (u16, Value) {
    call(
        router,
        "PUT",
        &policy_uri_at_revision(resource_arn, expected_revision_id),
        Some(json!({ "policy": policy.to_string() })),
    )
    .await
}

/// `DeleteResourcePolicy`: `DELETE /policy/{resourceArn}`.
pub(crate) async fn delete_policy(
    router: &MultiServiceRouter,
    resource_arn: &str,
    expected_revision_id: Option<&str>,
) -> (u16, Value) {
    call(
        router,
        "DELETE",
        &policy_uri_at_revision(resource_arn, expected_revision_id),
        None,
    )
    .await
}

/// A bot to attach policies to, and the ARNs of the two kinds of resource a Lex V2
/// resource policy can be attached to: the bot itself and the alias Amazon Lex keeps for
/// testing it, which every bot is created with.
async fn bot_with_resources(router: &MultiServiceRouter, name: &str) -> (String, Vec<String>) {
    let bot_id = create_bot(router, &create_body(name, 300, json!({}))).await;
    let resources = vec![
        bot_arn(&bot_id),
        bot_alias_arn(&bot_id, state::TEST_BOT_ALIAS_ID),
    ];
    (bot_id, resources)
}

/// A resource-based policy document granting `action` to `principal`.
fn policy_granting(statement_id: &str, principal: &str, action: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": statement_id,
            "Effect": "Allow",
            "Principal": { "AWS": principal },
            "Action": action,
        }],
    })
}

/// The documents every round-trip assertion runs over: the rows differ in how many
/// statements the document holds, in the form its principals and actions are written in (a
/// string or a list of them), in whether it carries a `Version` or a condition at all, and
/// in which effect a statement states — everything the IAM JSON policy language lets a
/// resource-based document vary along.
fn policy_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "one statement granting one action to one principal",
            policy_granting(
                "AllowRecognition",
                "arn:aws:iam::000000000000:role/lex-caller",
                "lex:RecognizeText",
            ),
        ),
        (
            "a document declaring no Version",
            json!({
                "Statement": [{
                    "Sid": "NoVersion",
                    "Effect": "Allow",
                    "Principal": { "AWS": "arn:aws:iam::000000000000:root" },
                    "Action": ["lex:RecognizeText", "lex:RecognizeUtterance"],
                }],
            }),
        ),
        (
            "two statements, one of them a deny",
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Sid": "AllowOne",
                        "Effect": "Allow",
                        "Principal": { "Service": "lambda.amazonaws.com" },
                        "Action": "lex:RecognizeText",
                    },
                    {
                        "Sid": "DenyTheOther",
                        "Effect": "Deny",
                        "Principal": { "AWS": ["arn:aws:iam::000000000000:role/blocked"] },
                        "Action": "lex:DeleteBot",
                    },
                ],
            }),
        ),
        (
            "a statement holding a condition",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Sid": "AllowFromOneAccount",
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "lex:RecognizeText",
                    "Condition": { "StringEquals": { "aws:SourceAccount": "000000000000" } },
                }],
            }),
        ),
    ]
}

/// The sentence AWS answers a resource-policy request naming a resource that carries no
/// policy with: the fixed head, the ARN the request carried and the fixed tail. Written
/// out here rather than taken from the crate, so the wording itself is what is asserted.
fn no_policy_sentence(resource_arn: &str) -> String {
    format!(
        "There is no policy for resourceArn {resource_arn}. Create a resource-based policy \
         and try your request again."
    )
}

/// The sentence AWS answers a resource-policy READ with when the `resourceArn` names no
/// resource at all: the fixed head, the ARN the request carried and the fixed tail that says
/// to create the resource first. Written out here rather than taken from the crate, so the
/// wording itself is what is asserted.
fn no_resource_sentence(resource_arn: &str) -> String {
    format!(
        "A resource policy can't be retrieved because resource {resource_arn} doesn't exist. \
         Create the resource before creating a policy for it."
    )
}

/// The document a response reports, parsed — what a client reads out of the `policy`
/// member, whatever whitespace the document was submitted with.
fn reported_document(case: &str, response: &Value) -> Value {
    let policy = text(response, "policy");
    serde_json::from_str(&policy)
        .unwrap_or_else(|error| panic!("case {case:?}: the reported policy is JSON: {error}"))
}

/// RULE: a created policy is held against the resource the `resourceArn` names at its
/// first revision, and every later read reports that document and that revision back.
#[tokio::test]
async fn a_created_policy_is_read_back_off_the_stored_record() {
    let router = emulator();
    for (index, (case, document)) in policy_cases().into_iter().enumerate() {
        // One bot per row: a bot name is unique in the account, so each row names its own.
        let (_, resources) =
            bot_with_resources(&router, &format!("PolicyReadBackBot{index}")).await;
        for resource_arn in resources {
            let case = format!("{case} on {resource_arn}");

            let (status, created) = create_policy(&router, &resource_arn, &document).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} {created:?}"
            );
            assert_eq!(
                text(&created, "resourceArn"),
                resource_arn,
                "case {case:?}: the create reports the resource the policy was attached to, \
                 got {created:?}"
            );
            assert_eq!(
                text(&created, "revisionId"),
                state::FIRST_POLICY_REVISION.to_string(),
                "case {case:?}: a created policy is at its first revision, got {created:?}"
            );

            // Read twice: a read reports the stored record, so it answers the same thing
            // every time and never advances the revision.
            for read in 1..=2 {
                let (status, described) = describe_policy(&router, &resource_arn).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: read {read} expected 200, got {status} {described:?}"
                );
                assert_eq!(
                    reported_document(&case, &described),
                    document,
                    "case {case:?}: read {read} reports the document that was attached, got \
                     {described:?}"
                );
                assert_eq!(
                    text(&described, "revisionId"),
                    state::FIRST_POLICY_REVISION.to_string(),
                    "case {case:?}: read {read} reports the stored revision, got {described:?}"
                );
                assert_eq!(
                    text(&described, "resourceArn"),
                    resource_arn,
                    "case {case:?}: read {read} reports the resource it read, got {described:?}"
                );
            }
        }
    }
}

/// RULE: a replace writes the new document and mints the NEXT revision of the policy, and
/// a read reports both.
#[tokio::test]
async fn a_replaced_policy_mints_the_next_revision() {
    let router = emulator();
    let (_, resources) = bot_with_resources(&router, "PolicyReplaceBot").await;
    for resource_arn in resources {
        let (status, _) = create_policy(&router, &resource_arn, &policy_cases()[0].1).await;
        assert_eq!(status, 200, "{resource_arn}: the create is served");

        // Each replace is submitted at the revision the policy has reached, which is the
        // revision the previous answer reported.
        let mut revision = state::FIRST_POLICY_REVISION;
        for (case, document) in policy_cases() {
            let case = format!("{case} replacing revision {revision} on {resource_arn}");
            let (status, updated) = update_policy(
                &router,
                &resource_arn,
                &document,
                Some(&revision.to_string()),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the replace to be served, got {status} {updated:?}"
            );
            revision += 1;
            assert_eq!(
                text(&updated, "revisionId"),
                revision.to_string(),
                "case {case:?}: a replace mints the next revision, got {updated:?}"
            );

            let (status, described) = describe_policy(&router, &resource_arn).await;
            assert_eq!(status, 200, "case {case:?}: the read is served, got {status}");
            assert_eq!(
                reported_document(&case, &described),
                document,
                "case {case:?}: the read reports the replaced document, got {described:?}"
            );
            assert_eq!(
                text(&described, "revisionId"),
                revision.to_string(),
                "case {case:?}: the read reports the minted revision, got {described:?}"
            );
        }
    }
}

/// RULE: an edit naming a revision the policy has moved past is refused with the error its
/// model declares and changes nothing; an edit naming the current revision, or naming
/// none, is served.
#[tokio::test]
async fn an_edit_naming_a_superseded_revision_is_refused() {
    let router = emulator();
    let (_, resources) = bot_with_resources(&router, "PolicyRevisionBot").await;
    let document = policy_cases()[0].1.clone();
    let replacement = policy_cases()[2].1.clone();

    for resource_arn in resources {
        create_policy(&router, &resource_arn, &document).await;
        // One replace, so revision 1 is superseded by revision 2.
        let (status, _) = update_policy(
            &router,
            &resource_arn,
            &replacement,
            Some(&state::FIRST_POLICY_REVISION.to_string()),
        )
        .await;
        assert_eq!(status, 200, "{resource_arn}: the first replace is served");

        // The rows differ in which revision the edit names: the superseded one, one the
        // policy has never reached, and the largest the modelled `RevisionId` can carry.
        for superseded in ["1", "4", "99999"] {
            let answers = [
                (
                    "UpdateResourcePolicy",
                    update_policy(&router, &resource_arn, &document, Some(superseded)).await,
                ),
                (
                    "DeleteResourcePolicy",
                    delete_policy(&router, &resource_arn, Some(superseded)).await,
                ),
            ];
            for (operation, (status, body)) in answers {
                let case = format!("{operation} at revision {superseded} on {resource_arn}");
                assert_eq!(
                    status, 412,
                    "case {case:?}: expected the precondition to fail, got {status} {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "PreconditionFailedException",
                    "case {case:?}: expected the modelled precondition error, got {body:?}"
                );
                // The refusal is the slice's one precondition sentence, carrying the
                // `expectedRevisionId` and the `resourceArn` the request named and not the
                // revision the store holds.
                assert_eq!(
                    text(&body, "message"),
                    precondition_sentence(superseded, &resource_arn),
                    "case {case:?}: expected the service's precondition sentence, got {body:?}"
                );
            }

            // Nothing the refusals touched: the policy is still the replacement, at the
            // revision the replace minted.
            let (status, described) = describe_policy(&router, &resource_arn).await;
            assert_eq!(
                status, 200,
                "case {superseded:?}: the policy is still there, got {status} {described:?}"
            );
            assert_eq!(
                reported_document(superseded, &described),
                replacement,
                "case {superseded:?}: a refused edit left the document as it was, got \
                 {described:?}"
            );
            assert_eq!(
                text(&described, "revisionId"),
                "2",
                "case {superseded:?}: a refused edit left the revision as it was, got \
                 {described:?}"
            );
        }

        // And the edit that names the revision the policy is actually at is served.
        let (status, updated) = update_policy(&router, &resource_arn, &document, Some("2")).await;
        assert_eq!(
            status, 200,
            "{resource_arn}: the edit at the current revision is served, got {updated:?}"
        );
        assert_eq!(
            text(&updated, "revisionId"),
            "3",
            "{resource_arn}: it mints the next revision, got {updated:?}"
        );
        // A request naming no revision edits whatever revision the store holds.
        let (status, updated) = update_policy(&router, &resource_arn, &replacement, None).await;
        assert_eq!(
            status, 200,
            "{resource_arn}: an edit naming no revision is served, got {updated:?}"
        );
        assert_eq!(
            text(&updated, "revisionId"),
            "4",
            "{resource_arn}: it mints the next revision too, got {updated:?}"
        );
    }
}

/// RULE: a delete removes the policy, so a later read cannot find it, and the resource is
/// left carrying none — which is the state it was in before the create.
#[tokio::test]
async fn a_delete_leaves_the_resource_without_a_policy() {
    let router = emulator();
    let (_, resources) = bot_with_resources(&router, "PolicyDeleteBot").await;
    let document = policy_cases()[0].1.clone();

    // The rows differ in whether the delete names the revision it means to remove.
    for (case, resource_arn, expected_revision) in [
        ("naming the revision", &resources[0], Some("1")),
        ("naming no revision", &resources[1], None),
    ] {
        // Before the create there is no policy to read, and the read says so.
        let (status, missing) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a resource with no policy has none to read, got {status} {missing:?}"
        );
        assert_eq!(
            error_code(&missing),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found error, got {missing:?}"
        );
        assert_eq!(
            text(&missing, "message"),
            no_policy_sentence(resource_arn),
            "case {case:?}: expected the no-policy sentence naming the ARN, got {missing:?}"
        );

        create_policy(&router, resource_arn, &document).await;

        let (status, deleted) = delete_policy(&router, resource_arn, expected_revision).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the delete to be served, got {status} {deleted:?}"
        );

        // And the resource is back to carrying no policy: the read, the replace and a
        // second delete all answer the policy that is not there.
        let (status, missing) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the deleted policy is gone, got {status} {missing:?}"
        );
        assert_eq!(
            text(&missing, "message"),
            no_policy_sentence(resource_arn),
            "case {case:?}: the read says the resource has no policy, got {missing:?}"
        );
        for (operation, (status, body)) in [
            (
                "UpdateResourcePolicy",
                update_policy(&router, resource_arn, &document, None).await,
            ),
            (
                "DeleteResourcePolicy",
                delete_policy(&router, resource_arn, None).await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?}: {operation} on a resource with no policy is refused, got \
                 {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?}: {operation} answers the modelled not-found error, got {body:?}"
            );
        }
    }
}

/// RULE: a create attaches a NEW policy, so a resource that already carries one is refused
/// and keeps the policy and the revision it has.
#[tokio::test]
async fn a_create_on_a_resource_that_already_has_a_policy_is_refused() {
    let router = emulator();
    let (_, resources) = bot_with_resources(&router, "PolicyRecreateBot").await;
    let attached = policy_cases()[0].1.clone();

    for resource_arn in resources {
        create_policy(&router, &resource_arn, &attached).await;

        // The rows differ in what the second create carries: the same document, and a
        // different one — neither replaces what is there.
        for (case, document) in [
            ("the same document", attached.clone()),
            ("another document", policy_cases()[2].1.clone()),
        ] {
            let case = format!("{case} on {resource_arn}");
            let (status, refused) = create_policy(&router, &resource_arn, &document).await;
            assert_eq!(
                status, 412,
                "case {case:?}: expected the precondition to fail, got {status} {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "PreconditionFailedException",
                "case {case:?}: expected the modelled precondition error, got {refused:?}"
            );

            let (_, described) = describe_policy(&router, &resource_arn).await;
            assert_eq!(
                reported_document(&case, &described),
                attached,
                "case {case:?}: the attached policy is untouched, got {described:?}"
            );
            assert_eq!(
                text(&described, "revisionId"),
                state::FIRST_POLICY_REVISION.to_string(),
                "case {case:?}: its revision is untouched, got {described:?}"
            );
        }
    }
}

/// RULE: a policy belongs to ONE resource — every bot and every bot alias carries its own,
/// and an edit or a delete of one is not an edit of another's.
#[tokio::test]
async fn each_resource_carries_its_own_policy() {
    let router = emulator();
    let (first_bot, first_resources) = bot_with_resources(&router, "PolicyScopeBotOne").await;
    let (_, second_resources) = bot_with_resources(&router, "PolicyScopeBotTwo").await;

    // One document per resource, each naming a principal of its own, so a response that
    // reported another resource's policy would be visible.
    let resources: Vec<(String, Value)> = first_resources
        .iter()
        .chain(second_resources.iter())
        .enumerate()
        .map(|(index, resource_arn)| {
            (
                resource_arn.clone(),
                policy_granting(
                    &format!("Grant{index}"),
                    &format!("arn:aws:iam::000000000000:role/caller-{index}"),
                    "lex:RecognizeText",
                ),
            )
        })
        .collect();

    for (resource_arn, document) in &resources {
        let (status, created) = create_policy(&router, resource_arn, document).await;
        assert_eq!(
            status, 200,
            "{resource_arn}: the create is served, got {status} {created:?}"
        );
    }
    for (resource_arn, document) in &resources {
        let (_, described) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            reported_document(resource_arn, &described),
            *document,
            "{resource_arn}: a read reports that resource's own policy, got {described:?}"
        );
    }

    // Deleting the first bot's policy leaves every other resource's where it was.
    let removed = bot_arn(&first_bot);
    let (status, _) = delete_policy(&router, &removed, None).await;
    assert_eq!(status, 204, "{removed}: the delete is served");
    for (resource_arn, document) in &resources {
        let (status, described) = describe_policy(&router, resource_arn).await;
        if *resource_arn == removed {
            assert_eq!(
                status, 404,
                "{resource_arn}: the deleted policy is gone, got {status} {described:?}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "{resource_arn}: another resource's delete left this policy alone, got {status}"
        );
        assert_eq!(
            reported_document(resource_arn, &described),
            *document,
            "{resource_arn}: and left its document alone, got {described:?}"
        );
    }
}

/// RULE: a `resourceArn` naming no bot or bot alias of this control plane names nothing to
/// attach a policy to, and nothing is stored for it.
#[tokio::test]
async fn an_arn_naming_no_bot_or_bot_alias_attaches_nothing() {
    let router = emulator();
    let (bot_id, _) = bot_with_resources(&router, "PolicyArnBot").await;
    let document = policy_cases()[0].1.clone();
    let account = ::emulator_server::emulator_account_id();

    // The rows differ along what makes the ARN name nothing: an id no record carries, an
    // alias of a bot that does exist, a resource type this service does not have, another
    // vendor's resource, an identifier the form leaves out, more path than the form names,
    // and a value that is no ARN at all.
    let unknown: Vec<(&str, String)> = vec![
        ("a botId no record carries", bot_arn("ZZZZZZZZZZ")),
        (
            "an alias id the bot does not have",
            bot_alias_arn(&bot_id, "ZZZZZZZZZZ"),
        ),
        (
            "an alias of a bot that does not exist",
            bot_alias_arn("ZZZZZZZZZZ", state::TEST_BOT_ALIAS_ID),
        ),
        (
            "a resource type this service does not have",
            format!("arn:aws:lex:{REGION}:{account}:intent/{bot_id}"),
        ),
        (
            "another vendor's resource",
            format!("arn:aws:lambda:{REGION}:{account}:function:{bot_id}"),
        ),
        (
            "a bot ARN naming no bot at all",
            format!("arn:aws:lex:{REGION}:{account}:bot/"),
        ),
        (
            "more path than the bot form names",
            format!("arn:aws:lex:{REGION}:{account}:bot/{bot_id}/extra"),
        ),
        ("a value that is no ARN", format!("bot/{bot_id}")),
    ];

    for (case, resource_arn) in unknown {
        let (status, refused) = create_policy(&router, &resource_arn, &document).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the create to find no resource, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found error, got {refused:?}"
        );
        assert_eq!(
            text(&refused, "message"),
            state::RESOURCE_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the service's absent-resource sentence, got {refused:?}"
        );

        // And nothing was stored under it: the read finds no policy either.
        let (status, missing) = describe_policy(&router, &resource_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: nothing was attached to it, got {status} {missing:?}"
        );
        assert_eq!(
            error_code(&missing),
            "ResourceNotFoundException",
            "case {case:?}: the read answers the modelled not-found error, got {missing:?}"
        );
    }
}

/// RULE: the read of a resource policy models ONE not-found error for two conditions and
/// tells them apart by the sentence it states — the `resourceArn` naming no resource of this
/// control plane is answered with the sentence that says to create the RESOURCE, and a
/// resource that exists and carries no policy with the one that says to create a POLICY —
/// each interpolating only the `resourceArn` the request carried.
#[tokio::test]
async fn a_read_tells_the_absent_resource_apart_from_the_absent_policy() {
    let router = emulator();
    let (bot_id, resources) = bot_with_resources(&router, "PolicyNotFoundBot").await;
    let account = ::emulator_server::emulator_account_id();

    // Both kinds of resource a policy can be attached to EXIST here, and neither carries a
    // policy yet: that is the condition the no-policy sentence is reserved for.
    for resource_arn in &resources {
        let (status, missing) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            (status, error_code(&missing), text(&missing, "message")),
            (
                404,
                "ResourceNotFoundException",
                no_policy_sentence(resource_arn)
            ),
            "case {resource_arn:?}: a resource that exists and carries no policy must be \
             answered with the no-policy sentence, got {status} {missing:?}"
        );
    }

    // The rows differ along WHY the ARN names no resource of this control plane: an id no
    // record carries (the class the recording was taken from), an alias id the bot does not
    // have, an alias of a bot that does not exist, a resource type this service has no
    // policies for, another vendor's resource, an identifier the form leaves out, more path
    // than the form names, and a value that is no ARN at all.
    let absent: Vec<(&str, String)> = vec![
        ("a botId no record carries", bot_arn("ZZZZZZZZZZ")),
        (
            "an alias id the bot does not have",
            bot_alias_arn(&bot_id, "ZZZZZZZZZZ"),
        ),
        (
            "an alias of a bot that does not exist",
            bot_alias_arn("ZZZZZZZZZZ", state::TEST_BOT_ALIAS_ID),
        ),
        (
            "a resource type this service does not attach policies to",
            format!("arn:aws:lex:{REGION}:{account}:intent/{bot_id}"),
        ),
        (
            "another vendor's resource",
            format!("arn:aws:lambda:{REGION}:{account}:function:{bot_id}"),
        ),
        (
            "a bot ARN naming no bot at all",
            format!("arn:aws:lex:{REGION}:{account}:bot/"),
        ),
        (
            "more path than the bot form names",
            format!("arn:aws:lex:{REGION}:{account}:bot/{bot_id}/extra"),
        ),
        ("a value that is no ARN", format!("bot/{bot_id}")),
    ];
    for (case, resource_arn) in &absent {
        let (status, missing) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            (status, error_code(&missing), text(&missing, "message")),
            (
                404,
                "ResourceNotFoundException",
                no_resource_sentence(resource_arn)
            ),
            "case {case:?}: an ARN naming no resource must be answered with the \
             absent-resource sentence, got {status} {missing:?}"
        );
    }

    // Which sentence is stated follows the state, not the shape of the request: once a policy
    // is attached the same read serves it, and once it is removed the resource is back to the
    // no-policy sentence while the absent resources keep the other one.
    let document = policy_cases()[0].1.clone();
    for resource_arn in &resources {
        let (status, created) = create_policy(&router, resource_arn, &document).await;
        assert_eq!(
            status, 200,
            "case {resource_arn:?}: the create must be served, got {status} {created:?}"
        );
        let (status, described) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            (status, reported_document(resource_arn, &described)),
            (200, document.clone()),
            "case {resource_arn:?}: the attached policy must be served, got {status} \
             {described:?}"
        );

        let (status, deleted) = delete_policy(&router, resource_arn, None).await;
        assert_eq!(
            status, 204,
            "case {resource_arn:?}: the delete must be served, got {status} {deleted:?}"
        );
        let (status, missing) = describe_policy(&router, resource_arn).await;
        assert_eq!(
            (status, text(&missing, "message")),
            (404, no_policy_sentence(resource_arn)),
            "case {resource_arn:?}: the resource still exists, so the read must state the \
             no-policy sentence, got {status} {missing:?}"
        );
    }
    let (status, missing) = describe_policy(&router, &absent[0].1).await;
    assert_eq!(
        (status, text(&missing, "message")),
        (404, no_resource_sentence(&absent[0].1)),
        "case {:?}: an absent resource keeps the absent-resource sentence, got {status} \
         {missing:?}",
        absent[0].0
    );
}

/// RULE: the `policy` a request carries has to be a document of the IAM JSON policy
/// language, and one outside it is refused rather than attached.
#[tokio::test]
async fn a_document_outside_the_policy_language_is_refused() {
    let router = emulator();
    let (_, resources) = bot_with_resources(&router, "PolicyGrammarBot").await;
    let resource_arn = resources[0].clone();

    // The rows differ along which clause of the language the document breaks: it is not
    // JSON, it is JSON that is not an object, it declares a version that does not exist,
    // it declares no statement, and a statement of it names no effect, no action or no
    // principal (the element a RESOURCE-based policy states the grant's grantee in).
    let invalid: Vec<(&str, String)> = vec![
        ("text that is not JSON", "not a policy".to_string()),
        ("a JSON array", json!([]).to_string()),
        ("a JSON string", json!("policy").to_string()),
        (
            "a version that does not exist",
            json!({
                "Version": "2525-01-01",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "lex:RecognizeText",
                }],
            })
            .to_string(),
        ),
        (
            "no statement at all",
            json!({ "Version": "2012-10-17" }).to_string(),
        ),
        (
            "a statement declaring no effect",
            json!({
                "Statement": [{ "Principal": "*", "Action": "lex:RecognizeText" }],
            })
            .to_string(),
        ),
        (
            "a statement naming no action",
            json!({
                "Statement": [{ "Effect": "Allow", "Principal": "*" }],
            })
            .to_string(),
        ),
        (
            "a statement naming no principal",
            json!({
                "Statement": [{ "Effect": "Allow", "Action": "lex:RecognizeText" }],
            })
            .to_string(),
        ),
    ];

    for (case, document) in invalid {
        let (status, refused) = call(
            &router,
            "POST",
            &policy_uri(&resource_arn),
            Some(json!({ "policy": document })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the document to be refused, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the modelled validation error, got {refused:?}"
        );

        let (status, missing) = describe_policy(&router, &resource_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the refused document was not attached, got {status} {missing:?}"
        );
    }

    // The same documents are refused by the replace, on a resource that does carry a
    // policy, and leave that policy as it was.
    let attached = policy_cases()[0].1.clone();
    create_policy(&router, &resource_arn, &attached).await;
    let (status, refused) = call(
        &router,
        "PUT",
        &policy_uri(&resource_arn),
        Some(json!({ "policy": "not a policy" })),
    )
    .await;
    assert_eq!(
        status, 400,
        "the replace refuses a document outside the language, got {status} {refused:?}"
    );
    let (_, described) = describe_policy(&router, &resource_arn).await;
    assert_eq!(
        reported_document("the refused replace", &described),
        attached,
        "the refused replace left the attached policy as it was, got {described:?}"
    );
    assert_eq!(
        member(&described, "revisionId"),
        Value::String(state::FIRST_POLICY_REVISION.to_string()),
        "and left its revision as it was, got {described:?}"
    );
}
