// SPDX-License-Identifier: CC0-1.0

//! The EventBridge event a deployment publishes when it changes state.
//!
//! # The rule this module implements
//!
//! CodeDeploy is an event SOURCE, not only a control plane a client polls: every
//! state a deployment REACHES is published onto the account's default event bus
//! ([`DEFAULT_EVENT_BUS`]) under the `source` this service owns
//! ([`EVENT_SOURCE`], built from this service's own namespace —
//! `smithy_query(query="service_info")` gives `codedeploy` as its `arnNamespace`
//! and `endpointPrefix`) and the `detail-type` of a deployment state change
//! ([`DEPLOYMENT_STATE_CHANGE_DETAIL_TYPE`]), carrying the deployment's IDENTITY
//! in the event's `detail` — the `deploymentId`, the `application` and the
//! `deploymentGroup` it ran against, with the `state` it reached — and naming
//! both resources in the envelope's `resources`. A rule on that bus whose
//! `EventPattern` matches then delivers it to that rule's targets, which is how a
//! release pipeline promotes, notifies or rolls back off a deployment's outcome
//! without calling this service at all.
//!
//! Recording the outcome and publishing nothing is the one thing that must not
//! happen: a client driven by the event waits for ever on a deployment that has
//! long since finished, and there is no event record of what it did.
//!
//! The envelope and the `detail` member names are not in any Smithy model —
//! EventBridge events never are — so they are stated once here, and every value
//! in them is read off the deployment's own stored record, so an event and a
//! `GetDeployment` of the same instant report one fact.
//!
//! # Which states a deployment of this emulator reaches
//!
//! The same lifecycle facts this service records about a deployment and already
//! publishes to its group's Amazon SNS triggers
//! ([`super::trigger_notifications::events_reached`]), mapped onto the states a
//! deployment state change is published under ([`state_of_event`]): the start the
//! clock owes it, and each of the three outcomes it can hold. The rollback
//! deployment a stop gives it is a trigger event and not a state of the deployment
//! itself, so it publishes no state change of its own — the rollback DEPLOYMENT
//! publishes its own states, as any deployment does. No deployment of this
//! emulator is reported in the `Ready` status a blue/green deployment waits for
//! traffic rerouting in, so nothing here publishes that state: it would report a
//! fact nothing holds.
//!
//! # How a state change becomes an event
//!
//! Nothing here decides WHEN a deployment moves: the one pass that selects the
//! lifecycle events a deployment has newly reached does
//! ([`super::ComAmazonawsCodedeployCodedeploy20141006State::queue_due_lifecycle_announcements`]),
//! so one state change is queued exactly once however many passes run over the
//! record, and the Amazon SNS notification and the bus event of one event are
//! always of one instant.
//!
//! A queued event is published with the store UNLOCKED
//! ([`super::publish_due_announcements`]) — by the operation that produced it, and
//! by the deployment clock ([`super::deployment_clock`]) for the transitions that
//! fall due while nobody is calling this service, because a deployment's outcome is
//! announced whether or not anybody called CodeDeploy to observe it. EventBridge is
//! reached the way every emulated service reaches another, through the framework's
//! in-process callback (`service_common::eventbridge_client`): no socket is opened
//! and nothing outside this process is reachable from it.
//!
//! Publication never changes the deployment's own record: an emulator with no
//! EventBridge mounted beside this service has nowhere to publish, so a failure is
//! logged and the deployment keeps the outcome it reached.

use super::trigger_notifications::{
    EVENT_DEPLOYMENT_FAILURE, EVENT_DEPLOYMENT_START, EVENT_DEPLOYMENT_STOP,
    EVENT_DEPLOYMENT_SUCCESS,
};
use super::Deployment;

/// The `source` of every event CodeDeploy publishes.
///
/// EventBridge names the publishing service in an event's `source` as
/// `aws.<service>`, and this service's own name on the wire is `codedeploy`
/// (`smithy_query(query="service_info")`: its `endpointPrefix` and
/// `arnNamespace`).
pub const EVENT_SOURCE: &str = "aws.codedeploy";

/// The `detail-type` a deployment's state change is published under — the value a
/// rule's `EventPattern` matches on.
pub const DEPLOYMENT_STATE_CHANGE_DETAIL_TYPE: &str =
    "CodeDeploy Deployment State-change Notification";

/// The event bus this service publishes onto.
///
/// The events an AWS service generates go to the account's default event bus,
/// which is the bus a rule carrying no `EventBusName` is created on.
pub const DEFAULT_EVENT_BUS: &str = "default";

/// The `detail.state` of a deployment that has STARTED.
pub const STATE_START: &str = "START";
/// The `detail.state` of a deployment that reached
/// [`super::DEPLOYMENT_STATUS_SUCCEEDED`].
pub const STATE_SUCCESS: &str = "SUCCESS";
/// The `detail.state` of a deployment that reached
/// [`super::DEPLOYMENT_STATUS_FAILED`].
pub const STATE_FAILURE: &str = "FAILURE";
/// The `detail.state` of a deployment that reached
/// [`super::DEPLOYMENT_STATUS_STOPPED`].
pub const STATE_STOP: &str = "STOP";

/// How many entries one `PutEvents` request carries.
///
/// The bound the service this publishes to declares: its
/// `PutEventsRequestEntryList` is `@length(min: 1, max: 10)`, so a pass that owes
/// more state changes than that publishes them in several requests rather than one
/// the service would refuse.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// One state change waiting to be published.
///
/// Every field is read off the deployment's stored record, so the event reports
/// the deployment a read of the same instant reports and never a second, invented
/// copy of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingStateChange {
    /// The Region the deployment runs in, which is the Region its event is
    /// published in and the Region the ARNs in it name.
    pub region: String,
    /// The `detail.application`: the application the deployment belongs to.
    pub application_name: String,
    /// The `detail.deploymentGroup`: the group it was deployed to.
    pub deployment_group_name: String,
    /// The `detail.deploymentId`: the deployment itself.
    pub deployment_id: String,
    /// The `detail.state` it reached; one of the four states above.
    pub state: &'static str,
    /// WHEN it reached that state — the instant the record states, not the
    /// instant the event happened to be published.
    pub at_ms: i64,
}

impl PendingStateChange {
    /// The event `detail` this state change is reported in.
    ///
    /// Public because it IS the contract: the members a rule's `EventPattern`
    /// filters on, which is what a suite of this crate holds the published event
    /// to.
    #[must_use]
    pub fn detail(&self) -> ::serde_json::Value {
        let mut detail = ::serde_json::Map::new();
        for (member, value) in [
            ("region", self.region.as_str()),
            ("application", self.application_name.as_str()),
            ("deploymentGroup", self.deployment_group_name.as_str()),
            ("deploymentId", self.deployment_id.as_str()),
            ("state", self.state),
        ] {
            detail.insert(
                member.to_string(),
                ::serde_json::Value::String(value.to_string()),
            );
        }
        ::serde_json::Value::Object(detail)
    }

    /// The `resources` the envelope names: the two CodeDeploy resources this state
    /// change is about, by the ARNs this service reports them under
    /// ([`super::application_arn`], [`super::deployment_group_arn`]).
    #[must_use]
    pub fn resources(&self) -> Vec<String> {
        vec![
            super::application_arn(&self.region, &self.application_name),
            super::deployment_group_arn(
                &self.region,
                &self.application_name,
                &self.deployment_group_name,
            ),
        ]
    }
}

/// The `detail.state` the lifecycle event `event` is published as, or `None` for
/// a lifecycle event that is not a state of the deployment itself.
///
/// One mapping, from the one set of lifecycle events this service records about a
/// deployment ([`super::trigger_notifications::events_reached`]), so a state change
/// cannot be announced on one channel and withheld on the other.
#[must_use]
pub fn state_of_event(event: &str) -> Option<&'static str> {
    match event {
        EVENT_DEPLOYMENT_START => Some(STATE_START),
        EVENT_DEPLOYMENT_SUCCESS => Some(STATE_SUCCESS),
        EVENT_DEPLOYMENT_FAILURE => Some(STATE_FAILURE),
        EVENT_DEPLOYMENT_STOP => Some(STATE_STOP),
        _ => None,
    }
}

/// The state change one lifecycle event of `deployment` owes the bus, or `None`
/// when that event publishes none.
///
/// A deployment that went to no deployment group owes none either: the `detail`
/// NAMES the group, so there would be nothing to report it as.
#[must_use]
pub fn owed_for_event(deployment: &Deployment, event: &str) -> Option<PendingStateChange> {
    let state = state_of_event(event)?;
    let deployment_group_name = deployment.deployment_group_name.clone()?;
    Some(PendingStateChange {
        region: deployment.region.clone(),
        application_name: deployment.application_name.clone(),
        deployment_group_name,
        deployment_id: deployment.deployment_id.clone(),
        state,
        at_ms: reached_at_ms(deployment, state),
    })
}

/// WHEN `deployment` reached `state`, as its own record states it: the instant it
/// started for [`STATE_START`], and the instant it completed for an outcome.
///
/// A record that does not carry the instant of the state it is in falls back to
/// the one before it, so the event is always dated by something the record holds.
fn reached_at_ms(deployment: &Deployment, state: &str) -> i64 {
    let started = deployment.start_time_ms.unwrap_or(deployment.create_time_ms);
    match state {
        STATE_START => started,
        _ => deployment.complete_time_ms.unwrap_or(started),
    }
}

/// Publish every state change this store has queued.
///
/// Call it with the store UNLOCKED: a publication reaches EventBridge's own
/// handler, which matches the event against the account's rules and delivers it to
/// their targets — and a target may call back into this service, so holding this
/// store's lock across it would deadlock the very call the event set off.
pub async fn deliver<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let events = state.lock().take_state_change_events();
    if events.is_empty() {
        return;
    }
    publish(callback, &events).await;
}

/// Publish every state change in `events` onto the default bus of the Region its
/// own deployment ran in.
///
/// The state changes of one Region travel together, under the bus's own bound on
/// one request's entries, so a pass whose deployments all ran in one Region makes
/// one request.
async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    events: &[PendingStateChange],
) {
    let mut published = 0;
    while let Some(first) = events.get(published) {
        let region = first.region.as_str();
        let batch: Vec<&PendingStateChange> = events[published..]
            .iter()
            .take(MAX_PUT_EVENTS_ENTRIES)
            .take_while(|event| event.region == region)
            .collect();
        published += batch.len();
        let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
        let mut request = client.put_events();
        for event in &batch {
            request = request.entries(entry_of(event));
        }
        if let Err(error) = request.send().await {
            ::tracing::warn!(
                deployments = batch.len(),
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a CodeDeploy deployment state change could not be published to EventBridge"
            );
        }
    }
}

/// One state change as the entry a `PutEvents` request carries it in.
fn entry_of(event: &PendingStateChange) -> ::aws_sdk_eventbridge::types::PutEventsRequestEntry {
    ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
        .event_bus_name(DEFAULT_EVENT_BUS)
        .source(EVENT_SOURCE)
        .detail_type(DEPLOYMENT_STATE_CHANGE_DETAIL_TYPE)
        // The event's `time` is WHEN the deployment reached the state:
        // `PutEventsRequestEntry$Time` is "the time stamp of the event, per
        // RFC3339. If no time stamp is provided, the time stamp of the PutEvents
        // call is used."
        .time(::aws_sdk_eventbridge::primitives::DateTime::from_millis(
            event.at_ms,
        ))
        .set_resources(Some(event.resources()))
        .detail(event.detail().to_string())
        .build()
}
