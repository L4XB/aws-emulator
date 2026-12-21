// SPDX-License-Identifier: CC0-1.0

//! The words a resource-policy call reports a resource it cannot find in, driven end to end
//! through the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! `GetResourcePolicy`, `PutResourcePolicy` and `DeleteResourcePolicy` resolve a
//! `resourceArn` through the OWNING family's own lookup, so a 404 is worded for the FAMILY
//! the ARN named rather than for the ARN class: an ARN naming a guardrail this account does
//! not hold — one never created, and one created and then deleted — answers the guardrail's
//! own fixed sentence, "This guardrail does not exist.", the very one every operation
//! addressing a `guardrailIdentifier` answers. A value that names no family of this service
//! keeps the sentence the error shape itself documents. Either way the error is
//! `ResourceNotFoundException` (404) — a policy is attached TO a resource, so an ARN naming
//! none is a report about that resource — and the sentence carries no part of the request
//! but the ARN a family words its own miss with.
//!
//! # What the table below generalises over
//!
//! [`a_resource_policy_call_reports_a_miss_in_the_words_of_the_family_it_named`] crosses all
//! three operations with the ARNs a miss arrives as: a guardrail nothing created, a guardrail
//! that was created and deleted, a guardrail of another region, a prompt router nothing
//! created, a custom model nothing created, an inference profile nothing created, an ARN of
//! another vendor and text that is no ARN — so the sentence follows the family rather than
//! the operation or one recorded ARN.

use serde_json::json;

// The three resource-policy calls, single-homed in the suite that introduced them
// (`tests/all/resource_policies.rs`) rather than copied here.
use crate::resource_policies::{delete_policy, get_policy, put_policy};
use crate::support::{emulator, Reply, ACCOUNT, REGION};

/// The sentences this suite pins, each written out rather than read off the crate so a
/// re-wording fails this suite instead of following it.
const GUARDRAIL_NOT_FOUND: &str = "This guardrail does not exist.";
const CUSTOM_MODEL_NOT_FOUND: &str = "Custom model not found.";
const INFERENCE_PROFILE_NOT_FOUND: &str = "Inference profile not found.";
const RESOURCE_ARN_NOT_FOUND: &str = "The specified resource Amazon Resource Name (ARN) was not \
                                      found. Check the Amazon Resource Name (ARN) and try your \
                                      request again.";

/// That one answer is a 404 reporting `expected`.
fn assert_sentence(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "case {case:?}: expected 404 ResourceNotFoundException, got {} {:?}",
        reply.status,
        reply.body
    );
    let stated = reply.get("message").as_str().unwrap_or_default().to_string();
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

#[tokio::test]
async fn a_resource_policy_call_reports_a_miss_in_the_words_of_the_family_it_named() {
    let emu = emulator();

    // A guardrail that was created, given a policy and then DELETED: the policy read that
    // follows reports the guardrail as gone rather than the ARN as unknown.
    let deleted = emu.create_named("policy-wording-guardrail").await;
    let deleted_arn = format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:guardrail/{deleted}");
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
            "Action": "bedrock:ApplyGuardrail",
            "Resource": deleted_arn,
        }],
    })
    .to_string();
    let attached = put_policy(&emu, &deleted_arn, &document).await;
    assert_eq!(
        attached.status, 201,
        "case \"the put that sets this suite up\": expected 201, got {} {:?}",
        attached.status, attached.body
    );
    let removed = emu.delete(&deleted, None).await;
    assert_eq!(
        removed.status, 202,
        "case \"the delete that sets this suite up\": expected 202, got {} {:?}",
        removed.status, removed.body
    );

    // (case, the ARN the call carries, the sentence its family states)
    let rows: Vec<(String, String, String)> = vec![
        (
            "a guardrail nothing created".to_string(),
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:guardrail/zzzzzzzzzzzz"),
            GUARDRAIL_NOT_FOUND.to_string(),
        ),
        (
            "a guardrail that was created and deleted".to_string(),
            deleted_arn.clone(),
            GUARDRAIL_NOT_FOUND.to_string(),
        ),
        (
            "a guardrail of another region".to_string(),
            format!("arn:aws:bedrock:eu-west-1:{ACCOUNT}:guardrail/zzzzzzzzzzzz"),
            GUARDRAIL_NOT_FOUND.to_string(),
        ),
        (
            "a custom model nothing created".to_string(),
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:custom-model/anthropic.claude/zzzzzzzzzzzz"),
            CUSTOM_MODEL_NOT_FOUND.to_string(),
        ),
        (
            "an inference profile nothing created".to_string(),
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:application-inference-profile/zzzzzzzzzzzz"),
            INFERENCE_PROFILE_NOT_FOUND.to_string(),
        ),
        (
            "a prompt router nothing created".to_string(),
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:prompt-router/zzzzzzzzzzzz"),
            // The router family's sentence NAMES the ARN the request addressed, which is how
            // every read and delete of a router that resolves to none reports it.
            format!(
                "Cannot find prompt router arn:aws:bedrock:{REGION}:{ACCOUNT}:prompt-router/zzzzzzzzzzzz."
            ),
        ),
        (
            "another vendor's resource".to_string(),
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:endpoint/x"),
            RESOURCE_ARN_NOT_FOUND.to_string(),
        ),
        (
            "text that is no ARN".to_string(),
            "not-an-arn".to_string(),
            RESOURCE_ARN_NOT_FOUND.to_string(),
        ),
    ];

    for (case, resource_arn, expected) in rows {
        assert_sentence(
            &format!("GetResourcePolicy / {case}"),
            &get_policy(&emu, &resource_arn).await,
            &expected,
        );
        assert_sentence(
            &format!("PutResourcePolicy / {case}"),
            &put_policy(&emu, &resource_arn, &document).await,
            &expected,
        );
        assert_sentence(
            &format!("DeleteResourcePolicy / {case}"),
            &delete_policy(&emu, &resource_arn).await,
            &expected,
        );
    }
}
