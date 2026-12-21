// SPDX-License-Identifier: CC0-1.0

//! The answer this front door gives a request that presents NO credential at all.
//!
//! The emulator verifies every signature and a service never checks one itself, so what reaches
//! a service here is ONE structural verdict — authentication refused the caller — carrying the
//! generic code the layer names it with. That code is an AUTHORIZATION denial, and the status
//! the framework's renderers give the verdict is the `403` an authorization denial carries;
//! neither is what this API answers a call that presented nothing.
//!
//! This API is an AWS Query API, whose caller's credential is a PARAMETER of the request as far
//! as its front door is concerned, so a call that presents none is refused for the parameter it
//! did not carry: HTTP 400, the missing-parameter code, and the sentence naming the credential
//! parameter ([`MISSING_CREDENTIAL_CODE`], [`MISSING_CREDENTIAL_MESSAGE`]) — recorded behaviour,
//! since this model declares no error shape at all (`smithy_query(query="operation", …)`
//! reports `errors: []` for every operation of it). The shared rule for that class states the
//! split the emulator's layer cannot make — a request that presented NOTHING is the
//! missing-credential class and never the unknown-credential one — and leaves the class's words
//! and status to the service whose front door answers it
//! (`service_common::authentication_refusal`, whose `missing_credential` this service names
//! none of because it answers that class here, at its own status).
//!
//! Why it is answered here rather than through
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal): that seam
//! chooses a refusal's CODE and SENTENCE, while the status and the envelope stay with the
//! protocol that owns them — and the status is part of what this class answers. The one seam
//! handed the whole verdict and asked for the whole response is the service's own definition
//! ([`ErasedServiceDefinition::refusal_response`]), so [`UnsignedRequestDefinition`] wraps the
//! generated definition there.
//!
//! Every OTHER authentication verdict — a credential that WAS presented and did not resolve, a
//! signature that did not verify — keeps the code, the sentence and the status the layer and the
//! framework's own ec2Query renderer give it, and gains only what every other error of this
//! service carries: the media type EC2 declares and the `<RequestID>` its error envelope closes
//! with ([`super::super::stamp_envelope`]). That is the one framework response this service's
//! protocol seam cannot reach, which is why it is finished here.
//!
//! Nothing here reads a credential, a secret or any state, and nothing the caller sent is echoed
//! back: the request is read only for WHICH presentation it carries, and the sentence is fixed
//! text.

use super::*;

/// The code EC2 answers a call that presents no credential at all — a call missing the
/// parameter its front door reads a caller's credential from. Recorded behaviour: the API
/// declares no error shapes, so the answer is a CODE.
pub const MISSING_CREDENTIAL_CODE: &str = "MissingParameter";

/// The sentence EC2 states for that class, naming the parameter the request must carry. Fixed
/// text with no variable part, so nothing a caller sent reaches the answer.
pub const MISSING_CREDENTIAL_MESSAGE: &str =
    "The request must contain the parameter AWSAccessKeyId";

/// The status EC2 answers it with: a request missing a parameter is a client fault, which is
/// the `400` every other refusal of a parameter on this wire carries.
pub const MISSING_CREDENTIAL_STATUS: u16 = 400;

/// Whether `req` presents NO SigV4 credential at all — neither of SigV4's two presentations.
///
/// The tree's one reading of that question, asked of the same request the layer judged
/// (`service_common::authentication_refusal::presented_credential`), so the seam that answers
/// this class and the shared rule that names it cannot disagree about what a request offered.
fn presents_no_credential(req: &RtRequest) -> bool {
    !::service_common::authentication_refusal::presented_credential(req).credential
}

/// EC2's answer to a call that presented no credential: the missing-parameter refusal above, in
/// this service's own error envelope.
///
/// Rendered through the framework's ec2Query error body, the same document every other refusal
/// of this service is stated in, and finished with this service's envelope
/// ([`super::super::stamp_envelope`]) so it carries the media type EC2 declares and the
/// `<RequestID>` the envelope closes with.
fn missing_credential_response() -> RtResponse {
    let body = ::aws_smithy_schema_server::query_error_body(
        true,
        MISSING_CREDENTIAL_CODE,
        MISSING_CREDENTIAL_MESSAGE,
    );
    let mut response = RtResponse::new(
        ::aws_smithy_runtime_api::http::StatusCode::try_from(MISSING_CREDENTIAL_STATUS)
            .expect("the status is a valid constant"),
        ::aws_smithy_types::body::SdkBody::from(body),
    );
    stamp_envelope(&mut response);
    response
}

/// This service's model-derived half, with the refusal of a call that presented NO credential
/// stated as EC2 states it and every other authentication refusal finished with this service's
/// envelope (see the module docs).
///
/// Identity, the routing table, the protocol and every other rendering come from the wrapped
/// definition untouched — nothing model-derived is restated here. Generic over that definition
/// rather than over an engine, so this module names no generated type.
#[derive(Debug)]
pub struct UnsignedRequestDefinition<D> {
    inner: D,
}

impl<D: ::smithy_server_runtime::ErasedServiceDefinition> UnsignedRequestDefinition<D> {
    /// Wrap `inner`, answering a call that presents no credential as this API answers one.
    pub fn new(inner: D) -> Self {
        Self { inner }
    }
}

impl<D: ::smithy_server_runtime::ErasedServiceDefinition>
    ::smithy_server_runtime::ErasedServiceDefinition for UnsignedRequestDefinition<D>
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
        // Already finished with this service's envelope by
        // [`Service::override_routing_error`], the seam the router asks first, which takes this
        // rendering and stamps it: left with the wrapped definition so the stamp stays in the
        // one place that applies it.
        self.inner.routing_error_response(req)
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        // The same: answered by [`Service::override_framework_error`] ahead of this renderer.
        self.inner.framework_error_response(error, req)
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        if matches!(error, ProtocolError::Unauthenticated { .. }) && presents_no_credential(req) {
            return missing_credential_response();
        }
        let mut response = self.inner.refusal_response(error, chosen, req);
        stamp_envelope(&mut response);
        response
    }

    fn wire_protocol(&self, req: &RtRequest) -> ::smithy_server_runtime::WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One call of this API: a `POST /` of a parameter list, with the `Authorization` header
    /// `header` when it carries one and the query string `query` when its URI carries one.
    fn call(header: Option<&str>, query: Option<&str>) -> RtRequest {
        let target = match query {
            Some(query) => format!("/?{query}"),
            None => "/".to_string(),
        };
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri(target)
            .header("host", "ec2.us-west-2.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded");
        if let Some(header) = header {
            request = request.header("authorization", header);
        }
        let request = request
            .body(::aws_smithy_types::body::SdkBody::from(
                "Action=DescribeSecurityGroups&Version=2016-11-15",
            ))
            .expect("a well-formed request");
        RtRequest::try_from(request).expect("a request the runtime API accepts")
    }

    /// The `<Code>`, `<Message>` and `<RequestID>` of an error document, read as a client reads
    /// them.
    fn element(body: &str, name: &str) -> Option<String> {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let start = body.find(&open)? + open.len();
        let end = body[start..].find(&close)? + start;
        Some(body[start..end].to_string())
    }

    /// RULE: a call that presents no credential is refused for the credential parameter it did
    /// not carry — HTTP 400 `MissingParameter`, in EC2's own error envelope with its media type
    /// and the request id that envelope closes with — and never in a document a client of this
    /// wire cannot read.
    #[test]
    fn a_call_presenting_no_credential_is_refused_for_the_parameter_it_left_out() {
        let response = missing_credential_response();
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .unwrap_or_default()
            .to_string();
        let body =
            String::from_utf8_lossy(response.body().bytes().unwrap_or_default()).to_string();
        assert_eq!(
            status, MISSING_CREDENTIAL_STATUS,
            "case 'a call presenting nothing': expected HTTP {MISSING_CREDENTIAL_STATUS}, got \
             {status} with {body}"
        );
        assert_eq!(
            content_type, RESPONSE_CONTENT_TYPE,
            "case 'a call presenting nothing': expected {RESPONSE_CONTENT_TYPE:?}, got \
             {content_type:?}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some(MISSING_CREDENTIAL_CODE),
            "case 'a call presenting nothing': expected EC2's own code, got {body}"
        );
        assert_eq!(
            element(&body, "Message").as_deref(),
            Some(MISSING_CREDENTIAL_MESSAGE),
            "case 'a call presenting nothing': expected EC2's own sentence, got {body}"
        );
        assert!(
            element(&body, ERROR_REQUEST_ID_ELEMENT).is_some_and(|id| !id.is_empty()),
            "case 'a call presenting nothing': the refusal names the request it answers, got \
             {body}"
        );
        assert!(
            !body.contains("__type"),
            "case 'a call presenting nothing': this wire is never answered a JSON document, got \
             {body}"
        );
    }

    /// RULE, the other half: WHICH calls that refusal is for — the ones presenting neither of
    /// SigV4's two presentations — so a call that presented a credential the layer refused keeps
    /// the verdict that layer reached about it.
    ///
    /// The rows differ along what the rule generalises over: which presentation carries the
    /// credential (the header a signing client writes, the query a presigned URL carries), how
    /// complete that presentation is, and the forms that present nothing at all (no header, a
    /// header naming another scheme, an empty one, a query of the call's own parameters).
    #[test]
    fn the_refusal_is_for_a_call_that_presents_neither_sigv4_presentation() {
        let scope = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/ec2/\
                     aws4_request, SignedHeaders=host, Signature=00";
        let presigned = "Action=DescribeSecurityGroups&X-Amz-Algorithm=AWS4-HMAC-SHA256&\
                         X-Amz-Credential=AKIDEXAMPLE%2F20260101%2Fus-west-2%2Fec2%2F\
                         aws4_request&X-Amz-Signature=00";
        // (case, the `Authorization` header, the query string, whether the call presents nothing)
        let rows: [(&str, Option<&str>, Option<&str>, bool); 7] = [
            ("a call carrying no credential at all", None, None, true),
            (
                "a call whose query carries only its own parameters",
                None,
                Some("Action=DescribeSecurityGroups&Version=2016-11-15"),
                true,
            ),
            (
                "a header naming another authentication scheme",
                Some("Basic YS1jYWxsZXI6YS1zZWNyZXQ="),
                None,
                true,
            ),
            ("an empty header", Some("   "), None, true),
            ("a header-signed call", Some(scope), None, false),
            ("a presigned call", None, Some(presigned), false),
            (
                "a header naming the signature family and nothing else, which is an incomplete \
                 presentation rather than none",
                Some("AWS4-"),
                None,
                false,
            ),
        ];
        for (case, header, query, expected) in rows {
            let actual = presents_no_credential(&call(header, query));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the call to present no credential == {expected}, got \
                 {actual}"
            );
        }
    }
}
