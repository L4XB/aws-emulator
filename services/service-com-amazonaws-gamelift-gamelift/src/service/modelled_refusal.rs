// SPDX-License-Identifier: CC0-1.0

//! How this service states a request it refused for a MODELLED input constraint, before any
//! handler ran: a value outside a declared `@length`, `@range`, `@pattern` or enumerated
//! value set, or a member the model requires that the request left out.
//!
//! # The rule
//!
//! Every such refusal is HTTP 400 with the error code `InvalidRequestException` — "One or
//! more parameter values in the request are invalid" — which this model lists as a COMMON
//! error of every operation it declares (`smithy_query(query="service_info")` reports
//! `common_errors: [InternalServiceException, InvalidRequestException]`), and it is answered
//! in that shape's own body, so the text travels under the member the model spells
//! (`InvalidRequestException$Message`). No model of this service declares a
//! `ValidationException` at all, so a client branching on the codes its SDK models for these
//! calls could never match one.
//!
//! The text is the constraint report AWS words: `<n> validation error(s) detected: ` over one
//! clause per constraint the request broke, joined with `; `, each clause naming the member
//! as the wire spells it (lowerCamel, nested members dotted) and the requirement it broke.
//! Every constraint one request broke is reported in that ONE response rather than one at a
//! time. A clause of this API states NO value — `Value at '<member path>' failed to satisfy
//! constraint: <requirement>` — for every constraint class and for a member that was not
//! there at all, so the report is the same whatever a caller submitted.
//!
//! Only the two things above are this service's: the envelope, the clauses, the member paths
//! and every requirement are rendered by the framework's own constraint walk, and the value
//! half is dropped through the one shared spelling of that drop
//! ([`valueless_clause`]), so no two services word one violation differently.
//!
//! # Why this cannot live in `Service::override_refusal` alone
//!
//! That seam chooses an error CODE and a sentence, not a body: the framework renders a
//! pre-handler refusal from a synthetic shape whose one member is spelled lowercase
//! `message`, so the modelled `Message` is absent from the body entirely however the code is
//! reworded. [`ConstraintRefusal`] closes that: `super`'s `override_operation` serves every
//! modelled operation through it, it asks the framework's OWN boundary walk — read the
//! request into the operation's input shape with the codec of the protocol the request is
//! served in, then run the model's constraint traits over what was read
//! ([`refusing_violations`], the one shared collecting walk over the framework's deserializer
//! and `aws_smithy_schema_server::constraints::validate`, the same call the centralized
//! sequence makes) — what the request breaks, and renders those violations as the modelled
//! `InvalidRequestException`. The rules enforced are therefore exactly the model's, and a
//! request the model accepts is delegated, untouched, to the generated operation in the
//! routing table, so each handler, its state and its 501 are exactly as before.
//!
//! `super`'s `override_refusal` words what the framework still renders itself — a refusal
//! with no modelled operation to read the request against — from the SAME helper
//! ([`refused_for`]), so the two paths cannot state one request two ways.


use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::validation::refusing_violations;
use ::service_common::validation_message::{envelope_over, valueless_clause};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, ServerHttpProtocol, Service, Violation,
};

use crate::ops::types::{InvalidRequestException, SCHEMA_INVALID_REQUEST_EXCEPTION};

/// The wire error code (`__type`) of this service's input-validation refusal: the shape name
/// of the client error the model binds to every operation, which is what an SDK matches on.
pub(super) const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The status that shape's `@httpError` declares
/// (`smithy_query(query="shape",shape="InvalidRequestException")`: `httpError 400`).
pub(super) const INVALID_REQUEST_STATUS: u16 = 400;

/// The greatest number of clauses one report states: the same ceiling the framework's own
/// constraint walk collects violations under, read from the shared statement of it rather
/// than spelled again here, so the report cannot state more than the walk found.
const MAX_CLAUSES: usize = ::service_common::validation::MAX_VIOLATIONS;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table` as a
/// [`ConstraintRefusal`], keyed by the operation's own modelled name — the routing key the
/// protocol resolves and the generated table is keyed by, read off the operation rather than
/// typed again here.
macro_rules! refuse_operations {
    ($table:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(
                    ConstraintRefusal::of::<crate::ops::$module::$operation<Eng>>(),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// Every modelled operation of this service, served through [`ConstraintRefusal`].
///
/// A constraint is a property of the INPUT SHAPE and `InvalidRequestException` is a common
/// error of every operation here, so the check goes in front of all of them — implemented or
/// still scaffolded. A stub answers 501 for a request it could serve and the modelled 400 for
/// one no operation could, which is the order the real service evaluates them in.
///
/// An operation left out of this list keeps the framework's generic envelope — the defect this
/// layer removes — so the list is not left to review: the inline test
/// `every_modelled_operation_states_the_modelled_refusal` drives it against the model's own
/// surface and fails when one operation is missing or keyed differently.
pub(super) fn constraint_refusals<Eng: Send + Sync + 'static>() -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    refuse_operations!(
        table,
        accept_match::AcceptMatch,
        claim_game_server::ClaimGameServer,
        create_alias::CreateAlias,
        create_build::CreateBuild,
        create_container_fleet::CreateContainerFleet,
        create_container_group_definition::CreateContainerGroupDefinition,
        create_fleet::CreateFleet,
        create_fleet_locations::CreateFleetLocations,
        create_game_server_group::CreateGameServerGroup,
        create_game_session::CreateGameSession,
        create_game_session_queue::CreateGameSessionQueue,
        create_location::CreateLocation,
        create_matchmaking_configuration::CreateMatchmakingConfiguration,
        create_matchmaking_rule_set::CreateMatchmakingRuleSet,
        create_player_session::CreatePlayerSession,
        create_player_sessions::CreatePlayerSessions,
        create_script::CreateScript,
        create_vpc_peering_authorization::CreateVpcPeeringAuthorization,
        create_vpc_peering_connection::CreateVpcPeeringConnection,
        delete_alias::DeleteAlias,
        delete_build::DeleteBuild,
        delete_container_fleet::DeleteContainerFleet,
        delete_container_group_definition::DeleteContainerGroupDefinition,
        delete_fleet::DeleteFleet,
        delete_fleet_locations::DeleteFleetLocations,
        delete_game_server_group::DeleteGameServerGroup,
        delete_game_session_queue::DeleteGameSessionQueue,
        delete_location::DeleteLocation,
        delete_matchmaking_configuration::DeleteMatchmakingConfiguration,
        delete_matchmaking_rule_set::DeleteMatchmakingRuleSet,
        delete_scaling_policy::DeleteScalingPolicy,
        delete_script::DeleteScript,
        delete_vpc_peering_authorization::DeleteVpcPeeringAuthorization,
        delete_vpc_peering_connection::DeleteVpcPeeringConnection,
        deregister_compute::DeregisterCompute,
        deregister_game_server::DeregisterGameServer,
        describe_alias::DescribeAlias,
        describe_build::DescribeBuild,
        describe_compute::DescribeCompute,
        describe_container_fleet::DescribeContainerFleet,
        describe_container_group_definition::DescribeContainerGroupDefinition,
        describe_container_group_port_mappings::DescribeContainerGroupPortMappings,
        describe_ec2_instance_limits::DescribeEC2InstanceLimits,
        describe_fleet_attributes::DescribeFleetAttributes,
        describe_fleet_capacity::DescribeFleetCapacity,
        describe_fleet_deployment::DescribeFleetDeployment,
        describe_fleet_events::DescribeFleetEvents,
        describe_fleet_location_attributes::DescribeFleetLocationAttributes,
        describe_fleet_location_capacity::DescribeFleetLocationCapacity,
        describe_fleet_location_utilization::DescribeFleetLocationUtilization,
        describe_fleet_port_settings::DescribeFleetPortSettings,
        describe_fleet_utilization::DescribeFleetUtilization,
        describe_game_server::DescribeGameServer,
        describe_game_server_group::DescribeGameServerGroup,
        describe_game_server_instances::DescribeGameServerInstances,
        describe_game_session_details::DescribeGameSessionDetails,
        describe_game_session_placement::DescribeGameSessionPlacement,
        describe_game_session_queues::DescribeGameSessionQueues,
        describe_game_sessions::DescribeGameSessions,
        describe_instances::DescribeInstances,
        describe_matchmaking::DescribeMatchmaking,
        describe_matchmaking_configurations::DescribeMatchmakingConfigurations,
        describe_matchmaking_rule_sets::DescribeMatchmakingRuleSets,
        describe_player_sessions::DescribePlayerSessions,
        describe_runtime_configuration::DescribeRuntimeConfiguration,
        describe_scaling_policies::DescribeScalingPolicies,
        describe_script::DescribeScript,
        describe_vpc_peering_authorizations::DescribeVpcPeeringAuthorizations,
        describe_vpc_peering_connections::DescribeVpcPeeringConnections,
        get_compute_access::GetComputeAccess,
        get_compute_auth_token::GetComputeAuthToken,
        get_game_session_log_url::GetGameSessionLogUrl,
        get_instance_access::GetInstanceAccess,
        get_player_connection_details::GetPlayerConnectionDetails,
        list_aliases::ListAliases,
        list_builds::ListBuilds,
        list_compute::ListCompute,
        list_container_fleets::ListContainerFleets,
        list_container_group_definition_versions::ListContainerGroupDefinitionVersions,
        list_container_group_definitions::ListContainerGroupDefinitions,
        list_fleet_deployments::ListFleetDeployments,
        list_fleets::ListFleets,
        list_game_server_groups::ListGameServerGroups,
        list_game_servers::ListGameServers,
        list_locations::ListLocations,
        list_scripts::ListScripts,
        list_tags_for_resource::ListTagsForResource,
        put_scaling_policy::PutScalingPolicy,
        register_compute::RegisterCompute,
        register_game_server::RegisterGameServer,
        request_upload_credentials::RequestUploadCredentials,
        resolve_alias::ResolveAlias,
        resume_game_server_group::ResumeGameServerGroup,
        search_game_sessions::SearchGameSessions,
        start_fleet_actions::StartFleetActions,
        start_game_session_placement::StartGameSessionPlacement,
        start_match_backfill::StartMatchBackfill,
        start_matchmaking::StartMatchmaking,
        stop_fleet_actions::StopFleetActions,
        stop_game_session_placement::StopGameSessionPlacement,
        stop_matchmaking::StopMatchmaking,
        suspend_game_server_group::SuspendGameServerGroup,
        tag_resource::TagResource,
        terminate_game_session::TerminateGameSession,
        untag_resource::UntagResource,
        update_alias::UpdateAlias,
        update_build::UpdateBuild,
        update_container_fleet::UpdateContainerFleet,
        update_container_group_definition::UpdateContainerGroupDefinition,
        update_fleet_attributes::UpdateFleetAttributes,
        update_fleet_capacity::UpdateFleetCapacity,
        update_fleet_port_settings::UpdateFleetPortSettings,
        update_game_server::UpdateGameServer,
        update_game_server_group::UpdateGameServerGroup,
        update_game_session::UpdateGameSession,
        update_game_session_queue::UpdateGameSessionQueue,
        update_matchmaking_configuration::UpdateMatchmakingConfiguration,
        update_runtime_configuration::UpdateRuntimeConfiguration,
        update_script::UpdateScript,
        validate_matchmaking_rule_set::ValidateMatchmakingRuleSet,
    );
    table
}

/// How this service states a refusal the framework renders ITSELF: the same code and the same
/// report, which is all [`Refused`] can carry.
///
/// `None` for anything that is not a constraint refusal (an unauthenticated caller keeps the
/// framework's own 403 code and wording) and for an empty violation set, which is not a
/// refusal at all.
pub(super) fn refused_for(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    Some(Refused {
        code: INVALID_REQUEST_EXCEPTION.to_string(),
        message: refusal_report(violations)?,
    })
}

/// The whole text one refusal carries: the framework's envelope over the framework's clauses,
/// with the value half dropped from every one of them.
///
/// `None` when there is no violation to state.
fn refusal_report(violations: &[Violation]) -> Option<String> {
    let clauses: Vec<String> = violations
        .iter()
        .take(MAX_CLAUSES)
        // A clause whose value half the framework did not write the way the shared drop
        // expects keeps the framework's own text rather than losing the clause altogether:
        // the fail-safe direction, since a dropped clause is a violation the caller is never
        // told about.
        .map(|violation| valueless_clause(violation).unwrap_or_else(|| violation.message()))
        .collect();
    envelope_over(&clauses)
}

/// This service's modelled refusal of the request `Op` cannot be served from, or `None` when
/// the request breaks no constraint the model declares — in which case it goes on to the
/// generated operation and is served exactly as before.
///
/// This is the boundary walk the framework runs, in the framework's order and with the
/// framework's own code, reached through the ONE shared collecting walk every service that
/// words its own pre-handler refusal uses. Only the ENVELOPE and the dropped value half are
/// this service's.
fn modelled_refusal<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<InvalidRequestException> {
    let violations = refusing_violations::<Op>(protocol, req);
    refusal_report(&violations).map(|message| InvalidRequestException {
        message: Some(message),
    })
}

/// One modelled operation, wrapped so the refusal that precedes its handler — a value outside
/// a constraint the model declares, or a member it requires that the request left out — is
/// answered in this service's own `InvalidRequestException` rather than in the framework's
/// generic envelope.
///
/// NOT generic in the operation: everything the body below needs from one is its NAME and the
/// refusal its own input earns — a name and a function pointer — so one copy of that body
/// serves every wrapped operation rather than one copy per operation in every binary that
/// links this service. It holds no operation instance and no engine, and delegates a request
/// it does not refuse to the one instance the generated routing table built from the shared
/// engine — so there is no second instance of any operation and no second store.
///
/// The cost is DELIBERATE: a request this wrapper does not refuse is read twice, once here and
/// once in the operation's own sequence, because the framework hands no already-built input to
/// an operation.
struct ConstraintRefusal {
    /// The operation's own name: the key the generated routing table holds it under, and the
    /// operation a refused request is recorded against.
    operation: &'static str,
    /// The refusal this operation's own input earns ([`modelled_refusal`]).
    refusal: ModelledRefusalOf,
}

/// How [`ConstraintRefusal`] asks what one request's input earns: [`modelled_refusal`] for ONE
/// operation, passed as a pointer so the body below is compiled once rather than once per
/// operation.
type ModelledRefusalOf = fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<InvalidRequestException>;

impl ConstraintRefusal {
    /// The wrapper for one operation type.
    fn of<Op: Operation>() -> Self {
        Self {
            operation: Op::NAME,
            refusal: modelled_refusal::<Op>,
        }
    }
}

impl ErasedOperation for ConstraintRefusal {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let started = std::time::Instant::now();
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across that await
            // would make this future non-`Send`.
            let refused = {
                let definition = svc.definition();
                // The collecting walk reads the request with the codec of the protocol THIS
                // REQUEST is served in, which this model declares two of (`awsJson1_1` and
                // `rpcv2Cbor`): the first-declared codec would read a CBOR body as JSON, find
                // no member at all and so state nothing about a request it cannot parse.
                let wire = definition.wire_protocol(req);
                if wire.is_unrecognised() {
                    // A request naming none of this service's protocols has no envelope to be
                    // refused in; the framework answers it its own way.
                    None
                } else {
                    let protocol = wire.protocol();
                    (self.refusal)(protocol, req).and_then(|exception| {
                        // Serialized through the protocol of the request, exactly as a
                        // handler-returned `InvalidRequestException` is: the same body member
                        // (`Message`), the same `__type`, and the status the model declares.
                        protocol
                            .serialize_error(
                                &exception,
                                &SCHEMA_INVALID_REQUEST_EXCEPTION,
                                INVALID_REQUEST_EXCEPTION,
                                INVALID_REQUEST_STATUS,
                            )
                            .map_err(|error| {
                                // A modelled error that will not serialize leaves the request
                                // to the framework, which refuses it in the generic envelope
                                // — the very divergence this wrapper removes, so it is logged
                                // rather than passed over silently.
                                ::tracing::warn!(
                                    operation = self.operation,
                                    %error,
                                    "the modelled InvalidRequestException would not \
                                     serialize; this refusal falls back to the framework's \
                                     generic envelope"
                                );
                            })
                            .ok()
                    })
                }
            };
            if let Some(response) = refused {
                // The row the framework's own sequence would have recorded for this request,
                // so a refusal answered here is not a hole in the telemetry series.
                record_refusal(ctx, self.operation, started.elapsed());
                return response;
            }
            // Nothing to state: the request is served by the generated operation, which runs
            // the whole framework sequence (deserialize, validate, handle, serialize) plus its
            // telemetry over the same bytes. Reached through the routing table rather than
            // through `override_operation`, which would route straight back here.
            let served = svc.definition().routing_table().get(self.operation);
            match served {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this wrapper is only reachable under the key the
                // generated table registered. Answer the framework's own no-such-operation
                // response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the request's
    /// routing key names, which is what the model bakes them on, so wrapping an operation
    /// cannot change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// Record the refusal answered above as the operation row the framework's sequence would have
/// recorded: the same classification (from the status and error code this refusal carries),
/// the same folded handle (this service's signing name and the operation's own name), and the
/// same already-sanitized request metadata. Gated on a client collecting, exactly as the
/// framework gates it.
fn record_refusal(
    ctx: &OperationContext<'_>,
    operation: &'static str,
    latency: std::time::Duration,
) {
    if !::emulator_telemetry::recording_active() {
        return;
    }
    let handle = ::emulator_telemetry::OperationHandle::folded(
        ctx.identity().signing_name_static(),
        operation,
    );
    ::emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(::emulator_telemetry::OperationFailure::classify(
            INVALID_REQUEST_STATUS,
            INVALID_REQUEST_EXCEPTION,
        )),
        ::smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers)
            .into_metadata(),
    );
}

#[cfg(test)]
mod tests {
    //! The WORDS of a refusal, and the SURFACE it covers. Which request earns one, and the
    //! body it reaches the wire in, are driven end to end over the production dispatch path
    //! in `tests/all/refusal_message_wording.rs`.

    use super::*;
    use ::aws_smithy_schema_server::constraints::ViolationKind;
    use std::sync::Arc;

    /// A violation of `kind` at `path`, as the framework's walk records one for a value it
    /// refused (`value`) or for a member that was not there at all (`None`).
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: every constraint class is stated as one clause naming the member and the
    /// requirement and NO value, inside the `1 validation error detected: ` envelope, under
    /// the code `InvalidRequestException`.
    ///
    /// The rows span the classes this service's model declares — a `@pattern`, both `@length`
    /// bounds, a `@range` floor and ceiling, an enumerated value set, and a member the model
    /// requires that the request left out — and the member paths span a top-level member and a
    /// nested one.
    #[test]
    fn every_constraint_class_is_one_valueless_clause() {
        // (case, the violation the walk recorded, the clause expected)
        let rows: [(&str, Violation, &str); 8] = [
            (
                "a value outside a pattern",
                violation(
                    "gameServerGroupName",
                    ViolationKind::Pattern(
                        r"^([a-zA-Z0-9-\.]+|arn:.*:gameservergroup\/[a-zA-Z0-9-\.]+)$"
                            .to_string(),
                    ),
                    Some("not a group name"),
                ),
                "Value at 'gameServerGroupName' failed to satisfy constraint: Member must \
                 satisfy regular expression pattern: \
                 ^([a-zA-Z0-9-\\.]+|arn:.*:gameservergroup\\/[a-zA-Z0-9-\\.]+)$",
            ),
            (
                "a value under a length floor",
                violation("gameServerId", ViolationKind::MinLength(3), Some("ab")),
                "Value at 'gameServerId' failed to satisfy constraint: Member must have \
                 length greater than or equal to 3",
            ),
            (
                "a value over a length ceiling",
                violation("placementId", ViolationKind::MaxLength(48), Some("x")),
                "Value at 'placementId' failed to satisfy constraint: Member must have length \
                 less than or equal to 48",
            ),
            (
                "a number under a range floor",
                violation("limit", ViolationKind::MinValue("1".to_string()), Some("0")),
                "Value at 'limit' failed to satisfy constraint: Member must have value \
                 greater than or equal to 1",
            ),
            (
                "a number over a range ceiling",
                violation(
                    "desiredInstances",
                    ViolationKind::MaxValue("100".to_string()),
                    Some("500"),
                ),
                "Value at 'desiredInstances' failed to satisfy constraint: Member must have \
                 value less than or equal to 100",
            ),
            (
                "a value outside an enumerated set",
                violation(
                    "utilizationStatus",
                    ViolationKind::EnumValue(vec![
                        "AVAILABLE".to_string(),
                        "UTILIZED".to_string(),
                    ]),
                    Some("BUSY"),
                ),
                "Value at 'utilizationStatus' failed to satisfy constraint: Member must \
                 satisfy enum value set: [AVAILABLE, UTILIZED]",
            ),
            (
                "a nested collection under its length floor",
                violation(
                    "runtimeConfiguration.serverProcesses",
                    ViolationKind::MinLength(1),
                    Some("0 items"),
                ),
                "Value at 'runtimeConfiguration.serverProcesses' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1",
            ),
            (
                "a member the model requires that the request left out",
                violation("fleetId", ViolationKind::MissingRequiredMember, None),
                "Value at 'fleetId' failed to satisfy constraint: Member must not be null",
            ),
        ];

        for (case, violated, clause) in rows {
            let refused = refused_for(&Refusal::Invalid(vec![violated]))
                .unwrap_or_else(|| panic!("case {case:?}: one violation is a refusal"));
            assert_eq!(
                refused.code, INVALID_REQUEST_EXCEPTION,
                "case {case:?}: expected {INVALID_REQUEST_EXCEPTION:?}, got {:?}",
                refused.code
            );
            let expected = format!("1 validation error detected: {clause}");
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: every constraint one request broke is reported in ONE response — the count the
    /// envelope states is the number of clauses, and the clauses are joined with `; ` in the
    /// order the walk found them.
    #[test]
    fn every_violation_of_one_request_is_reported_together() {
        // (case, the violations the walk recorded, the whole report expected)
        let rows: [(&str, Vec<Violation>, &str); 3] = [
            (
                "one member breaking two of its own constraints",
                vec![
                    violation("instanceId", ViolationKind::MinLength(19), Some("i-1")),
                    violation(
                        "instanceId",
                        ViolationKind::Pattern("^i-[0-9a-zA-Z]{17}$".to_string()),
                        Some("i-1"),
                    ),
                ],
                "2 validation errors detected: Value at 'instanceId' failed to satisfy \
                 constraint: Member must have length greater than or equal to 19; Value at \
                 'instanceId' failed to satisfy constraint: Member must satisfy regular \
                 expression pattern: ^i-[0-9a-zA-Z]{17}$",
            ),
            (
                "two members each breaking one constraint",
                vec![
                    violation("gameServerId", ViolationKind::MinLength(3), Some("a")),
                    violation("limit", ViolationKind::MinValue("1".to_string()), Some("0")),
                ],
                "2 validation errors detected: Value at 'gameServerId' failed to satisfy \
                 constraint: Member must have length greater than or equal to 3; Value at \
                 'limit' failed to satisfy constraint: Member must have value greater than \
                 or equal to 1",
            ),
            (
                "three violations, one of them an absent member",
                vec![
                    violation("fleetId", ViolationKind::MissingRequiredMember, None),
                    violation(
                        "limit",
                        ViolationKind::MaxValue("100".to_string()),
                        Some("500"),
                    ),
                    violation("nextToken", ViolationKind::MinLength(1), Some("")),
                ],
                "3 validation errors detected: Value at 'fleetId' failed to satisfy \
                 constraint: Member must not be null; Value at 'limit' failed to satisfy \
                 constraint: Member must have value less than or equal to 100; Value at \
                 'nextToken' failed to satisfy constraint: Member must have length greater \
                 than or equal to 1",
            ),
        ];

        for (case, violations, expected) in rows {
            let refused = refused_for(&Refusal::Invalid(violations))
                .unwrap_or_else(|| panic!("case {case:?}: these violations are a refusal"));
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: nothing to state is no refusal, and a refusal that is not about the request's
    /// VALUES keeps the framework's own wording.
    #[test]
    fn only_a_constraint_refusal_is_reworded() {
        assert!(
            refused_for(&Refusal::Invalid(Vec::new())).is_none(),
            "an empty violation set must not be worded as a refusal"
        );
        assert!(
            refused_for(&Refusal::Unauthenticated).is_none(),
            "an authentication refusal keeps the framework's own 403 code and wording"
        );
    }

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-gamelift-gamelift.json"
    );

    /// RULE applied to the whole surface: every operation the model declares is served through
    /// [`ConstraintRefusal`], under the same key the generated routing table is keyed by — so
    /// a request refused for a modelled constraint is answered in the modelled shape wherever
    /// it is sent, not only on the operations a recording happened to cover.
    ///
    /// The names come from the MODEL rather than from a second hand-written list, so an
    /// operation missing from `refuse_operations!` fails here instead of silently answering a
    /// constraint refusal in the framework's generic envelope — and a key spelled differently
    /// from the generated table's fails here instead of silently never being reached by
    /// `override_operation`.
    #[test]
    fn every_modelled_operation_states_the_modelled_refusal() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert_eq!(
            operations.len(),
            120,
            "case \"the model's surface\": expected this service's 120 operations, got {}",
            operations.len()
        );

        let service = super::super::EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation:?}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.refusals.get(operation).is_some(),
                "case {operation:?}: every modelled operation is served through \
                 ConstraintRefusal; this one is missing from refuse_operations!, so a \
                 constraint refusal of it is answered in the framework's generic envelope \
                 instead of the modelled InvalidRequestException"
            );
        }
    }
}
