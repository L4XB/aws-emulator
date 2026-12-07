// SPDX-License-Identifier: CC0-1.0

//! What a job family's CONCURRENCY ceiling counts, end to end over the wire, for both
//! families whose start documents a queue.
//!
//! Every call goes through the same `MultiServiceRouter` the production router
//! dispatches on, so these tests exercise the awsJson1_1 envelope, the boundary
//! constraint validation and the handlers' own refusals — not just the handler bodies.
//! The emulator and the call are the transcription-job suite's harness
//! (`crate::transcription_jobs`) and the jobs that fill a ceiling are
//! `crate::job_concurrency_quota`'s, both reused rather than stood up a second time.
//!
//! THE RULE UNDER TEST: the ceiling a start operation answers `LimitExceededException`
//! for bounds the jobs of that family the service is actually PROCESSING. A job that is
//! only WAITING in the queue its family's start documents occupies none of those slots —
//! it is waiting for one — so however many records wait, a start made while the service
//! is processing fewer jobs than the ceiling is SERVED, and processes from the moment it
//! is started whether or not it opted into the queue. The model states the ceiling from
//! the queueing side: a request that opts in waits "until the number of jobs falls below
//! the concurrent request limit" (`smithy_query(query="shape",
//! shape="JobExecutionSettings")`), and the sibling family's start says the same ("your
//! job will automatically be added to a queue to be processed once your concurrent job
//! count is below the limit", `smithy_query(query="doc",
//! shape="StartCallAnalyticsJob")`), so a job still waiting for that number to fall
//! cannot itself be part of it. What the queue IS bounded by — its own depth — and the
//! refusal a start gets while the ceiling's worth of jobs really are processing are
//! `crate::transcription_job_queueing`'s, `crate::call_analytics_job_queueing`'s and
//! `crate::job_concurrency_quota`'s subjects.
//!
//! Each test asserts that over a table spanning the class the rule generalises over: the
//! two families (batch transcription, keyed on
//! `JobExecutionSettings.AllowDeferredExecution`, and Call Analytics, keyed on
//! `DataAccessRoleArn`), and for each one a start that opts into the queue and starts
//! that opt into nothing at all — the minimal request, a rich one, and one carrying the
//! whole opt-in structure with the flag explicitly `false` — varying the media URI
//! scheme and format, the language, the output location form and the settings, subtitles,
//! redaction and tags beside them.
//!
//! HOW THE SITUATION IS REACHED, and why no step of it is timed: every fact these tests
//! act on is read back off the service. That a family is AT its ceiling is its own
//! listing reporting that many jobs in `IN_PROGRESS` ([`count_in_status`], over the
//! documented `Status` filter); that a record is only waiting is the `QUEUED` its own
//! reader reports; that a slot is free again is that listing reporting fewer than the
//! ceiling ([`a_free_slot`], which looks again until it does, since the transition it
//! waits for is due at an instant stored on a record). Nothing sleeps for a span and
//! nothing is asserted about elapsed time. A record the clock legitimately moved on
//! before an attempt could look at it is a [`Lapse`]: the attempt is made again on a
//! fresh emulator, while an attempt that sees the ceiling count a WAITING record, or let
//! a start past the processing ones, fails the test.

use std::time::Duration;

use serde_json::{json, Value};

use crate::job_concurrency_quota::{call_analytics_request, transcription_request};
use crate::transcription_jobs::{Reply, Transcribe};

/// An IAM role ARN of the form the opt-in members are modelled to accept
/// (`^arn:(aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{0,63}:role/…$`,
/// `smithy_query(query="shape", shape="JobExecutionSettings")`).
const ROLE_ARN: &str = "arn:aws:iam::111122223333:role/TranscribeAccess";

/// How many records an attempt leaves WAITING in its family's queue: more than one, so
/// what the rule says about "however many records wait" is exercised rather than the
/// single-record case alone. How DEEP that queue may get is
/// `crate::transcription_job_queueing`'s subject.
const WAITING_RECORDS: usize = 3;

/// How long [`a_free_slot`] waits between two looks at the family, and how many looks it
/// takes before giving up: what it waits for — a job the service was working on has
/// finished, freeing a slot — is POLLED rather than slept for, so an attempt acts at the
/// first look that holds instead of guessing an instant. Generous on purpose: the
/// transition it waits for is one this service owes in under a second, the loop stops as
/// soon as the listing says so, and a slow host only makes it look more times.
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const POLLS_FOR_A_FREE_SLOT: usize = 600;

/// How many times a test rebuilds the whole situation, on a fresh emulator, before it
/// reports that it never got to make its assertions. See [`Lapse`].
const ATTEMPTS: usize = 4;

/// The most pages [`count_in_status`] reads before giving up, so a listing that kept
/// handing out cursors could not loop for ever. A family holds at most its ceiling of
/// processing jobs and its queue's depth of waiting ones, each a page of
/// `crate::state::MAX_LIST_MAX_RESULTS`, so two pages answer and this is slack above it.
const PAGE_LIMIT: usize = 8;

/// Why one attempt did not get to make its assertions: the clock moved a record on —
/// finished a job that was holding a slot, or took a record out of the family's queue —
/// before the attempt could look at it. That is this service behaving as it must and not
/// the rule being broken, so the attempt is made again on a fresh emulator; only an
/// attempt that observes the rule BROKEN fails the test.
struct Lapse(String);

/// A source of distinct job names for one attempt, and of the index each request builder
/// varies its media and settings by.
struct Names {
    minted: usize,
}

impl Names {
    fn new() -> Self {
        Self { minted: 0 }
    }

    /// The next name under `prefix`, with the index its start varies its request by.
    fn mint(&mut self, prefix: &str) -> (String, usize) {
        let index = self.minted;
        self.minted += 1;
        (format!("{prefix}-{index}"), index)
    }
}

/// A batch transcription start that opts into NO queue, over
/// `crate::job_concurrency_quota`'s varying media: that suite's request defers every
/// fifth job's execution, which below the ceiling changes nothing but AT the ceiling
/// would be accepted into the queue instead of refused — and the refusal is what these
/// tests are about.
fn processing_transcription_request(name: &str, index: usize) -> Value {
    let mut request = transcription_request(name, index);
    request
        .as_object_mut()
        .expect("a transcription start request is a JSON object")
        .remove("JobExecutionSettings");
    request
}

/// A batch transcription start that opts into the queue the model documents for this
/// family, over the same varying media.
fn deferring_transcription_request(name: &str, index: usize) -> Value {
    let mut request = transcription_request(name, index);
    request["JobExecutionSettings"] = json!({
        "AllowDeferredExecution": true,
        "DataAccessRoleArn": ROLE_ARN
    });
    request
}

/// A Call Analytics start that opts into the queue this family's start documents, over
/// the same varying media.
fn queueing_call_analytics_request(name: &str, index: usize) -> Value {
    let mut request = call_analytics_request(name, index);
    request["DataAccessRoleArn"] = json!(ROLE_ARN);
    request
}

/// One start made while the family holds waiting records: the request, and whether it
/// opts into that family's queue at all.
struct Row {
    case: &'static str,
    /// `true` when the request carries the member its family's start documents as the
    /// opt-in into job queueing. Below the ceiling there is nothing to wait for, so such
    /// a start must be processing like any other.
    opts_in: bool,
    request: fn(&str) -> Value,
}

/// One job family that has a documented queue: how a job of it is started, read back and
/// listed, where its name and status live on the wire, the ceiling its starts are bounded
/// by, and the starts to make while it holds waiting records.
struct Family {
    case: &'static str,
    start: &'static str,
    get: &'static str,
    list: &'static str,
    /// The member both the start request and the read request carry the job name in.
    name_member: &'static str,
    /// The member of the read response the job's projection sits under.
    job_member: &'static str,
    /// The member of the listing carrying the page of summaries.
    summaries_member: &'static str,
    /// The member of a projection or summary carrying the job's `*JobStatus`.
    status_member: &'static str,
    ceiling: usize,
    /// A start that opts into no queue, so below the ceiling it processes straight away
    /// and AT the ceiling it is refused. Varied by its index in the fill.
    processing: fn(&str, usize) -> Value,
    /// A start that opts into this family's queue, varied the same way.
    queueing: fn(&str, usize) -> Value,
    rows: Vec<Row>,
}

/// Both families whose start documents a queue, each with the ceiling its own start is
/// bounded by read off the service rather than restated here.
fn families() -> Vec<Family> {
    use service_com_amazonaws_transcribe_transcribe::state;
    vec![
        Family {
            case: "batch transcription jobs",
            start: "StartTranscriptionJob",
            get: "GetTranscriptionJob",
            list: "ListTranscriptionJobs",
            name_member: "TranscriptionJobName",
            job_member: "TranscriptionJob",
            summaries_member: "TranscriptionJobSummaries",
            status_member: "TranscriptionJobStatus",
            ceiling: state::MAX_CONCURRENT_TRANSCRIPTION_JOBS,
            processing: processing_transcription_request,
            queueing: deferring_transcription_request,
            rows: vec![
                Row {
                    case: "transcription: no JobExecutionSettings at all, minimal request",
                    opts_in: false,
                    request: |name| {
                        json!({
                            "TranscriptionJobName": name,
                            "LanguageCode": "en-US",
                            "Media": {"MediaFileUri": "s3://example-media/audio.flac"}
                        })
                    },
                },
                Row {
                    case: "transcription: no JobExecutionSettings, output key, subtitles, tags",
                    opts_in: false,
                    request: |name| {
                        json!({
                            "TranscriptionJobName": name,
                            "LanguageCode": "es-US",
                            "MediaFormat": "wav",
                            "Media": {"MediaFileUri": "s3://example-media/lecture.wav"},
                            "OutputBucketName": "example-output",
                            "OutputKey": "transcripts/lecture.json",
                            "Subtitles": {"Formats": ["vtt", "srt"], "OutputStartIndex": 1},
                            "Tags": [
                                {"Key": "team", "Value": "research"},
                                {"Key": "cost", "Value": "7"}
                            ]
                        })
                    },
                },
                Row {
                    case: "transcription: AllowDeferredExecution explicitly false, https media",
                    opts_in: false,
                    request: |name| {
                        json!({
                            "TranscriptionJobName": name,
                            "MediaFormat": "mp4",
                            "Media": {"MediaFileUri": "https://example.invalid/media/clip.mp4"},
                            "IdentifyLanguage": true,
                            "LanguageOptions": ["en-US", "fr-FR"],
                            // Both sub-parameters are required once
                            // `JobExecutionSettings` is included
                            // (`smithy_query(query="shape",
                            // shape="JobExecutionSettings")`).
                            "JobExecutionSettings": {
                                "AllowDeferredExecution": false,
                                "DataAccessRoleArn": ROLE_ARN
                            }
                        })
                    },
                },
                Row {
                    case: "transcription: AllowDeferredExecution true, redacted output",
                    opts_in: true,
                    request: |name| {
                        json!({
                            "TranscriptionJobName": name,
                            "LanguageCode": "de-DE",
                            "MediaFormat": "ogg",
                            "Media": {"MediaFileUri": "s3://example-media/call.ogg"},
                            // Both members of `ContentRedaction` are required
                            // (`smithy_query(query="shape", shape="ContentRedaction")`).
                            "ContentRedaction": {
                                "RedactionType": "PII",
                                "RedactionOutput": "redacted_and_unredacted"
                            },
                            "JobExecutionSettings": {
                                "AllowDeferredExecution": true,
                                "DataAccessRoleArn": ROLE_ARN
                            }
                        })
                    },
                },
            ],
        },
        Family {
            case: "Call Analytics jobs",
            start: "StartCallAnalyticsJob",
            get: "GetCallAnalyticsJob",
            list: "ListCallAnalyticsJobs",
            name_member: "CallAnalyticsJobName",
            job_member: "CallAnalyticsJob",
            summaries_member: "CallAnalyticsJobSummaries",
            status_member: "CallAnalyticsJobStatus",
            ceiling: state::MAX_CONCURRENT_CALL_ANALYTICS_JOBS,
            // This family's request carries no `DataAccessRoleArn`, the member its start
            // documents as the opt-in into queueing, so it opts into nothing.
            processing: call_analytics_request,
            queueing: queueing_call_analytics_request,
            rows: vec![
                Row {
                    case: "Call Analytics: no role, the family's minimal request",
                    opts_in: false,
                    request: |name| {
                        json!({
                            "CallAnalyticsJobName": name,
                            "Media": {"MediaFileUri": "s3://example-media/call.flac"}
                        })
                    },
                },
                Row {
                    case: "Call Analytics: no role, output location, settings, channels, tags",
                    opts_in: false,
                    request: |name| {
                        json!({
                            "CallAnalyticsJobName": name,
                            "Media": {"MediaFileUri": "s3://example-media/two-channel.ogg"},
                            "OutputLocation": "s3://example-output/analytics/",
                            "Settings": {"LanguageOptions": ["en-US", "es-US"]},
                            "ChannelDefinitions": [
                                {"ChannelId": 0, "ParticipantRole": "AGENT"},
                                {"ChannelId": 1, "ParticipantRole": "CUSTOMER"}
                            ],
                            "Tags": [
                                {"Key": "team", "Value": "support"},
                                {"Key": "cost", "Value": "7"}
                            ]
                        })
                    },
                },
                Row {
                    case: "Call Analytics: a role, redacted input audio and an output folder",
                    opts_in: true,
                    request: |name| {
                        json!({
                            "CallAnalyticsJobName": name,
                            "Media": {
                                "RedactedMediaFileUri": "s3://example-media/call-redacted.wav"
                            },
                            "OutputLocation": "s3://example-output/analytics/",
                            "DataAccessRoleArn": "arn:aws-cn:iam::111122223333:role/Queued"
                        })
                    },
                },
            ],
        },
    ]
}

impl Family {
    /// Start one job of this family that opts into no queue, as the `index`-th of a fill.
    async fn start_processing(&self, transcribe: &Transcribe, name: &str, index: usize) -> Reply {
        transcribe
            .call(self.start, (self.processing)(name, index))
            .await
    }

    /// Start one job of this family that opts into its queue.
    async fn start_queueing(&self, transcribe: &Transcribe, name: &str, index: usize) -> Reply {
        transcribe
            .call(self.start, (self.queueing)(name, index))
            .await
    }

    /// Read one job of this family back.
    async fn get_job(&self, transcribe: &Transcribe, name: &str) -> Reply {
        transcribe
            .call(self.get, json!({self.name_member: name}))
            .await
    }

    /// The status this family's own read operation reports for `name`.
    async fn status_of(&self, transcribe: &Transcribe, case: &str, name: &str) -> String {
        let reply = self.get_job(transcribe, name).await;
        let body = reply.ok(case).clone();
        body[self.job_member][self.status_member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {} for {name} in the answer, got {body:?}",
                    self.status_member
                )
            })
            .to_string()
    }
}

/// How many of the family's jobs a caller sees in `status`, over every page of its
/// listing: the listing's own documented `Status` filter is what makes the split between
/// the jobs being processed and the jobs only waiting observable from outside.
async fn count_in_status(transcribe: &Transcribe, family: &Family, status: &str) -> usize {
    let case = format!("{}: counting the jobs in {status}", family.case);
    let mut counted = 0;
    let mut token: Option<String> = None;
    for _ in 0..PAGE_LIMIT {
        let mut request = json!({"Status": status, "MaxResults": 100});
        if let Some(cursor) = &token {
            request["NextToken"] = json!(cursor);
        }
        let reply = transcribe.call(family.list, request).await;
        let page = reply.ok(&case).clone();
        counted += page[family.summaries_member]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        token = page["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return counted;
        }
    }
    panic!("case {case:?}: the listing handed out more than {PAGE_LIMIT} pages of cursors");
}

/// Start this family's ceiling's worth of jobs that opt into no queue, on a fresh
/// emulator: every one of them is below the ceiling when it is made, so every one must be
/// served.
async fn fill_to_the_ceiling(transcribe: &Transcribe, family: &Family, names: &mut Names) {
    for index in 0..family.ceiling {
        let (name, varies_by) = names.mint("processing");
        let case = format!("{}: job {index} of the ceiling", family.case);
        family
            .start_processing(transcribe, &name, varies_by)
            .await
            .ok_status(&case, 200);
    }
}

/// Put [`WAITING_RECORDS`] records into the family's queue, and answer their names.
///
/// At the ceiling a start that carries its family's opt-in into job queueing waits
/// instead of running, so each of these is accepted and its own reader reports it
/// `QUEUED`. A start made while a slot happens to be free is SERVED and processes — the
/// other half of the rule, and no reason to fail — so an attempt that meets that gives
/// up on the situation rather than on the rule.
async fn records_left_waiting(
    transcribe: &Transcribe,
    family: &Family,
    names: &mut Names,
) -> Result<Vec<String>, Lapse> {
    let mut waiting = Vec::with_capacity(WAITING_RECORDS);
    for _ in 0..WAITING_RECORDS {
        let (name, index) = names.mint("waiting");
        let case = format!("{}: the waiting record {name}", family.case);
        family
            .start_queueing(transcribe, &name, index)
            .await
            .ok_status(&case, 200);
        let status = family.status_of(transcribe, &case, &name).await;
        if status != "QUEUED" {
            return Err(Lapse(format!(
                "{}: a start that opted into the queue was served in {status} instead of \
                 waiting, so this host no longer had the ceiling's worth of {} jobs in \
                 flight when it was made",
                family.case, family.ceiling
            )));
        }
        waiting.push(name);
    }
    Ok(waiting)
}

/// Wait until the service is processing FEWER jobs of this family than its ceiling, and
/// answer how many it is processing then.
///
/// What this waits for — a job that was holding a slot has finished — is a transition due
/// at an instant stored on the record, so the family's own listing is looked at again
/// until it reports it: the loop returns at the first look that holds, and a slow host
/// only makes it look more times.
///
/// The pause between two looks is `std::thread::sleep`, because the workspace enables
/// tokio's `macros`, `rt` and `rt-multi-thread` features only, so `tokio::time::sleep` is
/// not available here.
async fn a_free_slot(transcribe: &Transcribe, family: &Family) -> Result<usize, Lapse> {
    for _ in 0..POLLS_FOR_A_FREE_SLOT {
        let processing = count_in_status(transcribe, family, "IN_PROGRESS").await;
        if processing < family.ceiling {
            return Ok(processing);
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    Err(Lapse(format!(
        "{}: none of the ceiling's worth of jobs the family was processing finished \
         within {POLLS_FOR_A_FREE_SLOT} looks",
        family.case
    )))
}

/// How many of the records an attempt put in the family's queue are STILL waiting, as the
/// family's own reader reports them.
///
/// A record leaves the queue on its own once the span it waits has passed, and a status
/// only ever moves forward, so a record this reports as `QUEUED` was `QUEUED` at every
/// earlier moment of the attempt too: that is what lets an attempt tell the rule being
/// broken (a start refused while records that are still waiting are all the family holds
/// above its processing jobs) from the clock having overtaken it (a record is no longer
/// waiting at all).
async fn still_waiting(transcribe: &Transcribe, family: &Family, records: &[String]) -> usize {
    let case = format!("{}: the records left waiting", family.case);
    let mut waiting = 0;
    for name in records {
        if family.status_of(transcribe, &case, name).await == "QUEUED" {
            waiting += 1;
        }
    }
    waiting
}

/// A start made while the service is processing fewer jobs than the ceiling is served,
/// however many of that family's records are only waiting in its queue.
#[tokio::test]
async fn a_waiting_job_does_not_exhaust_the_concurrency_ceiling() {
    for family in families() {
        for row in &family.rows {
            let mut asserted = false;
            let mut lapses = Vec::new();
            for _ in 0..ATTEMPTS {
                // A fresh emulator per attempt, so each one meets a family whose queue
                // holds waiting records and one of whose running jobs has just finished.
                let transcribe = Transcribe::new();
                let mut names = Names::new();
                match served_below_the_ceiling(&transcribe, &family, row, &mut names).await {
                    Ok(()) => {
                        asserted = true;
                        break;
                    }
                    Err(Lapse(reason)) => lapses.push(reason),
                }
            }
            assert!(
                asserted,
                "case {:?}: none of the {ATTEMPTS} attempts reached the situation the \
                 rule is about — fewer than the ceiling's worth of jobs processing with \
                 records still waiting: {lapses:?}",
                row.case
            );
        }
    }
}

/// One attempt at [`a_waiting_job_does_not_exhaust_the_concurrency_ceiling`]'s assertions
/// for `row`, on an emulator of its own.
async fn served_below_the_ceiling(
    transcribe: &Transcribe,
    family: &Family,
    row: &Row,
    names: &mut Names,
) -> Result<(), Lapse> {
    fill_to_the_ceiling(transcribe, family, names).await;
    let records = records_left_waiting(transcribe, family, names).await?;

    // The situation the rule is about, as the family's own listing reports it: the service
    // is processing fewer jobs than its ceiling, records are still only waiting, and
    // counting those waiting records would put the family AT the ceiling — so what this
    // next start is answered with says which of the two the ceiling bounds.
    let processing = a_free_slot(transcribe, family).await?;
    let waiting = count_in_status(transcribe, family, "QUEUED").await;
    if waiting == 0 {
        return Err(Lapse(format!(
            "{}: the clock had taken every record out of the queue by the time a slot \
             freed",
            family.case
        )));
    }

    let case = row.case;
    let name = "served-while-others-wait";
    let reply = transcribe.call(family.start, (row.request)(name)).await;
    if reply.status != 200 {
        // A start IS refused once the service is processing the ceiling's worth of jobs,
        // which the clock can bring about by taking a waiting record out of the queue:
        // that record is then not waiting, and the attempt is made again. With every one
        // of them still waiting, nothing but the rule being broken refuses this start.
        let waiting_now = still_waiting(transcribe, family, &records).await;
        if waiting_now < records.len() {
            return Err(Lapse(format!(
                "case {case:?}: the clock took a record out of the queue before the start \
                 was made, leaving {waiting_now} of {} waiting",
                records.len()
            )));
        }
        panic!(
            "case {case:?}: with {processing} jobs processing below the ceiling of {} and \
             {waiting} only waiting, the start must be served, got {} with body {:?}",
            family.ceiling, reply.status, reply.body
        );
    }
    let job = reply.ok(case)[family.job_member].clone();
    assert_eq!(
        job[family.status_member],
        json!("IN_PROGRESS"),
        "case {case:?}: a start below the concurrency ceiling has nothing to wait for, so \
         it must be processing already{}, got {job:?}",
        if row.opts_in {
            " even though it opted into the queue"
        } else {
            ""
        }
    );
    assert!(
        !job["StartTime"].is_null(),
        "case {case:?}: a job that is processing must report when it began, got {job:?}"
    );

    // The answer IS the stored record: the job is readable back in the status the start
    // reported.
    let read_back = family.status_of(transcribe, case, name).await;
    assert_eq!(
        read_back, "IN_PROGRESS",
        "case {case:?}: a read of the served job must report the status its start did, got \
         {read_back:?}"
    );

    // And serving it took nothing away from the records that are waiting: the listing's
    // own `QUEUED` filter reports every record that is still waiting when it is read back
    // AFTER that listing — a status only moves forward, so one waiting then was waiting
    // when the listing ran — and no more records than were put in the queue, since the
    // served start is processing and joined none of them.
    let listed = count_in_status(transcribe, family, "QUEUED").await;
    let waiting_now = still_waiting(transcribe, family, &records).await;
    if waiting_now == 0 {
        return Err(Lapse(format!(
            "case {case:?}: the clock had taken all {} records out of the queue by the \
             time the served start was read back",
            records.len()
        )));
    }
    assert!(
        listed >= waiting_now && listed <= records.len(),
        "case {case:?}: serving a start must not disturb the waiting records — the listing \
         reported {listed} of them, with {waiting_now} still waiting of the {} put in the \
         queue",
        records.len()
    );
    Ok(())
}

/// The other half of the same rule, on the same setup: a job the service is PROCESSING
/// does hold a slot, so while the ceiling's worth of them are in flight a start that opts
/// into nothing is refused even though records of that family are only waiting — the
/// waiting records are what does not count, not the quota itself, which serves that very
/// start again as soon as one of those jobs finishes.
#[tokio::test]
async fn processing_jobs_still_fill_the_ceiling_while_others_wait() {
    for family in families() {
        let mut asserted = false;
        let mut lapses = Vec::new();
        for _ in 0..ATTEMPTS {
            let transcribe = Transcribe::new();
            let mut names = Names::new();
            match refused_at_the_ceiling(&transcribe, &family, &mut names).await {
                Ok(()) => {
                    asserted = true;
                    break;
                }
                Err(Lapse(reason)) => lapses.push(reason),
            }
        }
        assert!(
            asserted,
            "case {:?}: none of the {ATTEMPTS} attempts reached the situation the rule is \
             about — the ceiling's worth of jobs processing with records still waiting: \
             {lapses:?}",
            family.case
        );
    }
}

/// One attempt at [`processing_jobs_still_fill_the_ceiling_while_others_wait`]'s
/// assertions, on an emulator of its own.
async fn refused_at_the_ceiling(
    transcribe: &Transcribe,
    family: &Family,
    names: &mut Names,
) -> Result<(), Lapse> {
    fill_to_the_ceiling(transcribe, family, names).await;
    let records = records_left_waiting(transcribe, family, names).await?;

    let case = format!("{}: at the ceiling with records still waiting", family.case);
    // The family as its own listing reports it: the ceiling's worth of jobs really are
    // being processed, and beside them sit the records that only wait.
    let processing = count_in_status(transcribe, family, "IN_PROGRESS").await;
    let waiting = count_in_status(transcribe, family, "QUEUED").await;
    if processing < family.ceiling {
        return Err(Lapse(format!(
            "case {case:?}: only {processing} of the ceiling's {} jobs were still being \
             processed by the time the start past it was made",
            family.ceiling
        )));
    }
    if waiting == 0 {
        // The clock takes a record out of the queue once the span it waits has passed,
        // and the job it becomes holds a slot of its own, so a family can be at its
        // ceiling with nothing waiting: that is this service behaving as it must, and the
        // attempt is made again rather than failed.
        return Err(Lapse(format!(
            "case {case:?}: the clock had taken every record out of the queue by the time \
             the family was read at its ceiling"
        )));
    }

    let (refused_name, index) = names.mint("over-the-limit");
    let refused = family.start_processing(transcribe, &refused_name, index).await;
    if refused.status == 200 {
        // Either a job holding a slot finished between the listing above and this start —
        // the clock, and no reason to fail — or the ceiling let a start past the jobs
        // being processed. A finished job shows up as fewer jobs processing than the
        // ceiling even with this served one holding a slot of its own.
        let after = count_in_status(transcribe, family, "IN_PROGRESS").await;
        assert!(
            after <= family.ceiling,
            "case {case:?}: with the ceiling's {} jobs being processed and {waiting} \
             records only waiting, a start that opted into no queue must be refused, got \
             200 and {after} jobs processing",
            family.ceiling
        );
        return Err(Lapse(format!(
            "case {case:?}: a job holding a slot finished before the start past the \
             ceiling was made, leaving {after} processing"
        )));
    }
    refused.refused(&case, 400, "LimitExceededException");
    let message = refused.error_message(&case);
    assert!(
        message.contains(&family.ceiling.to_string()),
        "case {case:?}: the refusal must name the quota it exceeded, got {message:?}"
    );
    // The refusal stored nothing, and it was the processing jobs that caused it: the
    // records that only wait are still waiting, in the status the listing filters on.
    family
        .get_job(transcribe, &refused_name)
        .await
        .refused(&case, 400, "BadRequestException");
    let listed = count_in_status(transcribe, family, "QUEUED").await;
    let waiting_now = still_waiting(transcribe, family, &records).await;
    if waiting_now == 0 {
        return Err(Lapse(format!(
            "case {case:?}: the clock had taken all {} records out of the queue by the \
             time the refusal was read back",
            records.len()
        )));
    }
    assert!(
        listed >= waiting_now && listed <= records.len(),
        "case {case:?}: the family must still hold the records that only wait for the \
         refusal to be about the processing ones — the listing reported {listed} of them, \
         with {waiting_now} still waiting of the {} put in the queue",
        records.len()
    );

    // And the quota itself is what it always was, not something the waiting records
    // disabled: the very same start is SERVED as soon as one of the jobs that filled the
    // ceiling finishes, while those records are still waiting.
    let processing = a_free_slot(transcribe, family).await?;
    let (served_name, index) = names.mint("once-a-job-finished");
    let served = family.start_processing(transcribe, &served_name, index).await;
    if served.status != 200 {
        let waiting_now = still_waiting(transcribe, family, &records).await;
        if waiting_now < records.len() {
            return Err(Lapse(format!(
                "case {case:?}: the clock took a record out of the queue before the start \
                 below the ceiling was made, leaving {waiting_now} of {} waiting",
                records.len()
            )));
        }
        panic!(
            "case {case:?}: with {processing} jobs processing below the ceiling of {} and \
             {} records only waiting, the start must be served, got {} with body {:?}",
            family.ceiling,
            records.len(),
            served.status,
            served.body
        );
    }
    let job = served.ok(&case)[family.job_member].clone();
    assert_eq!(
        job[family.status_member],
        json!("IN_PROGRESS"),
        "case {case:?}: the slot a finished job released is this one's, so it must be \
         processing rather than waiting, got {job:?}"
    );
    let listed = count_in_status(transcribe, family, "QUEUED").await;
    let waiting_now = still_waiting(transcribe, family, &records).await;
    if waiting_now == 0 {
        return Err(Lapse(format!(
            "case {case:?}: the clock had taken all {} records out of the queue by the \
             time the served start was read back",
            records.len()
        )));
    }
    assert!(
        listed >= waiting_now && listed <= records.len(),
        "case {case:?}: serving that start must not disturb the waiting records — the \
         listing reported {listed} of them, with {waiting_now} still waiting of the {} put \
         in the queue",
        records.len()
    );
    Ok(())
}
