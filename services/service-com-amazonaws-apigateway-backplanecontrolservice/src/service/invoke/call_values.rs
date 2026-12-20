// SPDX-License-Identifier: CC0-1.0

//! The VALUES OF ONE CALL this data plane resolves off the request and the records it
//! matched: the `$context` map every template, log record and proxy event of the call reads
//! ([`call_context`]), the `$context.identity` members naming who called, the path the api's
//! own endpoint carries, the address the request came from and the instants the call is
//! reported at.
//!
//! One concern, in one place: the parent module resolves and serves a call, and this is where
//! the values that DESCRIBE it are read, so the record a stage logs, the template an
//! integration renders and the event a function is handed cannot name one call three ways.

use super::*;

/// WHICH records of the api a request resolved to, as the values of the call name them: the
/// api and the stage that answered it, the deployed route it matched, and the path the client
/// asked for.
///
/// One argument rather than five, because they travel together: the two readers of a call's own
/// values — the serving and the record a stage logs afterwards — resolve the same five and
/// cannot hand them over in two shapes.
pub(super) struct Routed<'a> {
    /// The api that answered the call.
    pub api_id: &'a str,
    /// The stage within it.
    pub stage: &'a str,
    /// The TEMPLATE the deployment matched, which `$context.resourcePath` names — a method
    /// deployed on `/pets/{petId}` carries that spelling whichever pet a request addressed.
    pub resource_path: &'a str,
    /// The `Resource` that path matched, which `$context.resourceId` names: "the identifier
    /// that API Gateway assigns to your resource", which is the very id `CreateResource`
    /// reported for it and the id the `Resource` goes on being addressed by however it is
    /// later renamed or reparented. EMPTY for a call that matched no resource of the
    /// deployment, which carries no resource to name.
    pub resource_id: &'a str,
    /// The path WITHIN the api the CLIENT addressed, which `$context.path` names together
    /// with the stage ([`stage_qualified_path`]) — it differs from the template for a
    /// parameterised resource, and only this is what was asked for.
    pub request_path: &'a str,
    /// The ENDPOINT the request was ADDRESSED TO, as the call reports it
    /// ([`AddressedEndpoint`]).
    pub endpoint: &'a AddressedEndpoint,
}

/// The ENDPOINT a request was ADDRESSED TO, as the values of the call name it: the host of
/// that endpoint and the path the client asked for AT it.
///
/// A request reaches an api through one of several endpoints — the api's own
/// `execute-api` endpoint, an interface VPC endpoint's own DNS name, or a CUSTOM DOMAIN NAME a
/// caller put in front of it — and `$context.domainName` is "the full domain name used to
/// invoke the API", so the values a call reports about where it arrived are that endpoint's.
/// ONE reading of it, so the record a stage logs, the template an integration renders and the
/// event a function is handed cannot name one call's endpoint three ways.
pub(super) struct AddressedEndpoint {
    /// The host of that endpoint, which `$context.domainName` reports and
    /// `$context.domainPrefix` is the first label of.
    pub host: String,
    /// The path the client asked for at it, for an endpoint whose own path space is not the
    /// api's — a custom domain name, whose statements name the stage so no client of one
    /// spells it — and `None` where the stage-qualified path within the api IS the path asked
    /// for ([`addressed_path`]).
    pub path: Option<String>,
}

/// What `resolved` says about the endpoint `req` was addressed to ([`AddressedEndpoint`]).
///
/// The host is the CUSTOM DOMAIN NAME for a request that arrived on one — the record's own
/// name, which is the name a client of it addresses whichever published address it dialled,
/// since the api and the stage are read out of that record rather than out of the request — and
/// the host the client ADDRESSED otherwise, which is the same reading API Gateway V2 takes of
/// the api's own endpoint
/// (`service-com-amazonaws-apigatewayv2-apigatewayv2/src/service/invoke.rs`'s `endpoint_host`).
/// Any PORT is removed: `domainName` is "the domain name" the request was made to, which a
/// port belongs to the transport of rather than to the name. A request that states no host at
/// all was made to the api's own endpoint, which is reported under the host AWS gives one
/// ([`announced_address::execute_api_host`]), composed from the record's own id and Region.
pub(super) fn addressed_endpoint(
    resolved: &Resolved<'_, '_>,
    req: &RtRequest,
) -> AddressedEndpoint {
    let host = resolved
        .custom_domain
        .map(str::to_string)
        .or_else(|| request_host_of(req))
        .map(|host| ::service_common::data_plane_addressing::host_only(&host).to_string())
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| {
            announced_address::execute_api_host(&resolved.api.id, resolved.api.arn_region())
        });
    AddressedEndpoint {
        host,
        path: resolved.custom_domain_path.map(str::to_string),
    }
}

/// The `$context` values of this call, keyed by the member path a mapping template writes.
///
/// Only what the api's own records and the request itself say about the call: which api and
/// stage answered it, the method it reached, the path it arrived at, WHICH REQUEST it is and
/// WHEN it arrived, the account the api belongs to, the endpoint it was addressed on and the
/// address it came from. A member no value here names is a reference the template is not
/// rendered from at all.
///
/// `ids` are the ids this call is named by ([`CallIds`]): `$context.requestId` is the one the
/// response is reported under, so a mapping template and the header a client reads the id off
/// name ONE request, and `$context.extendedRequestId` is "the same request's id under the
/// member API Gateway reports it in" (`crate::ops::update_stage` holds that reading for an
/// access-log format) — the one the endpoint minted, which nothing the request carried
/// decides. The instants are `now`'s, in the units each member documents: `requestTime` in
/// the Common Log Format the access log writes it in and `requestTimeEpoch` in milliseconds.
///
/// `routed` is WHICH records the request resolved to ([`Routed`]), each named by the member it
/// fills: a call that matched no resource of the deployment carries no `resourceId` member at
/// all rather than carrying it empty — a reference to it then resolves nothing, exactly as a
/// reference to any other member the call has no value for does.
///
/// What the method's AUTHORIZATION published is added by the caller, once the authorizer has
/// decided: a user pool's claims under `authorizer.claims.<name>` (the member path a
/// template reads a signed-in user by, `$context.authorizer.claims.sub`) and a custom
/// authorizer's own values under `authorizer.<key>`. A method whose authorization publishes
/// none adds no member, so such a reference stays unrendered.
///
/// `httpMethod` is the verb the CLIENT SENT, read off the request here rather than taken
/// from the method that serves it: "the HTTP method used" is a value of the call, and the
/// verbs it may be are the HTTP methods a request can carry. The [`ANY_METHOD`] catch-all is
/// not one of them — it is the name a method is CONFIGURED under, the stand-in for every verb
/// (the same reading [`http_integration`] applies to an integration's own `httpMethod`) — so
/// a request served by it renders its own verb, exactly as one served by a method of that
/// verb does.
pub(super) fn call_context(
    routed: &Routed<'_>,
    req: &RtRequest,
    ids: &CallIds,
    now: SystemTime,
) -> BTreeMap<String, String> {
    let Routed {
        api_id,
        stage,
        resource_path,
        resource_id,
        request_path,
        endpoint,
    } = *routed;
    let mut context: BTreeMap<String, String> = [
        ("apiId", api_id.to_string()),
        ("stage", stage.to_string()),
        ("httpMethod", wire_verb(req.method())),
        ("resourcePath", resource_path.to_string()),
        ("path", addressed_path(stage, request_path, endpoint.path.as_deref())),
        ("accountId", ::engine::emulator_account_id().to_string()),
        ("requestId", ids.request_id.clone()),
        ("extendedRequestId", ids.extended_request_id.clone()),
        ("requestTimeEpoch", epoch_millis(now).to_string()),
        ("identity.sourceIp", source_address()),
        // "The request protocol, for example, HTTP/1.1" (`$context.protocol`): every
        // request this data plane is handed arrives over the emulator's own HTTP/1.1
        // front door, which is the protocol version a client sends it with.
        (PROTOCOL_MEMBER, HTTP_PROTOCOL.to_string()),
    ]
    .into_iter()
    .map(|(member, value)| (member.to_string(), value))
    .collect();
    if !resource_id.is_empty() {
        context.insert(RESOURCE_ID_MEMBER.to_string(), resource_id.to_string());
    }
    if let Some(stated) = common_log_time(now) {
        context.insert("requestTime".to_string(), stated);
    }
    // WHERE this call arrived: the endpoint it was addressed to, whose first label is the
    // prefix API Gateway reports beside the whole name.
    if let Some((prefix, _)) = endpoint.host.split_once('.') {
        context.insert("domainPrefix".to_string(), prefix.to_string());
    }
    context.insert("domainName".to_string(), endpoint.host.clone());
    if let Some(agent) = req.headers().get(USER_AGENT_HEADER) {
        context.insert("identity.userAgent".to_string(), agent.to_string());
    }
    context
}

/// The `$context` member the `Resource` a call matched is named by: "the identifier that API
/// Gateway assigns to your resource" (`$context.resourceId`).
///
/// `pub(crate)` because a PROXY integration's event reports the same id as its
/// `requestContext.resourceId` ([`lambda_proxy`]), a stage's access log renders it from this
/// same map, and a SIMULATED call through `TestInvokeMethod` names the resource the caller
/// addressed by it: one reading of which resource answered, under one member name.
pub(crate) const RESOURCE_ID_MEMBER: &str = "resourceId";

/// The `$context` member path prefix of every value that says WHO made a call — the address
/// it came from, the user agent it declared, and the principal its authorization
/// authenticated ([`authenticated_identity`]).
///
/// `pub(super)` because a PROXY integration's event reports that whole namespace as its
/// `requestContext.identity` ([`lambda_proxy`]): one reading of who called, so the event the
/// function is handed, the template the integration renders and the record the stage logs
/// cannot name one caller three ways.
pub(crate) const IDENTITY_MEMBER_PREFIX: &str = "identity.";

/// The `$context.identity` members that name the PRINCIPAL a method's authorization
/// authenticated for a call, keyed by the member path a reference reads each by.
///
/// `$context.identity.accessKey` is "the AWS access key associated with the request",
/// `accountId` "the AWS account ID associated with the request", `caller` "the principal
/// identifier of the caller making the request", `user` "the principal identifier of the user
/// making the request" and `userArn` "the Amazon Resource Name (ARN) of the effective user of
/// the request" — all of them facts about the credential the request SIGNED with, so each is
/// read off the principal that credential speaks for
/// ([`execute_api_authorization::AuthenticatedCaller`]) and off nothing else. API Gateway
/// authenticates such a principal for an `AWS_IAM` method and for no other
/// `authorizationType`, so a call it authenticated nobody for carries none of these members
/// at all rather than carrying them empty.
///
/// What is reported of the credential is its access key ID — the identifier AWS names in this
/// very member, which authenticates nothing on its own. The secret the request signed with,
/// the session token it presented and the signature it computed are reported nowhere: the
/// headers they travel in stay withheld from an integration's event and from a
/// passed-through request ([`lambda_proxy`]).
pub(super) fn authenticated_identity(
    authenticated: execute_api_authorization::AuthenticatedCaller,
) -> BTreeMap<String, String> {
    let member = |name: &str| format!("{IDENTITY_MEMBER_PREFIX}{name}");
    BTreeMap::from([
        (member("accessKey"), authenticated.access_key),
        (member("accountId"), authenticated.account_id),
        (member("caller"), authenticated.principal_id.clone()),
        (member("user"), authenticated.principal_id),
        (member("userArn"), authenticated.arn),
    ])
}

/// The path the api's OWN endpoint carries for a call of `stage` that addressed
/// `request_path` within the api: the stage segment and then that path.
///
/// `$context.path` is "the request path" — "for a non-proxy request URL of
/// `https://{rest-api-id}.execute-api.{region}.amazonaws.com/{stage-name}/root/child`, the
/// `$context.path` value is `/{stage-name}/root/child`" — so it is the path the api is
/// reached at, which carries the stage and NOTHING of the endpoint a client happened to
/// reach this emulator by: the addressings this plane is claimed under
/// ([`resolve`]) name the api in the host or ahead of the stage in the path, and neither is
/// part of the path the api serves. A client that cannot resolve the api's own invoke host
/// therefore reads the same value as one that can. A call that arrived on a CUSTOM DOMAIN
/// NAME reached another endpoint, whose own path is what it reports ([`addressed_path`]).
///
/// `pub(super)` because a PROXY integration's event reports that same path under
/// `requestContext.path` ([`lambda_proxy`]) — one reading, so the record a stage logs and the
/// event its function is handed cannot name one request's path two ways.
///
/// `request_path` is the api-relative path as this plane's ONE reader of an invoke path
/// resolved it ([`split_stage`]), which drops empty segments: a target spelled `/{stage}//x`
/// or `/{stage}/x/` names the same resource of the deployment as `/{stage}/x`, and this
/// emulator reports that resolved path rather than keeping each spelling of it — AWS
/// documents the value for the plain form only.
pub(crate) fn stage_qualified_path(stage: &str, request_path: &str) -> String {
    format!("/{stage}{request_path}")
}

/// The path THIS CALL reports as its own, which `$context.path` names: the path the CLIENT
/// ASKED FOR at the endpoint it reached.
///
/// On the api's OWN endpoint that is the stage and then the resource path
/// ([`stage_qualified_path`]), the form `$context.path` is documented for. On a CUSTOM DOMAIN
/// NAME it is `addressed` — the path the client sent to that domain — because a client of one
/// addresses the domain and not the api: which api and stage serve it are read out of the
/// record's own statements ([`custom_domain_arrival`]), so a client never spells the stage and
/// the path it asked for carries whatever base path a statement matched on and nothing more.
///
/// `pub(super)` for the same reason [`stage_qualified_path`] is reached from beyond this
/// module: a PROXY integration's event reports this same path as its `requestContext.path`
/// ([`lambda_proxy`]), so the record a stage logs, the template an integration renders and the
/// event a function is handed cannot name one request's path three ways.
pub(super) fn addressed_path(
    stage: &str,
    request_path: &str,
    addressed: Option<&str>,
) -> String {
    match addressed {
        Some(addressed) => addressed.to_string(),
        None => stage_qualified_path(stage, request_path),
    }
}

/// The request header the caller's user agent travels in, which `$context.identity.userAgent`
/// reports.
pub(super) const USER_AGENT_HEADER: &str = "user-agent";

/// The protocol version `$context.protocol` reports: "the request protocol, for example,
/// HTTP/1.1", which is the version the emulator's own front door serves a request over.
pub(super) const HTTP_PROTOCOL: &str = "HTTP/1.1";

/// The `$context` member that protocol is reported under.
///
/// `pub(super)` because a PROXY integration's event reports the same value as its
/// `requestContext.protocol` ([`lambda_proxy`]): one reading of what the request arrived
/// over, so the record a stage logs and the event its function is handed cannot name one
/// request's protocol two ways.
pub(crate) const PROTOCOL_MEMBER: &str = "protocol";

/// The address a request that crossed no socket from a remote peer came from: this
/// emulator is reached in process or over the loopback interface, so that is where such a
/// request arrived from.
pub(super) const LOOPBACK_SOURCE_ADDRESS: &str = "127.0.0.1";

/// The address this call came from, as `$context.identity.sourceIp` reports it ("the source
/// IP address of the TCP connection making the request").
///
/// The CONNECTION's own address, which for every request this plane serves is the loopback
/// it was dispatched over: such a request crossed no socket from a remote peer, so there is
/// no other address to report and none is invented. An address a client states in a
/// forwarded-for header is NOT it — that header is what the client CLAIMS about where it
/// came from, so reading it here would let any caller choose the address its own call is
/// judged by, both in the `aws:SourceIp` condition of the api's resource policy and in
/// every record that reports where the call came from.
///
/// `pub(crate)` because a PROXY integration's event reports the same address under the same
/// rule ([`lambda_proxy::identity`]) — one rule, one place.
pub(crate) fn source_address() -> String {
    LOOPBACK_SOURCE_ADDRESS.to_string()
}

/// The instant `at` in the Common Log Format API Gateway reports `requestTime` in
/// (`dd/Mon/yyyy:HH:mm:ss +0000`), built from the one HTTP-date rendering this tree has, so
/// there is no second calendar here.
pub(super) fn common_log_time(at: SystemTime) -> Option<String> {
    // The HTTP date is `Wed, 21 Oct 2015 07:28:00 GMT`: the same fields, in the same units.
    let http_date = ::aws_smithy_types::DateTime::from(at)
        .fmt(::aws_smithy_types::date_time::Format::HttpDate)
        .ok()?;
    let (_weekday, rest) = http_date.split_once(", ")?;
    let mut fields = rest.split(' ');
    let day = fields.next()?;
    let month = fields.next()?;
    let year = fields.next()?;
    let time = fields.next()?;
    Some(format!("{day}/{month}/{year}:{time} +0000"))
}

/// The instant `at` in milliseconds since the epoch, which is the unit `requestTimeEpoch`
/// reports.
pub(super) fn epoch_millis(at: SystemTime) -> i64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}
