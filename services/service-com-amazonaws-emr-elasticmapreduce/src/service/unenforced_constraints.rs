// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints Amazon EMR does NOT apply to a request, and how a request whose
//! only fault is one of them is served rather than refused.
//!
//! ## The rule
//!
//! A `@range` or a `@length` the model writes on a member is a bound on what the member may
//! CARRY, and Amazon EMR applies it where the member decides the answer. Three of this
//! model's bounds are recorded NOT being applied on the wire, and a request whose only fault
//! is one of them is answered by the operation itself — by its success, or by the refusal the
//! value really earns:
//!
//! * `InstanceTypeConfig$Priority` is modelled `NonNegativeDouble` (`@range(min: 0)`), and
//!   an instance fleet added with a priority BELOW that floor is recorded being accepted:
//!   the call answers the new fleet's id and the fleet listing reads the priority back
//!   exactly as sent. So the floor is a documentation bound on that member rather than a
//!   server-side check, and the value is persisted and echoed as sent;
//! * the `InstanceFleetId` a fleet modification names is an id the service RESOLVES, and
//!   every value it cannot resolve — a short id of no fleet, one at the member's modelled
//!   maximum, one past it — is recorded drawing the same unresolvable-fleet refusal
//!   ([`crate::state::unknown_instance_fleet`]). The length is therefore judged by the
//!   resolution and not by the walk: a longer value names no fleet, which is what the
//!   handler already answers for;
//! * the `ApplicationId` an application-user-interface read names "the application ID
//!   associated with the presigned URL" (`GetPersistentAppUIPresignedURL$ApplicationId`
//!   doc) — a selector for WHICH application's interface the URL opens, not an identifier
//!   the service resolves — and such a read is recorded being served with a value at that
//!   member's modelled maximum, past it, and carrying characters the member's `@pattern`
//!   does not admit, the answer being about the user interface the request named.
//!
//! Nothing else is relaxed: every other member keeps the bound the model declares, and a
//! request that breaks one of those is refused by the framework's own walk, in this
//! service's wording.
//!
//! ## Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate
//! step refuses a request for every constraint the model declares before any handler runs —
//! so no handler can serve a request the walk has already refused, and
//! [`smithy_server_runtime::Service::override_refusal`] can only reword such a refusal. The
//! only layer that can SERVE it is one in front of the sequence, which is where
//! [`crate::service::EmulatedService`] already words this service's pre-handler refusals.
//!
//! A request whose violations are ALL unenforced is read, handled and serialized here, by
//! the same three steps the framework's own sequence runs, through the same protocol and the
//! same operation — so the behaviour answered is still the operation's own. Everything else
//! is left to that sequence untouched: a request that satisfies the model, and one that
//! breaks a constraint this service does apply, never reaches past this module.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{
    DeserializableStruct, Operation, OperationContext, ServerHttpProtocol, Service, Violation,
    ViolationKind,
};

/// The operations that carry a member whose modelled bound Amazon EMR does not apply, and so
/// the only ones whose request is judged by this module at all.
///
/// Read off the members named in this module's docs and the operations whose input shapes
/// carry them (`smithy_query(query="operation", operation="AddInstanceFleet,
/// ModifyInstanceFleet,RunJobFlow,GetPersistentAppUIPresignedURL,
/// GetOnClusterAppUIPresignedURL")`): the three operations that take an instance fleet
/// configuration carrying `InstanceTypeConfigs`, and the two application-user-interface reads
/// that take an `ApplicationId`.
///
/// Sorted, which [`serves_values_past_a_constraint`] relies on for `binary_search` and
/// `the_operations_served_past_the_walk_are_sorted` pins.
const SERVES_VALUES_PAST_A_CONSTRAINT: &[&str] = &[
    "AddInstanceFleet",
    "GetOnClusterAppUIPresignedURL",
    "GetPersistentAppUIPresignedURL",
    "ModifyInstanceFleet",
    "RunJobFlow",
];

/// Whether `operation` carries a member whose modelled bound this service does not apply.
#[must_use]
pub fn serves_values_past_a_constraint(operation: &str) -> bool {
    SERVES_VALUES_PAST_A_CONSTRAINT.binary_search(&operation).is_ok()
}

/// The member of an instance type configuration that carries its priority, as a validator
/// member path spells it, and the member of a fleet configuration that lists those
/// configurations.
const PRIORITY: &str = "priority";
const INSTANCE_TYPE_CONFIGS: &str = "instanceTypeConfigs";

/// The member a fleet modification names the fleet by, as a validator member path spells it,
/// under the member that carries the modification.
const INSTANCE_FLEET: &str = "instanceFleet";
const INSTANCE_FLEET_ID: &str = "instanceFleetId";

/// The member an application-user-interface read names the application by, as a validator
/// member path spells it.
const APPLICATION_ID: &str = "applicationId";

/// Whether `violation` is one of the requirements Amazon EMR does not apply on the wire (see
/// this module's docs), on an operation that carries the member it is about.
///
/// Keyed on the member PATH and the class of violation, so each rule holds for every
/// operation whose input carries that member and for nothing else: a value one step deeper or
/// one step shallower is a different member, and another class of violation of the same
/// member keeps its refusal.
#[must_use]
pub fn is_unenforced(operation: &str, violation: &Violation) -> bool {
    if !serves_values_past_a_constraint(operation) {
        return false;
    }
    let steps = super::structure_steps(&violation.path);
    is_an_instance_type_priority_floor(&steps, violation)
        || is_a_resolved_fleet_ids_length(&steps, violation)
        || is_the_application_selector(&steps)
}

/// Whether the violation is the `@range` FLOOR of the priority an instance type
/// configuration carries — at whatever depth the operation's input nests that configuration.
fn is_an_instance_type_priority_floor(steps: &[&str], violation: &Violation) -> bool {
    let mut tail = steps.iter().rev();
    matches!(violation.kind, ViolationKind::MinValue(_))
        && tail.next() == Some(&PRIORITY)
        && tail.next() == Some(&INSTANCE_TYPE_CONFIGS)
}

/// Whether the violation is the `@length` MAXIMUM of the instance fleet id a fleet
/// modification resolves.
fn is_a_resolved_fleet_ids_length(steps: &[&str], violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxLength(_))
        && steps == [INSTANCE_FLEET, INSTANCE_FLEET_ID]
}

/// Whether the violation is about the application an application-user-interface read selects,
/// whatever the class: that member is judged by nothing.
fn is_the_application_selector(steps: &[&str]) -> bool {
    steps == [APPLICATION_ID]
}

/// Dispatch [`response_past_the_walk`] on the routing key, one line per operation of
/// [`SERVES_VALUES_PAST_A_CONSTRAINT`].
///
/// The arm's key is the operation type's own name, because this service's one protocol
/// (`smithy_query(query="service_info")`: awsJson1_1) resolves its routing key to the
/// operation shape name, which is also the name of the generated operation type — the same
/// dispatch [`crate::service::declared_patterns`] makes for the same reason.
macro_rules! past_the_walk_by_key {
    ($key:expr, $engine:expr, $svc:expr, $req:expr, $ctx:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        match $key {
            $(
                stringify!($operation) => {
                    let operation =
                        crate::ops::$module::$operation::<Eng>::new(::std::sync::Arc::clone($engine));
                    response_past_the_walk(&operation, $svc, $req, $ctx).await
                }
            )+
            _ => None,
        }
    };
}

/// The answer the operation `key` names gives `req` when every violation of it is a
/// requirement this service does not apply — `None` for every other request, which is then
/// served by the framework's own sequence exactly as it would have been.
pub async fn response_served_past_the_walk<Eng: Send + Sync + 'static>(
    key: &str,
    engine: &::std::sync::Arc<Eng>,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    past_the_walk_by_key!(
        key,
        engine,
        svc,
        req,
        ctx,
        add_instance_fleet::AddInstanceFleet,
        get_on_cluster_app_ui_presigned_url::GetOnClusterAppUIPresignedURL,
        get_persistent_app_ui_presigned_url::GetPersistentAppUIPresignedURL,
        modify_instance_fleet::ModifyInstanceFleet,
        run_job_flow::RunJobFlow,
    )
}

/// `req` served HERE by `operation`, past the constraint walk that would have refused it for
/// a requirement this service does not apply.
///
/// The SAME sequence the framework's own runs — read the input through this service's
/// protocol, call the operation's `handle`, serialize its output or its modelled error — and
/// nothing else, so what is answered is still the operation's own behaviour.
///
/// `None` leaves the request to that sequence: a request the walk finds nothing wrong with, a
/// request carrying a violation this service DOES apply, a walk that filled its collecting
/// bound (which may have left an applied violation out of the set), and a body this service's
/// own codec cannot read into the input at all.
async fn response_past_the_walk<O: Operation>(
    operation: &O,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    // The protocol is read, used and dropped inside each statement below, so nothing borrowed
    // from the service definition is held across an await: `&dyn ErasedServiceDefinition` is
    // not `Sync`.
    let violations = {
        let protocol = svc.definition().protocol();
        ::service_common::validation::refusing_violations::<O>(protocol, req)
    };
    if violations.is_empty()
        || violations.len() >= ::service_common::validation::MAX_VIOLATIONS
        || !violations
            .iter()
            .all(|violation| is_unenforced(O::NAME, violation))
    {
        return None;
    }
    let input = {
        let protocol = svc.definition().protocol();
        read_input::<O>(protocol, req)
    }?;
    let answered = operation.handle(input, ctx).await;
    let protocol = svc.definition().protocol();
    Some(match answered {
        Ok(output) => protocol
            .serialize_output(&output, O::OUTPUT_SCHEMA, O::NAME, O::SUCCESS_STATUS)
            .unwrap_or_else(|error| svc.definition().framework_error_response(error, req)),
        // The modelled error through the shared renderer, so a failure answered here and the
        // same failure answered from the framework's sequence are one response.
        Err(error) => ::service_common::event_stream::error_response(protocol, &error),
    })
}

/// `req` read into `O`'s input shape through this service's own protocol, or `None` when it
/// does not READ as that input at all.
///
/// Deliberately NOT validated: the whole point of this module is to serve a request the
/// constraint walk would have refused for a requirement Amazon EMR does not apply.
fn read_input<O: Operation>(protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Option<O::Input> {
    let mut deserializer = protocol.deserialize_input(req, O::INPUT_SCHEMA).ok()?;
    let read = <O::Input as DeserializableStruct>::deserialize(&mut *deserializer);
    drop(deserializer);
    read.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("-1".to_string()),
            sensitive: false,
        }
    }

    /// The operations table is sorted, which [`serves_values_past_a_constraint`] searches it
    /// as.
    #[test]
    fn the_operations_served_past_the_walk_are_sorted() {
        let mut sorted = SERVES_VALUES_PAST_A_CONSTRAINT.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            SERVES_VALUES_PAST_A_CONSTRAINT, sorted,
            "the operations served past the walk must be sorted, got \
             {SERVES_VALUES_PAST_A_CONSTRAINT:?}"
        );
    }

    /// RULE: exactly three requirements go unapplied — an instance type configuration's
    /// priority FLOOR at whatever depth the input nests it, the maximum length of the
    /// instance fleet id a modification resolves, and every requirement on the application an
    /// application-UI read selects — and each only on an operation that carries the member.
    ///
    /// The rows span the depth the member sits at, the class of violation, the other classes
    /// of violation of the same members, the neighbouring members, and an operation that
    /// carries none of them.
    #[test]
    fn only_the_three_unapplied_requirements_are_served_past_the_walk() {
        // (case, the operation, the violation, whether it goes unapplied)
        let rows: Vec<(&str, &str, Violation, bool)> = vec![
            (
                "a fleet addition's instance type priority below its floor",
                "AddInstanceFleet",
                violation(
                    "instanceFleet.instanceTypeConfigs.1.member.priority",
                    ViolationKind::MinValue("0".to_string()),
                ),
                true,
            ),
            (
                "a fleet modification's instance type priority below its floor",
                "ModifyInstanceFleet",
                violation(
                    "instanceFleet.instanceTypeConfigs.2.member.priority",
                    ViolationKind::MinValue("0".to_string()),
                ),
                true,
            ),
            (
                "a launch's instance type priority below its floor, nested deeper",
                "RunJobFlow",
                violation(
                    "instances.instanceFleets.1.member.instanceTypeConfigs.1.member.priority",
                    ViolationKind::MinValue("0".to_string()),
                ),
                true,
            ),
            (
                "an instance type priority above a maximum",
                "AddInstanceFleet",
                violation(
                    "instanceFleet.instanceTypeConfigs.1.member.priority",
                    ViolationKind::MaxValue("100".to_string()),
                ),
                false,
            ),
            (
                "another member of the same configuration below its floor",
                "AddInstanceFleet",
                violation(
                    "instanceFleet.instanceTypeConfigs.1.member.weightedCapacity",
                    ViolationKind::MinValue("0".to_string()),
                ),
                false,
            ),
            (
                "a priority that is not an instance type configuration's",
                "AddInstanceFleet",
                violation("instanceFleet.priority", ViolationKind::MinValue("0".to_string())),
                false,
            ),
            (
                "the resolved fleet id past its maximum length",
                "ModifyInstanceFleet",
                violation("instanceFleet.instanceFleetId", ViolationKind::MaxLength(256)),
                true,
            ),
            (
                "the resolved fleet id below a minimum length",
                "ModifyInstanceFleet",
                violation("instanceFleet.instanceFleetId", ViolationKind::MinLength(1)),
                false,
            ),
            (
                "the cluster id beside it past its maximum length",
                "ModifyInstanceFleet",
                violation("clusterId", ViolationKind::MaxLength(256)),
                false,
            ),
            (
                "the application a persistent UI read selects, past its maximum length",
                "GetPersistentAppUIPresignedURL",
                violation("applicationId", ViolationKind::MaxLength(256)),
                true,
            ),
            (
                "the application an on-cluster UI read selects, outside its pattern",
                "GetOnClusterAppUIPresignedURL",
                violation("applicationId", ViolationKind::Pattern("[ -~]*".to_string())),
                true,
            ),
            (
                "the persistent UI id beside it, past its maximum length",
                "GetPersistentAppUIPresignedURL",
                violation("persistentAppUIId", ViolationKind::MaxLength(256)),
                false,
            ),
            (
                "an instance type priority on an operation that carries none",
                "DescribeCluster",
                violation(
                    "instanceFleet.instanceTypeConfigs.1.member.priority",
                    ViolationKind::MinValue("0".to_string()),
                ),
                false,
            ),
        ];

        for (case, operation, refused, expected) in &rows {
            let actual = is_unenforced(operation, refused);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unenforced == {expected}, got {actual}"
            );
        }
    }
}
