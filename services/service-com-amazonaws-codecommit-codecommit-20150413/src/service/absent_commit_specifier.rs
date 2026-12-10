// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request that sent NO commit specifier with:
//! the error code and the status alone, carrying no `message` member at all.
//!
//! # The rule
//!
//! `CommitRequiredException` is the refusal for a commit specifier member the request
//! did not send, and the service answers it with the code and the status and nothing
//! else — no `message` member is serialized for it, so a client can tell a refusal
//! the service associated no message with from one it did
//! ([`crate::state::COMMIT_REQUIRED_MESSAGE`], where this crate words that code). An
//! error shape's DOCUMENTATION sentence is not a wire message: it states the refusal
//! for a reader of the model, while the member is "any message associated with the
//! exception", which this refusal associates none with.
//!
//! A specifier that IS present and carries no character is a different refusal and
//! carries a message of its own: `InvalidCommitException` stating that a commit
//! specifier cannot be empty ([`crate::state::EMPTY_COMMIT_SPECIFIER_MESSAGE`]),
//! raised by the handler that reads the member, because `CommitName` carries no
//! modelled constraint and such a value reaches the handler.
//!
//! # Why it lives here and not at the refusal seam
//!
//! A member the model marks `@required` never reaches a handler — it is non-`Option`
//! on the generated input shape, so the request is refused while it is being read —
//! and the one seam over that refusal,
//! [`smithy_server_runtime::Service::override_refusal`], carries an error code and a
//! SENTENCE ([`smithy_server_runtime::Refused`]), which the framework's envelope then
//! always writes. It can reword a refusal but not drop its message, so a refusal that
//! carries none cannot be stated through it. This layer states it at the seam that
//! runs earlier ([`smithy_server_runtime::Service::override_operation`], where
//! [`super::conflict_resolution`] states its own), serialized through the operation's
//! own modelled error channel — so the member is absent exactly as it is for a
//! refusal a handler raises with no message
//! ([`crate::state::IDEMPOTENCY_PARAMETER_MISMATCH_MESSAGE`]).
//!
//! Nothing about the model is written down here. WHICH member the request left out
//! comes from the framework's own deserializer and constraint walk over it
//! ([`service_common::validation::refusing_violations`], the collecting half every
//! service that words its own pre-handler refusal shares), so this layer cannot find a
//! different refusal from the walk that runs behind it; the code and the status come
//! from the operation's modelled error. A request this layer declines is handed to the
//! operation the routing table names, which still owns deserialize -> validate ->
//! handle -> serialize and every modelled error.
//!
//! The cost is that such a request's body is read twice before it is answered (once
//! where the decision is made, in `override_operation`, and again when this operation
//! re-derives it from the request the router passes back — that seam hands back a
//! BORROWED operation, so there is nowhere to carry the first answer), and a third
//! time by the dispatch that serves it when this layer leaves it alone. It is paid
//! only by the operations that take a `@required` commit specifier; the routing key
//! decides that before a byte of the body is read.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationError, ServerHttpProtocol,
    Service, Violation, ViolationKind,
};

/// The members that carry a commit SPECIFIER — a branch name, a tag, `HEAD` or a full
/// commit id — and that the model marks `@required`: the two sides a merge is
/// evaluated between, and the after side of a comparison. Every other member of the
/// service that carries a `CommitName` is optional (a comparison's
/// `beforeCommitSpecifier`, a content read's `commitSpecifier`), so no request can
/// leave one of those out.
const REQUIRED_COMMIT_SPECIFIER_MEMBERS: &[&str] = &[
    "sourceCommitSpecifier",
    "destinationCommitSpecifier",
    "afterCommitSpecifier",
];

/// The operations that take a `@required` commit specifier, each able to state its own
/// modelled `CommitRequiredException` — the enum is per operation, so the refusal is
/// reached through this trait rather than by naming one error channel.
trait CommitSpecifierOperation: Operation {
    /// This operation's `CommitRequiredException`, carrying the message the service
    /// answers it with: none.
    fn commit_required() -> Self::Error;
}

/// Implement [`CommitSpecifierOperation`] for each operation that takes a `@required`
/// commit specifier, and dispatch [`probe`] on the routing key over the same list —
/// one line per operation, naming its module, its generated operation type (whose name
/// is also its routing key) and its modelled error enum.
macro_rules! commit_specifier_operations {
    ($($module:ident :: $operation:ident / $errors:ident),+ $(,)?) => {
        $(
            impl<Eng: Send + Sync + 'static> CommitSpecifierOperation
                for crate::ops::$module::$operation<Eng>
            {
                fn commit_required() -> Self::Error {
                    crate::ops::$module::$errors::CommitRequiredException(
                        crate::ops::types::CommitRequiredException {
                            message: crate::state::COMMIT_REQUIRED_MESSAGE,
                        },
                    )
                    .into()
                }
            }
        )+

        /// The response this layer answers `req` with, or `None` to leave the request
        /// to the framework and the operation it names.
        pub fn refusal_response_for<Eng: Send + Sync + 'static>(
            key: &str,
            protocol: &dyn ServerHttpProtocol,
            req: &RtRequest,
        ) -> Option<RtResponse> {
            match key {
                $(
                    stringify!($operation) => {
                        probe::<crate::ops::$module::$operation<Eng>>(protocol, req)
                    }
                )+
                _ => None,
            }
        }
    };
}

commit_specifier_operations!(
    get_differences::GetDifferences / GetDifferencesErrorModeled,
    get_merge_options::GetMergeOptions / GetMergeOptionsErrorModeled,
    get_merge_conflicts::GetMergeConflicts / GetMergeConflictsErrorModeled,
    get_merge_commit::GetMergeCommit / GetMergeCommitErrorModeled,
    describe_merge_conflicts::DescribeMergeConflicts / DescribeMergeConflictsErrorModeled,
    batch_describe_merge_conflicts::BatchDescribeMergeConflicts
        / BatchDescribeMergeConflictsErrorModeled,
    create_unreferenced_merge_commit::CreateUnreferencedMergeCommit
        / CreateUnreferencedMergeCommitErrorModeled,
    merge_branches_by_fast_forward::MergeBranchesByFastForward
        / MergeBranchesByFastForwardErrorModeled,
    merge_branches_by_squash::MergeBranchesBySquash / MergeBranchesBySquashErrorModeled,
    merge_branches_by_three_way::MergeBranchesByThreeWay / MergeBranchesByThreeWayErrorModeled,
);

/// Is the refusal `violations` describes a commit specifier member the request did not
/// send?
///
/// The service answers the FIRST violation it names an error for (the refusal seam's
/// own order), so this layer answers only when that first violation is an absent
/// commit specifier member. A member the request did not send is found while READING
/// the request, and the reader stops at the first one it meets, so such a refusal
/// normally stands alone: a request that also leaves another member out is refused for
/// whichever of them the reader met first, exactly as the seam refuses it, and a
/// request that broke a declared constraint instead carries no absent member at all.
fn names_an_absent_commit_specifier(violations: &[Violation]) -> bool {
    violations.first().is_some_and(|violation| {
        matches!(violation.kind, ViolationKind::MissingRequiredMember)
            && REQUIRED_COMMIT_SPECIFIER_MEMBERS.contains(&violation.path.as_str())
    })
}

/// The message-less `CommitRequiredException` `req` earns before `O`'s handler runs,
/// rendered in this service's own error envelope, or `None` where it earns none.
fn probe<O: CommitSpecifierOperation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<RtResponse> {
    if !names_an_absent_commit_specifier(&refusing_violations::<O>(protocol, req)) {
        return None;
    }
    let refusal = O::commit_required();
    match protocol.serialize_error(
        refusal.as_serializable(),
        refusal.variant_schema(),
        refusal.shape_name(),
        refusal.http_status(),
    ) {
        Ok(response) => Some(response),
        // A refusal that will not serialize leaves the request to the framework,
        // which refuses it in its own envelope — the very divergence this layer
        // removes, so it is traced rather than passed over silently.
        Err(error) => {
            tracing::warn!(
                operation = O::NAME,
                %error,
                "the message-less commit-specifier refusal would not serialize; it falls back \
                 to the framework's own envelope"
            );
            None
        }
    }
}

/// The operation this service serves a request that sent no commit specifier.
///
/// An [`ErasedOperation`] rather than a response built in `override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the
/// refusal is re-derived from the same request the router passes back into
/// [`ErasedOperation::run`], so one value serves every such request.
///
/// `Eng` is the engine the service is generic over. It is never touched — the refusal
/// reads nothing and writes nothing — but naming it is what lets this value sit on
/// `EmulatedService<Eng>` and reach the per-operation types, which are generic over
/// the same engine.
pub struct AbsentCommitSpecifier<Eng> {
    engine: PhantomData<Eng>,
}

impl<Eng> AbsentCommitSpecifier<Eng> {
    /// The one refusal value a service holds.
    pub const fn new() -> Self {
        Self {
            engine: PhantomData,
        }
    }
}

impl<Eng> Default for AbsentCommitSpecifier<Eng> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for AbsentCommitSpecifier<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one block: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await
            // below would make this future non-`Send`. The routing key is borrowed
            // from the request, which outlives it.
            let (key, answered) = {
                let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
                let key = protocol.routing_key(req).ok();
                let answered =
                    key.and_then(|key| refusal_response_for::<Eng>(key, protocol, req));
                (key, answered)
            };
            if let Some(response) = answered {
                return response;
            }
            // Nothing to state: this operation is reached only when
            // `override_operation` answered `Some`, so the refusal is normally found
            // again. If it somehow is not, the request is served by the operation the
            // routing table names, which runs the whole framework sequence over the
            // same bytes — the fail-safe direction.
            let operation = key.and_then(|key| svc.definition().routing_table().get(key));
            match operation {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the
    /// request's routing key names, which is what the model bakes them on, so
    /// answering one refusal here cannot change which schemes sign the request.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}
