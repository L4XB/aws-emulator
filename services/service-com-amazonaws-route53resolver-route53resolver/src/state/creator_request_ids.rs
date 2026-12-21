// SPDX-License-Identifier: CC0-1.0

//! What a `CreatorRequestId` the model marks `@idempotencyToken` means to the
//! creates that carry one: the token identifies ONE request, so a later request
//! wearing a token already spent is either that very request again — answered
//! with the resource it made — or a DIFFERENT one, which is refused.
//!
//! The service's own refusals say which part of the request decides that: "A
//! creator request ID with this name already exists … Enter a different name"
//! ([`firewall_creator_request_id_exists`]), so the question each create asks of
//! a replayed token is whether the `Name` it carries is the name the token's
//! resource already holds. The bodies live here so the creates of one plane
//! cannot word that refusal differently, beside the query-logging plane's own
//! ([`query_log_config_creator_request_id_exists`]).

use super::*;

/// The Route 53 Resolver service error code for a DNS Firewall create whose
/// `CreatorRequestId` is already spent on a resource of another name.
///
/// Carried for the same reason as [`RSLVR_CODE_RESOURCE_NOT_FOUND`]: the HTTP
/// status (400) and the exception shape name together do not say which Resolver
/// fault occurred, and the model states no message text.
pub const RSLVR_CODE_CREATOR_REQUEST_ID_EXISTS: &str = "RSLVR-02000";

/// The Route 53 Resolver service error code the query-logging plane reports for
/// a `CreatorRequestId` already spent on a configuration.
pub const RSLVR_CODE_QUERY_LOG_CONFIG_EXISTS: &str = "RSLVR-01101";

/// Whether a create wearing an already-spent `@idempotencyToken` is the SAME
/// request again, i.e. one that asks for the resource the token already made.
///
/// `CreatorRequestId` "identifies the request and … allows failed requests to be
/// retried without the risk of running the operation twice": a retry is the same
/// request, and the service's refusal of the other case names what tells them
/// apart — the resource's name ("A creator request ID with this name already
/// exists … Enter a different name"). So a replay that asks for the name the
/// token's resource holds is a retry and creates nothing, while one that asks
/// for another name is a different request wearing a spent token and is refused.
pub fn creator_request_is_a_retry(requested_name: &str, stored_name: &str) -> bool {
    requested_name == stored_name
}

/// The `ValidationException` a DNS Firewall create answers for a
/// `CreatorRequestId` an earlier create of a resource with another name already
/// spent.
///
/// The sentence states that fault behind the service's own code for it and has
/// one variable part: the ID of the resource the token is already spent on,
/// which is what tells the caller where its token went. It closes with the trace
/// clause of the request ([`traced_message`]), as the DNS Firewall refusals do.
pub fn firewall_creator_request_id_exists(
    existing_id: &str,
    trace_root: &str,
) -> ValidationException {
    ValidationException {
        message: Some(traced_message(
            rslvr_message_sentences(
                RSLVR_CODE_CREATOR_REQUEST_ID_EXISTS,
                &[
                    &format!("A creator request ID with this name already exists: \"{existing_id}\""),
                    "Enter a different name",
                ],
            ),
            trace_root,
        )),
    }
}

/// The `ResourceExistsException` `CreateResolverQueryLogConfig` answers for a
/// `CreatorRequestId` an earlier create of a configuration with another name
/// already spent.
///
/// The query-logging plane states the same fault as its own: the operation
/// models `ResourceExistsException` ("the resource that you tried to create
/// already exists"), and the sentence behind that plane's code for the fault
/// names the configuration the token is spent on and the token itself — both
/// taken from the store and the request, with the rest fixed text. It closes
/// with the trace clause of the request ([`traced_message`]), as this plane's
/// refusals do.
pub fn query_log_config_creator_request_id_exists(
    existing_id: &str,
    creator_request_id: &str,
    trace_root: &str,
) -> ResourceExistsException {
    ResourceExistsException {
        message: Some(traced_message(
            rslvr_message(
                RSLVR_CODE_QUERY_LOG_CONFIG_EXISTS,
                &format!(
                    "The query logging configuration '{existing_id}' with the CreatorRequestId \
                     '{creator_request_id}' already exists"
                ),
            ),
            trace_root,
        )),
        resource_type: Some(RESOURCE_TYPE_RESOLVER_QUERY_LOG_CONFIG.to_string()),
    }
}
