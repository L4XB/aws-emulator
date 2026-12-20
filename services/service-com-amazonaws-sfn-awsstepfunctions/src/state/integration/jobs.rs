// SPDX-License-Identifier: CC0-1.0

//! The CATALOGUE of run-a-job (`.sync`) service integrations: which integrations this
//! emulator performs that pattern for, and the facts of the invoked service's own API
//! each one's three calls are made from.
//!
//! Split out of `super`'s file so that file stays inside the project's length limit;
//! the catalogue and the readings over it are unchanged by the move. The pattern is
//! PERFORMED in `super::super::run_a_job`, which polls the job an entry here names the
//! reporting call of.

use super::*;

/// One run-a-job (`.sync`) service integration: the three calls the pattern is made
/// of, and where the job's identifier, status and failure sit in their documents.
///
/// The pattern itself is not in any Smithy model — it is Step Functions' own
/// behaviour over another service's API — so each entry names the operations and
/// members of the INVOKED service's model, cited on the entry. Only integrations
/// whose reporting and stopping calls this emulator can really make have an entry:
/// an integration with none is reported by [`read`] as one no job was started for,
/// rather than parked at a job nothing could poll.
#[derive(Debug)]
pub struct RunAJob {
    /// The `<service>:<action>` of the `Resource` that starts the job, as the
    /// optimized integration spells it.
    pub starts: &'static str,
    /// Where the STARTING call's response identifies the job: the path to that
    /// member ([`member_at`]).
    ///
    /// One segment for an operation that answers the identifier at the top level of
    /// its response. An operation that answers for a BATCH of units carries each unit's
    /// own document inside a list — Amazon ECS's `RunTask` answers `tasks` — and the
    /// pattern starts ONE job, so the path names the element that job is and the member
    /// of it that identifies the job.
    pub job_id: &'static [&'static str],
    /// The operation that reports the job, and the member of its request the
    /// identifier goes in.
    pub describe: &'static str,
    pub describe_member: &'static str,
    /// Whether the REPORTING call's identifier member is a LIST of identifiers, as that
    /// operation's own model types it — a batched report takes the ids of several jobs,
    /// and the one job a task started is a batch of one ([`RunAJob::stops_in_batch`] is
    /// the same fact of the stopping call).
    pub describes_in_batch: bool,
    /// Where the job's status sits in the reporting call's response.
    pub status_at: &'static [&'static str],
    /// Where the document the TASK REPORTS sits in that same response: the member the
    /// integration answers with, and empty for an integration that answers with the
    /// whole response.
    ///
    /// Step Functions reports what the invoked service said about the job, and for an
    /// operation whose answer WRAPS the job's own document — Glue's `GetJobRun`, whose
    /// response carries the run under `JobRun` — what it reports is that document
    /// rather than the wrapper, so a task's `ResultPath` and a `Catch` reading the
    /// failure's cause address the job's own members (`Id`, `JobRunState`) directly.
    /// An operation whose answer IS the job's document carries no wrapper to unwrap.
    pub reports_at: &'static [&'static str],
    /// The status values that mean the job finished its work, and those that mean it
    /// ended without finishing it. A status in neither list is the job still running.
    pub succeeded: &'static [&'static str],
    pub failed: &'static [&'static str],
    /// Where the reporting call's response carries a document of the job's own as a
    /// JSON-encoded STRING — its input, its output — each of which the pattern's
    /// second revision reports as the parsed document; empty where that service
    /// carries none.
    pub json_text_at: &'static [&'static [&'static str]],
    /// The operation that stops the job, and the member of its request the
    /// identifier goes in.
    pub stop: &'static str,
    pub stop_member: &'static str,
    /// Whether the stopping call's identifier member is a LIST of identifiers, as
    /// that operation's own model types it — a batch stop takes the ids of several
    /// jobs, and the one job a task started is a batch of one.
    pub stops_in_batch: bool,
    /// The members of the STARTING call's REQUEST that the reporting and stopping
    /// calls carry BESIDE the job's identifier, because those operations do not name
    /// the job by that identifier alone: each is a member of the job's own identity
    /// rather than of the run the identifier names. Named in the integration's own
    /// PascalCase, and empty for a job its identifier names on its own.
    pub names_job_with: &'static [&'static str],
    /// The members of the REPORTING call's response that carry an INSTANT, which the
    /// task's result renders in the SDK's own date type — whole epoch milliseconds,
    /// exactly as the STARTING call's response does
    /// ([`EPOCH_MILLIS_MEMBERS`]). Empty for an integration whose report carries none
    /// at its top level.
    pub instants_at: &'static [&'static str],
    /// The members of the job's own document the FAILURE cause does not carry, named
    /// as the reporting call's response spells them.
    ///
    /// RECORDED: the cause a failed job's task reports is the invoked service's report
    /// of the job, and the job's own execution DATA — a nested execution's `input` and
    /// the detail that says whether it was included — is part of that cause only where
    /// the state machine's logging configuration asks for execution data to be included
    /// ("determines whether execution data is included in your log"). The cause is
    /// GENERATED by the service and travels into the parent's history, its failure and
    /// its log, so the same reading of that configuration decides all of them
    /// ([`RunAJob::outcome_of`]). Empty for an integration whose report carries no
    /// document of the job's own.
    pub redacted_in_cause: &'static [&'static str],
    /// The members of the reporting call's response the task's REPORT of the job does not
    /// carry at all, named as that response spells them.
    ///
    /// RECORDED: what the pattern reports is the JOB, and a member of the invoked
    /// service's answer that describes how the run is OBSERVED rather than what the job
    /// did — a nested execution's X-Ray trace header, the correlation the run's own trace
    /// is followed by — is not part of it. Dropped from the result and from a failure's
    /// cause alike ([`RunAJob::reported`]), because both are that one report. Empty for an
    /// integration whose report carries every member its service answered.
    pub absent_from_report: &'static [&'static str],
    /// Where the resource the pattern's OWN calls are taken on is named, for the
    /// access request each is subject to ([`JobTarget`]); `None` for an integration
    /// whose target resource is not stated, whose calls are then made as before.
    pub acts_on: Option<JobTarget>,
    /// What a refusal of the REPORTING call does to the task that started the job
    /// ([`ReportDenial`]).
    pub report_denial: ReportDenial,
    /// What tells a job the invoked service reports as FINISHED apart from one that
    /// ended without doing its work, for an integration whose report says so somewhere
    /// other than the job's status ([`DidItsWork`]); `None` for an integration whose
    /// status alone says it, which is the usual case.
    pub did_its_work: Option<DidItsWork>,
    /// How long the invoked service holds a job it has just accepted before its own
    /// clock can have given it an outcome — the span that service's submission falls
    /// due after.
    ///
    /// The pattern asks for its FIRST report of a job that long after the submission
    /// ([`crate::state::JobTask::first_report_due_at`]), because a report asked for
    /// sooner could only say the job had not started yet: the job is still being
    /// accepted, so nothing it did is knowable. That matters beyond the wasted call,
    /// because the ANSWER to that first report is what resolves the task when the
    /// answer is a refusal — so asking before the job's own span has run would end
    /// the workflow waiting on the job before the job it submitted could itself have
    /// ended, an order no caller of this pattern observes.
    pub settles_after: Duration,
}

/// Where the resource the calls that REPORT and STOP a job are taken on is named.
///
/// Those calls are made as the execution role too, so each is subject to an access
/// request — and the resource that request is over is not in the call's own request:
/// a reporting operation names the JOB by its identifier, while IAM takes the action
/// on the resource the job belongs to. Which resource that is, is the integration's
/// own fact, so it is stated per entry.
#[derive(Debug, Clone, Copy)]
pub enum JobTarget {
    /// The job's own identifier IS the resource's ARN, so the pattern's calls are
    /// taken on the thing the starting call minted (a nested execution).
    Identifier,
    /// The job belongs to the resource the STARTING integration acts on, named by the
    /// `<namespace>:<action>` of that integration: its [`TARGET_RESOURCES`] entry says
    /// which member of the starting request names it and how (a query's workgroup, a
    /// run's job).
    Started(&'static str),
}

/// The members of the starting request that name the job, beside its own identifier
/// ([`RunAJob::names_job_with`]), as the calls that report and stop it carry them.
pub type JobNaming = ::std::collections::BTreeMap<String, String>;

/// What an authorization refusal of the call that REPORTS a job does to the task the
/// job belongs to.
///
/// Such a refusal is not an answer ABOUT the job: it says the execution role may not
/// ask, and says nothing about what the job did. So the task is left with one of two
/// readings, and which one is the integration's own behaviour rather than a rule that
/// holds for every one of them — the completion poll is each optimized integration's
/// own piece of Step Functions, and they do not agree. It is therefore stated per
/// entry, from what each integration is OBSERVED to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportDenial {
    /// The refusal is the task's own failure: the job was submitted and the pattern
    /// surfaces what the report answered, so the task fails with it
    /// ([`crate::state::task_authorization::job_report_denial`]).
    FailsTheTask,
    /// The refusal leaves the job UNOBSERVED: the task stays submitted, because
    /// nothing has said the job reached a terminal status, so it is the time the state
    /// allowed its task that ends it — the Amazon States Language's own timeout
    /// ([`crate::state::JobTask::times_out_at`], which reports
    /// [`crate::state::TASK_TIMEOUT_ERROR`]) — and no failure of the task is reported.
    LeavesTheJobUnobserved,
}

/// What tells a job the invoked service reports as FINISHED apart from one that ended
/// without doing its work.
///
/// For most integrations the job's own STATUS says which it was, and the two lists of
/// values say it ([`RunAJob::succeeded`], [`RunAJob::failed`]). Some report ONE terminal
/// status whichever way the work went — a container task STOPS whether its program
/// succeeded or failed — and there what the job did is reported elsewhere in the same
/// document, so where that is, is the integration's own fact and is stated per entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DidItsWork {
    /// Every unit of the job's work ended with the exit status of a program that
    /// succeeded: `units_at` is the path to the list of units in the reporting call's
    /// answer ([`member_at`]) and `exit_status` the member of each unit that carries the
    /// status its program ended with. A unit that ended with any other status is work
    /// that failed, and one that reports no status at all produced none — nothing of it
    /// ran — which is not work the job did either.
    EveryUnitExitedZero {
        units_at: &'static [&'static str],
        exit_status: &'static str,
    },
}

/// The status a program that did its work exits with, which is what one unit of a job's
/// work having succeeded is read from ([`DidItsWork::EveryUnitExitedZero`]).
const SUCCESSFUL_EXIT_STATUS: i64 = 0;

impl DidItsWork {
    /// Whether `answer` — the reporting call's own response — says the job did the work
    /// it was submitted for.
    fn holds(self, answer: &Value) -> bool {
        match self {
            Self::EveryUnitExitedZero {
                units_at,
                exit_status,
            } => member_at(answer, units_at)
                .and_then(Value::as_array)
                .is_some_and(|units| {
                    !units.is_empty()
                        && units.iter().all(|unit| {
                            unit.get(exit_status).and_then(Value::as_i64)
                                == Some(SUCCESSFUL_EXIT_STATUS)
                        })
                }),
        }
    }
}

/// The value the member path `path` names inside `document`, where a segment that is a
/// NUMBER indexes a list.
///
/// A batched operation answers for a LIST of units — Amazon ECS's `DescribeTasks`
/// answers one entry per task asked about — and the run-a-job pattern submits and
/// reports ONE job, so the path to that job's own document names the element it is
/// ([`RunAJob::job_id`], [`RunAJob::status_at`], [`RunAJob::reports_at`]). `None` where
/// the path names nothing in `document`.
pub(super) fn member_at<'a>(document: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut node = document;
    for member in path {
        node = match node {
            Value::Array(elements) => elements.get(member.parse::<usize>().ok()?)?,
            other => other.get(*member)?,
        };
    }
    Some(node)
}

impl RunAJob {
    /// The members of the starting call's `request` that the calls which REPORT and
    /// STOP the job carry beside its identifier.
    ///
    /// Each is read under both spellings a definition may write it in — the
    /// integration's own PascalCase and the invoked model's ([`MemberCase`]) — since
    /// either reaches the operation ([`wire_request`]), and is carried on under the
    /// name this entry gives it. A member the request did not carry is not invented:
    /// the invoked operation answers for a request that omits one, which is its own
    /// answer to give.
    pub fn naming(&self, request: &Value) -> JobNaming {
        let mut naming = JobNaming::new();
        for member in self.names_job_with {
            let named = [MemberCase::Pascal, MemberCase::LowerCamel]
                .into_iter()
                .find_map(|case| request.get(case.spell(member)))
                .and_then(Value::as_str);
            if let Some(value) = named {
                naming.insert((*member).to_string(), value.to_string());
            }
        }
        naming
    }

    /// How the request that STARTED the job addresses the resource the pattern's own
    /// calls are taken on ([`JobTarget`]), and `None` for an integration that states
    /// none or a request that named none.
    ///
    /// Read where the job is STARTED, because that request is where the resource is
    /// named: the calls that report and stop the job carry the job's identifier
    /// instead, so what they are authorized over is carried with the parked job
    /// ([`crate::state::JobTask::acts_on`]).
    pub fn acts_on_named(&self, request: &Value, job_id: &str) -> Option<String> {
        match self.acts_on? {
            JobTarget::Identifier => Some(job_id.to_string()),
            JobTarget::Started(integration) => TARGET_RESOURCES
                .iter()
                .find(|entry| entry.integration == integration)?
                .named_in(request),
        }
    }

    /// The ARN of that resource, as addressed in the Region `region` the pattern's
    /// calls are made in ([`TargetNaming::arn_of`]).
    pub fn acts_on_arn(&self, named: &str, region: &str) -> Option<String> {
        match self.acts_on? {
            JobTarget::Identifier => TargetNaming::Arn.arn_of(named, region),
            JobTarget::Started(integration) => TARGET_RESOURCES
                .iter()
                .find(|entry| entry.integration == integration)?
                .named
                .arn_of(named, region),
        }
    }

    /// Whether `status` is one the job ENDED on, and whether it ended having done its
    /// work: `None` while the job is still running.
    pub(super) fn finished(&self, status: &str) -> Option<bool> {
        if self.succeeded.contains(&status) {
            return Some(true);
        }
        if self.failed.contains(&status) {
            return Some(false);
        }
        None
    }

    /// The value `path` names in `document`, as text.
    pub(super) fn text_at(document: &Value, path: &[&str]) -> Option<String> {
        match member_at(document, path)? {
            Value::String(text) => Some(text.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        }
    }

    /// The IDENTIFIER of the job the starting call's `answer` reports
    /// ([`RunAJob::job_id`]), and `None` for an answer that carries none — which is an
    /// answer no job can be reported from.
    pub fn started_job_id(&self, answer: &Value) -> Option<String> {
        member_at(answer, self.job_id)?
            .as_str()
            .map(str::to_string)
    }

    /// Where the identifier was looked for, as a cause names it ([`RunAJob::job_id`]).
    #[must_use]
    pub fn job_id_named(&self) -> String {
        self.job_id.join(".")
    }

    /// The job's status, as the reporting call's `answer` carries it.
    pub fn status_of(&self, answer: &Value) -> Option<String> {
        Self::text_at(answer, self.status_at)
    }

    /// Whether the job `answer` reports has ENDED, and with what: `Ok(answer)` for
    /// one that did its work, `Err(the cause its task fails with)` for one that did
    /// not, and `None` while it is still running.
    ///
    /// ONE document answers for the job whichever way it ended: the invoked service's
    /// own report of it. A job that did its work makes the task succeed WITH that
    /// report, and a job that ended without doing its work makes the task fail with
    /// that same report as the failure's `cause` — the JSON text of it, in the
    /// integration's own convention ([`task_result`]), because `cause` is a string.
    /// So a `Catch` reading why a job failed reads the whole of what the service said
    /// about it — its status, its identity and the error and reason it ended on —
    /// rather than one member of it picked out here.
    ///
    /// `execution_data` is whether the state machine this task belongs to has execution
    /// data included in what it reports ([`RunAJob::redacted_in_cause`]): the cause is
    /// GENERATED by the service, so the documents the job's own report carries are part
    /// of it only where the configuration asks for execution data. Those documents are
    /// carried as the TEXT the invoked service answered with whichever revision of the
    /// pattern asked for them ([`RunAJob::json_text_at`]) — RECORDED: a reader of the
    /// delivered cause parses that member as a JSON STRING, where the task's own RESULT
    /// carries the parsed document for the second revision, because the cause is itself
    /// a string a `Catch` and a log reader parse.
    pub fn outcome_of(
        &self,
        answer: &Value,
        parsed_output: bool,
        execution_data: bool,
    ) -> Option<Result<Value, String>> {
        let status = self.status_of(answer)?;
        // A job the invoked service reports as finished did its WORK where that
        // service's own report says so: the status alone for an integration whose
        // terminal statuses say which way the work went, and the reading the entry
        // states for one whose single terminal status does not ([`DidItsWork`]).
        let did_its_work = self.finished(&status)?
            && self
                .did_its_work
                .is_none_or(|reading| reading.holds(answer));
        match did_its_work {
            true => Some(Ok(self.reported(answer, parsed_output))),
            false => {
                let reported = self.reported(answer, false);
                let cause = match execution_data {
                    true => reported,
                    false => self.redacted(reported),
                };
                Some(Err(task_result_of(Some(self.starts), &cause).to_string()))
            }
        }
    }

    /// `reported` without the members a failure's cause does not carry
    /// ([`RunAJob::redacted_in_cause`]).
    fn redacted(&self, mut reported: Value) -> Value {
        if let Some(members) = reported.as_object_mut() {
            for member in self.redacted_in_cause {
                members.remove(*member);
            }
        }
        reported
    }

    /// The document the task reports as its result: what the reporting call said about
    /// the job — the member of its response that carries the job's own document
    /// ([`RunAJob::reports_at`]) — with each document the job carries as JSON TEXT
    /// parsed in place for the pattern's second revision.
    ///
    /// A response the wrapper is absent from is reported whole: the task answers with
    /// what the service said, so nothing is invented where the member it names is not
    /// there.
    pub(super) fn reported(&self, answer: &Value, parsed_output: bool) -> Value {
        let mut reported = answer.clone();
        if parsed_output {
            for path in self.json_text_at {
                parse_in_place(&mut reported, path);
            }
        }
        let unwrapped = member_at(&reported, self.reports_at).cloned();
        let mut reported = unwrapped.unwrap_or(reported);
        if let Some(members) = reported.as_object_mut() {
            for member in self.absent_from_report {
                members.remove(*member);
            }
        }
        reported
    }
}

/// Replace the JSON TEXT `path` names in `document` with the document that text
/// holds, leaving `document` as it is where the path names nothing or names text
/// that is not JSON.
pub(super) fn parse_in_place(document: &mut Value, path: &[&str]) {
    let Some((last, leading)) = path.split_last() else {
        return;
    };
    let mut node = document;
    for member in leading {
        match node.get_mut(*member) {
            Some(next) => node = next,
            None => return,
        }
    }
    let parsed = node
        .get(*last)
        .and_then(Value::as_str)
        .and_then(|text| ::serde_json::from_str::<Value>(text).ok());
    if let (Some(parsed), Some(object)) = (parsed, node.as_object_mut()) {
        object.insert((*last).to_string(), parsed);
    }
}

/// The run-a-job integrations this emulator performs.
///
/// One entry per `<service>:<action>` that STARTS a job, naming the calls that
/// report and stop it. A `.sync` `Resource` outside this list starts nothing: see
/// [`read`].
pub const RUN_A_JOB: &[RunAJob] = &[
    // A nested execution of a state machine, through this service's own API:
    // `StartExecution` answers `executionArn`, `DescribeExecution` reports `status`
    // (`ExecutionStatus`: RUNNING, SUCCEEDED, FAILED, TIMED_OUT, ABORTED) beside
    // `error`, `cause` and the string `output`, and `StopExecution` stops it
    // (`smithy_query(query="operation",operation="StartExecution,DescribeExecution,
    // StopExecution")` on this crate's own model).
    RunAJob {
        starts: "states:startExecution",
        job_id: &["executionArn"],
        describe: "DescribeExecution",
        describe_member: "executionArn",
        // `DescribeExecution` takes the one execution's ARN, not a list of them.
        describes_in_batch: false,
        status_at: &["status"],
        // `DescribeExecution`'s answer IS the execution's own document, so there is no
        // wrapper to unwrap.
        reports_at: &[],
        succeeded: &[crate::state::EXECUTION_STATUS_SUCCEEDED],
        failed: &[
            crate::state::EXECUTION_STATUS_FAILED,
            crate::state::EXECUTION_STATUS_TIMED_OUT,
            crate::state::EXECUTION_STATUS_ABORTED,
        ],
        // `DescribeExecution` carries both the execution's `input` and its `output`
        // as "the string that contains the JSON input data" and the JSON output of
        // the execution.
        json_text_at: &[&["input"], &["output"]],
        stop: "StopExecution",
        stop_member: "executionArn",
        stops_in_batch: false,
        // `DescribeExecution` and `StopExecution` each name the execution by its own
        // ARN alone.
        names_job_with: &[],
        // `DescribeExecution` reports the instants the execution began and ended at,
        // "the date the execution is started" and "stopped".
        instants_at: &["startDate", "stopDate"],
        // The cause a failed child's task reports carries what the child ENDED as, and
        // the input it was handed only where the configuration asks for execution data:
        // `input` and the `inputDetails` that says whether it was included.
        redacted_in_cause: &["input", "inputDetails"],
        // The report says what the nested EXECUTION did; the X-Ray header its own trace is
        // correlated by says how the run is observed, so the report carries none of it.
        absent_from_report: &["traceHeader"],
        // Both of those calls are taken on the EXECUTION the start minted, whose ARN
        // is the identifier it answered.
        acts_on: Some(JobTarget::Identifier),
        // RECORDED: a nested execution whose role may not report it fails its parent's
        // task with the refusal of that report, so the pattern surfaces it here.
        report_denial: ReportDenial::FailsTheTask,
        // `ExecutionStatus` says which way the run went on its own: `SUCCEEDED` is the
        // execution that did its work and the three others are the ones that did not.
        did_its_work: None,
        // A child execution is THIS service's own job, and its outcome falls due one
        // settle delay after the start that minted it
        // ([`crate::state::EXECUTION_SETTLE_DELAY`]), so that is the span it is held
        // in before there is anything to report.
        settles_after: crate::state::EXECUTION_SETTLE_DELAY,
    },
    // An Athena query: `StartQueryExecution` answers `QueryExecutionId`,
    // `GetQueryExecution` reports `QueryExecution.Status.State`
    // (`QueryExecutionState`: QUEUED, RUNNING, SUCCEEDED, FAILED, CANCELLED) beside
    // `StateChangeReason`, and `StopQueryExecution` stops it
    // (`smithy_query(query="operation",operation="StartQueryExecution,
    // GetQueryExecution,StopQueryExecution",model_path="services/
    // service-com-amazonaws-athena-amazonathena/smithy-model/
    // com-amazonaws-athena-amazonathena.json")`).
    RunAJob {
        starts: "athena:startQueryExecution",
        job_id: &["QueryExecutionId"],
        describe: "GetQueryExecution",
        describe_member: "QueryExecutionId",
        // `GetQueryExecution` takes the one query's id.
        describes_in_batch: false,
        status_at: &["QueryExecution", "Status", "State"],
        // `GetQueryExecution` answers `{"QueryExecution": …}`, which is the document
        // this integration reports — the task's result carries the wrapper, as the
        // service's own answer does.
        reports_at: &[],
        succeeded: &["SUCCEEDED"],
        failed: &["FAILED", "CANCELLED"],
        json_text_at: &[],
        stop: "StopQueryExecution",
        stop_member: "QueryExecutionId",
        stops_in_batch: false,
        // `GetQueryExecution` and `StopQueryExecution` each name the query by its own
        // id alone.
        names_job_with: &[],
        // `GetQueryExecution` carries the query's instants nested inside
        // `QueryExecution.Status`, which is not a member of the report's top level.
        instants_at: &[],
        // The report of a query carries no document of the query's own.
        redacted_in_cause: &[],
        // Every member this service's own report of the job answered is part of it.
        absent_from_report: &[],
        // Both of those calls are taken on the WORKGROUP the query runs in, which the
        // starting request named ([`TARGET_RESOURCES`]).
        acts_on: Some(JobTarget::Started("athena:startQueryExecution")),
        // RECORDED: a query whose role may not report it fails the task with the
        // refusal of that report, so this integration's poll surfaces it.
        report_denial: ReportDenial::FailsTheTask,
        // `QueryExecutionState` says which way the query went on its own.
        did_its_work: None,
        // A submitted query is QUEUED — "the query has been submitted to the service,
        // and Athena will execute the query as soon as resources are available" — and
        // then RUNNING before it completes, which in this emulator is the span an
        // accepted submission's outcome falls due after ([`JOB_SETTLES_AFTER`]).
        settles_after: JOB_SETTLES_AFTER,
    },
    // A Glue job run: `StartJobRun` answers `JobRunId`, `GetJobRun` reports
    // `JobRun.JobRunState` (`JobRunState`: STARTING, RUNNING, STOPPING, STOPPED,
    // SUCCEEDED, FAILED, TIMEOUT, ERROR, WAITING, EXPIRED) beside
    // `JobRun.ErrorMessage`, and `BatchStopJobRun` stops it. Both of those name the
    // run by the `JobName` of the job it is a run of — `@required` on each of them —
    // beside the run's own id, which `GetJobRun` takes as `RunId` and
    // `BatchStopJobRun` as the `JobRunIds` LIST
    // (`smithy_query(query="operation",operation="StartJobRun,GetJobRun,
    // BatchStopJobRun",model_path="services/service-com-amazonaws-glue-awsglue/
    // smithy-model/com-amazonaws-glue-awsglue.json")`).
    RunAJob {
        starts: "glue:startJobRun",
        job_id: &["JobRunId"],
        describe: "GetJobRun",
        describe_member: "RunId",
        // `GetJobRun` takes the one run's id, where `BatchStopJobRun` takes a list.
        describes_in_batch: false,
        status_at: &["JobRun", "JobRunState"],
        // `GetJobRun` answers `{"JobRun": …}` and this integration reports the RUN
        // itself: the task's result carries the run's own members (`Id`, `JobName`,
        // `JobRunState`, `ErrorMessage`, the instants and the capacity) at its top
        // level, which is what a `ResultPath` of such a task addresses and what the
        // failure's cause carries for a run that ended without doing its work.
        reports_at: &["JobRun"],
        succeeded: &["SUCCEEDED"],
        // The `JobRunState` values a run never moves out of again; `STARTING`,
        // `RUNNING`, `STOPPING` and `WAITING` each still owe a further state.
        failed: &["STOPPED", "FAILED", "TIMEOUT", "ERROR", "EXPIRED"],
        json_text_at: &[],
        stop: "BatchStopJobRun",
        stop_member: "JobRunIds",
        stops_in_batch: true,
        names_job_with: &["JobName"],
        // `GetJobRun` carries the run's instants inside the `JobRun` it answers with,
        // which is not a member of the report's top level.
        instants_at: &[],
        // The report of a job run carries no document of the run's own.
        redacted_in_cause: &[],
        // Every member this service's own report of the job answered is part of it.
        absent_from_report: &[],
        // Both of those calls are taken on the JOB the run belongs to, which the
        // starting request named ([`TARGET_RESOURCES`]).
        acts_on: Some(JobTarget::Started("glue:startJobRun")),
        // RECORDED: a run whose role may not report it does NOT fail the task. The
        // execution keeps its submission, gains neither a succeeded nor a failed task,
        // and ends on the time the state allowed its task — the run itself goes on to
        // its own terminal state in Glue, the denial being on observing it rather than
        // on running it.
        report_denial: ReportDenial::LeavesTheJobUnobserved,
        // `JobRunState` says which way the run went on its own: `SUCCEEDED` is the run
        // that did its work and the terminal states beside it are the ones that did not.
        did_its_work: None,
        // A started run is STARTING before it is RUNNING, each for the span an accepted
        // submission's outcome falls due after ([`JOB_SETTLES_AFTER`]), so one span is
        // the soonest the run can have reported anything at all.
        settles_after: JOB_SETTLES_AFTER,
    },
    // An Amazon ECS task: `RunTask` answers the `tasks` it placed, one `Task` per task,
    // `DescribeTasks` reports those tasks' `lastStatus` — "the last known status for the
    // task" — beside each one's `stopCode`, `stoppedReason` and its `containers`, each
    // carrying the `exitCode` "returned from the container", and `StopTask` stops one.
    // `DescribeTasks` takes the `tasks` to report as a LIST, `StopTask` the one `task`,
    // and both name the task beside its own id by the `cluster` "that hosts the task"
    // (`smithy_query(query="operation",operation="RunTask,DescribeTasks,StopTask",
    // model_path="services/
    // service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/
    // com-amazonaws-ecs-amazonec2containerservicev20141113.json")`).
    RunAJob {
        starts: ECS_RUN_TASK_INTEGRATION,
        // `RunTask` places `count` tasks and answers them as the `tasks` list; the
        // pattern starts ONE task, which is the first of them, and `Task$taskArn` is
        // "the Amazon Resource Name (ARN) of the task".
        job_id: &["tasks", "0", "taskArn"],
        describe: "DescribeTasks",
        describe_member: "tasks",
        // `DescribeTasksRequest$tasks` is a LIST, `@required`: the one task a `Task`
        // state started is a batch of one.
        describes_in_batch: true,
        status_at: &["tasks", "0", "lastStatus"],
        // `DescribeTasks` answers `{"tasks": […]}` and this integration reports the
        // TASK itself: the task's result carries the task's own members (`taskArn`,
        // `lastStatus`, `containers`, `stopCode`, `stoppedReason`) at its top level,
        // which is what a `ResultPath` of such a task addresses and what the failure's
        // cause carries for a task that ended without doing its work.
        reports_at: &["tasks", "0"],
        // A task runs until it STOPS: "the task transitions from the RUNNING state to
        // STOPPING" and reaches `STOPPED`, the one status a task never moves out of
        // again — whether the work it ran succeeded or failed, which is why which of
        // the two it was is read from the containers' own exit statuses below.
        succeeded: &["STOPPED"],
        failed: &[],
        json_text_at: &[],
        stop: "StopTask",
        stop_member: "task",
        // `StopTaskRequest$task` is the one task, not a list of them.
        stops_in_batch: false,
        names_job_with: &["Cluster"],
        // `DescribeTasks` carries the task's instants inside the task it answers with,
        // which is not a member of the report's top level.
        instants_at: &[],
        // The report of a task carries no document of the task's own.
        redacted_in_cause: &[],
        // Every member this service's own report of the job answered is part of it.
        absent_from_report: &[],
        // Both of those calls are taken on the TASK the start placed, whose ARN is the
        // identifier it answered — the resource `ecs:DescribeTasks` and `ecs:StopTask`
        // are taken on, which neither call's own request names as a resource.
        acts_on: Some(JobTarget::Identifier),
        // A task's completion is reported through `ecs:DescribeTasks`, which is one of
        // the permissions this integration's own calls need beside `ecs:RunTask` and
        // `ecs:StopTask`, so a role that may not report the task cannot be told what it
        // did: the task was submitted and the pattern surfaces what the report
        // answered, as every other integration whose poll is a report of the job does.
        report_denial: ReportDenial::FailsTheTask,
        // `STOPPED` is where a task ends whichever way its work went, so what the job
        // DID is the containers' own: "if the essential parameter of a container is
        // marked as true, and that container fails or stops for any reason, all other
        // containers that are part of the task are stopped", and `Container$exitCode`
        // is the status the program each container ran ended with.
        did_its_work: Some(DidItsWork::EveryUnitExitedZero {
            units_at: &["tasks", "0", "containers"],
            exit_status: "exitCode",
        }),
        // A placed task is `PENDING` — the status Amazon ECS reports for a task that
        // has been placed but has not started yet — before it is `RUNNING`, which in
        // this emulator is the span an accepted submission's outcome falls due after
        // ([`JOB_SETTLES_AFTER`]).
        settles_after: JOB_SETTLES_AFTER,
    },
];

/// The span an emulated service holds a submission in before its own clock settles it,
/// which is what the entries above whose job belongs to another service are held to.
///
/// Emulator span, not a published duration: a service here owes the outcome of an
/// accepted submission to its clock a span after the call that started it, and this is
/// that span. It is ONE such span, which for a job that walks several states — a Glue
/// run is `STARTING` before it is `RUNNING` — is the first of them, so the reports this
/// delays are exactly the ones that could only have said the job had not started.
const JOB_SETTLES_AFTER: Duration = Duration::from_secs(3);
