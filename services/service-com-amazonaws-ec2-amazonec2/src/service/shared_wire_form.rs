// SPDX-License-Identifier: CC0-1.0

//! The AWS Query wire form every query API shares, which this front door CLAIMS — and the
//! request of ANOTHER API that claim brings it.
//!
//! An AWS Query API request is a `POST` of a form-encoded body to the root path, and that form
//! is the whole of what identifies some of those requests: a call presenting no SigV4 credential
//! carries no credential scope to name a service by, and a client pointed at this emulator
//! reaches it on an ADDRESS, which names no service either. This service claims that form
//! ([`Service::can_handle`](smithy_server_runtime::Service::can_handle)), because without the
//! claim a conforming call of this API reaches no service here at all.
//!
//! Claiming a SHARED form means claiming requests of other APIs too, and the router then keeps
//! the claimants that name an OPERATION for the request — which it reads from each claimant's
//! own model. Two AWS Query APIs publish actions of the same NAME (`DescribeSnapshots` is one
//! this model and Amazon ElastiCache's both have), so a model-derived answer alone cannot tell
//! one API's request from the other's, and a request naming no service at all would be claimed
//! by two services that both model its action.
//!
//! What tells them apart is what such a request STATES: the `Version` parameter every AWS Query
//! API request carries names the API it is for, and for an action more than one emulated query
//! API publishes with no version stated, the shared catalog of those names records which API
//! such a request is read as. So a request that names no service, names an action and states
//! another API that way is a request of ANOTHER API ([`states_another_api`], this service's own
//! reading of the tree's one rule
//! [`::service_common::query_wire_form::states_another_query_api`]) — and this service answers
//! the router that such a request names none of its protocols
//! ([`SharedWireFormDefinition::wire_protocol`]), which is how the arbitration leaves it with
//! the API it states. Every claimant of the shared form asks that same rule, so exactly one of
//! them keeps any one request. A request that states THIS API, or states no API and names an
//! action only this one publishes — where this model's routing table then decides — is this
//! service's as before.
//!
//! Nothing here reads a credential, a secret or any state: one request is read for the API it
//! states, and nothing it carries is echoed anywhere.

use super::*;

/// Whether `req` states an AWS Query API that is NOT this one.
///
/// The tree's one reading of that question
/// ([`::service_common::query_wire_form::states_another_query_api`]), asked for this service's
/// own names: a request that names no service in any routing signal, names an action, and states
/// — by its `Version`, or for an action more than one emulated query API publishes by that
/// catalog — an API that is not this one. Every claimant of the shared form asks it the same
/// way, so exactly one of them keeps any one request.
pub fn states_another_api(req: &RtRequest) -> bool {
    ::service_common::query_wire_form::states_another_query_api(req, SIGNING_NAME, API_VERSION)
}

/// The SigV4 signing name of this service, as the shared rule above names an API by. It is the
/// name the model's `aws.auth#sigv4` trait states, which the generated identity carries
/// (`definition().identity().signing_name()`); the rule is asked where no definition is in hand,
/// so it is named here beside the version.
const SIGNING_NAME: &str = "ec2";

/// This service's model-derived half, answering that a request of ANOTHER AWS Query API names
/// none of this service's protocols (see the module docs).
///
/// Identity, the routing table, every rendering and the protocol of every request that IS this
/// service's come from the wrapped definition untouched — nothing model-derived is restated
/// here. Generic over that definition rather than over an engine, so this module names no
/// generated type.
#[derive(Debug)]
pub struct SharedWireFormDefinition<D> {
    inner: D,
}

impl<D: ::smithy_server_runtime::ErasedServiceDefinition> SharedWireFormDefinition<D> {
    /// Wrap `inner`, leaving a request of another AWS Query API to the API it states.
    pub fn new(inner: D) -> Self {
        Self { inner }
    }
}

impl<D: ::smithy_server_runtime::ErasedServiceDefinition>
    ::smithy_server_runtime::ErasedServiceDefinition for SharedWireFormDefinition<D>
{
    fn identity(&self) -> &::smithy_server_runtime::ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn smithy_server_runtime::ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &::smithy_server_runtime::OperationRoutingTable {
        self.inner.routing_table()
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        self.inner.routing_error_response(req)
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        self.inner.framework_error_response(error, req)
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        self.inner.refusal_response(error, chosen, req)
    }

    /// The protocol `req` is served in — and, for a request of ANOTHER AWS Query API, the answer
    /// that it names none of this service's protocols.
    ///
    /// That answer is what the router's arbitration between several claimants of the shared wire
    /// form reads first, so a request another API states is not counted as one this service
    /// serves (see the module docs). It is read for a request this service SERVES too, where
    /// `states_another_api` is false by construction: this service names an operation only for a
    /// request that does not state another API
    /// ([`Service::override_operation`](smithy_server_runtime::Service::override_operation)), so
    /// no request it serves is ever told its protocol is unrecognised.
    fn wire_protocol(&self, req: &RtRequest) -> ::smithy_server_runtime::WireProtocol<'_> {
        if states_another_api(req) {
            return ::smithy_server_runtime::WireProtocol::unrecognised();
        }
        self.inner.wire_protocol(req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One request in the shared wire form: a `POST /` of `parameters` to `host`, with the
    /// `Authorization` header `header` when it carries one.
    fn posted(host: &str, header: Option<&str>, parameters: &[(&str, &str)]) -> RtRequest {
        let body = parameters
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<String>>()
            .join("&");
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", host)
            .header("content-type", "application/x-www-form-urlencoded");
        if let Some(header) = header {
            request = request.header("authorization", header);
        }
        let request = request
            .body(::aws_smithy_types::body::SdkBody::from(body))
            .expect("a well-formed request");
        RtRequest::try_from(request).expect("a request the runtime API accepts")
    }

    /// RULE: a request that names no service and states another API's version is that API's;
    /// one that names this endpoint, names no action, or states this API's version or none at
    /// all, is this service's.
    ///
    /// The rows span what the rule generalises over: which version is stated, whether an action
    /// is named, whether the action is one both APIs publish, and which signal names a service
    /// (none, this endpoint's host, this service's credential scope).
    #[test]
    fn a_request_of_another_query_api_is_left_to_the_api_it_states() {
        let address = "127.0.0.1:9297";
        let endpoint = "ec2.us-west-2.amazonaws.com";
        let scope = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/ec2/\
                     aws4_request, SignedHeaders=host, Signature=00";
        // One row: how the request is addressed, what it presents, the parameters it states,
        // and whether those parameters state an API that is not this one.
        struct Row<'r> {
            case: &'static str,
            host: &'r str,
            header: Option<&'r str>,
            parameters: Vec<(&'r str, &'r str)>,
            states_another_api: bool,
        }
        let rows: Vec<Row<'_>> = vec![
            Row {
                case: "another API's version on an action both APIs publish",
                host: address,
                header: None,
                parameters: vec![("Action", "DescribeSnapshots"), ("Version", "2015-02-02")],
                states_another_api: true,
            },
            Row {
                case: "another API's version on an action this model does not have",
                host: address,
                header: None,
                parameters: vec![("Action", "DescribeCacheClusters"), ("Version", "2015-02-02")],
                states_another_api: true,
            },
            Row {
                case: "an action BOTH APIs publish, under THIS API's own version, which is this \
                       service's request",
                host: address,
                header: None,
                parameters: vec![("Action", "DescribeSnapshots"), ("Version", API_VERSION)],
                states_another_api: false,
            },
            Row {
                case: "no version at all, where the action is all the request states",
                host: address,
                header: None,
                parameters: vec![("Action", "DescribeSecurityGroups")],
                states_another_api: false,
            },
            Row {
                case: "an action BOTH APIs publish with NO version, which the shared catalog \
                       reads as this API's",
                host: address,
                header: None,
                parameters: vec![("Action", "DescribeSnapshots")],
                states_another_api: false,
            },
            Row {
                case: "no action at all, which is no call of a query API",
                host: address,
                header: None,
                parameters: vec![("Version", "2015-02-02")],
                states_another_api: false,
            },
            Row {
                case: "another API's version, on a request that reached THIS endpoint's host",
                host: endpoint,
                header: None,
                parameters: vec![("Action", "DescribeSnapshots"), ("Version", "2015-02-02")],
                states_another_api: false,
            },
            Row {
                case: "another API's version, on a request whose credential scope names this \
                       service",
                host: address,
                header: Some(scope),
                parameters: vec![("Action", "DescribeSnapshots"), ("Version", "2015-02-02")],
                states_another_api: false,
            },
            Row {
                case: "an empty version, which states no API, so the action is all the request \
                       states",
                host: address,
                header: None,
                parameters: vec![("Action", "DescribeSecurityGroups"), ("Version", "")],
                states_another_api: false,
            },
        ];
        for row in &rows {
            let Row {
                case,
                host,
                header,
                parameters,
                states_another_api: expected,
            } = row;
            let actual = states_another_api(&posted(host, *header, parameters));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the request to state another API == {expected}, got \
                 {actual}"
            );
        }
    }
}
