// SPDX-License-Identifier: CC0-1.0

//! The media types this service's responses are announced under — there are two.
//!
//! # What the wire shows
//!
//! The model declares `aws.protocols#awsJson1_0`
//! (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json")`),
//! which implies `application/x-amz-json-1.0`, and the framework's renderers stamp exactly
//! that value. The recorded wire of this service shows `application/x-amz-json-1.1` on what
//! its own FRONT DOOR answers and the protocol-implied value on what the layer in front of it
//! answers, and the split is visible inside one recorded session: a dashboard read, an
//! update, a delete, a resource-policy read and a scheduled-report read are recorded under
//! `1.1` — their successes and the errors their handlers raise about stored state alike —
//! while the refusal of a dashboard name outside its `@pattern` in the same session is
//! recorded under `1.0`. So this service answers through two announcers:
//!
//! * its FRONT DOOR announces `application/x-amz-json-1.1` on what it returns, on every
//!   status: a success, and an error a handler raises about stored state;
//! * a refusal that reports the REQUEST ITSELF as invalid — a member outside the constraint
//!   its shape declares — is answered by the request validator in front of that door and
//!   announces the protocol-implied `application/x-amz-json-1.0`. So do the other responses
//!   rendered in front of it: an unroutable request, a transport-level failure, and the
//!   authentication refusal the router renders before this service is asked anything;
//! * the RESOURCE-TAGGING operations announce the protocol-implied media type throughout, on
//!   every status ([`TAGGING_OPERATIONS`]): the recorded wire shows a tag read's answer about
//!   stored state under `1.0` where the dashboard read beside it is recorded under `1.1`, so
//!   that family is not served by the front door at all.
//!
//! The two lists are therefore read on different things, each on what the wire record shows:
//! the tagging family is a fact of the OPERATION, so it is read off the routing key before
//! the walk runs, while the validator's refusal is a fact of the RESPONSE.
//!
//! Which LAYER of the emulator renders a refusal about the request does not change what it
//! announces: the boundary validator refuses what the model's constraints express and a
//! handler refuses what they cannot (a name whose `@pattern` is a negative look-ahead the
//! boundary's expression engine will not compile), and both are the one refusal to the
//! client. So the question is asked of the GROUND the refusal states, read off the response
//! a client receives.
//!
//! The REQUEST side is untouched by it: the media type a caller sends is never re-read,
//! requests route by `X-Amz-Target: AWSBCMDashboardsService.<Operation>`, and the awsJson
//! `1.0` and `1.1` codecs are the same JSON over the same body, so a call sent under either
//! one reads byte for byte.
//!
//! # Where the rule lives
//!
//! Not here. The mechanism — the one function that re-announces a response, the predicate
//! type a service states its announcers with, the operation-seam wrapper that carries both
//! around the centralized walk, and the question "is this response the request validator's?"
//! — is [`service_common::response_media_type`], the tree's one statement of it. This module
//! holds only what is this SERVICE's: the pair its front door announces across, named once so
//! every seam in [`crate::service`] and every suite that pins it read the same two values
//! (`tests/all/response_media_type.rs` across the layers that answer, and
//! `tests/all/shared_media_type_rule.rs` across the media type the request announced).

use service_common::response_media_type::{ResponseMediaType, AWS_JSON_1_0, AWS_JSON_1_1};

/// The pair a response of this service's own front door is re-announced across: the
/// `application/x-amz-json-1.0` the model's protocol trait implies — stamped by the
/// framework's own renderers, and the ONLY value replaced — and the
/// `application/x-amz-json-1.1` that door announces.
pub const RESPONSE_MEDIA_TYPE: ResponseMediaType =
    ResponseMediaType::new(AWS_JSON_1_0, AWS_JSON_1_1);

/// The media type this service's own front door announces, named for the suites that pin it.
pub const ANNOUNCED_MEDIA_TYPE: &str = RESPONSE_MEDIA_TYPE.announced();

/// The media type the request validator's refusal — and every response rendered in front of
/// this service — keeps: the one the model's protocol trait implies.
pub const IMPLIED_MEDIA_TYPE: &str = RESPONSE_MEDIA_TYPE.implied();

/// The resource-tagging operations this service models — the whole family, not a chosen few
/// (source: `smithy_query(query="list_operations")`, which binds these three and no other
/// tagging operation). Their responses are not the front door's, on any status.
pub const TAGGING_OPERATIONS: [&str; 3] = ["ListTagsForResource", "TagResource", "UntagResource"];

/// Whether `routing_key` — the operation name the protocol reads out of `X-Amz-Target` —
/// names an operation this service's own front door fronts, as opposed to one of the
/// resource-tagging operations that answer under the protocol-implied media type throughout
/// ([`TAGGING_OPERATIONS`]).
#[must_use]
pub fn fronted_by_the_front_door(routing_key: &str) -> bool {
    !TAGGING_OPERATIONS.contains(&routing_key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the pair replaces the media type the model's protocol trait implies with the one
    /// the front door announces, and the two constants the suites read are those two values.
    #[test]
    fn the_pair_is_the_protocols_value_and_the_front_doors() {
        assert_eq!(
            (IMPLIED_MEDIA_TYPE, ANNOUNCED_MEDIA_TYPE),
            (AWS_JSON_1_0, AWS_JSON_1_1),
            "case \"the pair\": expected the protocol-implied value replaced by the front \
             door's, got {IMPLIED_MEDIA_TYPE} and {ANNOUNCED_MEDIA_TYPE}"
        );
    }

    /// RULE: which operations the front door fronts is read off the routing key, and it is
    /// every operation of this service but the resource-tagging family.
    ///
    /// The rows span both families — a read, a write and a delete of each resource this
    /// service models, and every tagging operation it binds — so an operation that changed
    /// family fails here.
    #[test]
    fn the_front_door_fronts_everything_but_the_tagging_operations() {
        // (the routing key, whether the front door fronts it)
        let rows: &[(&str, bool)] = &[
            ("CreateDashboard", true),
            ("GetDashboard", true),
            ("UpdateDashboard", true),
            ("DeleteDashboard", true),
            ("ListDashboards", true),
            ("GetResourcePolicy", true),
            ("CreateScheduledReport", true),
            ("GetScheduledReport", true),
            ("UpdateScheduledReport", true),
            ("DeleteScheduledReport", true),
            ("ListScheduledReports", true),
            ("ExecuteScheduledReport", true),
            ("ListTagsForResource", false),
            ("TagResource", false),
            ("UntagResource", false),
        ];

        for (routing_key, fronted) in rows {
            assert_eq!(
                fronted_by_the_front_door(routing_key),
                *fronted,
                "case {routing_key:?}: expected fronted_by_the_front_door {fronted}"
            );
        }
    }
}
