// SPDX-License-Identifier: CC0-1.0

//! One reading of an ec2Query request's own parameter list, shared by every gate of this
//! front door that needs it.
//!
//! An ec2Query request carries its parameters as an `application/x-www-form-urlencoded` body
//! (and, for a request that sends them in the URI, a query string), so reading them is one
//! walk over both through `form_urlencoded` — the crate that decodes that media type, rather
//! than a split of the bytes. Three readings of this front door need it and each needs a
//! different thing out of it: the resources a request ADDRESSES ([`super::addressed_resources`]),
//! whether it sets the `DryRun` flag ([`super::dry_run`]), and the parameters the audit leg
//! records ([`super::management_events`]). They share the walk so the body/query handling and
//! the bound on it cannot drift between them, and each passes the bound its own concern takes.
//!
//! Beside the walk, the same module answers WHICH of the two presentations states the request's
//! parameter list ([`parameter_list`]) and what that list names — its `Action`
//! ([`named_action`]) and its API `Version` ([`named_version`]) — so the codec of this front
//! door reads a request's parameters from the same place its gates do.

use ::std::borrow::Cow;

use aws_smithy_runtime_api::http::Request as RtRequest;

/// The most parameters a GATE of this front door walks in one request: a bound on the work a
/// request can ask of it — the parse itself and whatever each gate does per parameter — well
/// above the longest list an EC2 request carries (a filter or resource list of a few hundred
/// entries), so no request is read past it.
///
/// The audit leg passes its own, larger bound
/// (`super::audited_documents::MAX_RECORDED_PARAMETERS`): what it reads bounds a RECORD rather
/// than a decision, so the two are stated where each is taken.
pub const MAX_PARAMETERS_READ: usize = 4_096;

/// The `(name, value)` parameters `request` carries, body first and then its query string, at
/// most `most` of them.
///
/// Borrowed from the request throughout: nothing here copies the list, so a gate that reads one
/// parameter pays for one parameter.
pub fn request_parameters(
    request: &RtRequest,
    most: usize,
) -> impl Iterator<Item = (Cow<'_, str>, Cow<'_, str>)> {
    let body = request.body().bytes().unwrap_or_default();
    ::form_urlencoded::parse(body)
        .chain(::form_urlencoded::parse(query_string(request).as_bytes()))
        .take(most)
}

/// The ONE parameter list the request is DECODED from — the bytes the codec of this front door
/// reads an operation's input out of, and the list its `Action` is read from.
///
/// The tree's one reading of WHICH of the two presentations a query request states its list in
/// ([`::service_common::query_wire_form::parameter_list`]): the
/// `application/x-www-form-urlencoded` body it `POST`s, or — for a request that sends its
/// parameters in the URI, which is the form a SigV4 PRESIGNED call of this API takes — its query
/// string. `None` is a body that is not available as bytes at all, which states no parameter
/// list this front door can read: the framework's own reader words that failure
/// ([`::aws_smithy_schema_server::ProtocolError::BodyRead`]).
///
/// The gates above read body AND query together ([`request_parameters`]) because a gate asks
/// WHETHER a value was sent whatever presentation carried it; the codec reads ONE list, because
/// a parameter list is what one request states and the two presentations are two ways of
/// stating it rather than two lists to merge.
#[must_use]
pub fn parameter_list(request: &RtRequest) -> Option<&[u8]> {
    ::service_common::query_wire_form::parameter_list(request)
}

/// The ACTION the request's parameter list names — the routing key of this protocol — as the
/// raw slice that list carries it as, or `None` when the list names none.
///
/// Raw rather than decoded, exactly as the framework's own reader of a form body answers it
/// (`vendor/smithy-schema-server/src/query.rs`): an operation name is an ASCII identifier that
/// needs no percent-encoding, so the raw slice equals the decoded value, a borrow is what the
/// protocol's routing key is, and one request cannot route two ways because this front door and
/// the framework read its action differently.
#[must_use]
pub fn named_action(request: &RtRequest) -> Option<&str> {
    let text = ::std::str::from_utf8(parameter_list(request)?).ok()?;
    text.split('&')
        .find_map(|pair| pair.strip_prefix(ACTION_PARAMETER_PREFIX))
}

/// The parameter an ec2Query request names its operation in, as a list states it.
const ACTION_PARAMETER_PREFIX: &str = "Action=";

/// The API version the request states, decoded, or `None` when it states none.
///
/// Read through the shared reading of a stated parameter
/// ([`::service_common::query_wire_form::stated_parameter`]), which is what the shared rule for
/// WHICH API a request states reads it with, so the two cannot disagree about the version one
/// request stated.
#[must_use]
pub fn named_version(request: &RtRequest) -> Option<String> {
    ::service_common::query_wire_form::stated_parameter(
        request,
        ::service_common::query_wire_form::VERSION_PARAMETER,
    )
}

/// The request's own query string, without the `?` that introduces it, or the empty string for
/// a request whose URI carries none.
fn query_string(request: &RtRequest) -> &str {
    request
        .uri()
        .split_once('?')
        .map_or("", |(_, query)| query)
}
