// SPDX-License-Identifier: CC0-1.0

//! What a REMOVED advanced prompt optimization job leaves behind, driven end to end through
//! the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! A job the clock has removed leaves NOTHING a later call can be answered from: the
//! `clientToken` the create carried is released with the record, so a replay of that token
//! mints a NEW job instead of answering with the one that is gone, and the removed job's own
//! ARN still resolves to nothing. While the job is HELD the token keeps answering with it,
//! which is what makes the release observable rather than a token that never worked.
//!
//! `tests/all/batch_delete_advanced_prompt_optimization_jobs.rs` owns the batch delete's own
//! rules — the terminal-status requirement, the per-job errors and the `Deleting` status the
//! clock owes a removal — and this suite asserts only what the REMOVAL frees, which that one
//! does not cover.
//!
//! # What the rows generalise over
//!
//! The replay is driven at each stage of the job's life — while it is in flight, while it is
//! winding down, once it is in a terminal status, once the delete has been accepted and once
//! the removal is due — so the rule is about the record being GONE rather than about the
//! status it last held. Every span is reached by aging the stored record
//! ([`age_advanced_prompt_optimization_job`]), so nothing waits on wall-clock time.

use serde_json::json;

use crate::support::{
    age_advanced_prompt_optimization_job, emulator, label, Emulator, Reply, REGION,
};

/// How long after a stop the job's move to `Stopped` is owed, as the handler holds it.
const STOP_SPAN: std::time::Duration =
    service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::ADVANCED_PROMPT_OPTIMIZATION_JOB_STOPPED_AFTER;

/// How long after an accepted delete the job's removal is owed, as the handler holds it.
const DELETE_SPAN: std::time::Duration =
    service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::ADVANCED_PROMPT_OPTIMIZATION_JOB_DELETED_AFTER;

/// How much past a span a record is aged, so a row that asserts what the clock owes reads it
/// strictly after the instant it was owed at.
const PAST_THE_DUE_INSTANT: std::time::Duration = std::time::Duration::from_millis(150);

/// The `clientToken` every call of this suite replays: an `IdempotencyToken`
/// (`^[a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?$`).
const TOKEN: &str = "removed-job-token";

/// A create body carrying the members the model requires and this suite's `clientToken`
/// (`smithy_query(query="operation",operation="CreateAdvancedPromptOptimizationJob")`).
fn create_body(name: &str) -> serde_json::Value {
    json!({
        "jobName": name,
        "clientToken": TOKEN,
        "inputConfig": { "s3Uri": "s3://prompt-optimization-input/templates.jsonl" },
        "outputConfig": { "s3Uri": "s3://prompt-optimization-output/results/" },
        "modelConfigurations": [{ "modelId": "anthropic.claude-v2" }],
    })
}

/// `POST /advanced-prompt-optimization-jobs` with this suite's token.
async fn create(emu: &Emulator, name: &str) -> Reply {
    emu.call(
        "POST",
        "/advanced-prompt-optimization-jobs",
        Some(create_body(name)),
    )
    .await
}

/// `GET /advanced-prompt-optimization-jobs/{jobIdentifier}`.
async fn get_job(emu: &Emulator, identifier: &str) -> Reply {
    emu.call(
        "GET",
        &format!("/advanced-prompt-optimization-jobs/{}", label(identifier)),
        None,
    )
    .await
}

/// The ARN a create answered with, asserting it WAS accepted.
fn accepted_arn(case: &str, reply: &Reply) -> String {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the create must be accepted, got {} {:?}",
        reply.status, reply.body
    );
    reply.text("jobArn")
}

#[tokio::test]
async fn a_removed_job_releases_the_token_that_minted_it() {
    let emu = emulator();
    let first = accepted_arn("the first create", &create(&emu, "token-release").await);

    // While the job is HELD the token answers with it, at every status it passes through.
    let replayed = accepted_arn("a replay while the job is in flight", &create(&emu, "token-release").await);
    assert_eq!(
        replayed, first,
        "case \"a replay while the job is in flight\": the token answers with the job it minted"
    );

    let stopped = emu
        .call(
            "POST",
            &format!(
                "/advanced-prompt-optimization-jobs/{}/stop",
                label(&first)
            ),
            None,
        )
        .await;
    assert_eq!(
        stopped.status, 200,
        "case \"the stop that sets this suite up\": expected 200, got {} {:?}",
        stopped.status, stopped.body
    );
    let replayed = accepted_arn(
        "a replay while the job is winding down",
        &create(&emu, "token-release").await,
    );
    assert_eq!(
        replayed, first,
        "case \"a replay while the job is winding down\": the token still answers with it"
    );

    // Once the stop has taken effect the job is in a terminal status, which is what a
    // deletion admits; the token still answers with it.
    age_advanced_prompt_optimization_job(&emu, &first, STOP_SPAN + PAST_THE_DUE_INSTANT);
    let replayed = accepted_arn(
        "a replay once the job has stopped",
        &create(&emu, "token-release").await,
    );
    assert_eq!(
        replayed, first,
        "case \"a replay once the job has stopped\": the token still answers with it"
    );

    let deleted = emu
        .call(
            "POST",
            "/advanced-prompt-optimization-job/batch-delete",
            Some(json!({ "jobIdentifiers": [first.clone()] })),
        )
        .await;
    assert_eq!(
        deleted.status, 202,
        "case \"the delete that sets this suite up\": expected 202, got {} {:?}",
        deleted.status, deleted.body
    );
    let replayed = accepted_arn(
        "a replay while the job is being removed",
        &create(&emu, "token-release").await,
    );
    assert_eq!(
        replayed, first,
        "case \"a replay while the job is being removed\": the record is still held, so the \
         token answers with it"
    );

    // The removal the clock owes: the job is gone, and the token it was minted under is
    // released with it, so the next replay mints a NEW job.
    age_advanced_prompt_optimization_job(&emu, &first, DELETE_SPAN + PAST_THE_DUE_INSTANT);
    let read = get_job(&emu, &first).await;
    assert_eq!(
        (read.status, read.error.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "case \"the removed job\": its own ARN resolves to nothing, got {} {:?}",
        read.status,
        read.body
    );
    let minted = accepted_arn(
        "a replay once the job has been removed",
        &create(&emu, "token-release").await,
    );
    assert_ne!(
        minted, first,
        "case \"a replay once the job has been removed\": the token is released with the \
         record, so the replay mints a new job rather than answering with the one that is gone"
    );
    let read = get_job(&emu, &minted).await;
    assert_eq!(
        read.status, 200,
        "case \"the job the replay minted\": it is a job of this account, got {} {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.text("jobArn"),
        minted,
        "case \"the job the replay minted\": the read reports the ARN the create answered"
    );
    // The ARN the new job carries is one of THIS account and region, as every minted job's
    // is, so the replay minted a resource rather than echoing the request.
    assert!(
        minted.contains(&format!(":bedrock:{REGION}:")),
        "case \"the job the replay minted\": expected an ARN of the signing region, got \
         {minted:?}"
    );
}
