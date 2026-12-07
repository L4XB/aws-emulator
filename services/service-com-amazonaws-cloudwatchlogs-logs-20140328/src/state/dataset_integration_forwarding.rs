// SPDX-License-Identifier: CC0-1.0

//! Forwarding the events a log group took IN to the DATASET an active dataset integration of
//! the account routes them into.
//!
//! A client that wants a log group's events readable beside the rest of its telemetry
//! establishes ONE dataset integration for the account — the record CloudWatch Observability
//! Admin's `CreateDatasetIntegration` makes, which carries the `RoleArn` of the IAM role that
//! "grants Amazon CloudWatch permission to access the resources needed for the dataset
//! integration" — and from then on the events written into the log groups that role is allowed
//! to integrate become readable from the account's dataset. Nothing else is configured per log
//! group: the role's own permissions are what select the groups, which is why this decision
//! lives HERE, in the service that holds the groups and knows which group an ingestion went
//! into.
//!
//! So an ingestion is forwarded when two things hold, and otherwise it is not:
//!
//! 1. the account HAS a dataset integration at the Region the ingestion arrived in — the
//!    integration is a singleton of the account and Region, read from the service that owns it
//!    through the shared engine rather than from a second copy kept here, so an integration
//!    that was never created, or that a delete retired, forwards nothing;
//! 2. the integration's execution role is GRANTED the dataset action
//!    ([`INTEGRATE_WITH_DATASET_ACTION`]) on the log group the events were written to, decided
//!    over the documents in force on that role by the same shared evaluation every other gate
//!    of this crate decides an identity-based grant with ([`::service_common::iam_authorization`]).
//!
//! The grant is read against BOTH published ARN forms of one log group
//! ([`crate::state::log_group_source_arn_forms`]): the form that ends in the `:*` covering the
//! streams under the group, and the form without it. They name the same group, so a document
//! written against it grants the action whichever form its author used — the rule this crate
//! already keeps wherever a log group's ARN is matched against a caller's document.
//!
//! Nothing is forwarded on an absent grant. A role whose documents this emulator cannot read —
//! no IAM store on the engine, a role IAM holds no record for, an attachment whose document
//! this account does not hold — shows no grant, so the events stay where they were written:
//! the dataset is a copy of what the integration is permitted to route, so an unprovable
//! permission routes nothing rather than everything. That is also what keeps a log group the
//! role does not name out of the dataset.
//!
//! The forwarding itself is the owning service's write ([`omni::forward_log_events`]): the
//! records land in the dataset that service holds and reads its telemetry queries from, so a
//! forwarded event is readable through that service's own API rather than from a second store
//! kept here. Only events that were really STORED are forwarded, so an event this service
//! refused — one outside the ingestion window, say — reaches no dataset either.
//!
//! LOCK ORDER: every store here is read or written with no guard of another held, and the
//! caller reaches this holding none of its own.

use ::service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend::state as omni;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_observabilityadmin_observabilityadmin::state as observability_admin;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The action an integration's execution role has to be allowed on a log group for that
/// group's events to be routed into the dataset, as IAM names it
/// ([`crate::state::identity_authorization::action_for`]).
pub const INTEGRATE_WITH_DATASET_ACTION: &str = "IntegrateWithDataset";

/// Forward the events `stored` — each `(timestamp, message)` exactly as this service stored it
/// — written into the stream `log_stream` of the log group `log_group` in `region`, and answer
/// how many records that wrote into the dataset.
///
/// `0` for an ingestion the account's dataset integration does not route (see the module
/// docs), which is also what an engine serving neither of the two other services answers.
pub fn forward_ingested_events<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
    log_group: &str,
    log_stream: &str,
    stored: &[(i64, String)],
) -> usize {
    if stored.is_empty() {
        return 0;
    }
    let Some(role_arn) = integration_role(engine, region) else {
        return 0;
    };
    if !role_may_integrate(engine, region, &role_arn, log_group) {
        return 0;
    }
    let forwarded: Vec<omni::ForwardedLogEvent<'_>> = stored
        .iter()
        .map(|(timestamp, message)| omni::ForwardedLogEvent {
            timestamp_ms: *timestamp,
            message,
        })
        .collect();
    omni::forward_log_events(engine, log_group, log_stream, &forwarded)
}

/// The execution role of the dataset integration the account holds at the `region` endpoint,
/// or `None` when it holds none there.
///
/// The integration is the owning service's record, addressed by the well-known ARN of the
/// account's one integration, so this service keeps no second reading of whether one exists.
fn integration_role<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
) -> Option<String> {
    let state = observability_admin::service_state(engine)?;
    let arn = observability_admin::singleton_dataset_integration_arn(region);
    let store = state.lock();
    store
        .dataset_integration(region, &arn)
        .map(|integration| integration.role_arn.clone())
}

/// Whether the documents in force on the role `role_arn` allow it to integrate the log group
/// `log_group` of `region` with the dataset.
///
/// `false` for a role nothing shows a grant for, which is every case the module docs call an
/// absent grant.
fn role_may_integrate<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
    role_arn: &str,
    log_group: &str,
) -> bool {
    let Some(documents) = role_documents(engine, role_arn) else {
        return false;
    };
    let action = crate::state::identity_authorization::action_for(INTEGRATE_WITH_DATASET_ACTION);
    let forms = crate::state::log_group_source_arn_forms(&crate::state::log_group_arn(
        region, log_group, false,
    ));
    let mut granted = false;
    for resource in &forms {
        // An identity-based document states no `Principal` element, so the decision rests on
        // the action and the resource it is asked about.
        let request = iam::Request::new(&action, resource, &[]);
        match iam::identity_decision(&documents, &request) {
            // An explicit deny on either form of the group's name refuses the routing, the
            // way an explicit deny wins wherever IAM evaluates one.
            Decision::Denied => return false,
            Decision::Allowed => granted = true,
            Decision::NotStated => {}
        }
    }
    granted
}

/// The identity-based documents in force on the role `role_arn`, or `None` when this emulator
/// cannot show what that role may do: no IAM store on this engine, and a role IAM holds no
/// record for.
fn role_documents<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    role_arn: &str,
) -> Option<Vec<String>> {
    let state = iam_store::service_state(engine)?;
    let store = state.lock();
    // A role this account's IAM holds no record for shows nothing about what it may do.
    store.roles.values().find(|role| role.arn == role_arn)?;
    Some(store.principal_policies(role_arn)?.documents)
}
