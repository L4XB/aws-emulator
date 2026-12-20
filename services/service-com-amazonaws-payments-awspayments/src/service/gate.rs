// SPDX-License-Identifier: CC0-1.0

//! One modelled operation served only to a caller IAM allows, and only once this service has
//! stated its own refusal of the request's members.
//!
//! The ORDER is what this module exists for. AWS answers a call to this service in three
//! stages, and a client distinguishes them by the error it gets back:
//!
//! 1. **authorization**, at the IAM layer, before the service reads the request at all
//!    ([`super::authorization`]) — so a caller whose policies do not allow the action is told
//!    that, and not told anything about the request it sent;
//! 2. **the request's own members**, against the constraints the model declares
//!    ([`super::validation`]) — the modelled `ValidationException` with its `reason` and
//!    `fieldList`;
//! 3. **the operation**, which is where a pagination token, an identifier and the account's
//!    records are looked at.
//!
//! The framework's centralized sequence owns stages 2 and 3 together (deserialize → validate →
//! `handle`), and a handler is the FIRST place a service's own code runs — one stage too late
//! for a decision AWS takes ahead of the request, and one envelope too narrow for a refusal
//! that carries modelled members. So this wrapper stands in front of the generated routing
//! table's entry for the operation: it takes stage 1 and states stage 2, and every request it
//! does not refuse is delegated to that one operation instance, built from the same shared
//! engine — there is no second instance of the operation, no second store, and the framework
//! still owns the whole sequence behind it.
//!
//! The wrapper is NOT generic in the operation: what it needs from one is the operation's name
//! and two readings of the request, which it carries as a name and two function pointers. One
//! copy of this gate therefore serves all six operations, rather than one copy of the whole
//! body per operation in every binary that links this service.

use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationContext,
    ServerHttpProtocol, Service,
};

use super::{authorization, validation};
use crate::ops::types::{GetPaymentInstrumentInput, ValidationException};

/// The media type an awsJson1_0 client is answered in, as the model's protocol trait declares
/// it — the one the hand-built fallback below stamps when the codec itself could not render.
const CONTENT_TYPE: &str = "application/x-amz-json-1.0";

/// How the ARN an operation's permission can be scoped to is read off the request.
type JudgedResource = fn(&dyn ServerHttpProtocol, &RtRequest) -> String;

/// How one operation's own members are judged, which is the only thing about it that depends
/// on its input TYPE ([`validation::refusal_of`]).
type MemberRefusal = fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<ValidationException>;

/// One operation of this service behind the two decisions above.
pub struct Gated<Eng> {
    engine: Arc<Eng>,
    /// The operation's own name: the action it is performed under, and the key the generated
    /// routing table holds the operation itself under.
    operation: &'static str,
    judged: JudgedResource,
    refusal: MemberRefusal,
}

impl<Eng: Send + Sync + 'static> Gated<Eng> {
    /// Put one operation that addresses no resource of its own behind the gate, judged
    /// against the policies held in `engine`.
    pub fn gating<Op: Operation>(engine: Arc<Eng>) -> Self {
        Self {
            engine,
            operation: Op::NAME,
            judged: |_, _| authorization::account_resources(),
            refusal: validation::refusal_of::<Op>,
        }
    }

    /// The same, for an operation whose permission can be scoped to the resource it names:
    /// `judged` reads that resource's ARN off the request.
    pub fn addressing<Op: Operation>(engine: Arc<Eng>, judged: JudgedResource) -> Self {
        Self {
            judged,
            ..Self::gating::<Op>(engine)
        }
    }

    /// The routing key this gate stands in front of.
    pub fn operation(&self) -> &'static str {
        self.operation
    }

    /// What this request is refused with, or `None` to serve it.
    ///
    /// Synchronous and self-contained: the protocol handle is read, used and dropped here, so
    /// nothing that is not `Send` is alive while the delegate below is awaited.
    fn refusal(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<RtResponse> {
        let wire = svc.definition().wire_protocol(req);
        let protocol = wire.protocol();
        let resource = (self.judged)(protocol, req);
        if let Err(denial) = authorization::authorize(&*self.engine, ctx, self.operation, &resource)
        {
            return Some(stated(
                protocol,
                &denial,
                &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
                authorization::ACCESS_DENIED_EXCEPTION,
                authorization::ACCESS_DENIED_STATUS,
                &denial.message,
            ));
        }
        let refused = (self.refusal)(protocol, req)?;
        Some(stated(
            protocol,
            &refused,
            &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
            validation::VALIDATION_EXCEPTION,
            validation::VALIDATION_STATUS,
            &refused.message,
        ))
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Gated<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            if let Some(refusal) = self.refusal(svc, req, ctx) {
                return refusal;
            }
            match svc.definition().routing_table().get(self.operation) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this wrapper is only reachable under the key the
                // generated table registered. Answer the framework's own no-such-operation
                // response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed as the MODEL says
        // for the operation it names, so authentication is decided by the modelled operation
        // this wrapper stands in front of.
        None
    }
}

/// The ARN `GetPaymentInstrument` is judged against: the instrument its request NAMES, read
/// with the framework's own deserializer — the one decision of this service that needs a
/// member of the request before the request is validated.
///
/// A request no input can be built from names nothing, so it is judged against the account's
/// resources: the decision is taken before the request is validated, so it cannot wait for a
/// body that reads.
#[must_use]
pub fn addressed_instrument(protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> String {
    let read = protocol
        .deserialize_input(req, crate::ops::types::GET_PAYMENT_INSTRUMENT_INPUT_SCHEMA)
        .ok()
        .and_then(|mut deserializer| {
            <GetPaymentInstrumentInput as DeserializableStruct>::deserialize(&mut *deserializer)
                .ok()
        });
    match read {
        Some(input) => authorization::instrument_resource(&input.identifier),
        None => authorization::account_resources(),
    }
}

/// The wire answer to a request this gate refused: the modelled error at its modelled status,
/// serialized through the SAME protocol a handler-returned error of that shape goes through,
/// so a refusal taken in front of the operation and one taken in a handler are
/// indistinguishable on the wire.
///
/// The hand-built fallback carries the two things a client branches on — the status and the
/// shape in the body's `__type` — for the one case the serializer can fail: a value it cannot
/// render.
fn stated(
    protocol: &dyn ServerHttpProtocol,
    error: &dyn SerializableStruct,
    schema: &Schema,
    code: &str,
    status: u16,
    message: &str,
) -> RtResponse {
    protocol
        .serialize_error(error, schema, code, status)
        .unwrap_or_else(|_| {
            let body = ::serde_json::json!({ "__type": code, "message": message });
            let mut response = RtResponse::new(
                StatusCode::try_from(status).expect("the status is a constant of this module"),
                SdkBody::from(body.to_string()),
            );
            response.headers_mut().insert("content-type", CONTENT_TYPE);
            response
        })
}
