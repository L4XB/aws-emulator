// SPDX-License-Identifier: CC0-1.0

//! The retries CodeBuild makes ON ITS OWN after a build of a project with an auto-retry
//! limit fails, and the build one retry — automatic or asked for — runs.
//!
//! # The rule this module implements
//!
//! `AutoRetryConfig$autoRetryLimit` is "the maximum number of additional automatic retries
//! after a failed build. For example, if the auto-retry limit is set to 2, CodeBuild will
//! call the RetryBuild API to automatically retry your build for up to 2 additional times".
//! So a build that settles on `FAILED` under such a limit, and whose own
//! `autoRetryNumber` is still below it, is RETRIED by the service with no further call:
//! the retry is a new build of the same project, carrying the settings the failed build
//! resolved, and the two are linked — "`nextAutoRetry`: the build ARN of the auto-retried
//! build triggered by the current build" on the build that failed, "`previousAutoRetry`:
//! the build ARN of the build that triggered the current auto-retry build" on the retry,
//! with the retry's `autoRetryNumber` one past the retried build's ("the initial build
//! will have an auto-retry number of 0").
//!
//! The transition is the CLOCK's, not a reader's: it is owed from the instant the build
//! reached `FAILED`, whether or not anybody looks, so it is materialised by the pass that
//! performs the runs the clock owes ([`super::build_run::settle_due_builds`]) — the same
//! rule every other settle in this crate follows. A build that is not retried again once
//! its chain has spent the limit is simply not owed one.
//!
//! What a retry RUNS is written once, here: `RetryBuild` restarts a build on the caller's
//! say-so and this module restarts one on the service's, and the build both of them mint is
//! the same record.

use super::{
    build_arn, build_artifacts_of, build_logs_location, build_uuid, datetime, in_progress_phases,
    ComAmazonawsCodebuildCodebuild20161006State, StoredBuild, BUILD_SETTLE_MILLIS,
    BUILD_STATUS_FAILED,
};
use crate::ops::types::{AutoRetryConfig, Build, LogsConfig};

/// How many automatic retries ONE attempt chain gets here.
///
/// THIS NUMBER IS THE EMULATOR'S: `AutoRetryConfig$autoRetryLimit` carries no `@range`, so the
/// limit is the caller's own number, and every retry it allows is a build record this store
/// keeps and a run this process performs — a limit of a million would be a million builds. Past
/// this ceiling the chain stops, exactly as it stops at a limit inside it. It is far above the
/// retries a flaky build needs.
pub const MAX_AUTO_RETRIES: i32 = 10;

impl ComAmazonawsCodebuildCodebuild20161006State {
    /// The build a RETRY of `retried_id` runs: a new build of that build's project, carrying
    /// the settings the retried build resolved, linked to it in both directions, persisted
    /// and owed its own run.
    ///
    /// `initiator` is the entity that asked for the retry, and `None` is the service having
    /// retried the build itself — a retry CodeBuild made carries the initiator of the build
    /// it retried, because nobody else asked for it.
    ///
    /// `None` when `retried_id` names no retained build, or one that belongs to no project:
    /// there is then no project to run again and nothing is written.
    pub fn mint_retry_build(
        &mut self,
        retried_id: &str,
        region: &str,
        now_millis: i64,
        initiator: Option<String>,
    ) -> Option<Build> {
        let (retried, retried_artifacts, retried_secondary_artifacts) = self
            .builds
            .get(retried_id)
            .map(|stored| {
                (
                    stored.build.clone(),
                    stored.artifacts.clone(),
                    stored.secondary_artifacts.clone(),
                )
            })?;
        let project_name = retried.project_name.clone()?;

        let build_number = self.allocate_build_number(&project_name);
        let id = format!(
            "{project_name}:{}",
            build_uuid(&project_name, build_number, now_millis)
        );
        let arn = build_arn(region, &id);
        // "The number of times that the build has been retried. The initial build will have
        // an auto-retry number of 0" — so a retry of a build that has been retried `n` times
        // is the (n + 1)th.
        let retry_number = retried
            .auto_retry_config
            .as_ref()
            .and_then(|config| config.auto_retry_number)
            .unwrap_or(0)
            .saturating_add(1);
        // The limit governs how many retries CodeBuild makes on its own; it is carried
        // forward, and a caller's explicit `RetryBuild` is not counted against it, because
        // the caller is the one asking.
        let auto_retry_limit = retried
            .auto_retry_config
            .as_ref()
            .and_then(|config| config.auto_retry_limit);
        // "The build ARN of the build that triggered the current auto-retry build."
        let previous_auto_retry = retried
            .arn
            .clone()
            .or_else(|| Some(build_arn(region, retried_id)));

        // Every other member comes from the retried build's own record — the settings it
        // resolved when it was started, which is what "restarts a build" runs again — never
        // from the request, which carries no settings at all.
        //
        // The delivery of its output is one of those settings, and the retry is its OWN
        // build: it runs under the retried build's log configuration and writes the stream
        // its own id names ([`build_logs_location`]).
        let retried_logs_config = retried.logs.as_ref().map(|logs| LogsConfig {
            cloud_watch_logs: logs.cloud_watch_logs.clone(),
            s3_logs: logs.s3_logs.clone(),
        });
        // The destinations the retry RUNS WITH, as its own record reports them: the same
        // configured destinations the retried build was started with, projected onto THIS
        // build's id — the location a destination resolves carries the run's own id, and
        // nothing of the retry has been uploaded yet ([`build_artifacts_of`]).
        let artifacts = retried_artifacts
            .clone()
            .map(|artifacts| build_artifacts_of(artifacts, &id));
        let secondary_artifacts = retried.secondary_artifacts.as_ref().map(|_| {
            retried_secondary_artifacts
                .iter()
                .cloned()
                .map(|artifacts| build_artifacts_of(artifacts, &id))
                .collect()
        });
        let initiator = initiator.or_else(|| retried.initiator.clone());
        let build = Build {
            id: Some(id.clone()),
            arn: Some(arn.clone()),
            build_number: Some(build_number),
            start_time: Some(datetime(now_millis)),
            end_time: None,
            current_phase: Some("QUEUED".to_string()),
            build_status: Some("IN_PROGRESS".to_string()),
            environment: retried.environment.clone(),
            artifacts,
            secondary_artifacts,
            // Nothing clones a repository here, so the retry has no resolved revision of its
            // own yet.
            resolved_source_version: None,
            phases: Some(in_progress_phases(now_millis)),
            logs: Some(build_logs_location(
                region,
                &project_name,
                &id,
                retried_logs_config.as_ref(),
            )),
            build_complete: false,
            initiator,
            // Allocated when a build container joins the project's VPC; no container is
            // provisioned here.
            network_interface: None,
            // Exported by a buildspec's `env/exported-variables` while it runs, and reports
            // and artifacts are produced by a running build.
            exported_environment_variables: None,
            report_arns: None,
            // A retry is its own build: it is not a member of the batch the retried build may
            // have belonged to (`RetryBuildBatch` retries a batch).
            build_batch_arn: None,
            auto_retry_config: Some(AutoRetryConfig {
                auto_retry_limit,
                auto_retry_number: Some(retry_number),
                next_auto_retry: None,
                previous_auto_retry,
            }),
            ..retried
        };

        // The retried build keeps everything else it reported and gains the forward half of
        // the link: "the build ARN of the auto-retried build triggered by the current build".
        self.link_next_auto_retry(retried_id, arn);
        self.insert_build(
            id,
            StoredBuild {
                build: build.clone(),
                start_millis: now_millis,
                // A retry is a build of its own, so its environment is provisioned before any
                // command of it runs, exactly as the build a `StartBuild` mints is: the
                // transition out of the queue falls due a provisioning span after it.
                settle_due_millis: now_millis + BUILD_SETTLE_MILLIS,
                // A retry "restarts a build", so it uploads to the destinations the build it
                // retries was started with, exactly as it runs that build's source and
                // specification again.
                artifacts: retried_artifacts,
                secondary_artifacts: retried_secondary_artifacts,
                run_claimed: false,
                run_claimed_millis: None,
                lost_runs: 0,
                on_fleet_machine: false,
                executing: None,
            },
        );
        Some(build)
    }

    /// Start the automatic retries this store OWES — one per build that settled on `FAILED`
    /// under an auto-retry limit its chain has not spent — and answer the builds they minted.
    ///
    /// Owed from the instant the build reached `FAILED`: CodeBuild "will call the RetryBuild
    /// API to automatically retry your build", so the retry is the service's own move rather
    /// than one a client asks for, and it is materialised by the pass that performs the runs
    /// the clock owes ([`super::build_run::settle_due_builds`]).
    ///
    /// Idempotent, and bounded by the limit itself: a build that has already named its retry
    /// carries `nextAutoRetry` and is owed none, and each retry's own `autoRetryNumber` is
    /// one higher than the build it retried — so a chain under a limit of `n` runs `n`
    /// retries and then stops, and no chain runs more than [`MAX_AUTO_RETRIES`] of them. A
    /// build the caller retried by hand is in the same chain, which is why the number rather
    /// than the count of records is what the limit is read against.
    pub fn start_due_auto_retries(&mut self, region: &str, now_millis: i64) -> Vec<Build> {
        // The builds owed one, oldest first: a retry is a new build of the project, so the
        // order the numbers are allocated in is the order the builds failed in.
        let mut owed: Vec<(i64, String)> = self
            .builds
            .iter()
            .filter(|(_, stored)| owes_an_auto_retry(stored))
            .map(|(id, stored)| (stored.start_millis, id.clone()))
            .collect();
        owed.sort();
        owed.into_iter()
            .filter_map(|(_, id)| self.mint_retry_build(&id, region, now_millis, None))
            .collect()
    }
}

/// Whether the clock owes `stored` an automatic retry: a build that has ENDED on
/// [`BUILD_STATUS_FAILED`], under an auto-retry limit its own `autoRetryNumber` is still
/// below (and no further than [`MAX_AUTO_RETRIES`]), and that has not already named the retry
/// it triggered.
///
/// The limit is "the maximum number of additional automatic retries after a FAILED build", so
/// a build that was stopped, that timed out or that never ran is not one the service restarts
/// by itself.
fn owes_an_auto_retry(stored: &StoredBuild) -> bool {
    if !stored.build.build_complete
        || stored.build.build_status.as_deref() != Some(BUILD_STATUS_FAILED)
    {
        return false;
    }
    let Some(config) = stored.build.auto_retry_config.as_ref() else {
        return false;
    };
    if config.next_auto_retry.is_some() {
        return false;
    }
    config
        .auto_retry_limit
        .map(|limit| limit.min(MAX_AUTO_RETRIES))
        .is_some_and(|limit| config.auto_retry_number.unwrap_or(0) < limit)
}
