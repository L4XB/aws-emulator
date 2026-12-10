// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-macie2-macie2` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// The in-process emulator every unit test of this crate drives, so no two of
/// them mount this service differently.
#[cfg(test)]
pub(crate) mod test_emulator;

/// How this service words a request the framework refused before any handler
/// ran, end to end.
#[cfg(test)]
mod tests;

/// The HTTP method of the one route of this service whose model requires a
/// query parameter: `UntagResource` is `DELETE /tags/{resourceArn}`
/// (`smithy_query(query="operation",operation="UntagResource")`).
const TAG_REMOVAL_METHOD: &str = "DELETE";

/// The first and only literal segment of the URI the three tagging operations
/// share, `/tags/{resourceArn}`. Compared the way the router compares it:
/// the path's leading and trailing `/` are trimmed and the rest is split into
/// segments, so `/tags/<arn>` and `/tags/<arn>/` are the same two segments and
/// anything else is another route.
const TAG_PATH_SEGMENT: &str = "tags";

/// How many segments that URI has: the literal above plus the one `@httpLabel`.
const TAG_PATH_SEGMENTS: usize = 2;

/// The `@httpQuery`-bound input members of `UntagResource`, as `(member path,
/// parameter name)`, read off the generated input schema rather than written out
/// here so the model stays the one source of both names.
///
/// `tagKeys` is the only one, and it is `@required`
/// (`smithy_query(query="operation",operation="UntagResource")`), which is
/// exactly the set the REST router's generated required-binding table holds for
/// this route — so a name here that a request leaves out is a name the router
/// refused to match the route for.
fn tag_removal_parameters() -> impl Iterator<Item = (String, &'static str)> {
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA
        .members()
        .iter()
        .filter_map(|member| {
            let parameter = member.http_query()?.value();
            let path = aws_smithy_schema_server::constraints::path::member(member.member_name()?);
            Some((path, parameter))
        })
}

/// The query parameters of the tag-removal route that `req` leaves out, as the
/// violations the boundary validator would have raised for them — or `None` when
/// `req` addresses another route, or carries them all (in which case it failed
/// to route for some other reason and the framework's default stands).
///
/// A parameter counts as present when its NAME is on the query string, whatever
/// value it carries, which is precisely the test the router's own
/// required-binding check applies (`required_binding_score`,
/// `vendor/smithy-schema-server/src/rest_xml.rs`): it reads raw `key[=value]`
/// pairs and asks whether the name occurs. A parameter that IS present but names
/// no key is not this function's business — the route then matches and the
/// handler refuses the request itself, with the same words.
fn absent_tag_removal_parameters(
    req: &aws_smithy_runtime_api::http::Request,
) -> Option<Vec<Violation>> {
    if req.method() != TAG_REMOVAL_METHOD {
        return None;
    }
    // Parsed with `http::Uri` rather than by hand, so an absolute-form URI, an
    // origin-form one, and the userinfo/port/fragment variants all yield the
    // same path and query the router reads. A URI that does not parse is not
    // this route's.
    let uri: http::Uri = req.uri().parse().ok()?;
    // Segmented exactly as the router segments it, with an INTERIOR empty
    // segment kept — so a path the router matches to no route (`/tags//<arn>`,
    // three segments to it) is not read here as the two-segment tagging route
    // either.
    let trimmed = uri.path().trim_matches('/');
    let segments: Vec<&str> = if trimmed.is_empty() {
        Vec::new()
    } else {
        trimmed.split('/').collect()
    };
    if segments.len() != TAG_PATH_SEGMENTS || segments[0] != TAG_PATH_SEGMENT {
        return None;
    }

    let query = uri.query().unwrap_or_default();
    let supplied: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').map_or(pair, |(name, _)| name))
        .collect();
    let absent: Vec<Violation> = tag_removal_parameters()
        .filter(|(_, parameter)| !supplied.contains(parameter))
        .map(|(path, _)| Violation {
            path,
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        })
        .collect();
    (!absent.is_empty()).then_some(absent)
}

/// How this service states a request that left a required query parameter out:
/// the modelled client-input error, carrying the parameter the request is
/// missing — the one wording [`crate::ops::untag_resource`] states for the same
/// request when the parameter is present but names no key.
///
/// The route this is reached for has exactly ONE query parameter
/// ([`tag_removal_parameters`]), so the refusal names the first parameter the
/// router found absent and nothing else: how a model that grew a second one
/// would list two is not something any answer of this service shows, so it is
/// not invented here.
fn missing_parameters_refusal(absent: &[Violation]) -> Option<Refused> {
    let named = absent.iter().find_map(|violation| {
        tag_removal_parameters()
            .find(|(path, _)| *path == violation.path)
            .map(|(_, parameter)| parameter)
    })?;
    Some(Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: crate::state::missing_parameter_message(named),
    })
}

/// The wire error code of the modelled error this service refuses invalid client
/// input with (`com.amazonaws.macie2#ValidationException`, `@httpError(400)`),
/// which is the code its handlers answer the same failure with.
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// What separates the segments of the member path a violation is reported at.
const VIOLATION_PATH_SEPARATOR: char = '.';

/// The `com-amazonaws-macie2-macie2` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        let _ = req;
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Returning `None` keeps the framework's default
        // wording.
        //
        // ONE class is reworded: a request whose BODY does not carry a property the
        // modelled input requires. The REST front door ahead of this service validates
        // that body against the operation's input schema and states what its
        // body-schema validator found, in brackets — the properties the request left
        // out, named as the schema spells them — rather than the per-member constraint
        // sentence the framework's own walk writes. The code stays the modelled
        // `ValidationException` the framework answers such a refusal with, which is what
        // a client of this service branches on; only the words are the door's.
        //
        // Every other class keeps the framework's wording: this is the door's reading of
        // a BODY, and nothing else about a refused request is reworded here. A
        // `@required` member of this model that travels OUTSIDE the body never reaches
        // this seam at all — a path label is part of the route the request matched, and
        // the one `@required` query parameter (`UntagResource$tagKeys`) is settled by the
        // router's required-binding match, which `override_routing_error` below answers —
        // so a missing required member seen here is a body property.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        let mut absent: Vec<&str> = Vec::new();
        for violation in violations {
            if !matches!(violation.kind, ViolationKind::MissingRequiredMember) {
                continue;
            }
            // Named as the SCHEMA declares the property, which is the last segment of
            // the member path the walk reports it at: the door states which property an
            // object is missing, not where that object sits in the request.
            let property = violation
                .path
                .rsplit(VIOLATION_PATH_SEPARATOR)
                .next()
                .unwrap_or(violation.path.as_str());
            if !property.is_empty() && !absent.contains(&property) {
                absent.push(property);
            }
        }
        if absent.is_empty() {
            return None;
        }
        Some(Refused {
            code: VALIDATION_EXCEPTION_CODE.to_string(),
            message: ::service_common::validation_message::bracketed_findings(&[
                ::service_common::validation_message::missing_required_properties(&absent),
            ]),
        })
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501).
        //
        // ONE class of request lands here that this service DOES serve: the REST
        // router tells the operations bound to one URI apart by the required
        // header and query parameters each model declares, so a
        // `DELETE /tags/{resourceArn}` carrying no `tagKeys` parameter matches no
        // route at all — and the protocol default would answer 501
        // `NotImplemented`, claiming nobody implemented the removal, when what
        // happened is that the request left a required parameter out. That
        // discrimination exists to pick BETWEEN operations bound to one route; it
        // cannot un-name the only operation a route has.
        //
        // Such a request is therefore stated as the refusal it is, in the same
        // words `UntagResource` itself states for a `tagKeys` parameter that is
        // present but names no key, so one failure is worded one way however the
        // request spelled it. Anything else — another path, another method —
        // keeps the framework's protocol-correct default.
        let absent = absent_tag_removal_parameters(req)?;
        let chosen = missing_parameters_refusal(&absent)?;
        // Rendered through the generated entry, so this refusal lands in the same
        // envelope as one the boundary validator raises.
        Some(self.entry.refusal_response(
            aws_smithy_schema_server::ProtocolError::Invalid(absent),
            Some(chosen),
            req,
        ))
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
