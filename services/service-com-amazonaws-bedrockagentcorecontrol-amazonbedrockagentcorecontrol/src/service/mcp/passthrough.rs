// SPDX-License-Identifier: CC0-1.0

//! What a gateway serves on the path of one of its HTTP PASSTHROUGH targets: the request it
//! forwards to the endpoint that target names, and the answer it relays back.
//!
//! # The path
//!
//! A gateway endpoint publishes its own protocol's transport path (`/mcp`, [`super`]) and,
//! beside it, one path per target: `<gateway endpoint>/<targetName>/<path>` addresses the
//! target named by the first segment, at the path that follows it. That is the address
//! recorded for a passthrough call, and it is read back off the two forms a `gatewayUrl` can
//! carry exactly as the MCP path is ([`super::AddressedGateway`]).
//!
//! # What is forwarded
//!
//! A passthrough target "forwards requests directly to an external HTTP endpoint"
//! (`smithy_query shape=HttpTargetConfiguration`), so the request the gateway makes IS the
//! request it was given: the caller's method, the path at the target appended to the
//! target's own `endpoint`, the caller's query string, and the body as it arrived under the
//! media type the caller stated. Nothing of the request's own credential travels: the
//! gateway presents what the TARGET is configured to authenticate to its endpoint with, so
//! the caller's `Authorization` and session token are not relayed.
//!
//! `staticQueryParameters` are "static query parameters that the gateway always appends to
//! the outbound URL when forwarding requests to the target", and
//! `staticQueryParameterConflictResolution` "controls precedence when a client request
//! supplies a query parameter whose name matches a configured static query parameter. If not
//! set, defaults to `CLIENT_OVERRIDE`" (`smithy_query shape=PassthroughTargetConfiguration`),
//! which is what [`forwarded_query`] applies.
//!
//! The call goes out as a session of the GATEWAY'S ROLE, signed for the service and Region
//! the target's IAM credential provider names, through the one in-process caller every call
//! a gateway makes on a target's behalf goes out by ([`super::role_signed_call`]) — so which
//! paths such a call may reach is the called endpoint's own authorization decision, and its
//! refusal is what the caller is handed. A target configured with a provider this emulator
//! presents nothing for carries no credential at all, and then the call observes what the
//! endpoint serves to everyone.
//!
//! The destination is NOT the caller's value as written: it is reached only when the
//! target's endpoint addresses an endpoint THIS EMULATOR publishes and serves
//! ([`crate::state::endpoint_this_emulator_serves`]), and then over the in-process transport,
//! which dispatches the request back into this process without opening a socket or resolving
//! a name. Every other endpoint is reported as the endpoint that answered nothing.
//!
//! # What is relayed back
//!
//! The status, the media type and the body the endpoint answered, whatever they are: a
//! gateway forwarding a request relays the answer to it, refusal included, because that
//! answer is what the caller has to act on.

use ::std::collections::BTreeMap;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_types::body::SdkBody;

use ::smithy_server_runtime::OperationContext;

use crate::ops::types::PassthroughTargetConfiguration;
use crate::state;

use super::rest_api_stage::{encoded, QUERY_VALUE};
use super::role_signed_call::{self, Answer};

/// The `staticQueryParameterConflictResolution` that keeps the CONFIGURED value for a
/// parameter the client also supplied: "`STATIC_OVERRIDE` - The configured static value is
/// retained, overriding the client-supplied value for that parameter name"
/// (`smithy_query shape=PassthroughTargetConfiguration member=staticQueryParameterConflictResolution`).
/// Its sibling `CLIENT_OVERRIDE` is the documented DEFAULT, so it is the behaviour of every
/// other value of the member.
const STATIC_OVERRIDE: &str = "STATIC_OVERRIDE";

/// One `READY` passthrough target of a gateway, as the surface serving it reads it: owned,
/// so the store's lock is not held across the call the forward makes.
#[derive(Debug, Clone)]
pub(super) struct PassthroughTarget {
    /// The target's own name, which is the path segment that addresses it.
    pub(super) name: String,
    /// The HTTPS endpoint the target forwards to.
    pub(super) endpoint: String,
    /// The query parameters the gateway always appends to the outbound URL, and whether a
    /// configured one wins over a client-supplied parameter of the same name.
    pub(super) static_query_parameters: BTreeMap<String, String>,
    pub(super) static_overrides_client: bool,
    /// What the gateway presents when it reaches this target's endpoint: its own role and
    /// Region, with what the target is configured to authenticate to that endpoint with.
    pub(super) credential: state::FetchCredential,
}

impl PassthroughTarget {
    /// The target `name` of a gateway whose configuration is `passthrough`, with the
    /// credential `credential` the gateway presents for it.
    pub(super) fn of(
        name: &str,
        passthrough: &PassthroughTargetConfiguration,
        credential: state::FetchCredential,
    ) -> Self {
        Self {
            name: name.to_string(),
            endpoint: passthrough.endpoint.clone(),
            static_query_parameters: passthrough
                .static_query_parameters
                .iter()
                .flatten()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            static_overrides_client: passthrough
                .static_query_parameter_conflict_resolution
                .as_deref()
                == Some(STATIC_OVERRIDE),
            credential,
        }
    }
}

/// The target one path of a gateway endpoint addresses and the path at that target, or
/// `None` for a path that names no target at all.
///
/// `/<targetName>/<path>` -> `("<targetName>", "/<path>")`, and `/<targetName>` -> the
/// target's own root.
pub(super) fn addressed_target(path: &str) -> Option<(&str, &str)> {
    let (name, at_target) = ::service_common::data_plane_addressing::first_segment(path)?;
    (!name.is_empty()).then_some((name, at_target))
}

/// Forward one request to the passthrough target `target_name` of this gateway, and answer
/// what its endpoint answered.
///
/// A first segment naming no `READY` passthrough target of the gateway addresses nothing the
/// endpoint publishes, which is the same not-found the MCP endpoint answers a path it does
/// not serve with: a target of another shape serves its tools through the gateway's MCP
/// surface and publishes no path of its own.
pub(super) async fn serve<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    req: &RtRequest,
    targets: &[PassthroughTarget],
    target_name: &str,
    at_target: &str,
) -> RtResponse {
    let Some(target) = targets.iter().find(|target| target.name == target_name) else {
        return super::aws_error(404, super::RESOURCE_NOT_FOUND, super::NO_SUCH_PATH);
    };
    // Each segment of the path the caller addressed travels as the segment it is: a `.` or a
    // `..` names the place it is in or the one above it, which would address a path the
    // target does not publish, so such a path addresses nothing here rather than being
    // resolved away against the endpoint. Read through the tree's one reading of that
    // question, so an encoded separator cannot hide one.
    if ::service_common::data_plane_addressing::carries_a_dot_segment(at_target) {
        return super::aws_error(404, super::RESOURCE_NOT_FOUND, super::NO_SUCH_PATH);
    }
    let Some(url) = forwarded_url(target, at_target, ::service_common::request_query(req.uri()))
    else {
        return endpoint_answered_nothing(&target.name, "its endpoint is not one this emulator serves");
    };
    let mut builder = ::http::Request::builder().method(req.method()).uri(&url);
    // The two headers that describe the BODY, which a forwarded request carries because they
    // say what is being forwarded. Everything else the caller sent — its own credential above
    // all — is the caller's to the gateway and not the gateway's to the target.
    for header in FORWARDED_HEADERS {
        if let Some(value) = req.headers().get(*header) {
            builder = builder.header(*header, value);
        }
    }
    let body = req.body().bytes().unwrap_or_default().to_vec();
    let Ok(request) = builder.body(body) else {
        return endpoint_answered_nothing(&target.name, "the call does not render a request");
    };
    let answer = match target.credential.sigv4_scope() {
        Some((signing_name, region)) => {
            role_signed_call::send(
                engine,
                ctx,
                &signing_name,
                &region,
                &target.credential.gateway_role_arn,
                request,
                role_signed_call::CALL_TIMEOUT,
            )
            .await
        }
        None => role_signed_call::send_unsigned(ctx, request, role_signed_call::CALL_TIMEOUT).await,
    };
    match answer {
        Answer::Answered {
            status,
            content_type,
            body,
        } => relayed(status, content_type.as_deref(), body),
        Answer::Unreached(why) => endpoint_answered_nothing(&target.name, &why),
    }
}

/// The request headers a forward carries over, which are the ones that describe the body
/// itself.
const FORWARDED_HEADERS: &[&str] = &["content-type", "accept"];

/// WHERE one forwarded request goes: the target's own endpoint, the path the caller
/// addressed at the target, and the query the forward carries ([`forwarded_query`]).
///
/// `None` when the target's endpoint is not one this emulator publishes and serves, which is
/// the one destination check every call a gateway makes on a target's behalf is held to
/// ([`crate::state::endpoint_this_emulator_serves`]): the address is rebuilt from the parsed
/// parts, so what is reached is the address that reading resolved and not the text around it.
fn forwarded_url(
    target: &PassthroughTarget,
    at_target: &str,
    client_query: Option<&str>,
) -> Option<String> {
    let served = state::endpoint_this_emulator_serves(&target.endpoint)?;
    let uri = served.parse::<::http::Uri>().ok()?;
    let authority = uri.authority()?.as_str();
    // The endpoint's own path with no trailing separator, so the path at the target follows
    // it as one path rather than as two.
    let base = uri.path().trim_end_matches('/');
    // A request at the target's own root addresses the endpoint itself, which is the endpoint
    // as it was configured rather than a child of it.
    let at_target = match at_target {
        "" | "/" => "",
        path => path,
    };
    let mut url = format!("https://{authority}{base}{at_target}");
    let query = forwarded_query(target, uri.query(), client_query);
    if !query.is_empty() {
        url.push('?');
        url.push_str(&query);
    }
    Some(url)
}

/// The query string one forwarded request carries: the query the TARGET's own endpoint was
/// configured with, the query the client sent, and the target's static query parameters
/// appended — each static parameter kept out where the client already supplies that name,
/// unless the target's conflict resolution says the configured value is retained.
///
/// The client's query travels as written: it arrived encoded, and re-encoding it would change
/// the values it carries. A static parameter's name and value are the stored configuration's,
/// so each is encoded here as every other value this tree puts in a query is.
fn forwarded_query(
    target: &PassthroughTarget,
    endpoint_query: Option<&str>,
    client_query: Option<&str>,
) -> String {
    let mut carried: Vec<String> = Vec::new();
    for part in [endpoint_query, client_query].into_iter().flatten() {
        if !part.is_empty() {
            carried.push(part.to_string());
        }
    }
    let supplied: Vec<&str> = carried
        .iter()
        .flat_map(|query| query.split('&'))
        .map(|pair| pair.split('=').next().unwrap_or(pair))
        .collect();
    let mut appended: Vec<String> = Vec::new();
    for (name, value) in &target.static_query_parameters {
        let encoded_name = encoded(name, QUERY_VALUE);
        let already = supplied.iter().any(|carried| *carried == encoded_name);
        if already && !target.static_overrides_client {
            continue;
        }
        appended.push(format!("{encoded_name}={}", encoded(value, QUERY_VALUE)));
    }
    if target.static_overrides_client && !appended.is_empty() {
        // The configured value is RETAINED over the client's, so the client's pair for that
        // name is dropped rather than left beside it.
        let overridden: Vec<String> = target
            .static_query_parameters
            .keys()
            .map(|name| encoded(name, QUERY_VALUE))
            .collect();
        carried = carried
            .iter()
            .map(|query| {
                query
                    .split('&')
                    .filter(|pair| {
                        let name = pair.split('=').next().unwrap_or(pair);
                        !overridden.iter().any(|configured| configured == name)
                    })
                    .collect::<Vec<&str>>()
                    .join("&")
            })
            .filter(|query| !query.is_empty())
            .collect();
    }
    carried.extend(appended);
    carried.join("&")
}

/// The answer the endpoint gave, relayed to the caller: its status, its media type where it
/// stated one, and its body as it stands.
fn relayed(status: u16, content_type: Option<&str>, body: Vec<u8>) -> RtResponse {
    let mut answer = RtResponse::new(super::answered_status(status), SdkBody::from(body));
    if let Some(media) = content_type.and_then(|media| ::http::HeaderValue::from_str(media).ok()) {
        answer.headers_mut().insert("content-type", media);
    }
    answer
}

/// What a caller is told when the endpoint a target names answered nothing: the gateway
/// could not serve the call, which is a failure inside the gateway and not a refusal of the
/// request. The detail is logged rather than handed over — it is the target's, not the
/// caller's.
fn endpoint_answered_nothing(target_name: &str, why: &str) -> RtResponse {
    ::tracing::warn!(
        target = %target_name,
        why = %why,
        "the endpoint a gateway's passthrough target names answered nothing"
    );
    super::aws_error(
        500,
        super::INTERNAL_SERVER,
        "the endpoint this gateway target forwards to did not answer",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A target forwarding to `endpoint`, with `static_query_parameters` configured and
    /// `static_overrides_client` set.
    fn target(
        endpoint: &str,
        statics: &[(&str, &str)],
        static_overrides_client: bool,
    ) -> PassthroughTarget {
        PassthroughTarget {
            name: "crates".to_string(),
            endpoint: endpoint.to_string(),
            static_query_parameters: statics
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            static_overrides_client,
            credential: state::FetchCredential {
                gateway_role_arn: String::new(),
                gateway_region: "us-west-2".to_string(),
                configurations: Vec::new(),
            },
        }
    }

    /// RULE: the path of a gateway endpoint that is not its protocol's transport path names a
    /// TARGET by its first segment, and the path at that target is what follows it.
    #[test]
    fn a_target_path_names_the_target_and_the_path_at_it() {
        // (case, the path, what it addresses)
        //
        // The rows differ along what the rule generalises over: how deep the path at the
        // target is, whether it carries a trailing separator, and a path that names no
        // segment at all.
        /// One row: the case, the path a request addresses, and the target and path at it
        /// that path names.
        type AddressedRow = (&'static str, &'static str, Option<(&'static str, &'static str)>);
        let rows: Vec<AddressedRow> = vec![
            ("a path at the target", "/crates/echo", Some(("crates", "/echo"))),
            ("a deeper path", "/crates/a/b", Some(("crates", "/a/b"))),
            ("the target's own root", "/crates", Some(("crates", "/"))),
            ("a trailing separator", "/crates/", Some(("crates", "/"))),
            ("no segment at all", "/", None),
            ("a path that is not absolute", "crates/echo", None),
        ];
        for (case, path, expected) in rows {
            let actual = addressed_target(path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {path:?} to address {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a forwarded request is made at the target's own endpoint with the path the
    /// caller addressed at the target appended, and at no other address.
    #[test]
    fn a_forward_is_made_at_the_targets_endpoint_with_the_callers_path() {
        let served = format!(
            "https://{}/_aws/execute-api/abc1230000/live",
            local_authority()
        );
        // (case, the path at the target, the client's query, the address the forward is made
        // at)
        //
        // The rows differ along what the rule generalises over: the path at the target
        // (a child, a deeper one, the target's own root) and whether the caller sent a query.
        let rows: Vec<(&str, &str, Option<&str>, String)> = vec![
            ("a path at the target", "/echo", None, format!("{served}/echo")),
            ("a deeper path", "/a/b", None, format!("{served}/a/b")),
            ("the target's own root", "/", None, served.clone()),
            (
                "a query the caller sent",
                "/echo",
                Some("page=2&size=10"),
                format!("{served}/echo?page=2&size=10"),
            ),
        ];
        for (case, at_target, query, expected) in rows {
            let actual = forwarded_url(&target(&served, &[], false), at_target, query);
            assert_eq!(
                actual.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the forward at {expected:?}, got {actual:?}"
            );
        }
        // An endpoint this emulator neither publishes nor serves is reached by nothing.
        for (case, endpoint) in [
            ("a host on the operator's network", "https://inventory.internal/api"),
            ("a private address", "https://10.0.0.7/api"),
            ("a scheme the member does not admit", "http://127.0.0.1:9297/api"),
        ] {
            let actual = forwarded_url(&target(endpoint, &[], false), "/echo", None);
            assert_eq!(
                actual, None,
                "case {case:?}: expected {endpoint:?} to be reached by nothing, got {actual:?}"
            );
        }
    }

    /// RULE: the gateway always appends the target's static query parameters to the outbound
    /// URL, and a name the client also supplied is the client's unless the target's conflict
    /// resolution retains the configured value.
    #[test]
    fn static_query_parameters_are_appended_under_the_configured_precedence() {
        // (case, the statics, whether the configured value is retained, the client's query,
        // the query the forward carries)
        //
        // The rows differ along what the rule generalises over: whether a static name
        // collides with the client's, which side the configuration gives precedence to, how
        // many statics there are, and whether the client sent a query at all.
        /// One row: the case, the static query parameters the target is configured with,
        /// whether the configured value is retained over a colliding client one, the query
        /// the client sent, and the query the forward carries.
        type QueryRow = (
            &'static str,
            &'static [(&'static str, &'static str)],
            bool,
            Option<&'static str>,
            &'static str,
        );
        let rows: Vec<QueryRow> = vec![
            ("no static at all", &[], false, Some("page=2"), "page=2"),
            ("a static the client does not send", &[("tenant", "acme")], false, Some("page=2"), "page=2&tenant=acme"),
            ("a static and no client query", &[("tenant", "acme")], false, None, "tenant=acme"),
            ("two statics", &[("tenant", "acme"), ("zone", "eu")], false, None, "tenant=acme&zone=eu"),
            ("a colliding name, client precedence", &[("tenant", "acme")], false, Some("tenant=other"), "tenant=other"),
            ("a colliding name, static precedence", &[("tenant", "acme")], true, Some("tenant=other"), "tenant=acme"),
            (
                "a colliding name beside one the client keeps, static precedence",
                &[("tenant", "acme")],
                true,
                Some("page=2&tenant=other"),
                "page=2&tenant=acme",
            ),
            ("a value needing encoding", &[("tenant", "a&b")], false, None, "tenant=a%26b"),
        ];
        for (case, statics, static_overrides_client, client_query, expected) in rows {
            let actual = forwarded_query(
                &target("https://127.0.0.1:9297/x", statics, static_overrides_client),
                None,
                client_query,
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the query {expected:?}, got {actual:?}"
            );
        }
    }

    /// An authority on a socket of this process, which is the form every plane this emulator
    /// serves publishes for a client to dial.
    fn local_authority() -> String {
        "127.0.0.1:9297".to_string()
    }
}
