// SPDX-License-Identifier: CC0-1.0

//! WHERE this service's authorization decision is taken: AHEAD of the request validator that
//! reads a request's body, not behind it.
//!
//! AWS evaluates IAM before the service ever looks at the request, so a caller whose
//! identity-based policies do not allow the action is told it is not authorized WHATEVER the
//! request carries — a body outside a modelled bound, a path segment outside its pattern, a
//! member the request should have carried and did not. The refusal is about WHO called, and
//! it is reached before anything about the request is read.
//!
//! This service fronts its control plane with a validator of its own
//! ([`crate::service::body_door`]), which answers a body it would not read in that layer's
//! own words. That validator stands BEHIND this gate: a request this gate refuses never
//! reaches it, so an unauthorized caller reads IAM's sentence rather than a complaint about
//! the body it sent, exactly as it would from AWS.
//!
//! What the gate decides is the same `(action, resource, condition context)` triple the
//! operation behind it decides ([`crate::service::authorization`]) — the action is
//! `grafana:<OperationName>`, the resource is the ARN the REQUEST addresses
//! ([`addressed_resource`]), and the context carries the tags the request passes — so the two
//! cannot disagree. The operation keeps its own decision: it is the one that holds whichever
//! resource the request resolves to, and an operation reached any other way is authorized
//! too.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use ::std::sync::Arc;

use crate::ops::types::shared_types::SCHEMA_ACCESS_DENIED_EXCEPTION;

/// The wire error code this refusal carries, and the status its shape declares
/// (`smithy_query(query="shape",shape="AccessDeniedException")` -> `@httpError` 403).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The operation whose request carries the tags a CREATE applies at creation time.
const CREATE_WORKSPACE: &str = "CreateWorkspace";

/// The body member both tag-passing operations carry their `TagMap` in.
const TAGS_MEMBER: &str = "tags";

/// `ListVersions`'s own query parameter naming the workspace a scoped call reads.
const WORKSPACE_ID_QUERY: &str = "workspace-id";

/// One operation served behind this service's identity gate.
pub struct IdentityGate<Eng> {
    /// The operation's own modelled name, which is what the action is built from.
    operation: &'static str,
    /// The shared engine, for the IAM and STS stores the decision is read from.
    engine: Arc<Eng>,
    /// The operation itself, behind its body validator.
    served: Box<dyn ErasedOperation>,
}

impl<Eng: Send + Sync + 'static> IdentityGate<Eng> {
    /// Serve `served` behind the gate, judged as `operation`.
    pub(super) fn new(
        operation: &'static str,
        engine: Arc<Eng>,
        served: impl ErasedOperation + 'static,
    ) -> Self {
        Self {
            operation,
            engine,
            served: Box::new(served),
        }
    }

    /// This gate's answer to `req`, or `None` when IAM permits it — in which case the
    /// validator and the operation behind the gate serve it.
    ///
    /// The protocol is read, used and dropped inside this one call, so nothing borrowed from
    /// the service definition is held across the caller's await.
    fn refusal(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<RtResponse> {
        let region = crate::state::request_region(ctx.parts());
        let resource = addressed_resource(ctx.parts(), &region);
        let passed = passed_tags(self.operation, req);
        // A create that passes tags performs this service's tagging action as well, judged
        // ahead of the create itself — the order [`crate::service::authorization`] states.
        let refused = if self.operation == CREATE_WORKSPACE {
            crate::service::authorization::authorize_tag_on_create(
                &*self.engine,
                ctx,
                &resource,
                &passed,
            )
            .err()
        } else {
            None
        };
        let refused = refused.or_else(|| {
            crate::service::authorization::authorize_with_tags(
                &*self.engine,
                ctx,
                self.operation,
                &resource,
                &passed,
            )
            .err()
        })?;
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        protocol
            .serialize_error(
                &refused,
                &SCHEMA_ACCESS_DENIED_EXCEPTION,
                ACCESS_DENIED_EXCEPTION,
                ACCESS_DENIED_STATUS,
            )
            .ok()
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for IdentityGate<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        match self.refusal(svc, req, ctx) {
            Some(response) => ::service_common::served_future::answered(response),
            None => self.served.run(svc, req, ctx),
        }
    }

    /// The served operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// The resource ARN the request `parts` addresses, by the route it named.
///
/// The same ARN the operation behind the gate is judged against: the resource the request
/// names, and otherwise the COLLECTION ITS OWN ROUTE addresses — the workspaces collection
/// for a route beneath `/workspaces`, the version catalogue for the one that publishes it —
/// and, on the tag plane, whose `resourceArn` is the resource itself, the ARN the request
/// carried. A path this service serves no operation for never reaches the gate, so the
/// workspaces collection stands for it.
fn addressed_resource(parts: &::http::request::Parts, region: &str) -> String {
    let path = parts.uri.path().trim_matches('/');
    let mut segments = path.split('/');
    let plane = segments.next().unwrap_or_default();
    let named = segments.next().unwrap_or_default();
    match plane {
        // `/tags/{resourceArn}`: the member IS the resource, and it travels percent-encoded
        // in one path segment.
        crate::state::TAG_PLANE_SEGMENT => decoded_segment(named),
        // `/versions`, which names a workspace in a query parameter when it is scoped to one
        // and otherwise addresses the version catalogue itself.
        crate::state::VERSIONS_PLANE_SEGMENT => match query_value(parts, WORKSPACE_ID_QUERY) {
            Some(id) => crate::state::workspace_arn(region, &id),
            None => crate::state::versions_arn(region),
        },
        // `/workspaces` and everything beneath it, which is every other route of this
        // service: the first segment after the collection is the workspace.
        _ if named.is_empty() => crate::state::workspaces_arn(region),
        _ => crate::state::workspace_arn(region, &decoded_segment(named)),
    }
}

/// One path segment as the member bound to it carries it: percent-decoded, the way the
/// framework decodes an `@httpLabel`. A segment whose escapes are not valid UTF-8 is taken as
/// it was sent, which is what the refusal then names.
fn decoded_segment(segment: &str) -> String {
    ::percent_encoding::percent_decode_str(segment)
        .decode_utf8()
        .map(|decoded| decoded.into_owned())
        .unwrap_or_else(|_| segment.to_string())
}

/// The first value the request's query string carries for `name`, decoded the same way.
fn query_value(parts: &::http::request::Parts, name: &str) -> Option<String> {
    parts.uri.query()?.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| decoded_segment(value))
    })
}

/// The tags `operation`'s request PASSES, read off the body it carries.
///
/// Only the two operations whose input binds a `TagMap` carry any — `CreateWorkspace$tags`
/// and `TagResource$tags`
/// (`smithy_query(query="operation",operation="CreateWorkspace,TagResource")`) — so every
/// other operation passes none, which is an answer rather than an absence (see
/// [`crate::service::authorization`]). A body this read cannot parse carries no tags either:
/// the validator behind the gate is what answers for a body, and a caller IAM refuses is
/// refused whatever it sent.
fn passed_tags(operation: &str, req: &RtRequest) -> Vec<(String, String)> {
    if operation != CREATE_WORKSPACE && operation != crate::service::authorization::TAGGING_OPERATION
    {
        return Vec::new();
    }
    let Some(body) = req.body().bytes() else {
        return Vec::new();
    };
    let Ok(document) = ::serde_json::from_slice::<::serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(tags) = document.get(TAGS_MEMBER).and_then(::serde_json::Value::as_object) else {
        return Vec::new();
    };
    tags.iter()
        .filter_map(|(key, value)| {
            value
                .as_str()
                .map(|value| (key.clone(), value.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request parts one route of this service arrives as.
    fn parts(uri: &str) -> ::http::request::Parts {
        ::http::Request::builder()
            .method("GET")
            .uri(uri)
            .body(())
            .expect("the test request is well formed")
            .into_parts()
            .0
    }

    /// RULE: the gate is judged against the ARN the REQUEST addresses — the workspace its
    /// path names, the collection its own route addresses for a request that names no single
    /// resource, and the `resourceArn` itself on the tag plane.
    ///
    /// The rows span every route shape this service serves: the collection, one workspace,
    /// a sub-resource beneath one, the version catalogue in both its scopes, and the tag
    /// plane's single percent-encoded segment.
    #[test]
    fn the_gate_is_judged_against_the_resource_the_request_addresses() {
        let region = "eu-west-1";
        let account = ::engine::emulator_account_id();
        let collection = format!("arn:aws:grafana:{region}:{account}:/workspaces");
        let workspace = format!("{collection}/g-0123456789");
        let catalogue = format!("arn:aws:grafana:{region}:{account}:/versions");
        // (case, the request URI, the ARN it addresses)
        let rows: Vec<(&str, String, String)> = vec![
            ("the workspaces collection", "/workspaces".to_string(), collection.clone()),
            (
                "the collection with a trailing slash",
                "/workspaces/".to_string(),
                collection.clone(),
            ),
            (
                "one workspace",
                "/workspaces/g-0123456789".to_string(),
                workspace.clone(),
            ),
            (
                "a sub-resource beneath one workspace",
                "/workspaces/g-0123456789/apikeys/dashboards".to_string(),
                workspace.clone(),
            ),
            (
                "the version catalogue, which names no workspace",
                "/versions".to_string(),
                catalogue.clone(),
            ),
            (
                "the version catalogue beside another parameter, still naming no workspace",
                "/versions?maxResults=1".to_string(),
                catalogue.clone(),
            ),
            (
                "the version catalogue scoped to one workspace",
                "/versions?workspace-id=g-0123456789".to_string(),
                workspace.clone(),
            ),
            (
                "the version catalogue scoped beside another parameter",
                "/versions?maxResults=1&workspace-id=g-0123456789".to_string(),
                workspace.clone(),
            ),
            (
                "the tag plane, whose resourceArn is the resource",
                format!(
                    "/tags/arn%3Aaws%3Agrafana%3A{region}%3A{account}%3A%2Fworkspaces%2Fg-0123456789"
                ),
                workspace.clone(),
            ),
            (
                "the tag plane naming a resource of another service",
                "/tags/arn%3Aaws%3As3%3A%3A%3Abucket".to_string(),
                "arn:aws:s3:::bucket".to_string(),
            ),
        ];
        for (case, uri, expected) in rows {
            let addressed = addressed_resource(&parts(&uri), region);
            assert_eq!(
                addressed, expected,
                "case {case:?}: expected {expected:?} for {uri:?}, got {addressed:?}"
            );
        }
    }
}
