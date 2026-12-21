// SPDX-License-Identifier: CC0-1.0

//! The COLLECTION a constraint refusal quotes, for a member whose `@length` the MODEL
//! publishes on a list.
//!
//! A request value outside a constraint the model declares is refused by the validator in
//! front of the operation, in one clause per violation: the value that was rejected, the
//! member position it sat at and the requirement it failed (`1 validation error detected:
//! Value '<value>' at '<member>' failed to satisfy constraint: <requirement>`,
//! [`super::invalid_parameter_value`]). The value half is the only place a request's own
//! input is reported back, so a client comparing it against what it sent has to see its own
//! input there.
//!
//! A `@length` on a LIST is checked ON THE MEMBER, before the validating walk descends into
//! the elements, so the only rendering that walk has for the rejected value is a SUMMARY of
//! its size — `<n> items` — which is not a value any caller sent
//! (`vendor/smithy-schema-server/src/constraints.rs`), and a clause built from it states no
//! value at all. AWS states the collection itself: a list as `[<element>, …]`, with a
//! STRUCTURE element printed over every member its shape declares
//! (`<ShapeName>(<member>=<value>, …)`, a member the request left unset as `null`) — the
//! form the validation layer in front of the service prints a modelled structure in.
//!
//! The seam that can state it is NOT `Service::override_refusal`: that one is handed the
//! violations alone and never the request they were found in, so the collection cannot be
//! recovered there. This module is where it can be — a pre-dispatch pass of this front
//! door's envelope wrapper, beside the two refusals already decided there
//! ([`super::unresolved_reference`], [`super::validator_enforced_members`]), which holds the
//! request and can re-read it.
//!
//! Nothing is re-implemented and no constraint is re-checked in other words: the violations
//! and the renderings come from the tree's shared collecting walk
//! ([`service_common::validation::refusing_violations_with_declared_echoes_rendering_up_to`],
//! which runs the protocol's own deserializer and the framework's own `constraints::validate`
//! and owns every bound on what one clause may quote), the restoring rule is
//! [`service_common::validation_message::quoting_the_submitted_collection`] — which touches
//! ONLY a `@length` clause whose value is that walk's own size summary — and the code, the
//! sentence and the envelope are this service's own
//! ([`super::invalid_parameter_value`]), so a refusal stated here cannot word anything
//! differently from the identical refusal stated on the seam. A request with no such clause
//! is handed on untouched, so every other refusal is answered exactly as before.
//!
//! WHICH operations are passed through it is read off the model: an operation whose input
//! declares no bounded collection member can never earn such a clause, and would only have
//! its body read a second time ([`bounded_collection_members`]).

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::{constraints::Violation, ProtocolError};
use service_common::validation::{
    refusing_violations_with_declared_echoes_rendering_up_to, SubmittedEcho,
};
use service_common::validation_message::{quoting_the_submitted_collection, submitted_collection};
use smithy_server_runtime::{Operation, Refusal, ServerHttpProtocol, Service};

/// How many members the element of this front door's largest bounded collection declares:
/// `UserAuthConfig` declares six — `Description`, `UserName`, `AuthScheme`, `SecretArn`,
/// `IAMAuth` and `ClientPasswordAuthType` (`smithy_query(query="shape",
/// shape="UserAuthConfig",
/// model_path="services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json")`).
const AUTH_ENTRY_MEMBERS: usize = 6;

/// The longest text ONE element of that collection renders to: the shape's name, its member
/// names and the separators the printed form writes between them (under 160 characters
/// together), plus a value at each member held to the maximum the MODEL declares for it —
/// `Description` len 1..1000, `UserName` len 1..128, `SecretArn` (`Arn`) len 20..2048, and
/// the three enumerated members, whose longest published value is under 32 characters.
const MAX_RENDERED_ELEMENT: usize = 160 + 1000 + 128 + 2048 + 3 * 32;

/// The ceiling the rendering of ONE refused collection is kept up to: the most elements a
/// refused list can hold — the published maximum of the largest collection this front door
/// bounds (`UserAuthConfigList`, len 0..200, [`crate::state::MAX_USER_AUTH_CONFIGS`]) plus
/// the one element that breaks that maximum — each at [`MAX_RENDERED_ELEMENT`].
///
/// Read off the model's own maxima, so the text one refusal carries is bounded by the MODEL
/// rather than by the request. Past it the validating walk's own count summary stands and
/// the clause states no value, which is the fail-safe direction.
const MAX_RENDERED_COLLECTION: usize =
    (crate::state::MAX_USER_AUTH_CONFIGS + 1) * MAX_RENDERED_ELEMENT;

/// How many member positions the walk may visit before it stops: a composite renders only
/// from children the walk reached, so the largest bounded collection needs one position per
/// element plus one per member that element carries — `(200 + 1) * (6 + 1)` — and the rest
/// of an input needs the slack beside it. A request that fills it leaves the clause stating
/// the walk's own summary, the same fail-safe direction.
const MAX_RENDERED_POSITIONS: usize =
    (crate::state::MAX_USER_AUTH_CONFIGS + 1) * (AUTH_ENTRY_MEMBERS + 1) + POSITION_SLACK;

/// The positions the members BESIDE the bounded collection are given, so a request carrying
/// the whole collection is still rendered when the input holds other members and other
/// lists.
const POSITION_SLACK: usize = 256;

/// Every violation `req` earns from `O`'s own constraints, each paired with how a clause can
/// state the value it is about — with a STRUCTURE printed over every member its shape
/// declares, which is the form AWS prints an element of a quoted collection in.
///
/// The two ceilings are stated because this front door's largest bounded collection is far
/// past the shared defaults; both are read off the model
/// ([`MAX_RENDERED_POSITIONS`], [`MAX_RENDERED_COLLECTION`]).
fn echoed<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    refusing_violations_with_declared_echoes_rendering_up_to::<O>(
        protocol,
        req,
        MAX_RENDERED_POSITIONS,
        MAX_RENDERED_COLLECTION,
    )
}

/// The violations and value renderings of a request addressed to an operation whose input
/// declares a member the model bounds with a `@length` on a COLLECTION, or `None` for every
/// other operation — whose refusals no clause of this kind can belong to, and whose bodies
/// are therefore not read a second time.
///
/// The list is the MODEL's: these are the inputs of this model that declare such a member —
/// `Auth` (`UserAuthConfigList`, len 0..200) on the two proxy operations, `AssociatedRoles`
/// (`DBClusterAssociatedRoles`, len 0..15) on the cluster create and the three cluster
/// restores, `TargetResourceConfigurations` (`TargetResourceConfigurationList`, len ..20)
/// and `Tables` (`TableIdentifierList`, len 1..100), as each operation's own modelled
/// contract reports them (`smithy_query(query="operation", operation="CreateDBProxy")` ->
/// input member `Auth` -> `UserAuthConfigList`, length 0..200).
fn bounded_collection_members<Eng: Send + Sync + 'static>(
    served: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<Vec<(Violation, SubmittedEcho)>> {
    use crate::ops;
    Some(match served {
        "CreateDBProxy" => echoed::<ops::create_db_proxy::CreateDBProxy<Eng>>(protocol, req),
        "ModifyDBProxy" => echoed::<ops::modify_db_proxy::ModifyDBProxy<Eng>>(protocol, req),
        "CreateDBCluster" => echoed::<ops::create_db_cluster::CreateDBCluster<Eng>>(protocol, req),
        "RestoreDBClusterFromS3" => {
            echoed::<ops::restore_db_cluster_from_s3::RestoreDBClusterFromS3<Eng>>(protocol, req)
        }
        "RestoreDBClusterFromSnapshot" => echoed::<
            ops::restore_db_cluster_from_snapshot::RestoreDBClusterFromSnapshot<Eng>,
        >(protocol, req),
        "RestoreDBClusterToPointInTime" => echoed::<
            ops::restore_db_cluster_to_point_in_time::RestoreDBClusterToPointInTime<Eng>,
        >(protocol, req),
        "CreateBlueGreenDeployment" => {
            echoed::<ops::create_blue_green_deployment::CreateBlueGreenDeployment<Eng>>(
                protocol, req,
            )
        }
        "ResyncIntegration" => {
            echoed::<ops::resync_integration::ResyncIntegration<Eng>>(protocol, req)
        }
        _ => return None,
    })
}

/// Whether this clause is one the pass exists for: a `@length` broken by a COLLECTION, whose
/// value the validating walk left as its own size summary, and for which the request's own
/// collection could be rendered.
fn quotes_a_collection((violation, echo): &(Violation, SubmittedEcho)) -> bool {
    submitted_collection(violation).is_some() && matches!(echo, SubmittedEcho::Rendered(_))
}

/// The refusal `req` earns when at least one of its clauses is about a COLLECTION whose
/// submitted value can be stated, or `None` for every other request — including one refused
/// only by clauses this changes nothing about, which the framework's own channel then
/// answers exactly as before.
///
/// The CODE and the SENTENCE are the ones this front door states for the class
/// ([`super::invalid_parameter_value`], which is also what the refusal seam answers with), so
/// the only difference from the refusal that channel would have rendered is the collection a
/// clause about a collection quotes. The status and the wire envelope come from the
/// framework's own refusal channel.
pub fn refusal<Eng: Send + Sync + 'static>(
    svc: &dyn Service,
    req: &RtRequest,
    served: &str,
) -> Option<RtResponse> {
    // The codec the request is SERVED in, resolved the way the framework's own dispatch
    // resolves it: this service replaces the model-derived one (it reads a boolean member's
    // text in the lexical space the Query wire carries one in), and a pass that read the
    // request with a different codec from the operation behind it would find a different
    // violation set.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    let echoed = bounded_collection_members::<Eng>(served, protocol, req)?;
    if !echoed.iter().any(quotes_a_collection) {
        return None;
    }
    let violations: Vec<Violation> = echoed
        .into_iter()
        .map(|(violation, echo)| quoting_the_submitted_collection(violation, echo))
        .collect();
    let chosen = super::invalid_parameter_value(&Refusal::Invalid(violations.clone()))?;
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(violations),
        Some(chosen),
        req,
    ))
}
