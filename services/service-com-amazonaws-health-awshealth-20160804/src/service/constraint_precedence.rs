// SPDX-License-Identifier: CC0-1.0

//! What a request breaks before anything about the ACCOUNT is reported: the rules the
//! model declares about this service's inputs.
//!
//! A value outside a member's declared bound, or a `@required` member the request does
//! not carry, is a fault in the REQUEST — a caller fixes it by sending a different
//! request, not by buying a different Amazon Web Services Support plan. So the Health API
//! answers such a request for what is wrong with it (HTTP 400, the awsJson
//! `ValidationException` envelope naming the member and the rule it broke) whichever plan
//! the account holds, and the account-level subscription refusal
//! (`crate::service::SubscriptionGate`) is reserved for a request that is otherwise well
//! formed.
//!
//! That gate is served through [`smithy_server_runtime::Service::override_operation`],
//! the one seam that answers a request WITHOUT running the operation its routing key
//! names — so the centralized sequence's own deserialize -> validate steps never ran for
//! a gated call, and the rules the model declares went unenforced for exactly the
//! accounts the gate refuses. This module is the half that was missing: it asks the
//! framework's OWN boundary walk what the request violates, for the operation the
//! routing key names, and hands the violations back for the gate to answer with.
//!
//! The walk is the framework's, in the framework's order and with the framework's own
//! code — read the request into the operation's input shape
//! ([`DeserializableStruct::deserialize`]), then run the model's constraint traits over
//! what was read ([`aws_smithy_schema_server::constraints::validate`], the same call
//! `smithy_server_runtime::run_operation_http` makes) — so a gated request and an ungated
//! one cannot be refused for different reasons, and no rule is written here: the rules are
//! the model's.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::serde::SerdeError;
use aws_smithy_schema_server::constraints;
use smithy_server_runtime::{
    DeserializableStruct, Operation, ServerHttpProtocol, Violation, ViolationKind,
};

/// Every modelled rule `req` breaks, read against the input shape of the operation
/// `routing_key` names, or empty when it breaks none.
///
/// Empty as well for a routing key this service binds no operation for (the router
/// answers that one from its routing-error path) and for a body the codec cannot read at
/// all, which is not a constraint refusal and keeps the answer it already had.
///
/// Generic over the engine only so each operation type can be named
/// (`DescribeTags<Eng>`); nothing here touches the engine or this service's store — a
/// constraint is a property of the REQUEST, so no stored state can change the answer.
pub(super) fn violations<Eng: Send + Sync + 'static>(
    routing_key: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    /// One arm per operation this service's generated routing table binds, keyed by the
    /// routing key the protocol resolves — the operation's shape name. Every bound
    /// operation is listed: a constraint is declared on the INPUT SHAPE, so which
    /// operation carries one is the model's business, and an operation left out would
    /// quietly go back to reporting a plan problem for a request that breaks a rule.
    macro_rules! violations_for {
        ($($module:ident :: $operation:ident),+ $(,)?) => {
            match routing_key {
                $(
                    stringify!($operation) => {
                        violations_of::<crate::ops::$module::$operation<Eng>>(protocol, req)
                    }
                )+
                _ => Vec::new(),
            }
        };
    }

    violations_for!(
        configure_tags::ConfigureTags,
        configure_tags_for_organization::ConfigureTagsForOrganization,
        describe_affected_accounts_for_organization::DescribeAffectedAccountsForOrganization,
        describe_affected_entities::DescribeAffectedEntities,
        describe_affected_entities_for_organization::DescribeAffectedEntitiesForOrganization,
        describe_entity_aggregates::DescribeEntityAggregates,
        describe_entity_aggregates_for_organization::DescribeEntityAggregatesForOrganization,
        describe_event_aggregates::DescribeEventAggregates,
        describe_event_details::DescribeEventDetails,
        describe_event_details_for_organization::DescribeEventDetailsForOrganization,
        describe_event_types::DescribeEventTypes,
        describe_events::DescribeEvents,
        describe_events_for_organization::DescribeEventsForOrganization,
        describe_service_lifecycle::DescribeServiceLifecycle,
        describe_tags::DescribeTags,
        describe_tags_for_organization::DescribeTagsForOrganization,
    )
}

/// The framework's boundary walk for one operation: read the request into `O`'s input
/// shape, then run the model's constraint traits over what was read.
fn violations_of<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    let Ok(mut deserializer) = protocol.deserialize_input(req, O::INPUT_SCHEMA) else {
        return Vec::new();
    };
    let read = <O::Input as DeserializableStruct>::deserialize(&mut *deserializer);
    drop(deserializer);
    match read {
        Ok(input) => constraints::validate(&input, O::INPUT_SCHEMA),
        // A member the shape requires is absent. It is found while READING the request
        // rather than by walking what was read, but to a caller it is the same refusal —
        // the framework's own `refusal_of` folds it onto the same structured refusal — so
        // it is collected here as the violation it is.
        //
        // ONE clause: the codec stops at the first required member it misses, which is
        // the frozen codec's behaviour, not a choice here.
        Err(SerdeError::MissingMember { member_name }) => vec![Violation {
            // The validating walk spells a member's path in lowerCamel; the codec hands
            // over the Smithy name, so it is cased here to the one spelling a clause
            // states.
            path: constraints::path::member(&member_name),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        }],
        // Any other codec failure is not a constraint refusal: a body the codec cannot
        // read at all is answered as it was before.
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests;
