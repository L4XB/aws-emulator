// SPDX-License-Identifier: CC0-1.0

//! The identifiers this service READS before it consults the store, driven end to end over
//! HTTP through the same `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! # The rule
//!
//! **An identifier a request addresses a resource by is read before it is looked up: a value
//! this endpoint cannot resolve to a resource — an ARN of a partition it does not serve, an
//! ARN of another Region where the operation reads the Region itself, or a resource id outside
//! the form that resource's own ids take — is refused with 400 `ValidationException` and that
//! family's own fixed sentence, while 404 `ResourceNotFoundException` is kept for an
//! identifier this service COULD read that names no resource.** Both the status and the error
//! class are requirements — the model classifies `ValidationException` at `@httpError(400)`
//! and `ResourceNotFoundException` at `@httpError(404)` on every one of these operations
//! (`smithy_query(query="operation",operation="GetGuardrail,GetPromptRouter")`) — so a client
//! that branches on them is told to fix its request rather than to retry a resource that may
//! appear.
//!
//! WHICH values a family's read covers follows from the FORM its own ids take, which the model
//! states: `GuardrailId` is `@length(max: 64)`
//! (`smithy_query(query="shape",shape="GuardrailId")`) while the `guardrailIdentifier`
//! carrying it is bounded at 2048, and `TaggableResourcesArn` spells a prompt router of the
//! account `prompt-router/[a-z0-9]{12}`
//! (`smithy_query(query="shape",shape="TaggableResourcesArn")`) while `PromptRouterArn` admits
//! `[a-zA-Z0-9-:.]+` there. The sentences are RECORDED behaviour
//! (`simparity-wire-aws-v1`), stated once each in `crate::state`.
//!
//! # What the tables below generalise over
//!
//! One row per independent input along the axes the rule spans: the resource FAMILY (a
//! guardrail, a prompt router and an Automated Reasoning policy, three families with three
//! sentences), the OPERATION and METHOD reaching it (a read, a delete, an update, a version
//! cut, an export), the SPELLING of the identifier (a bare id, the resource's own ARN, the
//! second resource type one family's ARN is spelled with), the FIELD of the ARN that is not
//! this endpoint's (the partition, the Region) and the LENGTH of the resource id (inside the
//! form its own ids take, at its bound, and past it).

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// What this service answers for an identifier it read and could not resolve to a resource of
/// this endpoint (`crate::state::PROVIDED_ARN_INVALID`). Written out here rather than read off
/// the crate, so the recorded sentence is pinned by this suite independently of the constant
/// that produces it.
const PROVIDED_ARN_INVALID: &str = "The provided ARN is invalid.";

/// What this service answers for a `promptRouterArn` naming no router id
/// (`crate::state::PROMPT_ROUTER_IDENTIFIER_INVALID`), pinned here for the same reason.
const SMART_ROUTER_IDENTIFIER_INVALID: &str = "The provided smart router identifier is invalid.";

/// What this service answers for an ARN it will not take (`crate::state`'s
/// `ARN_INVALID_FOR_SERVICE_REGION`), pinned here for the same reason — the missing full stop
/// included, which is how the corpus records it.
const ARN_INVALID_FOR_SERVICE_REGION: &str = "The provided ARN is invalid for the service region";

/// `GuardrailId`'s `@length` maximum, as the model declares it
/// (`smithy_query(query="shape",shape="GuardrailId")`): the longest a guardrail id may be,
/// whatever spelling of the identifier carries it.
const GUARDRAIL_ID_MAX_LENGTH: usize = 64;

/// Assert `reply` is the 400 `ValidationException` this rule demands, carrying `sentence`.
fn assert_refused(case: &str, reply: &Reply, sentence: &str) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: an identifier this endpoint cannot resolve is refused before the \
         lookup, got {} {:?}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.body.get("message").and_then(Value::as_str),
        Some(sentence),
        "case {case:?}: expected the message {sentence:?}, got {:?}",
        reply.body
    );
}

/// Assert `reply` is the 404 `ResourceNotFoundException` an identifier this service COULD read
/// that names no resource gets.
fn assert_not_found(case: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "case {case:?}: a readable identifier naming no resource is a miss, got {} {:?}",
        reply.status,
        reply.body
    );
}

/// A `guardrailIdentifier` spelled as the guardrail's own ARN.
fn guardrail_arn(id: &str) -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:guardrail/{id}")
}

/// RULE, the guardrail family: every operation that addresses a guardrail by its
/// `guardrailIdentifier` reads the id out of it first, and an id past the bound `GuardrailId`
/// declares names no guardrail this service could hold.
#[tokio::test]
async fn a_guardrail_identifier_carrying_no_guardrail_id_is_refused_before_the_lookup() {
    let emu = emulator();
    // A guardrail that IS there, so the rows below are refused for the identifier they carry
    // rather than for an empty store.
    let live = emu.create_named("live-guardrail").await;

    // (case, the identifier the request carries, whether this service can read it)
    let rows: Vec<(&str, String, bool)> = vec![
        ("a minted bare id", live.clone(), true),
        ("the minted guardrail's own ARN", guardrail_arn(&live), true),
        (
            "a bare id nothing minted",
            "zzzzzzzzzzzz".to_string(),
            true,
        ),
        (
            "a bare id at the bound GuardrailId declares",
            "a".repeat(GUARDRAIL_ID_MAX_LENGTH),
            true,
        ),
        (
            "an ARN whose id is at that bound",
            guardrail_arn(&"a".repeat(GUARDRAIL_ID_MAX_LENGTH)),
            true,
        ),
        (
            "a bare id one character past that bound",
            "a".repeat(GUARDRAIL_ID_MAX_LENGTH + 1),
            false,
        ),
        (
            "an ARN whose id is one character past it",
            guardrail_arn(&"a".repeat(GUARDRAIL_ID_MAX_LENGTH + 1)),
            false,
        ),
        (
            "a bare id filling the member's own length bound",
            "h3".repeat(1024),
            false,
        ),
    ];

    for (case, identifier, readable) in rows {
        let read = emu.get(&identifier, None).await;
        if readable {
            assert!(
                read.status == 200 || read.status == 404,
                "case {case:?}: a readable identifier reaches the store, got {} {:?}",
                read.status,
                read.body
            );
        } else {
            assert_refused(case, &read, PROVIDED_ARN_INVALID);
            // The same read is taken by every other operation that addresses a guardrail by
            // this member, over three more methods and two more URI shapes.
            assert_refused(case, &emu.delete(&identifier, None).await, PROVIDED_ARN_INVALID);
            assert_refused(
                case,
                &emu.delete(&identifier, Some("1")).await,
                PROVIDED_ARN_INVALID,
            );
            assert_refused(
                case,
                &emu.create_version(&identifier, json!({})).await,
                PROVIDED_ARN_INVALID,
            );
            assert_refused(
                case,
                &emu
                    .update(
                        &identifier,
                        json!({
                            "name": "renamed-by-the-admission-suite",
                            "blockedInputMessaging": "blocked in",
                            "blockedOutputsMessaging": "blocked out",
                        }),
                    )
                    .await,
                PROVIDED_ARN_INVALID,
            );
        }
    }

    // The guardrail that is there still reads back, so the rows above were refused for the
    // identifier they carried and not for the operation.
    let read = emu.get(&live, None).await;
    assert_eq!(
        read.status, 200,
        "case \"the live guardrail\": the read must answer 200, got {} {:?}",
        read.status, read.body
    );
}

/// A prompt router ARN of the resource type a router OF THE ACCOUNT carries.
fn account_router_arn(region: &str, id: &str) -> String {
    format!("arn:aws:bedrock:{region}:{ACCOUNT}:prompt-router/{id}")
}

/// A prompt router ARN of the resource type a router Amazon Bedrock PUBLISHES carries.
fn published_router_arn(region: &str, id: &str) -> String {
    format!("arn:aws:bedrock:{region}:{ACCOUNT}:default-prompt-router/{id}")
}

/// Read the prompt router `arn` names.
async fn read_router(emu: &Emulator, arn: &str) -> Reply {
    emu.call("GET", &format!("/prompt-routers/{}", label(arn)), None)
        .await
}

/// Delete the prompt router `arn` names.
async fn delete_router(emu: &Emulator, arn: &str) -> Reply {
    emu.call("DELETE", &format!("/prompt-routers/{}", label(arn)), None)
        .await
}

/// RULE, the prompt router family: the read and the delete resolve a router by its ARN, so a
/// resource id of neither form a router carries — the account router's `[a-z0-9]{12}` and the
/// id of a router Amazon Bedrock publishes — names no router this service could hold.
#[tokio::test]
async fn a_prompt_router_arn_carrying_no_router_id_is_refused_before_the_lookup() {
    let emu = emulator();

    // A published router's id, read off the catalogue this service publishes rather than
    // written out: `type=default` lists exactly those routers.
    let listed = emu.call("GET", "/prompt-routers?type=default", None).await;
    assert_eq!(
        listed.status, 200,
        "case setup: the published listing must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    let published_arn = listed
        .body
        .get("promptRouterSummaries")
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .map(|row| row["promptRouterArn"].as_str().unwrap_or_default().to_string())
        .expect("the published catalogue carries a router in this region");
    let published_id = published_arn
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a published router's ARN carries its id");

    // (case, the ARN the request carries, whether this service can read it)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "an account router id nothing minted",
            account_router_arn(REGION, "zzzzzzzzzzzz"),
            true,
        ),
        (
            "an account router id nothing minted, in another region",
            account_router_arn("eu-central-1", "zzzzzzzzzzzz"),
            true,
        ),
        (
            "a published router id of another region",
            published_router_arn("eu-central-1", &published_id),
            true,
        ),
        (
            "an account router id one character short",
            account_router_arn(REGION, "zzzzzzzzzzz"),
            false,
        ),
        (
            "an account router id one character long",
            account_router_arn(REGION, "zzzzzzzzzzzzz"),
            false,
        ),
        (
            "a router id of the wrong case",
            account_router_arn(REGION, "ZZZZZZZZZZZZ"),
            false,
        ),
        (
            "a published router id the catalogue does not carry",
            published_router_arn(REGION, &format!("{published_id}00")),
            false,
        ),
        (
            "a router id filling the ARN's own length bound",
            account_router_arn(
                REGION,
                &"0".repeat(2048 - account_router_arn(REGION, "").len()),
            ),
            false,
        ),
    ];

    for (case, arn, readable) in rows {
        let read = read_router(&emu, &arn).await;
        let deleted = delete_router(&emu, &arn).await;
        if readable {
            assert_not_found(case, &read);
            assert_not_found(case, &deleted);
        } else {
            assert_refused(case, &read, SMART_ROUTER_IDENTIFIER_INVALID);
            assert_refused(case, &deleted, SMART_ROUTER_IDENTIFIER_INVALID);
        }
    }

    // The published router IS served under its own ARN, so the rows above were refused for the
    // id they carried and not for the operation.
    let served = read_router(&emu, &published_arn).await;
    assert_eq!(
        served.status, 200,
        "case \"the published router\": the read must answer 200, got {} {:?}",
        served.status, served.body
    );
}

/// An Automated Reasoning policy ARN in `partition`, of `region`.
fn policy_arn(partition: &str, region: &str, id: &str) -> String {
    format!("arn:{partition}:bedrock:{region}:{ACCOUNT}:automated-reasoning-policy/{id}")
}

/// Create a policy carrying a definition and hand back `(policyArn, definitionHash)`.
async fn given_policy(emu: &Emulator, name: &str) -> (String, String) {
    let definition = json!({
        "version": "1",
        "types": [{
            "name": "Type0",
            "description": "type 0",
            "values": [{ "value": "Value0A" }],
        }],
        "variables": [{
            "name": "variable0",
            "type": "Type0",
            "description": "variable 0",
        }],
        "rules": [{ "id": "R00000000000", "expression": "variable0 == Value0A" }],
    });
    let created = emu
        .call(
            "POST",
            "/automated-reasoning-policies",
            Some(json!({ "name": name, "policyDefinition": definition })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case setup {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    (created.text("policyArn"), created.text("definitionHash"))
}

/// RULE, the Automated Reasoning policy family: an ARN of a partition this endpoint does not
/// serve, and — where the operation reads the Region too — an ARN of another Region, name no
/// policy this endpoint can address, so both are refused before the policy is resolved. Each
/// operation words it with the sentence the corpus records for it.
#[tokio::test]
async fn a_policy_arn_this_endpoint_cannot_serve_is_refused_before_the_lookup() {
    let emu = emulator();
    let (policy_arn_of_this_region, hash) = given_policy(&emu, "admission-probe-policy").await;
    let id = policy_arn_of_this_region
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("the minted ARN carries the policy id");

    // The export of the revision `arn` names: the operation the corpus records reading the
    // policy ARN itself.
    async fn export(emu: &Emulator, arn: &str) -> Reply {
        emu.call(
            "GET",
            &format!("/automated-reasoning-policies/{}/export", label(arn)),
            None,
        )
        .await
    }

    // The PARTITION: every partition other than the one this endpoint mints its ARNs in names
    // no policy it could address, whichever operation reads the ARN.
    for partition in ["aws-cn", "aws-us-gov", "aws-zzz"] {
        let case = format!("a policy ARN in the {partition} partition");
        let arn = policy_arn(partition, REGION, &id);
        // The export words it as an ARN it will not take…
        assert_refused(
            &case,
            &export(&emu, &arn).await,
            ARN_INVALID_FOR_SERVICE_REGION,
        );
        // … and the update of the draft words the same refusal its own way, which is what the
        // corpus records for it.
        let updated = emu
            .call(
                "PATCH",
                &format!("/automated-reasoning-policies/{}", label(&arn)),
                Some(json!({ "policyDefinition": { "version": "1" } })),
            )
            .await;
        assert_refused(&case, &updated, PROVIDED_ARN_INVALID);
    }

    // The REGION, on the operation recorded reading it: a well-formed ARN of another Region is
    // refused rather than reported as a policy that is not there.
    for region in ["eu-west-1", "ap-southeast-2"] {
        let case = format!("a policy ARN of {region}");
        assert_refused(
            &case,
            &export(&emu, &policy_arn("aws", region, &id)).await,
            ARN_INVALID_FOR_SERVICE_REGION,
        );
    }

    // A policy id nothing minted, in THIS partition and Region, is an identifier this service
    // reads: it names no policy, which is the other answer.
    assert_not_found(
        "a policy id nothing minted",
        &export(&emu, &policy_arn("aws", REGION, "00000000000z")).await,
    );

    // The policy that IS there exports, so the rows above were refused for the ARN they
    // carried and not for the operation.
    let served = export(&emu, &policy_arn_of_this_region).await;
    assert_eq!(
        served.status, 200,
        "case \"the minted policy\": the export must answer 200, got {} {:?}",
        served.status, served.body
    );
    // And the update of its draft is served too, with the hash the create reported.
    let updated = emu
        .call(
            "PATCH",
            &format!(
                "/automated-reasoning-policies/{}",
                label(&policy_arn_of_this_region)
            ),
            Some(json!({
                "policyDefinition": {
                    "version": "1",
                    "types": [],
                    "variables": [],
                    "rules": [],
                },
                "lastUpdatedDefinitionHash": hash,
            })),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "case \"the minted policy\": the update must answer 200, got {} {:?}",
        updated.status, updated.body
    );
}
