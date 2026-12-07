// SPDX-License-Identifier: CC0-1.0

//! The STATUS CloudWatch Logs answers a request whose credential this account does not hold.
//!
//! WHICH failure an authentication refusal is, and the CODE and SENTENCE a service states it
//! with, are the shared rule's
//! ([`service_common::authentication_refusal`]): a key id that resolved to no credential is the
//! unknown-credential class, under the fixed sentence AWS's credential-resolution stage
//! carries, and this service names that class `UnrecognizedClientException` as every awsJson
//! service does.
//!
//! What the shared rule leaves with the framework is the STATUS: one envelope renders every
//! authentication refusal, and it answers each of them `403`, the status an AUTHORIZATION
//! denial carries (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, which is
//! agent-immutable). CloudWatch Logs answers the unknown-credential class `400` instead — the
//! request is wrong about the credential it presented rather than about what that credential
//! may do — so the status is restated here, for that class alone:
//!
//! * a request that PRESENTED a SigV4 credential the emulator holds no secret for is answered
//!   at [`UNKNOWN_CREDENTIAL_STATUS`], carrying the code and the sentence the shared rule
//!   already stated for it;
//! * a request that presented NO credential at all keeps the answer it has — nothing was
//!   presented, so nothing was unknown — and so does a signature that did not verify under a
//!   credential that DID resolve, which is a fault of the secret half of a known pair rather
//!   than of the key id.
//!
//! WHICH of those a refusal is, the authentication layer already decided and reports as the
//! code it hands the service ([`emulator_server::request_authentication::ACCESS_DENIED`] for a
//! credential it could not resolve), and what the request PRESENTED is read through the tree's
//! one reading of a SigV4 presentation
//! ([`service_common::authentication_refusal::presented_credential`]) — so this wrapper reads
//! no credential, no secret and no state, and nothing of the body it re-stamps.

use ::aws_smithy_runtime_api::http::{
    Request as RtRequest, Response as RtResponse, StatusCode,
};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    ErasedServiceDefinition, OperationRoutingTable, Refused, ServerHttpProtocol, ServiceIdentity,
    WireProtocol,
};

/// The status CloudWatch Logs answers a credential it does not hold with: a client error about
/// the request's own credential, which is what makes an SDK re-resolve its credential chain
/// rather than report a permissions problem.
pub const UNKNOWN_CREDENTIAL_STATUS: u16 = 400;

/// A service's model-derived half with the STATUS of the unknown-credential refusal restated
/// (see the module docs).
///
/// Identity, the routing table, the protocol and every other rendering come from the wrapped
/// definition untouched — nothing model-derived is restated here. Generic over that definition
/// rather than over an engine, so this wrapper names no generated type.
pub struct UnknownCredentialStatus<D> {
    inner: D,
}

impl<D: ErasedServiceDefinition> UnknownCredentialStatus<D> {
    /// Wrap `inner`, answering the unknown-credential class at this service's own status.
    pub fn new(inner: D) -> Self {
        Self { inner }
    }
}

/// Whether `error` is the refusal of a credential this emulator could not resolve, for a
/// request that PRESENTED one — the one class this service answers at another status.
fn is_unknown_credential(error: &ProtocolError, req: &RtRequest) -> bool {
    let reported_unresolved = matches!(
        error,
        ProtocolError::Unauthenticated { code, .. }
            if *code == ::emulator_server::request_authentication::ACCESS_DENIED.code
    );
    reported_unresolved
        && ::service_common::authentication_refusal::presented_credential(req).credential
}

/// `rendered` under `status`, with its body and every header it carries kept exactly as the
/// renderer wrote them: only the status line is this service's to restate.
fn at_status(rendered: RtResponse, status: u16) -> RtResponse {
    let headers: Vec<(String, String)> = rendered
        .headers()
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    let mut restated = RtResponse::new(
        StatusCode::try_from(status).expect("the status is a constant of this module"),
        rendered.into_body(),
    );
    for (name, value) in headers {
        // A header the renderer wrote is a header this response may carry, so the insert
        // cannot fail; a value that somehow could not be carried is dropped rather than
        // answered in a header naming it.
        let _ = restated.headers_mut().try_insert(name, value);
    }
    restated
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for UnknownCredentialStatus<D> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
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
        let unknown_credential = is_unknown_credential(&error, req);
        let rendered = self.inner.refusal_response(error, chosen, req);
        if unknown_credential {
            return at_status(rendered, UNKNOWN_CREDENTIAL_STATUS);
        }
        rendered
    }

    fn wire_protocol(&self, req: &RtRequest) -> WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}
