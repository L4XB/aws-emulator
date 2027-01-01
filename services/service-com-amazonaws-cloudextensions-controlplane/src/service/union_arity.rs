// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request that does not set EXACTLY ONE member of a union-typed
//! input member.
//!
//! # The rule
//!
//! A union carries one member — "Exactly one member is set" (`ValidationError`), and
//! `Authentication` "Controls how clients identify themselves" through one of `none`,
//! `runtimeCredentials` or `extensionKey`. The two ways a request can miss that are not the
//! same thing:
//!
//! * TWO members state no value the union can carry, which is "A problem with the request that
//!   a single field constraint doesn't describe": the modelled `ValidationException` whose one
//!   `errors[].semanticError` names the problem code, the dotted path of the offending union
//!   and the members the request did set ([`crate::state::union_arity_refusal`]).
//! * NO member makes no choice at all, so the request carries no value for that member — as a
//!   body stating it with `null` carries none. Such a request is SERVED, reading the member as
//!   one it does not state ([`super::unstated_unions`]): an optional member is then simply
//!   unset, so a profile carrying empty interface defaults keeps the authentication it holds,
//!   and a member the model requires is reported absent by the framework's own machinery.
//!
//! # Why a front is needed for both
//!
//! A union's arity is not a constraint: it is decided while the request is READ, by the
//! generated union reader, which fails with a codec error carrying no violation — for two
//! members and for none alike. That error travels the framework's pre-dispatch renderer, which
//! can state a sentence and nothing else — no `reason`, no `errors` — and reaches no handler,
//! so no handler can state it instead or serve the request in spite of it.
//!
//! [`UnionArity`] closes that gap. Every operation of this service whose input reaches a union
//! is served through it: it asks the workspace's shared walk what the request left unstated
//! about its input shapes (`service_common::unstated_members`, which drives the operation's OWN
//! generated reader and reports every union-typed member the request set other than once,
//! with the position it sits at) and answers the modelled shape, or hands the generated walk
//! the request with those positions unstated. A request that breaks one of the MODEL's own
//! constraints is handed to the generated walk, and so is every request this front finds
//! nothing to state.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::unstated_members::unstated_members;
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext, Service,
};

use super::unstated_unions::{self, COLLECTION_STEP};
use crate::ops::types::{ValidationException, SCHEMA_VALIDATION_EXCEPTION};

/// The HTTP status a `ValidationException` carries: the `@httpError(400)` the model declares
/// on it, restated here because this front serializes the error itself rather than returning
/// it through an operation's error channel.
const VALIDATION_STATUS: u16 = 400;

/// `path` spelled the way this service names a member path: the collection steps dropped, so
/// an interface's options read as `interfaces.<id>` — the same path this service's own
/// refusals about that member state ("The path of the field that failed validation, with
/// nested members joined by dots").
///
/// A map key spelled exactly like the collection step is dropped with it; no interface id of
/// this service is spelled that way, and a key that were would simply be named one segment
/// short.
fn stated_path(path: &str) -> String {
    path.split('.')
        .filter(|segment| *segment != COLLECTION_STEP)
        .collect::<Vec<&str>>()
        .join(".")
}

/// Whether the union at `path`, of which the request stated the members `stated` names, is one
/// the request can simply be read WITHOUT.
///
/// Only a union the request stated NO member of, and only where the body carries it as a
/// MEMBER of a record ([`unstated_unions::stated_as_a_member`]) — every other arity is this
/// front's refusal: two members state no value the union can carry, and a union carried as the
/// ENTRY of a map states its key as well, which is part of what the request asks for and
/// cannot be dropped with it (an `interfaces` key "is the id of an interface the extension
/// declares", so the entry must stay to be held to that).
fn unstatable(path: &str, stated: &[String]) -> bool {
    stated.is_empty() && unstated_unions::stated_as_a_member(path)
}

/// Serves `O` through the modelled `ValidationException` when the request set more than one
/// member of a union-typed input member, through the generated walk with the member unstated
/// when it set none, and hands every other request to that walk as it arrived.
///
/// Holds no operation and no engine: it carries the operation TYPE, which is all the walks
/// need (the input shape to read the request into and its `Schema` to validate against),
/// beside the auth schemes the generated operation reports for itself. A request this front
/// states nothing about is delegated to the one operation instance the service's own routing
/// table built, so there is no second instance of any operation and no second store.
pub(super) struct UnionArity<O: Operation> {
    /// The operation this front stands in front of, carried as a type alone.
    operation: PhantomData<fn() -> O>,
    /// The auth schemes the GENERATED operation of this key reports, read off the service's
    /// own routing table when this front was built and answered verbatim
    /// ([`ErasedOperation::auth_schemes`]), so standing in front of an operation cannot change
    /// what authentication its requests are held to.
    auth_schemes: Option<&'static [&'static str]>,
}

impl<O: Operation> UnionArity<O> {
    /// The front for `O` as the boxed operation a service's own table holds, keyed by
    /// [`Operation::NAME`] — the model-derived key the generated table is keyed by, so a
    /// fronted operation cannot be filed under a key the protocol never resolves.
    pub(super) fn serving(
        served: &dyn ErasedServiceDefinition,
    ) -> (&'static str, Box<dyn ErasedOperation>)
    where
        O: 'static,
    {
        (
            O::NAME,
            Box::new(Self {
                operation: PhantomData,
                auth_schemes: served
                    .routing_table()
                    .get(O::NAME)
                    .and_then(ErasedOperation::auth_schemes),
            }) as Box<dyn ErasedOperation>,
        )
    }
}

impl<O: Operation> ErasedOperation for UnionArity<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol the service answers modelled requests in — its own
            // `override_protocol`, so a failure this front raises is written through the same
            // codec every other answer of this service is.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
            // A request that breaks one of the MODEL's own rules is left to the generated
            // walk, which states those refusals in this service's own wording: the arity is
            // the one thing that walk cannot report, so it is the only thing stated here.
            let mut served = None;
            if refusing_violations::<O>(protocol, req).is_empty() {
                let unstated = unstated_members::<O>(protocol, req).await;
                // The arities this front REFUSES: a union carrying two members, and one
                // carrying none where the request cannot be read without the member it sits
                // at ([`unstated_unions::stated_as_a_member`]).
                if let Some(arity) = unstated
                    .arities
                    .iter()
                    .find(|arity| !unstatable(&arity.path, &arity.stated))
                {
                    let exception =
                        crate::state::union_arity_refusal(&stated_path(&arity.path), &arity.stated);
                    return protocol
                        .serialize_error(
                            &exception,
                            &SCHEMA_VALIDATION_EXCEPTION,
                            ValidationException::shape_name(),
                            VALIDATION_STATUS,
                        )
                        .unwrap_or_else(|error| {
                            svc.definition().framework_error_response(error, req)
                        });
                }
                // The rest state no value at all: each is a member the request does not
                // state, so the operation is handed the request without them (see
                // [`super::unstated_unions`]) rather than refused for a value there is none
                // of.
                let unstated: Vec<String> = unstated
                    .arities
                    .iter()
                    .map(|arity| arity.path.clone())
                    .collect();
                served = unstated_unions::with_unions_unstated(req, &unstated);
            }
            // Nothing this front states: run the generated deserialize -> validate -> handle
            // -> serialize walk. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, served.as_ref().unwrap_or(req), ctx).await,
                // Unreachable in practice: this front is only reachable under the key the
                // generated table registered. Answer the framework's own no-such-operation
                // response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The front is not an operation of its own, and it must not be able to widen or narrow
        // what the model requires: what is answered here is what the GENERATED operation of
        // this key reports, read off the routing table when this front was built, since this
        // method is handed no service to look it up through.
        self.auth_schemes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the path a refusal names is this service's own dotted member path — the steps
    /// the shared walk puts between a collection and its element are not part of it.
    ///
    /// The rows span what the rule generalises over: a union nested in structures alone, one
    /// inside a map entry, one inside a map entry of a nested structure, and a path with no
    /// collection in it at all.
    #[test]
    fn the_path_is_this_services_own_member_path() {
        // (case, the path the walk spells, the path this service states)
        let rows: &[(&str, &str, &str)] = &[
            (
                "a profile's default interface authentication",
                "extensionDefaults.interfaceDefaults.http.authentication",
                "extensionDefaults.interfaceDefaults.http.authentication",
            ),
            (
                "one entry of an interface map",
                "interfaces.httpApi.member",
                "interfaces.httpApi",
            ),
            (
                "a member inside one entry of that map",
                "interfaces.httpApi.member.http.authentication",
                "interfaces.httpApi.http.authentication",
            ),
            ("a member the request names directly", "approve", "approve"),
        ];
        for (case, spelled, expected) in rows {
            let stated = stated_path(spelled);
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
