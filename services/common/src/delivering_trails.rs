// SPDX-License-Identifier: CC0-1.0

//! WHICH trails of the account deliver the record of a call, asked PER CALL of the registry
//! that owns them.
//!
//! "When an event occurs in your account, CloudTrail evaluates the event selectors or
//! advanced event selectors in all trails. For each trail, if the event matches any event
//! selector, the trail processes and logs the event" (`PutEventSelectors`). The selectors
//! that decide a call are therefore the ones CONFIGURED WHEN THAT CALL IS SERVED: a trail
//! reconfigured a moment earlier decides the next call by its new set, and nothing by the
//! set it carried before.
//!
//! The service that serves a call cannot read CloudTrail's trail registry — it is another
//! service's crate — so what CloudTrail hands over is a SOURCE: a reader of its own live
//! registry ([`DeliveringTrails`]), registered here once in the shared engine and asked for
//! the trails that are logging RIGHT NOW every time a record is delivered. That is the whole
//! difference from a copy left in a store by the last trail call: a copy can be older than
//! the call it decides, and this cannot be.
//!
//! An engine carrying no such source — a unit test over a bare store, an emulator assembled
//! without CloudTrail — falls back to the projection in the shared management-event log
//! ([`crate::management_events::ManagementEventLog::trails_delivering`]), which is what a
//! suite that states the account's logging trails by hand writes.
//!
//! The source is asked with NO other store locked, and it takes CloudTrail's own lock for as
//! long as the reading takes: the delivery of a record is made outside every lock, after the
//! response the call is answered with has been rendered ([`crate::data_events`]).

use std::sync::Arc;
use std::time::SystemTime;

use crate::management_events::{DeliveringTrail, ServedApiCall};
use crate::trail_log_files::DeliveredLogFile;

/// What answers which trails of the account are LOGGING right now — CloudTrail's own trail
/// registry, read through the service that owns it.
///
/// `Debug` is required of an implementation because the register below is engine state, and
/// the state of this emulator is printable.
pub trait DeliveringTrails: std::fmt::Debug + Send + Sync + 'static {
    /// Every trail of the account that is logging, as the delivery of a record reads it.
    ///
    /// Answered from the registry's own store at the moment of the call, so two calls served
    /// either side of a reconfiguration are decided by the set each of them was served
    /// under.
    fn delivering_trails(&self) -> Vec<DeliveringTrail>;
}

/// The register holding that source, kept in the shared engine so the service that serves a
/// call and the service that owns the trails reach the one reading.
///
/// At most ONE source: the account has one CloudTrail, and a second registration replaces
/// the first rather than adding to it — re-registering the same service's reader (one per
/// constructed service) leaves the register naming exactly one live registry.
#[derive(Debug, Default)]
pub struct DeliveringTrailRegister {
    /// The registry CloudTrail registered, if this emulator carries it.
    source: Option<Arc<dyn DeliveringTrails>>,
}

impl DeliveringTrailRegister {
    /// Register `source` as the account's live trail registry.
    pub fn register(&mut self, source: Arc<dyn DeliveringTrails>) {
        self.source = Some(source);
    }

    /// The registered registry, if any.
    #[must_use]
    pub fn source(&self) -> Option<Arc<dyn DeliveringTrails>> {
        self.source.clone()
    }
}

/// The register in the shared engine, or `None` for an engine that carries no state at all.
pub fn register<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<DeliveringTrailRegister>> {
    (engine as &dyn std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<DeliveringTrailRegister>)
}

/// Register `source` as the live trail registry of `engine` — called by the service that owns
/// the trails when it is constructed, so the registry is reachable before any call is served.
pub fn registered<Eng: Send + Sync + 'static>(engine: &Eng, source: Arc<dyn DeliveringTrails>) {
    if let Some(register) = register(engine) {
        register.lock().register(source);
    }
}

/// The trails of the account that are logging as this call is served.
///
/// The live registry when one is registered, and the projection in the shared log otherwise
/// — in that order, because the registry is the account of what is logging and the projection
/// is a copy of an earlier reading of it.
#[must_use]
pub fn delivering_trails<Eng: Send + Sync + 'static>(engine: &Eng) -> Vec<DeliveringTrail> {
    // The register's guard is released before the registry is asked: the reading takes
    // CloudTrail's own lock, and no other lock is held while it does.
    let source = register(engine).and_then(|register| register.lock().source());
    if let Some(source) = source {
        return source.delivering_trails();
    }
    crate::on_behalf_of_calls::management_event_log(engine)
        .map(|log| log.lock().delivering_trails().to_vec())
        .unwrap_or_default()
}

/// The log files the account's trails deliver the DATA event `call` as — one per trail whose
/// selectors admit it, decided against the trails that are logging as this call is served.
///
/// The ONE seam every service's data-event delivery goes through
/// ([`crate::data_events::DataEventDelivery::delivered`]), so no two of them decide a
/// delivery against a different account of the account's trails. `request_id` is the id the
/// CALLER was answered under, which the record carries as its `requestID`; `at` is when the
/// call was served, which is the instant the file is named for.
#[must_use]
pub fn data_event_log_files<Eng: Send + Sync + 'static>(
    engine: &Eng,
    call: ServedApiCall,
    at: SystemTime,
    request_id: &str,
) -> Vec<DeliveredLogFile> {
    let trails = delivering_trails(engine);
    if trails.is_empty() {
        // Not silent: an undelivered data event leaves no trace in the account's trail by
        // definition, so it leaves one here instead.
        ::tracing::debug!(
            operation = call.event_name,
            "no trail of the account is logging: the call was served with nothing to deliver \
             its record"
        );
        return Vec::new();
    }
    crate::management_events::data_event_log_files_of(&trails, call, at, request_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_events::{DataEventFieldSelector, DataEventSelector};
    use crate::management_events::{ManagementEventClass, EVENT_CATEGORY_DATA};

    /// One trail of an account, logging the data events of `resource_type`.
    fn trail(arn: &str, bucket: &str, resource_type: &str) -> DeliveringTrail {
        DeliveringTrail {
            trail_arn: arn.to_string(),
            home_region: "us-east-1".to_string(),
            s3_bucket_name: bucket.to_string(),
            s3_key_prefix: None,
            multi_region: false,
            global_service_events: false,
            management_events: false,
            event_class: ManagementEventClass::All,
            data_event_selectors: vec![DataEventSelector {
                field_selectors: vec![
                    DataEventFieldSelector {
                        field: crate::data_events::EVENT_CATEGORY_FIELD.to_string(),
                        equals: vec![EVENT_CATEGORY_DATA.to_string()],
                        ..DataEventFieldSelector::default()
                    },
                    DataEventFieldSelector {
                        field: crate::data_events::RESOURCES_TYPE_FIELD.to_string(),
                        equals: vec![resource_type.to_string()],
                        ..DataEventFieldSelector::default()
                    },
                ],
            }],
        }
    }

    /// A registry whose answer CHANGES between two readings, which is what a reconfigured
    /// trail is.
    #[derive(Debug)]
    struct Reconfigured {
        /// The trails each reading answers, in order; the last answer stands for every later
        /// reading.
        readings: std::sync::Mutex<Vec<Vec<DeliveringTrail>>>,
    }

    impl DeliveringTrails for Reconfigured {
        fn delivering_trails(&self) -> Vec<DeliveringTrail> {
            let mut readings = self.readings.lock().expect("the fixture lock is not poisoned");
            if readings.len() > 1 {
                readings.remove(0)
            } else {
                readings.first().cloned().unwrap_or_default()
            }
        }
    }

    /// RULE: the trails that decide a call are read from the registered registry per call, so
    /// a reading taken after a reconfiguration answers the new set — and an engine carrying no
    /// registry falls back to the projection in the shared log.
    #[test]
    fn the_trails_that_decide_a_call_are_read_per_call() {
        let engine = ::engine::InMemoryEngine::new();
        let first = trail(
            "arn:aws:cloudtrail:us-east-1:000000000000:trail/one",
            "one-logs",
            "AWS::Events::EventBus",
        );
        let second = trail(
            "arn:aws:cloudtrail:us-east-1:000000000000:trail/two",
            "two-logs",
            "AWS::S3::Object",
        );

        // With nothing registered, the projection in the shared log is what answers.
        crate::on_behalf_of_calls::management_event_log(&engine)
            .expect("the engine carries a log")
            .lock()
            .trails_delivering(1, vec![first.clone()]);
        let projected: Vec<String> = delivering_trails(&engine)
            .iter()
            .map(|trail| trail.trail_arn.clone())
            .collect();
        assert_eq!(
            projected,
            vec![first.trail_arn.clone()],
            "case \"no registry\": expected the log's projection, got {projected:?}"
        );

        // Registered, the registry answers — and it answers again on the NEXT call, which is
        // what makes a reconfiguration take effect for the calls that follow it.
        registered(
            &engine,
            Arc::new(Reconfigured {
                readings: std::sync::Mutex::new(vec![
                    vec![first.clone()],
                    vec![first.clone(), second.clone()],
                ]),
            }),
        );
        for (case, expected) in [
            ("the set in force", vec![first.trail_arn.clone()]),
            (
                "the set after the reconfiguration",
                vec![first.trail_arn.clone(), second.trail_arn.clone()],
            ),
        ] {
            let actual: Vec<String> = delivering_trails(&engine)
                .iter()
                .map(|trail| trail.trail_arn.clone())
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a data event is delivered into the bucket of every trail whose selectors admit
    /// it, decided against the trails the registry answers when the call is served.
    #[test]
    fn a_data_event_is_delivered_to_every_trail_the_registry_admits() {
        let engine = ::engine::InMemoryEngine::new();
        let bus_trail = trail(
            "arn:aws:cloudtrail:us-east-1:000000000000:trail/bus",
            "bus-logs",
            "AWS::Events::EventBus",
        );
        let object_trail = trail(
            "arn:aws:cloudtrail:us-east-1:000000000000:trail/object",
            "object-logs",
            "AWS::S3::Object",
        );
        registered(
            &engine,
            Arc::new(Reconfigured {
                readings: std::sync::Mutex::new(vec![vec![
                    bus_trail.clone(),
                    object_trail.clone(),
                ]]),
            }),
        );
        let call = ServedApiCall {
            event_name: "PutEvents".to_string(),
            event_source: "events.amazonaws.com".to_string(),
            aws_region: "us-east-1".to_string(),
            read_only: false,
            access_key_id: None,
            user_name: None,
            principal_type: crate::management_events::PRINCIPAL_TYPE_IAM_USER.to_string(),
            principal_id: None,
            identity_provider: None,
            invoked_by: None,
            session: None,
            account_id: "000000000000".to_string(),
            user_agent: None,
            transport: None,
            resources: vec![crate::management_events::AuditedResource::new(
                "AWS::Events::EventBus",
                "arn:aws:events:us-east-1:000000000000:event-bus/orders",
            )],
            request_parameters: ::serde_json::json!({"Entries": []}),
            response_elements: None,
            additional_event_data: None,
            error_code: None,
            error_message: None,
        };
        let delivered = data_event_log_files(&engine, call, SystemTime::now(), "request-1");
        let buckets: Vec<String> = delivered.iter().map(|file| file.bucket.clone()).collect();
        assert_eq!(
            buckets,
            vec![bus_trail.s3_bucket_name.clone()],
            "case \"one admitting trail of two\": expected only the bus trail's bucket, got \
             {buckets:?}"
        );
    }
}
