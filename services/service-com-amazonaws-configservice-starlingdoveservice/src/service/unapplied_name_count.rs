// SPDX-License-Identifier: CC0-1.0

//! The one modelled bound Config does NOT apply at the wire: how many aggregator names a
//! `DescribeConfigurationAggregators` request may carry.
//!
//! `ConfigurationAggregatorNames` targets `ConfigurationAggregatorNameList`, declared
//! `@length` 0..10
//! (`smithy_query(query="operation",operation="DescribeConfigurationAggregators")`).
//! Recorded behaviour shows that maximum is a documentation bound rather than a
//! server-side check: a request carrying MORE names than it admits, none of which names
//! an aggregator the account holds, is answered with the operation's own
//! `NoSuchConfigurationAggregatorException` — the answer that can only be reached by
//! RESOLVING the names against state. A bound applied at the request layer is applied
//! before any lookup and so could not have let that request reach one, which is what
//! shows this one is not applied there at all.
//!
//! Nothing else is relaxed: the `@length` MINIMUM of that list, every bound on the
//! request's other members and every bound of every other operation keep their refusal,
//! and a request whose names DO resolve is served by the handler exactly as a shorter one
//! is.
//!
//! WHY a judgement in front of the walk rather than a check in the handler: the walk that
//! refuses the request is model-driven and runs inside the framework's own
//! deserialize -> validate -> handle -> serialize sequence, before any handler is reached,
//! so no handler can admit a list that walk rejects. The only layer that can is one in
//! FRONT of that sequence — [`super::WithSubmittedValues`], the door this service already
//! takes its pre-handler decisions at. The two steps taken there are the shared ones
//! ([`service_common::past_the_walk`]); what this module states is only WHICH requirement
//! goes unapplied, and it stands BEHIND the authorization decision, so a call the caller
//! may not make is refused rather than served.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::{Violation, ViolationKind};
use smithy_server_runtime::{BoxFuture, OperationContext, ServerHttpProtocol, Service};
use std::sync::Arc;

use crate::ops::describe_configuration_aggregators::DescribeConfigurationAggregators;

/// The member the unapplied bound belongs to, as the model declares it
/// (`DescribeConfigurationAggregatorsRequest$ConfigurationAggregatorNames`). A violation
/// path spells a member with its first character lowercased
/// (`aws_smithy_schema_server::constraints::path::member`), which is how it is compared.
const DECLARED_MEMBER: &str = "ConfigurationAggregatorNames";

/// Whether `violation` is the one requirement this service does not apply: the `@length`
/// MAXIMUM of the list of aggregator names a describe resolves.
///
/// Keyed on the member path and the CLASS of violation alone, so the same member's
/// minimum, a constraint one of its elements broke (reported one step deeper) and every
/// other member keep their refusal.
fn is_unapplied(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxLength(_))
        && violation.path == path::member(DECLARED_MEMBER)
}

/// Serving one request past the walk: the judgement over the violations the walk finds,
/// and the three steps that serve the request when every one of them goes unapplied.
///
/// Held by the ONE operation this applies to and by no other
/// ([`super::WithSubmittedValues`] carries `None` everywhere else), so no other operation
/// pays a walk for a requirement it cannot break.
pub(super) struct PastTheWalk {
    /// Whether the walk refuses this request and everything it found goes unapplied,
    /// read off the operation's own input ([`service_common::past_the_walk`]).
    judge: fn(&dyn ServerHttpProtocol, &RtRequest) -> bool,
    /// The same read -> handle -> serialize the framework's own sequence runs, with the
    /// walk between the read and the handler left out, over the operation built from the
    /// shared engine.
    serve: Arc<Serving>,
}

/// [`PastTheWalk::serve`]'s answer for one request: `None` for a body that does not read
/// as the operation's input at all, which the framework's own sequence answers.
type Serving = dyn for<'r> Fn(
        &'r dyn Service,
        &'r RtRequest,
        &'r OperationContext<'r>,
    ) -> BoxFuture<'r, Option<RtResponse>>
    + Send
    + Sync;

impl PastTheWalk {
    /// The seam for `DescribeConfigurationAggregators`, over the engine every operation of
    /// this service shares — so the aggregators the handler resolves the names against are
    /// the ones every other operation reads and writes.
    pub(super) fn resolving_the_names_first<Eng: Send + Sync + 'static>(
        engine: &Arc<Eng>,
    ) -> Self {
        let engine = Arc::clone(engine);
        Self {
            judge: |protocol, req| {
                ::service_common::past_the_walk::only_unapplied_requirements::<
                    DescribeConfigurationAggregators<Eng>,
                >(protocol, req, is_unapplied)
            },
            serve: Arc::new(move |svc, req, ctx| {
                let operation = DescribeConfigurationAggregators::new(Arc::clone(&engine));
                Box::pin(async move {
                    ::service_common::past_the_walk::served_past_the_walk(
                        &operation, svc, req, ctx,
                    )
                    .await
                })
            }),
        }
    }

    /// Whether this request is one to serve past the walk.
    pub(super) fn judges(&self, protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> bool {
        (self.judge)(protocol, req)
    }

    /// The operation's own answer to a request served past the walk.
    pub(super) fn serving<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, Option<RtResponse>> {
        (self.serve)(svc, req, ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::is_unapplied;
    use aws_smithy_schema_server::{Violation, ViolationKind};

    /// One violation at `path` of class `kind`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("submitted".to_string()),
            sensitive: false,
        }
    }

    /// Only the name list's `@length` MAXIMUM goes unapplied: not its minimum, not a bound
    /// on one of its elements, and not a bound on any other member.
    #[test]
    fn only_the_name_lists_maximum_is_unapplied() {
        let cases: Vec<(&str, Violation, bool)> = vec![
            (
                "more names than the list admits",
                violation("configurationAggregatorNames", ViolationKind::MaxLength(10)),
                true,
            ),
            (
                "fewer names than the list admits",
                violation("configurationAggregatorNames", ViolationKind::MinLength(0)),
                false,
            ),
            (
                "a name of the list past its own maximum",
                violation(
                    "configurationAggregatorNames.1.member",
                    ViolationKind::MaxLength(256),
                ),
                false,
            ),
            (
                "a name of the list outside its pattern",
                violation(
                    "configurationAggregatorNames.1.member",
                    ViolationKind::Pattern(r"^[\w\-]+$".to_string()),
                ),
                false,
            ),
            (
                "a single aggregator name past its maximum",
                violation("configurationAggregatorName", ViolationKind::MaxLength(256)),
                false,
            ),
            (
                "another list past its maximum",
                violation("resourceKeys", ViolationKind::MaxLength(100)),
                false,
            ),
            (
                "the page size outside its range",
                violation("limit", ViolationKind::MaxValue("100".to_string())),
                false,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = is_unapplied(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unapplied == {expected}, got {actual}"
            );
        }
    }
}
