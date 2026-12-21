// SPDX-License-Identifier: CC0-1.0

//! How this service refuses an `InvokeBrowser` request that does not set exactly one member of
//! the `BrowserAction` union.
//!
//! # The rule
//!
//! `BrowserAction` is "the browser action to perform. Exactly one member must be set per
//! request." (source: `smithy_query(query="shape", shape="BrowserAction")`), and
//! `InvokeBrowser$action` is documented with the same sentence. A request that sets none of its
//! members, that sets more than one, or that names one in a spelling the union does not declare
//! — the mistake a caller makes by capitalising a member — is refused with the modelled
//! `ValidationException` (`@httpError` 400) in ONE sentence: it names the union, the rule, and
//! the casing that distinguishes that common mistake, because the three are the same failure to
//! name exactly one action.
//!
//! # Why a front is needed for it
//!
//! A union's arity is not a constraint: it is decided while the request is READ, by the
//! generated union reader, which fails with a codec error carrying no violation. That error
//! travels the framework's pre-dispatch renderer, which words it from the reader's own text —
//! an internal phrasing that names the Smithy shape and the reader's own notion of a member
//! being "set", and that reaches no handler, so no handler can state the rule instead.
//!
//! [`BrowserActionUnion`] closes that gap for the one operation of this service whose input
//! reaches a union: it asks the workspace's shared walk what the request left unstated about its
//! input shapes (`service_common::unstated_members`, which drives the operation's OWN generated
//! reader and reports every union member the request set other than once) and answers the
//! modelled shape itself. A request that breaks one of the MODEL's own constraints is handed to
//! the generated walk, which words those refusals as it always did, and so is every request this
//! front finds nothing to state.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::unstated_members::unstated_members;
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext, Service,
};

use crate::ops::types::{
    ValidationException, ValidationExceptionField, ValidationRefusal, SCHEMA_VALIDATION_EXCEPTION,
};

/// The HTTP status a `ValidationException` carries: the `@httpError(400)` the model declares on
/// it, restated here because this front serializes the error itself rather than returning it
/// through an operation's error channel.
const VALIDATION_STATUS: u16 = 400;

/// The input member that targets the union, which is the member a refusal of its arity is
/// attributed to.
const ACTION_MEMBER: &str = "action";

/// The WHOLE sentence such a refusal carries: FIXED text, with no value of the request in it.
///
/// It names the union the rule is about, the rule itself, two of the actions it declares as
/// examples, and the casing a member has to be spelled in — the part that tells a caller whose
/// member name differs only in case what is wrong, which is otherwise indistinguishable from
/// having set no member at all.
const NO_VALID_ACTION_MESSAGE: &str = "No valid action member set in BrowserAction union. Ensure \
                                       exactly one action (e.g. mouseClick, keyShortcut) is \
                                       specified with correct casing.";

/// Serves `O` through the modelled `ValidationException` when the request set the union-typed
/// `action` member other than exactly once, and hands every other request to the generated walk.
///
/// Holds no operation and no engine: it carries the operation TYPE, which is all the walks need
/// (the input shape to read the request into and its `Schema` to validate against), beside the
/// auth schemes the generated operation reports for itself. A request this front states nothing
/// about is delegated to the one operation instance the service's own routing table built, so
/// there is no second instance of any operation and no second store.
pub(crate) struct BrowserActionUnion<O: Operation> {
    /// The operation this front stands in front of, carried as a type alone.
    operation: PhantomData<fn() -> O>,
    /// The auth schemes the GENERATED operation of this key reports, read off the service's own
    /// routing table when this front was built and answered verbatim
    /// ([`ErasedOperation::auth_schemes`]), so standing in front of an operation cannot change
    /// what authentication its requests are held to.
    auth_schemes: Option<&'static [&'static str]>,
}

impl<O: Operation> BrowserActionUnion<O> {
    /// The front for `O`, built off the service definition whose routing table holds the
    /// generated operation it stands in front of.
    pub(crate) fn serving(served: &dyn ErasedServiceDefinition) -> Self
    where
        O: 'static,
    {
        Self {
            operation: PhantomData,
            auth_schemes: served
                .routing_table()
                .get(O::NAME)
                .and_then(ErasedOperation::auth_schemes),
        }
    }
}

impl<O: Operation> ErasedOperation for BrowserActionUnion<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol the service answers in — its own `override_protocol`, which states the
            // `__type` form every failure this service raises carries, falling back to the
            // model's for a service that overrides none.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
            // A request that breaks one of the MODEL's own rules is left to the generated walk,
            // which states those refusals in the framework's envelope: the arity is the one
            // thing that walk cannot report, so it is the only thing stated here.
            if refusing_violations::<O>(protocol, req).is_empty() {
                let unstated = unstated_members::<O>(protocol, req).await;
                if unstated
                    .unions
                    .iter()
                    .any(|member| member == ACTION_MEMBER)
                {
                    // A MEMBER-level failure of the request, so it carries the classification
                    // this service gives one and names that member in the `fieldList` a client
                    // reads programmatically.
                    let refusal = ValidationRefusal::Field(ValidationException {
                        message: NO_VALID_ACTION_MESSAGE.to_string(),
                        reason: super::validation::FIELD_VALIDATION_FAILED.to_string(),
                        field_list: Some(vec![ValidationExceptionField {
                            name: ACTION_MEMBER.to_string(),
                            message: NO_VALID_ACTION_MESSAGE.to_string(),
                        }]),
                    });
                    return protocol
                        .serialize_error(
                            &refusal,
                            &SCHEMA_VALIDATION_EXCEPTION,
                            ValidationException::shape_name(),
                            VALIDATION_STATUS,
                        )
                        .unwrap_or_else(|error| {
                            svc.definition().framework_error_response(error, req)
                        });
                }
            }
            // Nothing this front states: run the generated deserialize -> validate -> handle ->
            // serialize walk. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this front only stands in front of an operation the
                // generated table registered. Answer the framework's own no-such-operation
                // response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The front is not an operation of its own, and it must not be able to widen or narrow
        // what the model requires: what is answered here is what the GENERATED operation of this
        // key reports, read off the routing table when this front was built, since this method
        // is handed no service to look it up through.
        self.auth_schemes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence is the service's own fixed text for the class — it states the union,
    /// the exactly-one rule, example actions the union declares and the casing requirement, and
    /// nothing of any request.
    #[test]
    fn the_refusal_states_the_rule_and_no_value_of_the_request() {
        assert_eq!(
            NO_VALID_ACTION_MESSAGE,
            "No valid action member set in BrowserAction union. Ensure exactly one action (e.g. \
             mouseClick, keyShortcut) is specified with correct casing.",
            "the sentence a client matches on"
        );
        // The example actions it names are members the union really declares, so the hint cannot
        // drift from the model.
        for example in ["mouseClick", "keyShortcut"] {
            assert!(
                crate::ops::types::BROWSER_ACTION_SCHEMA
                    .members()
                    .iter()
                    .filter_map(|member| aws_smithy_schema::Schema::member_name(member))
                    .any(|member| member == example),
                "the sentence names {example:?}, which the union must declare"
            );
        }
    }
}
