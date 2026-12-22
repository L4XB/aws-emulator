// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events AUTOMATION publishes when an execution, or one step of it, reaches a
//! new status.
//!
//! # The rule this module implements
//!
//! Systems Manager is an event SOURCE as well as a control plane a client reads: every status
//! an automation execution REACHES is published onto the account's default event bus
//! ([`super::parameter_events::DEFAULT_EVENT_BUS`]) under the `source` this service owns
//! ([`super::parameter_events::EVENT_SOURCE`]) — the execution's own change under
//! [`AUTOMATION_EXECUTION_STATUS_CHANGE`] and one step's under
//! [`AUTOMATION_STEP_STATUS_CHANGE`] — carrying, in the envelope's `resources`, both the ARN
//! of the EXECUTION the change is about and the ARN of the automation DEFINITION it runs, and
//! in the `detail` the execution's id, the runbook and the version it resolved, the status
//! reached and when. A rule on that bus whose `EventPattern` matches then delivers the
//! envelope to that rule's targets — which is how a runbook finishing starts a notification or
//! another automation without the client polling for it, and why a rule filtered on one status
//! receives exactly the changes that reached it.
//!
//! What is published is a CHANGE: the status a record was minted with is what the start
//! already answered to the caller that minted it, so the first event about an execution is the
//! first status it MOVED to ([`super::automation::AutomationExecutionRecord::published_status`]
//! is what each record last published). Every later move publishes one more, so a client
//! reading the events sees the same sequence of statuses a client polling the execution would,
//! and no caller can make one transition reach a rule's targets twice.
//!
//! # How a transition becomes an event
//!
//! Nothing here decides what an execution reached. The moves are carried by the CLOCK and by
//! the walk the clock releases — a step finishes at the instant its own action was owed to,
//! whether or not anybody calls
//! ([`super::ComAmazonawsSsmAmazonssmState::advance_automations`]) — so the status each record
//! stands at is compared with the one it last published ([`take_automation_status_changes`])
//! and the difference is what is published.
//!
//! Publication is made with NO store lock held, through the framework's in-process callback
//! ([`::service_common::eventbridge_client`]), so this crate names no other service's crate.
//! It is best effort — an emulator with no EventBridge mounted has nowhere to publish — so a
//! failure is logged and the operation's own answer stands.

use ::std::sync::Arc;
use ::std::time::SystemTime;

use super::automation::{AutomationExecutionRecord, StepExecutionRecord};
use super::parameter_events::{DEFAULT_EVENT_BUS, EVENT_SOURCE};
use super::ComAmazonawsSsmAmazonssmState;

/// The `detail-type` of the event published when an automation EXECUTION reaches a new status.
pub const AUTOMATION_EXECUTION_STATUS_CHANGE: &str =
    "EC2 Automation Execution Status-change Notification";

/// The `detail-type` of the event published when ONE STEP of an execution reaches a new
/// status.
pub const AUTOMATION_STEP_STATUS_CHANGE: &str = "EC2 Automation Step Status-change Notification";

/// The resource portion an automation EXECUTION's ARN carries before the execution's id,
/// e.g. `arn:aws:ssm:us-east-1:111122223333:automation-execution/<id>`.
pub const ARN_EXECUTION_RESOURCE_PREFIX: &str = "automation-execution/";

/// The resource portion an automation DEFINITION's ARN carries before the runbook's name,
/// e.g. `arn:aws:ssm:us-east-1:111122223333:automation-definition/<name>:<version>` — the
/// spelling an EventBridge target names a runbook by.
pub const ARN_DEFINITION_RESOURCE_PREFIX: &str = "automation-definition/";

/// How many entries one `PutEvents` request carries (the bound the serving service's
/// `PutEventsRequestEntryList` declares, `@length(min: 1, max: 10)`).
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// How many milliseconds one second holds, which is the unit the `Time` member of these
/// events states a span in.
const MILLIS_PER_SECOND: f64 = 1_000.0;

/// The ARN the automation execution `execution_id` names in `region` is addressed by.
///
/// The one statement of that form for this service, so the envelope's `resources` and any
/// decision made about an execution name it the same way.
#[must_use]
pub fn automation_execution_arn(region: &str, execution_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("{ARN_EXECUTION_RESOURCE_PREFIX}{execution_id}"),
    )
}

/// The ARN the automation definition `document_name` at `document_version` names in `region`
/// is addressed by: the runbook's name and, after it, the version this execution resolved.
#[must_use]
pub fn automation_definition_arn(region: &str, document_name: &str, document_version: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("{ARN_DEFINITION_RESOURCE_PREFIX}{document_name}:{document_version}"),
    )
}


/// The optional SNS side effect belongs only to a step entering Waiting. Keep
/// resolved inputs separate from the public EventBridge detail.
#[derive(Clone, Debug)]
struct ApprovalNotice {
    topic: String,
    message: String,
}

impl ApprovalNotice {
    /// Build an emulator-specific envelope for the documented topic and optional message.
    /// <https://docs.aws.amazon.com/systems-manager/latest/userguide/automation-action-approve.html>
    fn for_step(record: &AutomationExecutionRecord, step: &StepExecutionRecord) -> Option<Self> {
        if step.definition.action != super::automation::ACTION_APPROVE
            || step.status != super::automation::STATUS_WAITING
        {
            return None;
        }
        let text = |name: &str| ::serde_json::from_str::<String>(step.inputs.get(name)?).ok();
        let topic = text("NotificationArn")?;
        let arn = ::service_common::arn::parse_of(&topic, super::SNS_TOPIC.vendor)?;
        if !super::SNS_TOPIC.admits(&topic) || !arn.resource.starts_with("Automation") {
            return None;
        }
        let message = ::serde_json::json!({
            "AutomationExecutionId": record.execution_id,
            "StepExecutionId": step.step_execution_id,
            "StepName": step.definition.name,
            "Message": text("Message").unwrap_or_default(),
        });
        Some(Self {
            topic,
            message: message.to_string(),
        })
    }

    /// Use the mounted SNS service after releasing the Systems Manager state lock.
    async fn publish(&self, callback: &::smithy_server_runtime::EmbeddedEmulator, region: &str) {
        let topic_region = ::service_common::arn::region_of(&self.topic, super::SNS_TOPIC.vendor)
            .unwrap_or(region);
        let sent = ::service_common::sns_client::sns_client(callback, topic_region)
            .publish()
            .topic_arn(&self.topic)
            .message(&self.message)
            .send()
            .await;
        if let Err(error) = sent {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an approval notification could not be published to Amazon SNS"
            );
        }
    }
}

/// ONE status an automation execution, or one step of it, really reached, waiting to be
/// published.
///
/// Every field is read off the record the walk carried, so the event reports what a read of
/// the same instant reports and never a second, invented copy of it.
#[derive(Debug, Clone)]
pub struct AutomationEvent {
    /// The Region the execution runs in, which is the Region the event is published in.
    pub region: String,
    /// Which kind of change this is — [`AUTOMATION_EXECUTION_STATUS_CHANGE`] or
    /// [`AUTOMATION_STEP_STATUS_CHANGE`].
    pub detail_type: &'static str,
    /// The ARN of the execution the change is about, which the envelope's `resources` names
    /// first.
    pub execution_arn: String,
    /// The ARN of the automation definition that execution runs, which it names second.
    pub definition_arn: String,
    /// The event `detail`: the execution, the runbook, the status reached and its span.
    pub detail: ::serde_json::Value,
    /// WHEN the record reached it — the instant the change was made, not the instant the
    /// event happened to be published.
    pub at: SystemTime,
    approval: Option<ApprovalNotice>,
}

impl AutomationEvent {
    /// The change the EXECUTION `record` has reached, read off that record.
    #[must_use]
    pub fn of_execution(record: &AutomationExecutionRecord, at: SystemTime) -> Self {
        let mut detail = base_detail(record);
        // "The time the execution started" and "the time the execution finished", which an
        // execution still running has not reached ([`AutomationExecutionRecord::ended_at`]).
        detail.insert(
            "StartTime".to_string(),
            ::serde_json::Value::String(super::commands::iso8601(record.started_at)),
        );
        state_span(&mut detail, Some(record.started_at), record.ended_at);
        // "The Amazon Resource Name (ARN) of the user who ran the automation"
        // (`AutomationExecution$ExecutedBy`), as the execution's own read reports it.
        detail.insert(
            "ExecutedBy".to_string(),
            ::serde_json::Value::String(record.executed_by.clone()),
        );
        Self {
            region: record.region.clone(),
            detail_type: AUTOMATION_EXECUTION_STATUS_CHANGE,
            execution_arn: automation_execution_arn(&record.region, &record.execution_id),
            definition_arn: automation_definition_arn(
                &record.region,
                &record.document_name,
                &record.document_version,
            ),
            detail: ::serde_json::Value::Object(detail),
            at,
            approval: None,
        }
    }

    /// The change the STEP `step` of `record` has reached, read off both records: the step
    /// names itself and the action it performs beside the execution it belongs to.
    #[must_use]
    pub fn of_step(
        record: &AutomationExecutionRecord,
        step: &StepExecutionRecord,
        at: SystemTime,
    ) -> Self {
        let mut detail = base_detail(record);
        detail.insert(
            "Status".to_string(),
            ::serde_json::Value::String(step.status.clone()),
        );
        // "The name of this execution step" and "the action this step performs"
        // (`StepExecution$StepName`, `StepExecution$Action`).
        detail.insert(
            "StepName".to_string(),
            ::serde_json::Value::String(step.definition.name.clone()),
        );
        detail.insert(
            "Action".to_string(),
            ::serde_json::Value::String(step.definition.action.clone()),
        );
        // "If a step has begun execution, this contains the time the step started": a step
        // that has not begun states no instant, the way its own read reports none.
        if let Some(started_at) = step.started_at {
            detail.insert(
                "StartTime".to_string(),
                ::serde_json::Value::String(super::commands::iso8601(started_at)),
            );
        }
        state_span(&mut detail, step.started_at, step.ended_at);
        Self {
            region: record.region.clone(),
            detail_type: AUTOMATION_STEP_STATUS_CHANGE,
            execution_arn: automation_execution_arn(&record.region, &record.execution_id),
            definition_arn: automation_definition_arn(
                &record.region,
                &record.document_name,
                &record.document_version,
            ),
            detail: ::serde_json::Value::Object(detail),
            at,
            approval: ApprovalNotice::for_step(record, step),
        }
    }
}

/// The members BOTH events carry about the execution they are about: the execution's id, the
/// runbook it runs and the version of it this execution resolved, and the status the record
/// stands at.
///
/// A step event states the STEP's own status over this one, because the status a step event
/// reports is that step's ([`AutomationEvent::of_step`]).
fn base_detail(record: &AutomationExecutionRecord) -> ::serde_json::Map<String, ::serde_json::Value> {
    let mut detail = ::serde_json::Map::new();
    detail.insert(
        "ExecutionId".to_string(),
        ::serde_json::Value::String(record.execution_id.clone()),
    );
    // "The name of the Automation runbook used during the execution"
    // (`AutomationExecution$DocumentName`) and the version it resolved, stated as the NUMBER
    // that version is — the form the definition's own version member takes — and as the text
    // for a version that is not one (`$DEFAULT`, `$LATEST`).
    detail.insert(
        "Definition".to_string(),
        ::serde_json::Value::String(record.document_name.clone()),
    );
    detail.insert("DefinitionVersion".to_string(), version_value(&record.document_version));
    detail.insert(
        "Status".to_string(),
        ::serde_json::Value::String(record.status.clone()),
    );
    detail
}

/// The version `version` as the event states it: the number a numeric document version is,
/// and the value itself for a version named by a label.
fn version_value(version: &str) -> ::serde_json::Value {
    match version.parse::<f64>() {
        Ok(number) => ::serde_json::Number::from_f64(number)
            .map_or_else(|| ::serde_json::Value::String(version.to_string()), ::serde_json::Value::Number),
        Err(_) => ::serde_json::Value::String(version.to_string()),
    }
}

/// State how long what reached this status took, for a record that has FINISHED: the instant
/// it ended and the span from its start, in milliseconds.
///
/// A record that is still running has neither — the span is not over — so neither member is
/// stated, the way its own read reports no end instant for it.
fn state_span(
    detail: &mut ::serde_json::Map<String, ::serde_json::Value>,
    started_at: Option<SystemTime>,
    ended_at: Option<SystemTime>,
) {
    let Some(ended_at) = ended_at else {
        return;
    };
    detail.insert(
        "EndTime".to_string(),
        ::serde_json::Value::String(super::commands::iso8601(ended_at)),
    );
    let Some(started_at) = started_at else {
        return;
    };
    let elapsed = ended_at
        .duration_since(started_at)
        .unwrap_or_default()
        .as_secs_f64()
        * MILLIS_PER_SECOND;
    if let Some(span) = ::serde_json::Number::from_f64(elapsed) {
        detail.insert("Time".to_string(), ::serde_json::Value::Number(span));
    }
}

/// Publish `events` onto the account's default EventBridge bus.
///
/// Called with NO store lock held, after the transition each event reports was recorded: a
/// publication reaches EventBridge's own handler, which matches the event against the
/// account's rules and delivers it to their targets — and a target may call back into this
/// service, so holding this store's lock across it would deadlock the very call the event set
/// off.
pub async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    events: &[AutomationEvent],
) {
    if events.is_empty() {
        return;
    }
    let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
    for window in events.chunks(MAX_PUT_EVENTS_ENTRIES) {
        let mut request = client.put_events();
        for event in window {
            if let Some(notice) = &event.approval {
                notice.publish(callback, region).await;
            }
            let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                .event_bus_name(DEFAULT_EVENT_BUS)
                .source(EVENT_SOURCE)
                .detail_type(event.detail_type)
                // "The time stamp of the event, per RFC3339. If no time stamp is provided,
                // the time stamp of the PutEvents call is used"
                // (`PutEventsRequestEntry$Time`): the instant the change was made.
                .time(::aws_sdk_eventbridge::primitives::DateTime::from(event.at))
                // "The Amazon Resource Names (ARNs) that identify the resources that are
                // involved in the event" — the execution the change is about, and the
                // automation definition it runs.
                .resources(event.execution_arn.clone())
                .resources(event.definition_arn.clone())
                .detail(event.detail.to_string())
                .build();
            request = request.entries(entry);
        }
        if let Err(error) = request.send().await {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an Automation status change could not be published to EventBridge"
            );
        }
    }
}

/// Materialise what the clock owes `region`'s automation executions and publish every status
/// change that materialisation — or an earlier one nothing has published yet — left behind.
///
/// The seam every operation that REPORTS or SIGNALS an automation reaches, after it has
/// performed the step runs that were owed
/// ([`super::automation::actions::advance_automation_actions`]): the moves are owed to the
/// clock, so the request that next reports the surface is what carries them, and the events
/// they produce leave from the same call. Takes the store's guard only to read and write this
/// store, and publishes with none held.
pub async fn publish_due_automation_events<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    let changes = {
        let mut store = state.lock();
        store.materialize_due(SystemTime::now());
        store.take_automation_status_changes(Some(region))
    };
    publish(callback, region, &changes).await;
}

/// How often the clock below wakes up to ask what a running execution has reached.
///
/// Emulator-chosen: fine enough that an event is published close to the instant the status it
/// reports was reached, and coarse enough that an idle emulator spends nothing noticeable on
/// it.
const CLOCK_TICK: ::std::time::Duration = ::std::time::Duration::from_millis(500);

/// How many ticks one clock takes before it stands down, so a task started by one request
/// cannot outlive the process it was started in by much: at [`CLOCK_TICK`] a tick, ten
/// minutes. A later start begins a fresh one ([`drive_automation_event_clock`]).
const MAX_CLOCK_TICKS: usize = 1_200;

/// After how long with no tick recorded another caller may take the clock over: a task that
/// ENDED without releasing the claim (a panic, a runtime shut down under it) would otherwise
/// keep these events from ever being published again.
///
/// Longer than the longest single step run one pass may perform — the wait for an interpreter
/// and the wait for the thread a script runs on
/// ([`super::automation::actions::SCRIPT_PERMIT_WAIT`],
/// [`super::automation::actions::SCRIPT_HOST_WAIT`]) — because a clock BUSY performing a step's
/// action records no tick while it waits for that run, and a clock mistaken for one that ended
/// is ABORTED where it stands ([`AutomationEventClock::set_task`]): the step it had taken would
/// then be left claimed with nothing recorded for it, so the execution would make no progress
/// until that claim lapsed ([`super::automation::ACTION_CLAIM_LEASE`]) and the pass that took it
/// up again would be aborted the same way. A pass records a tick around every action it
/// performs, so this window has to cover ONE of them and not a whole pass.
const CLAIM_LAPSES_AFTER: ::std::time::Duration = super::automation::actions::SCRIPT_PERMIT_WAIT
    .saturating_add(super::automation::actions::SCRIPT_HOST_WAIT)
    .saturating_add(::std::time::Duration::from_secs(30));

/// Which clock is publishing this store's automation status changes, and when it last ticked.
///
/// Held in the store so it outlives the task that reads it, the way every other claim of this
/// emulator is.
#[derive(Debug, Default)]
pub struct AutomationEventClock {
    /// The generation of the clock currently running, with the instant it last recorded a
    /// tick; `None` when no clock is running at all.
    running: Option<(u64, SystemTime)>,
    /// How many clocks this store has handed a claim to, which is the next generation.
    handed: u64,
    /// The task the clock of that generation runs as, so it stays ABORTABLE: a clock whose
    /// claim is taken over — because it stopped recording ticks — is stopped rather than left
    /// running beside the one that took it, and the handle is what stops it.
    task: Option<::tokio::task::JoinHandle<()>>,
}

impl AutomationEventClock {
    /// Claim the clock for a new task, answering its generation — or `None` when one is
    /// already running, in which case nothing new is started.
    fn claim(&mut self, now: SystemTime) -> Option<u64> {
        let held = self
            .running
            .is_some_and(|(_, ticked)| now < ticked + CLAIM_LAPSES_AFTER);
        if held {
            return None;
        }
        self.handed += 1;
        self.running = Some((self.handed, now));
        Some(self.handed)
    }

    /// Record a tick of the clock `generation`, answering whether it still holds the claim: a
    /// clock another task has taken over stands down.
    fn ticked(&mut self, generation: u64, now: SystemTime) -> bool {
        match self.running {
            Some((held, _)) if held == generation => {
                self.running = Some((generation, now));
                true
            }
            _ => false,
        }
    }

    /// Give the claim back, so the next start begins a clock straight away.
    fn release(&mut self, generation: u64) {
        if self.running.is_some_and(|(held, _)| held == generation) {
            self.running = None;
            self.task = None;
        }
    }

    /// Hold the task the clock just claimed runs as, stopping the one it took the claim from:
    /// a clock that stopped recording ticks is aborted rather than left running beside the
    /// one that replaced it.
    fn set_task(&mut self, task: ::tokio::task::JoinHandle<()>) {
        if let Some(previous) = self.task.replace(task) {
            previous.abort();
        }
    }
}

/// Start the one in-process task that carries this store's automation executions onward as
/// the clock makes their work due — performing the step runs they are owed and publishing the
/// status changes they reach — if one is not already running.
///
/// A client starts an automation and then watches what the runbook DOES: the rule's target, or
/// the resource a step writes. It makes no further Systems Manager call, so work only the next
/// call to this service could perform would never happen at all — the status would reach no
/// target and the step would never run. This is what makes a running automation progress
/// without one, and it changes no status of its own: the clock materialises what each execution
/// has already come due for ([`ComAmazonawsSsmAmazonssmState::materialize_due`]), performs the
/// step runs the walk has parked at ([`super::automation::actions::advance_automation_actions`],
/// the same runs a reporting operation performs) and publishes what those left behind.
///
/// At most one clock runs per store ([`AutomationEventClock::claim`]), it stands down as soon
/// as no execution of the store is still running, and with no async runtime to spawn onto
/// there is no clock — which is the case in a unit test that drives a handler directly, where
/// nothing is waiting for an event either.
pub fn drive_automation_event_clock<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let now = SystemTime::now();
    let Some(generation) = state.lock().automation_event_clock.claim(now) else {
        return;
    };
    let callback = ctx.callback().clone();
    // The identity of this service, kept so the clock can build the context the step runs it
    // performs ride, exactly as a handler's do: the clock serves no request, so there is
    // nothing of one to carry.
    let identity = ctx.identity().clone();
    let engine = Arc::clone(engine);
    let task = runtime.spawn(async move {
        for _ in 0..MAX_CLOCK_TICKS {
            ::tokio::time::sleep(CLOCK_TICK).await;
            let Some(state) = super::service_state(&*engine) else {
                return;
            };
            let owed = {
                let mut store = state.lock();
                if !store.automation_event_clock.ticked(generation, SystemTime::now()) {
                    return;
                }
                store.materialize_due(SystemTime::now());
                store.regions_with_running_automations()
            };
            // Every step the walk has parked at was owed a run from the instant it reached it,
            // whoever calls next — and a client watching what the step DOES calls nothing of
            // this service at all — so the runs are performed here, with no guard held, before
            // what they left behind is published. The parts the context is built over name
            // nothing: this task serves no request, so there is no caller, no credential and no
            // body.
            if !owed.is_empty() {
                let parts = ::http::Request::new(()).into_parts().0;
                let ctx = ::smithy_server_runtime::OperationContext::new(
                    &parts,
                    &identity,
                    callback.clone(),
                );
                for region in &owed {
                    super::automation::actions::advance_automation_actions(
                        &*engine,
                        &ctx,
                        region,
                        None,
                        Some(generation),
                    )
                    .await;
                    // And what a step whose work is Amazon EC2's has reached in that service
                    // is owed at the same instant whether or not anybody called, and only a
                    // CALL can learn it — asked for the SAME Region the runs above were
                    // performed for ([`super::automation::instance_state::drive_due`]).
                    super::automation::instance_state::drive_due(&*engine, &ctx, region).await;
                }
            }
            let changes = {
                let mut store = state.lock();
                store.materialize_due(SystemTime::now());
                store.take_automation_status_changes(None)
            };
            publish_by_region(&callback, &changes).await;
            // Nothing is left for a clock to carry once every execution has ended, so the
            // claim is given back HERE — in the same critical section that found nothing
            // running. A start that inserts an execution before it either leaves this clock
            // still holding the claim, in which case this clock carries that execution on its
            // next tick, or finds the claim free and starts a clock of its own: an execution
            // can never be left with no clock at all because one stood down beside it.
            let stood_down = {
                let mut store = state.lock();
                let running = store.automation_executions_still_running();
                if !running {
                    store.automation_event_clock.release(generation);
                }
                !running
            };
            if stood_down {
                return;
            }
        }
        if let Some(state) = super::service_state(&*engine) {
            state.lock().automation_event_clock.release(generation);
        }
    });
    // The task is held by the store, so it stays abortable: the clock that takes a lapsed
    // claim stops the one it took it from.
    state.lock().automation_event_clock.set_task(task);
}

/// Publish `events`, each in the Region its own execution runs in.
async fn publish_by_region(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    events: &[AutomationEvent],
) {
    let mut regions: Vec<&str> = events.iter().map(|event| event.region.as_str()).collect();
    regions.sort_unstable();
    regions.dedup();
    for region in regions {
        let of_region: Vec<AutomationEvent> = events
            .iter()
            .filter(|event| event.region == region)
            .cloned()
            .collect();
        publish(callback, region, &of_region).await;
    }
}

impl ComAmazonawsSsmAmazonssmState {
    /// Record a HEARTBEAT for the clock of `generation`, answering whether it still holds the
    /// claim — `false` for a clock another task has taken over, which stands down where it
    /// stands.
    ///
    /// A pass that performs a step's action records one around every run it begins
    /// ([`super::automation::actions::advance_automation_actions`]): the run is the one thing
    /// a clock spends a span of its own on, and a clock that recorded nothing for that span
    /// would be mistaken for one that ended ([`CLAIM_LAPSES_AFTER`]) and aborted mid-run.
    pub fn automation_clock_still_held(&mut self, generation: u64, now: SystemTime) -> bool {
        self.automation_event_clock.ticked(generation, now)
    }

    /// Whether any automation execution this store holds has still to reach a terminal
    /// status, which is what tells a clock there is anything left to carry.
    pub fn automation_executions_still_running(&self) -> bool {
        self.automation_executions
            .values()
            .any(|execution| !execution.ended())
    }

    /// Every Region this store holds an unfinished automation execution in, in ascending
    /// order: the Regions a clock owes work in, which is what it performs that work for.
    pub fn regions_with_running_automations(&self) -> Vec<String> {
        let mut regions: Vec<String> = self
            .automation_executions
            .values()
            .filter(|execution| !execution.ended())
            .map(|execution| execution.region.clone())
            .collect();
        regions.sort_unstable();
        regions.dedup();
        regions
    }

    /// Every status change the automation executions of `region` — or of EVERY Region, for
    /// `None` — and their steps have reached since this was last asked, with each record's
    /// published status brought up to what it now stands at.
    ///
    /// Taken rather than copied: an event this hands back is published by the caller, and one
    /// published twice would reach a rule's targets twice. A step's change is reported BEFORE
    /// the execution's own, because an execution reaches a status by its steps reaching
    /// theirs.
    pub fn take_automation_status_changes(
        &mut self,
        region: Option<&str>,
    ) -> Vec<AutomationEvent> {
        let at = SystemTime::now();
        let mut changes: Vec<AutomationEvent> = Vec::new();
        for execution in self.automation_executions.values_mut() {
            if region.is_some_and(|region| execution.region != region) {
                continue;
            }
            let mut moved: Vec<usize> = Vec::new();
            for (position, step) in execution.steps.iter_mut().enumerate() {
                if step.published_status == step.status {
                    continue;
                }
                step.published_status = step.status.clone();
                moved.push(position);
            }
            for position in moved {
                let step = execution.steps[position].clone();
                changes.push(AutomationEvent::of_step(execution, &step, at));
            }
            if execution.published_status == execution.status {
                continue;
            }
            execution.published_status = execution.status.clone();
            changes.push(AutomationEvent::of_execution(execution, at));
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a clock that is PERFORMING a step's action is not one that ended, so the window
    /// after which another caller may take its claim over — and stop it where it stands — is
    /// longer than the longest single run one pass may wait for. A window under that sum would
    /// have the clock aborted mid-run, leaving the step it took claimed with nothing recorded
    /// for it, so the execution would make no progress until that claim lapsed and the pass
    /// that took it up again would be stopped the same way.
    ///
    /// The spans one run may wait are read from the action module's own published constants
    /// rather than from this module's composition of them.
    #[test]
    fn the_claim_window_outlasts_one_run_of_a_steps_action() {
        let case = "a clock performing one step's action";
        let longest = super::super::automation::actions::SCRIPT_PERMIT_WAIT
            .saturating_add(super::super::automation::actions::SCRIPT_HOST_WAIT);
        assert!(
            CLAIM_LAPSES_AFTER > longest,
            "case {case:?}: expected a claim window longer than the longest single run a pass \
             waits for — an interpreter permit ({:?}) and the thread the script runs on \
             ({:?}), {longest:?} together — got {CLAIM_LAPSES_AFTER:?}",
            super::super::automation::actions::SCRIPT_PERMIT_WAIT,
            super::super::automation::actions::SCRIPT_HOST_WAIT,
        );
        assert!(
            CLAIM_LAPSES_AFTER > CLOCK_TICK,
            "case {case:?}: expected a claim window longer than one tick of the clock \
             ({CLOCK_TICK:?}), got {CLAIM_LAPSES_AFTER:?}"
        );
    }

    /// RULE: a step one pass TOOK is left to that pass for longer than the pass may spend on
    /// it, so no second pass takes a step that is still being run — and the lease is what frees
    /// a step whose runner went away.
    #[test]
    fn the_action_claim_outlasts_one_run_of_it() {
        let case = "a step another pass has taken";
        let longest = super::super::automation::actions::SCRIPT_PERMIT_WAIT
            .saturating_add(super::super::automation::actions::SCRIPT_HOST_WAIT);
        assert!(
            super::super::automation::ACTION_CLAIM_LEASE >= longest,
            "case {case:?}: expected the claim lease to outlast one run of {longest:?}, got {:?}",
            super::super::automation::ACTION_CLAIM_LEASE
        );
    }
}
