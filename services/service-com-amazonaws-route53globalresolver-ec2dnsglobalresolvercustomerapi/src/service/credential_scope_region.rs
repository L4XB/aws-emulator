// SPDX-License-Identifier: CC0-1.0

//! The REGION a request's SigV4 credential scope names, and the refusal of a scope naming
//! another one than this endpoint serves.
//!
//! ## The rule this module implements
//!
//! A SigV4 credential scope addresses ONE endpoint: its third field is the Region that endpoint
//! serves, and the signature is computed over that scope, so a scope naming another Region is a
//! signature for a different endpoint whatever secret produced it. Route 53 Global Resolver is a
//! global service served from a SINGLE Region — "you must specify the US East (Ohio) Region to
//! create, update, or otherwise work with Route 53 Global Resolver resources"
//! (`smithy_query(query="doc",shape="CreateGlobalResolver")`, and every other operation of this
//! model repeats it) — so a request scoped to any other Region is refused here, before any
//! operation of this service runs, with HTTP 403, the `InvalidSignatureException` error type and
//! the one fixed sentence AWS words that class with.
//!
//! The rule holds for EVERY operation, reporting or mutating: it is decided from the request's
//! own `Authorization` header, so nothing of the store, the clock or the operation is read.
//!
//! A request carrying no SigV4 credential scope at all states no Region to hold to this
//! endpoint, and is left to the framework's own authentication — which either admits it, for an
//! emulator authenticating nothing, or refuses it as the missing credential it is.
//!
//! ## Why it is an operation rather than a refusal wording
//!
//! For the reason [`super::resource_arn_authorization`] gives: the refusal has to come before
//! the modelled walk, and `Service::override_operation` is the seam that sees a whole request
//! first.

use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The error type AWS reports a credential scope that does not address this endpoint under, so
/// a client branches on the class rather than on the prose. Not a shape of this service's model
/// — a credential scope is the signature's, not the operation's — which is why the refusal is
/// rendered through the framework's own unauthenticated envelope rather than a modelled error.
const INVALID_SIGNATURE_CODE: &str = "InvalidSignatureException";

/// The sentence AWS refuses a credential scoped to another Region with: fixed text naming no
/// Region at all — neither the one the request scoped itself to nor the one this endpoint
/// serves — and ending in the full stop and the space AWS sends.
const MISREGIONED_CREDENTIAL: &str = "Credential should be scoped to a valid region. ";

/// Whether `req` presents a SigV4 credential scope naming a Region other than the one this
/// service's endpoint serves.
///
/// The scope is read by the framework's single scope parser
/// (`emulator_server::sigv4_credential_scope`), so this service has no second reading of the
/// `Authorization` header; the Region it is held to is the one every ARN this service mints
/// carries ([`crate::state::DEFAULT_REGION`]).
pub(crate) fn scoped_to_another_region(req: &aws_smithy_runtime_api::http::Request) -> bool {
    let Some(authorization) = req.headers().get("authorization") else {
        return false;
    };
    let Ok(value) = ::http::HeaderValue::from_str(authorization) else {
        return false;
    };
    let mut headers = ::http::HeaderMap::new();
    headers.insert(::http::header::AUTHORIZATION, value);
    ::emulator_server::sigv4_credential_scope(&headers)
        .is_some_and(|scope| scope.region != crate::state::DEFAULT_REGION)
}

/// Answers one request HTTP 403 `InvalidSignatureException`, in the sentence
/// [`MISREGIONED_CREDENTIAL`] states.
///
/// Holds nothing: the refusal carries no value of the request, so there is no state to carry.
pub(crate) struct DenyMisregionedCredential;

impl ErasedOperation for DenyMisregionedCredential {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        // Nothing of the request context is read: the refusal is decided from the credential
        // scope the request presents.
        let _ = ctx;
        // Computed before the await, so the service definition — which is not `Sync` — is not
        // held across it.
        let response = svc.definition().framework_error_response(
            aws_smithy_schema_server::ProtocolError::Unauthenticated {
                code: INVALID_SIGNATURE_CODE,
                message: MISREGIONED_CREDENTIAL,
            },
            req,
        );
        Box::pin(async move { response })
    }
}
