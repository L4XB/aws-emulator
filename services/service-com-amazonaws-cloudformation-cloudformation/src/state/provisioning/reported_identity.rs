// SPDX-License-Identifier: CC0-1.0

//! Which PHYSICAL IDENTIFIER a deployment leaves on the record of a resource it could not
//! carry through, and which identifier its events name.
//!
//! One concern, in its own file so [`super`] stays inside the length the build holds every
//! file to: the walk that reads these lives there.

use super::*;

/// Report NO instance on the cleanup events of a replaced resource whose identifier the
/// REPLACEMENT KEPT.
///
/// `StackEvent$PhysicalResourceId` is "the name or unique identifier associated with the
/// physical instance of the resource", so an event names the instance it is ABOUT. A
/// replacement is created under an identifier of its own, and the cleanup of the resource it
/// replaced names that resource; where the two carry ONE identifier — a child resource whose
/// name moved to another parent, a name that is unique only inside one
/// ([`crate::state::physical_name::scope_of`]) — that identifier now names the resource the stack
/// RECORDS, so naming it on the old half's event would name another resource's instance.
/// Such an event names an empty one, exactly as the event that opens a create does
/// ([`ResourceTransition::creating`]): the member is reported, and what it reports is that
/// the event names no instance of its own.
///
/// Applied to the transitions of the walk that takes down what this deployment REPLACED
/// ([`Policies::Replaced`]) and to no other, so a removal of a resource the deployment no
/// longer declares — which the stack records nothing else under — still names what it took
/// down. `recorded` is what the stack records after the deployment's own changes, which is
/// the set the identifier would otherwise be read against.
pub(super) fn name_no_instance_where_the_identifier_was_kept(
    transitions: &mut [ResourceTransition],
    recorded: &[StoredResource],
) {
    for transition in transitions {
        let kept = recorded.iter().any(|resource| {
            resource.logical_id == transition.logical_id
                && resource.resource_type == transition.resource_type
                && Some(&resource.physical_resource_id) == transition.physical_resource_id.as_ref()
        });
        if kept {
            transition.physical_resource_id = Some(String::new());
        }
    }
}

/// Forget the identifier the naming rules computed for a resource whose FIRST create was
/// never ISSUED at all.
///
/// `StackResource$PhysicalResourceId` is "the name or unique identifier associated with the
/// physical instance of the resource", and a create CloudFormation refused before asking
/// anybody — a Hook's veto, a name another resource of the stack holds, a reference it could
/// not resolve, a tag key it will not pass on, a custom resource it could not send a request
/// for — put no identifier in force for the resource: the computed value was only a STAND-IN a
/// reference was resolved against until the create answered
/// ([`crate::state::template::return_values`]), and no create was ever made. The resource is
/// therefore reported with NO identifier rather than with one that resolves to nothing in the
/// service that would own it.
///
/// A create CloudFormation DID issue is the other case, and the identifier it issued it under
/// stays on the record whatever that create answered ([`forget_unassigned_identity`]).
///
/// Only a FIRST create, judged by the status the resource's failure is reported under: a
/// refused REPLACEMENT leaves the resource the stack already has in place, under the identity
/// it really carries, and that identity is not this deployment's to forget.
pub(super) fn forget_uncreated_identity(resource: &mut StoredResource, reporting: Reporting) {
    if reporting.failed != crate::state::resource_status::CREATE_FAILED {
        return;
    }
    resource.physical_resource_id.clear();
}

/// Forget the identifier a resource whose create the OWNING SERVICE refused has on record,
/// where no identifier was ever in force for it.
///
/// CloudFormation reports a resource's physical id for the whole of its lifecycle once an
/// identifier IS in force, whatever `ResourceStatus` the resource is in: a create issued under
/// the identifier CloudFormation decided — the physical NAME the declaration stated, or the one
/// the naming rules generated for it ([`crate::state::template::return_values`]) — leaves that
/// identifier the one the resource is addressed by through the failure the refusal reports and
/// the deletion a rollback then makes. It is the only handle a client auditing a failed
/// deployment has on the resource the stack acted on, and what tells that resource apart from
/// one CloudFormation never attempted.
///
/// What is forgotten is an identifier the create was NOT issued under
/// ([`issued_under_its_identity`]): there the record carried a stand-in only the create's own
/// answer could have replaced ([`adopt_minted_identity`]), and a create that answered nothing
/// replaced it with nothing — so the resource reports no identifier rather than one that names
/// nothing anywhere.
pub(super) fn forget_unassigned_identity(
    resource: &mut StoredResource,
    reporting: Reporting,
    refusal: &Refusal,
) {
    if issued_under_its_identity(resource, refusal) {
        return;
    }
    forget_uncreated_identity(resource, reporting);
}

/// Whether the create CloudFormation made for this resource was ISSUED UNDER the identifier
/// the record carries — so that identifier is in force whatever the create then answered.
///
/// It is, for a type whose physical id is the resource's own NAME: CloudFormation decides that
/// name before it calls anybody and the create carries it, so the identifier is in force from
/// then on. Three things say it is not:
///
/// * a call NO service answered was issued to nobody at all ([`unanswered_call`]), so the
///   resource is in the position of one CloudFormation refused itself;
/// * a type whose physical id the owning service ASSIGNS
///   ([`crate::state::template::identity_is_service_assigned`]) has none until that service
///   answers one;
/// * an identifier that is not a name but a value DERIVED from one — the ARN of the created
///   resource, or the address the owning service reports it at
///   ([`crate::state::template::identity_is_a_reported_address`]) — is likewise established by
///   the create's answer: the create carried the declared name, and the derived value stood in
///   for what that service would report ([`repoint_references`]).
pub(super) fn issued_under_its_identity(resource: &StoredResource, refusal: &Refusal) -> bool {
    !unanswered_call(refusal)
        && !crate::state::template::identity_is_service_assigned(&resource.resource_type)
        && !crate::state::template::identity_is_a_reported_address(&resource.resource_type)
        && !resource.physical_resource_id.starts_with(ARN_PREFIX)
}

/// What every ARN opens with, which is what says an identifier is an ARN rather than a name.
pub(super) const ARN_PREFIX: &str = "arn:";

/// Whether a refusal is the emulator's own router reporting that NO service answered the call:
/// none is registered for the request, or more than one claims it
/// ([`in_process_calls::UNANSWERED_CALL_CODES`]), as against a code a service itself answered
/// the call with.
pub(super) fn unanswered_call(refusal: &Refusal) -> bool {
    in_process_calls::UNANSWERED_CALL_CODES
        .iter()
        .any(|code| *code == refusal.code)
}
