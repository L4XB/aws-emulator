// SPDX-License-Identifier: CC0-1.0

//! The `DryRun` flag a request carries, and the answer EC2 gives it ahead of performing the
//! request — read from the request itself, for the operations this emulator has not written.
//!
//! `DryRun` "checks whether you have the required permissions for the action, WITHOUT
//! ACTUALLY MAKING THE REQUEST, and provides an error response. If you have the required
//! permissions, the error response is DryRunOperation. Otherwise, it is
//! UnauthorizedOperation" (the member's own doc, carried by every input shape that models
//! it). So the flag is a question about the CALLER, answered before the request is performed,
//! and the answer is one of two refusals: the `UnauthorizedOperation` half is the
//! authorization gate's ([`super::authorization`], asked ahead of every operation whether the
//! flag is set or not), and the permitted half is
//! [`crate::state::DRY_RUN_OPERATION`].
//!
//! ## Which half of the answer lives here
//!
//! An operation this emulator HAS written answers the flag itself, at the point its own
//! recorded contract puts it among the checks it makes — before it resolves what the request
//! names, after it, or before it reads the form of an id at all. That placement is a fact of
//! each operation and belongs in its handler.
//!
//! An operation this emulator has NOT written answers the scaffold's HTTP 501
//! `NotImplemented` ([`crate::scaffolded`]), which is the signal that no implementation read
//! the request and nothing was performed — and the flag's answer does not depend on the work
//! the operation would have done, only on the caller's permissions. So that 501 is replaced
//! here by the verdict EC2 gives the flag, which is what a client using `DryRun` as a
//! permission probe (a preflight, a `--dry-run` call) asks for: without it, every such probe
//! reads as a hard failure of the action rather than as the permission answer.
//!
//! A 501 is NOT always that signal, and the difference is the whole of this gate's judgement:
//! a handful of IMPLEMENTED operations answer the same 501 for a MEMBER of the request this
//! emulator holds no state for, where it is a statement about the request rather than about
//! the operation. Those operations are named in
//! [`OPERATIONS_WHOSE_HANDLER_ANSWERS_NOT_IMPLEMENTED`] and their answers are left exactly as
//! the handler gave them: a request for work this emulator cannot perform must never read
//! "the request would have succeeded".
//!
//! Nothing else about such a call changes: the request was performed either way (not at all),
//! and the Region, authorization and fault-injection gates ahead of dispatch have already had
//! their say, so the verdict is only ever given to a caller those gates admitted.
//!
//! ## The other half: a probe the MODEL's own rules would have refused
//!
//! The flag is answered WITHOUT the request being made, so the values the request states for
//! its members are not checked against the rules the model declares for them — an enum
//! catalog, a `@range`, a `@length`, a `@pattern`, `@uniqueItems` — before the verdict is
//! given: a probe carrying such a value is answered the verdict, not the value's refusal. The
//! framework's own reader applies every one of those rules while it BUILDS the input, so by
//! the time a handler could answer the flag the call has already been refused; the verdict is
//! therefore stated for such a call here, at the one place that sees both the request and
//! what the framework answered ([`verdict_for_a_refused_probe`]).
//!
//! Three refusals stay in front of the verdict:
//!
//! * a member the request does not state AT ALL (`@required`), which leaves no request to
//!   probe — the refusal every operation of this service already answers for one, whether or
//!   not the flag is set;
//! * a value no member of its declared TYPE can hold — text that is no integer at all, material
//!   no blob can be read out of — which is a refusal of the request's own form: the flag itself is
//!   read out of that request, so a request that cannot be read is answered for what cannot be
//!   read in it ([`super::integer_parameters`], [`super::blob_parameters`], screened before
//!   [`reading_an_input_that_declares_the_flag`] records the input as one whose probe can be
//!   answered). A value that IS an integer and merely falls outside the WIDTH its member is
//!   declared in is NOT one of them: the width is a bound the member publishes, so the verdict
//!   stands in front of it exactly as it stands in front of the member's `@range`
//!   ([`refused_against_a_value_outside_a_width`]);
//! * a value of the request's OWN members that this service words the refusal of ITSELF and that
//!   is held to no catalog the model declares, which is the service's own request validation
//!   rather than a rule of the model: the service reads that value to decide whether the request
//!   could have succeeded at all, so it is refused ahead of the verdict
//!   ([`refused_by_this_services_own_validation`]) — and the same value held to a CATALOG, for
//!   the operations recorded reading their own members' catalogs first
//!   ([`OPERATIONS_WHOSE_PROBE_FOLLOWS_THE_REQUESTS_OWN_VALUES`]). A value of a SPECIFICATION the
//!   call would have STORED is not one of the request's own
//!   ([`names_one_of_the_requests_own_values`]): the service reads it to store it, not to decide
//!   whether the call could have succeeded.
//!
//! And so does a value outside the catalog one of the MEMBERS EC2 is recorded reading ahead of
//! the probe publishes ([`crate::state::catalog_read_ahead_of_the_dry_run_probe`]), wherever in
//! the input that member sits: WHICH of a request's values EC2 holds to its catalog before it
//! answers the flag is a fact of the MEMBER rather than of the operation carrying it — the
//! recorded traffic has one `CreateFleet` answering a probe the fleet type's own refusal and
//! another answering the verdict for a value outside the catalog its reserved capacity options
//! publish.
//!
//! And so does every value of an operation that answers the probe only once it has READ the
//! request's own values ([`OPERATIONS_WHOSE_PROBE_FOLLOWS_THE_REQUESTS_OWN_VALUES`]): where
//! the probe stands in an operation's sequence is a fact of that operation, so the gate
//! below is not given one whose own sequence puts the verdict last.

use ::std::cell::Cell;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{Violation, ViolationKind};

use super::management_events;
use super::request_parameters::{request_parameters, MAX_PARAMETERS_READ};

/// The member name an ec2Query request carries the flag under, as the model spells the
/// member every operation that takes it declares (`DryRun`).
const DRY_RUN_PARAMETER: &str = "DryRun";

/// The one value of a Smithy `Boolean` that sets the flag. `DryRun=false` is not a dry run:
/// it is an ordinary call.
const SET: &str = "true";

/// The HTTP status the scaffold answers an operation nobody has written with
/// (`crate::scaffolded::Scaffolded::NotImplemented`): the status that says no implementation
/// read the request and nothing was performed.
const NOT_IMPLEMENTED_STATUS: u16 = 501;

/// The operations this crate HAS written whose handler can still answer that 501 ITSELF, for
/// a MEMBER of the request this emulator holds no state for — "AssociateRouteTable with a
/// public IPv4 pool", a `CreateVpcEndpoint` of a kind nothing serves, an IPv6 subnet.
///
/// For those the 501 is a statement about the REQUEST rather than about the operation, so the
/// flag is the handler's own to answer and this gate leaves their answers exactly as they are:
/// a request for work this emulator cannot perform must not read "the request would have
/// succeeded". Every other operation's 501 can only be the whole-operation scaffold.
///
/// Sorted, and kept honest by a census over this crate's own sources rather than by hand: an
/// operation whose file carries no `SCAFFOLDED, NOT IMPLEMENTED` marker and still names
/// `not_implemented` belongs here, which is what
/// `tests/all/dry_run_verdict_and_ordering.rs` asserts.
pub const OPERATIONS_WHOSE_HANDLER_ANSWERS_NOT_IMPLEMENTED: &[&str] = &[
    "AssignPrivateIpAddresses",
    "AssociateRouteTable",
    "AssociateSubnetCidrBlock",
    "AssociateVpcCidrBlock",
    "CreateCapacityReservation",
    "CreateDefaultSubnet",
    "CreateNatGateway",
    "CreateNetworkInterface",
    "CreateRoute",
    "CreateSubnet",
    "CreateVpc",
    "CreateVpcEndpoint",
    "ModifySpotFleetRequest",
    "ModifyVpcEndpoint",
    "ReplaceRoute",
    "RequestSpotFleet",
    "RequestSpotInstances",
    "RunInstances",
    "UnassignPrivateIpAddresses",
];

/// The operations whose probe is answered only after the values the request states for ITS OWN
/// members have been read against the catalogs those members publish, so such a value is refused
/// for the value whether or not the flag is set.
///
/// Where the probe stands among an operation's checks is a fact of that operation, recorded per
/// operation. A LAUNCH is one of the two recorded reading its own members' catalogs first — the
/// type an instance is placed as, its metadata options, its maintenance options, its placement —
/// which is what `tests/all/run_instances_probe_follows_the_requests_own_values.rs` and
/// `tests/all/run_instances_values_refused_before_the_dry_run_verdict.rs` pin; the create of a
/// Reachability Analyzer PATH is the other, which reads the protocol it would analyze for
/// (`tests/all/create_network_insights_path.rs`). Every other operation answers the probe in
/// front of a value held to a catalog, which `tests/all/dry_run_precedes_modelled_value_rules.rs`
/// pins — the ACCESS SCOPE beside the path among them. Only a value whose refusal this service
/// words for the PARAMETER is held in front of the verdict here
/// ([`Probed::refused_against_the_requests_own_catalog_value`]): a value held only to the model's
/// rule is one no operation reads before the flag.
pub const OPERATIONS_WHOSE_PROBE_FOLLOWS_THE_REQUESTS_OWN_VALUES: &[&str] =
    &["CreateNetworkInsightsPath", "RunInstances"];

/// Whether `request` sets the `DryRun` flag.
///
/// The parameters come out of the request's own list, read through the one walk every gate of
/// this front door takes over it ([`super::request_parameters`]) and bounded by the same
/// number, so this gate cannot read a request differently from the ones beside it.
#[must_use]
pub fn requested(request: &RtRequest) -> bool {
    request_parameters(request, MAX_PARAMETERS_READ)
        .any(|(name, value)| name == DRY_RUN_PARAMETER && value.eq_ignore_ascii_case(SET))
}

/// The verdict EC2 gives a `DryRun` request for an operation this emulator has not written,
/// or `None` when the request does not set the flag, when `answered` did not come from the
/// scaffold at all, or when `operation` is one whose own handler answers that 501 for a member
/// of the request ([`OPERATIONS_WHOSE_HANDLER_ANSWERS_NOT_IMPLEMENTED`]).
///
/// The code, the status and the sentence are EC2's own
/// ([`crate::state::DRY_RUN_OPERATION`], [`crate::state::DRY_RUN_OPERATION_STATUS`],
/// [`crate::state::DRY_RUN_OPERATION_MESSAGE`]) — the same three a handler answers the flag
/// with, so one verdict is worded one way whichever side of dispatch states it. The envelope
/// is written through the framework's ec2Query error body and closed by the caller's
/// `stamp_envelope`, so it is shaped exactly like every other error of this service.
#[must_use]
pub fn verdict_for_unwritten_operation(
    request: &RtRequest,
    operation: &str,
    answered: &RtResponse,
) -> Option<RtResponse> {
    if answered.status().as_u16() != NOT_IMPLEMENTED_STATUS
        || OPERATIONS_WHOSE_HANDLER_ANSWERS_NOT_IMPLEMENTED.contains(&operation)
        || !requested(request)
    {
        return None;
    }
    verdict()
}

/// The verdict itself, as the caller reads it.
///
/// The code, the status and the sentence are EC2's own, and the envelope is written through
/// the framework's ec2Query error body, so one verdict is worded and shaped one way whichever
/// of the two gates above states it.
fn verdict() -> Option<RtResponse> {
    let body = ::aws_smithy_schema_server::query_error_body(
        true,
        crate::state::DRY_RUN_OPERATION,
        crate::state::DRY_RUN_OPERATION_MESSAGE,
    );
    let status =
        ::aws_smithy_runtime_api::http::StatusCode::try_from(crate::state::DRY_RUN_OPERATION_STATUS)
            .ok()?;
    // The AUDIT leg ([`management_events`]): what the layer in front held — the scaffold's
    // "not implemented", or the framework's refusal against a rule the model declares — is not
    // what this call was answered with, and a call answered the dry-run verdict WAS served,
    // exactly as one a handler answers the same verdict is. So the outcome recorded for it is
    // the code, the sentence and the status the caller really got.
    management_events::hold_refusal(
        crate::state::DRY_RUN_OPERATION,
        crate::state::DRY_RUN_OPERATION_MESSAGE,
        crate::state::DRY_RUN_OPERATION_STATUS,
        false,
    );
    Some(RtResponse::new(
        status,
        ::aws_smithy_types::body::SdkBody::from(body),
    ))
}

/// What this thread knows about the flag of the call it is serving: whether the input being
/// read declares the flag at all, and whether the framework refused the call against one of the
/// VALUE rules the model declares for its members.
#[derive(Debug, Clone, Copy, Default)]
struct Probed {
    /// The input shape this thread read declares `DryRun`, and the request could be read as
    /// that shape's members — so a probe of it is one this gate can answer.
    probeable: bool,
    /// The framework refused the call against a rule the model declares for a value the
    /// request stated.
    refused_against_a_value: bool,
    /// That refusal was of a value of one of the REQUEST'S OWN members, held to a CATALOG the
    /// model declares, and whose refusal this service words for the parameter itself — the one
    /// refusal an operation is recorded reading before it answers the flag
    /// ([`OPERATIONS_WHOSE_PROBE_FOLLOWS_THE_REQUESTS_OWN_VALUES`]).
    refused_against_the_requests_own_catalog_value: bool,
}

thread_local! {
    /// What this thread knows about the flag of the call it is serving.
    ///
    /// # The invariant this rests on
    ///
    /// Its sides are one poll apart and nothing is awaited between them: the framework's
    /// sequence reads the request through [`super::Ec2QueryEnvelope::deserialize_input`], walks
    /// the value it built against the model's rules, and asks the service to word any violation
    /// it found, all without yielding (`smithy_server_runtime::run_operation_http`) — and the
    /// verdict is read back in the same run, around that dispatch.
    ///
    /// The run about to serve a call CLEARS the slot ([`forget_the_probed_input`]) before
    /// anything is dispatched, so an empty slot — which is what every call the framework did
    /// not refuse reads — answers the refusal exactly as it was answered before, never from
    /// another call's request.
    static PROBED: Cell<Probed> = const {
        Cell::new(Probed {
            probeable: false,
            refused_against_a_value: false,
            refused_against_the_requests_own_catalog_value: false,
        })
    };
}

/// Forget whatever this thread may still know about another call's flag, before a call is
/// served.
pub fn forget_the_probed_input() {
    PROBED.with(|slot| slot.set(Probed::default()));
}

/// Record whether `input_schema` — the input this thread is reading — declares the flag, so a
/// request that states `DryRun` for an operation whose input carries no such member is answered
/// for the parameter it stated rather than given a verdict.
///
/// Called where the request is read ([`super::Ec2QueryEnvelope::deserialize_input`]), AFTER the
/// screens that refuse a value no member of its declared type can hold: such a request is
/// refused for its own form, and this gate leaves that refusal alone.
pub fn reading_an_input_that_declares_the_flag(input_schema: &Schema) {
    let declares = input_schema
        .members()
        .iter()
        .any(|member| super::member_is_named(member, DRY_RUN_PARAMETER));
    PROBED.with(|slot| {
        let mut held = slot.get();
        held.probeable = declares;
        slot.set(held);
    });
}

/// Record that the framework refused this call against a rule the model declares for one of the
/// VALUES the request stated.
///
/// Called from the one seam the framework asks this service to word such a refusal at
/// ([`super::EmulatedService::override_refusal`]), with `worded_by_this_service` saying whether
/// this service has EC2's own code and sentence for THAT PARAMETER
/// ([`super::parameter_refusals::refusal_worded_for_the_parameter`]): what the verdict stands in
/// front of is a rule the MODEL alone imposes, so a value this service validates ITSELF is not
/// one of them.
///
/// A member the request states NO value for is not one of them ([`is_a_stated_value`]), and a
/// refusal that names one at all is that member's: a request the model's own rules find
/// INCOMPLETE is refused for what it left out, whether or not it carries the flag.
pub(super) fn refused_against_a_modelled_value(
    violations: &[Violation],
    worded_by_this_service: bool,
) {
    if violations.is_empty() || !violations.iter().all(is_a_stated_value) {
        return;
    }
    // A value outside the catalog one of the members EC2 is recorded reading AHEAD of the probe
    // publishes: such a probe is answered that member's own refusal rather than the verdict,
    // wherever in the input the member sits — a requirement set a fleet's launch template
    // overrides carry is read exactly as the same member is on the request itself.
    if violations.iter().any(is_read_ahead_of_the_probe) {
        return;
    }
    let the_requests_own_value =
        refused_by_this_services_own_validation(violations, worded_by_this_service);
    // A value this SERVICE reads for itself is not one of them where the rule it broke is not a
    // catalog the model declares: a member the service holds to a rule of its own — the page size
    // a report would page with — is refused by the service's own request validation, which is
    // answered before the flag on every operation.
    if the_requests_own_value && !violations.iter().any(is_held_to_a_declared_catalog) {
        return;
    }
    PROBED.with(|slot| {
        let mut held = slot.get();
        held.refused_against_a_value = true;
        // A value of one of the request's own members, held to a catalog the model declares and
        // worded for the parameter: the one refusal an operation can be recorded reading before
        // it answers the flag, which the verdict's own gate decides per operation
        // ([`verdict_for_a_refused_probe`]).
        held.refused_against_the_requests_own_catalog_value = the_requests_own_value;
        slot.set(held);
    });
}

/// Record that the framework refused this call against a VALUE the request stated under an
/// integer member whose declared WIDTH cannot hold it ([`super::integer_parameters`]).
///
/// The width a member is declared in is a bound that member publishes, so a value outside it is a
/// value outside the member's own rule — which the verdict stands in front of, exactly as it
/// stands in front of a value outside the member's `@range`. It is recorded from the reading
/// rather than from [`refused_against_a_modelled_value`] because such a value stops the
/// framework's walk while the input is BUILT, which earns no violation for this service to word.
pub(super) fn refused_against_a_value_outside_a_width() {
    PROBED.with(|slot| {
        let mut held = slot.get();
        held.refused_against_a_value = true;
        slot.set(held);
    });
}

/// Whether `violation` is about a value held to a CATALOG the model declares.
fn is_held_to_a_declared_catalog(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::EnumValue(_))
}

/// Whether `violation` is about a value outside the catalog one of the MEMBERS EC2 is recorded
/// reading ahead of the probe publishes, read through the one place this service asks that
/// ([`super::parameter_refusals::read_ahead_of_the_dry_run_probe`]) — so the gate and the wording
/// of such a refusal cannot disagree about which member it is.
fn is_read_ahead_of_the_probe(violation: &Violation) -> bool {
    super::parameter_refusals::read_ahead_of_the_dry_run_probe(violation)
}

/// Whether `violations` describe a refusal this SERVICE makes rather than one the model alone
/// imposes: it has EC2's own code and sentence for THAT PARAMETER (`worded_by_this_service`) AND
/// the value at fault is one of the REQUEST'S OWN ([`names_one_of_the_requests_own_values`]).
///
/// Both halves are needed. A value held only to the model's rules answers AWS's own clause, and
/// the service reads nothing of it before the flag — so a probe carrying one is answered the
/// verdict, whatever CODE the refusal carries
/// (`super::parameter_refusals::refusal_worded_for_the_parameter` is what says whether the
/// PARAMETER's own refusal is recorded, rather than which code its class answers). And a value
/// the service DOES word a refusal for is still only read where the request itself states it: a
/// value of a SPECIFICATION the call would have stored (a Fleet's launch-template overrides, a
/// Spot Fleet's launch specifications) is a value of the record the call would write, which the
/// flag's answer stands in front of exactly as it stands in front of every other value the
/// request carries.
fn refused_by_this_services_own_validation(
    violations: &[Violation],
    worded_by_this_service: bool,
) -> bool {
    worded_by_this_service
        && violations.iter().any(names_one_of_the_requests_own_values)
        && !violations.iter().any(is_outside_a_declared_integer_width)
}

/// Whether `violation` is about a value outside the integer WIDTH the model declares for the
/// member — the one violation of that class this service reports itself while reading the request
/// ([`super::integer_parameters`]).
///
/// It is a rule of the MODEL rather than of this service: the width a member is declared in is a
/// bound that member publishes, so the verdict stands in front of it exactly as it stands in front
/// of the member's `@range`. The value that is NO INTEGER AT ALL carries the same kind and is not
/// reached here at all — it is screened in front of the record that makes a probe answerable
/// ([`reading_an_input_that_declares_the_flag`]), the refusal of a request's own form that it is.
fn is_outside_a_declared_integer_width(violation: &Violation) -> bool {
    matches!(&violation.kind, ViolationKind::Pattern(form)
        if form == crate::state::INTEGER_LITERAL_FORM)
}

/// Whether `violation` names a value of the REQUEST'S OWN — a member of the request, or of one
/// of the option structures it carries for itself — as against a value of a specification the
/// call would have STORED.
///
/// A violation names the offending member as a dotted path in lowerCamel
/// (`aws_smithy_schema_server::constraints::path`), and a specification a request carries
/// several of is a LIST entry, so the element position in the path is what tells the two apart:
/// the launch's own `metadataOptions.httpTokens` against a Fleet's
/// `launchTemplateConfigs.1.overrides.1.metadataOptions.httpTokens`.
///
/// A specification a request carries ONE of is told apart by the member it arrives under: a flex
/// cost allocation policy DOCUMENT is the record the call would write
/// ([`crate::state::is_flex_cost_allocation_document_member`]), so a rule over one of its members
/// is a rule over that record exactly as a Fleet's overrides are — the service words EC2's
/// sentence for it, and reads it only to STORE it.
fn names_one_of_the_requests_own_values(violation: &Violation) -> bool {
    let positions_an_entry_of_a_list = violation
        .path
        .split('.')
        .any(|step| !step.is_empty() && step.bytes().all(|byte| byte.is_ascii_digit()));
    !positions_an_entry_of_a_list
        && !crate::state::is_flex_cost_allocation_document_member(&violation.path)
}

/// Whether `violation` is about a VALUE the request stated, rather than about a member it left
/// out: every rule the model declares over a value is one
/// (`aws_smithy_schema_server::ViolationKind`), and an absent `@required` member is not.
fn is_a_stated_value(violation: &Violation) -> bool {
    !matches!(violation.kind, ViolationKind::MissingRequiredMember)
}

/// The verdict EC2 gives a `DryRun` request the framework refused against a rule the MODEL
/// declares for a value the request stated, or `None` when the request does not set the flag,
/// when its input declares no such member, when `operation` answers the probe only once it has
/// read the values its own members state against their catalogs
/// ([`OPERATIONS_WHOSE_PROBE_FOLLOWS_THE_REQUESTS_OWN_VALUES`]), or when the framework refused it
/// for anything else.
///
/// The flag is answered without the request being made, so those values are never reached: a
/// probe carrying one outside its enum catalog, its `@range`, its `@length` or its `@pattern`
/// is answered the verdict rather than the value's refusal — where the same request without the
/// flag is refused for the value exactly as before.
#[must_use]
pub fn verdict_for_a_refused_probe(request: &RtRequest, operation: &str) -> Option<RtResponse> {
    let probed = PROBED.with(Cell::get);
    if !probed.probeable
        || !probed.refused_against_a_value
        || (probed.refused_against_the_requests_own_catalog_value
            && OPERATIONS_WHOSE_PROBE_FOLLOWS_THE_REQUESTS_OWN_VALUES.contains(&operation))
        || !requested(request)
    {
        return None;
    }
    verdict()
}
