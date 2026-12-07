// SPDX-License-Identifier: CC0-1.0

//! The SEAM onto the tree's statement of one rule: the modelled `@pattern` the framework's
//! boundary DECLARES but does not APPLY, applied.
//!
//! The rule, the walk that finds those positions and the engine that evaluates their
//! expressions are NOT here — they are `service_common::unapplied_patterns`, which is the home
//! for them, and this module calls it. What is here is the one thing that belongs to this
//! service: its refusal path carries each violation beside the ECHO a clause can state the
//! submitted value with ([`SubmittedEcho`], which the shared collecting walk pairs the
//! violations it finds with), so the clauses that walk could not see have to be stated
//! together with the ones it did WITHOUT losing that pairing.
//!
//! Why the pairing matters, and why a clause added here needs no echo of its own: the echo
//! restores the COLLECTION a clause stated at a collection member quotes, where the walk
//! stored its own `<n> items` summary of one
//! (`service_common::validation_message::quoting_the_submitted_collection`). A clause the
//! boundary could not see is about a SCALAR leaf and already carries that leaf's own value, so
//! it is stated with no collection to restore.
//!
//! WHICH FORM a structure inside such a collection is printed in is this service's own fact,
//! and it is the one the validating front end in front of the service prints: every member the
//! shape declares, in declaration order, with a member the request left unset stated as `null`
//! (`service_common::validation::refusing_violations_with_declared_echoes_rendering_up_to`).
//!
//! HOW MUCH of such a collection is quoted is this service's own fact too, and the other thing
//! stated here: the shared walk holds a composite to a position count and a rendering size, and
//! a service whose model declares a collection longer than its own defaults states both
//! ceilings from that collection's declared maximum ([`MAX_ECHO_POSITIONS`],
//! [`QUOTED_RENDERING_BYTES`]) — so a list one element past the ten thousand
//! `ComplianceItemEntryList` admits is quoted as the list the caller sent, exactly as a list
//! one past a bound of ten is. The second of those is the ceiling one LEAF value is quoted up
//! to as well, which is what this service's rule about a LONG scalar needs. Both are MODEL
//! constants, so the text one refused request can make the walk hold is bounded by the model
//! rather than chosen by the request, and past them the framework's own count summary and its
//! own elision stand.
//!
//! RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
//! `ssm-get-inventory-aggregator-count-bounds` step `task#4`): the clause about an
//! `Aggregators` list past its modelled bound quotes each element as
//! `InventoryAggregator(expression=…, aggregators=null, groups=[…])` — the unset member named
//! and stated as `null`. The same form a HANDLER of this service prints a structure in
//! (`crate::state::ops_metadata`, where a quoted metadata map states its unset member that
//! way), so one reading of that form serves both.

use std::collections::{HashMap, VecDeque};

use ::aws_smithy_schema_server::constraints::Violation;
use ::service_common::unapplied_patterns::{stated_together, unapplied_violations};
use ::service_common::validation::{
    refusing_violations_with_declared_echoes_rendering_up_to, SubmittedEcho,
};
use ::smithy_server_runtime::{Operation, ServerHttpProtocol};

use super::RtRequest;

/// The largest `@length` maximum this service's model declares on a collection, which both
/// ceilings below are read from: ten thousand, which `ComplianceItemEntryList`
/// (`PutComplianceItemsRequest$Items`) and `InventoryItemEntryList` (the entry list an
/// inventory item carries) both declare
/// (`smithy_query(query="shape",shape="ComplianceItemEntryList,InventoryItemEntryList")`).
const LARGEST_COLLECTION_MAXIMUM: usize = 10_000;

/// The most elements of one collection a clause of this service quotes: that maximum plus
/// one, which is the SMALLEST list that breaks the bound and so the longest list such a
/// clause is ever about. A model constant, so no message this service sends is sized by the
/// request.
const QUOTED_ELEMENTS: usize = LARGEST_COLLECTION_MAXIMUM + 1;

/// The members one element of that collection declares
/// (`smithy_query(query="shape",shape="ComplianceItemEntry")`: `Id`, `Title`, `Severity`,
/// `Status`, `Details`), which is how many leaf positions one element costs the walk.
const MEMBERS_PER_ELEMENT: usize = 5;

/// The members the widest input shape of this service declares
/// (`smithy_query(query="shape",shape="CreateAssociationRequest")`: 22), rounded up, which is
/// the slack the ceiling below carries for the members that are not the quoted collection's.
const WIDEST_INPUT_MEMBERS: usize = 32;

/// The member POSITIONS the echo-collecting walk may visit for one request of this service,
/// stated from this model rather than left to the shared default.
///
/// A collection is quoted in a clause only when every one of its elements was walked, so the
/// ceiling is read off the MODEL: the largest collection this model declares, one element past
/// its maximum, each element with its own members, plus the members of the input that carries
/// it. So a caller that sends more elements than the bound admits is still quoted back the
/// list it sent — an `Aggregators` list one past `InventoryAggregatorList`'s `len 1..10` and an
/// `Items` list one past `ComplianceItemEntryList`'s ten thousand alike; past the ceiling the
/// framework's own count summary stands, which is the fail-safe direction.
const MAX_ECHO_POSITIONS: usize = QUOTED_ELEMENTS * MEMBERS_PER_ELEMENT + WIDEST_INPUT_MEMBERS;

/// The bytes one element of such a collection renders to, which the ceiling below is built
/// from: the fixed text of a structure printed over every member its shape declares
/// (`ComplianceItemEntry(id=…, title=…, severity=…, status=…, details=…)`, some sixty
/// characters), the longest value its two REQUIRED members admit (`ComplianceSeverity`'s
/// `INFORMATIONAL` and `ComplianceStatus`'s `NON_COMPLIANT`, thirteen characters each) and the
/// separator between elements — the smallest element the model admits, which is what a list at
/// its modelled maximum is made of.
const BYTES_PER_QUOTED_ELEMENT: usize = 128;

/// The rendering bytes this service's clauses are held to, the other ceiling the shared walk
/// takes from the service.
///
/// THREE things are measured against it, which is why it is a multiple of what one quoted
/// collection takes rather than that rendering alone: ONE composite's rendering — the quoted
/// collection itself — and the renderings the walk keeps while it builds that one, which for a
/// list of structures are the elements' own renderings plus their members'. Four times the
/// collection's rendering covers all three, and every factor in it is a model constant, so the
/// text one refused request makes the walk hold is bounded by the model and not by the
/// request. An element carrying more than [`BYTES_PER_QUOTED_ELEMENT`] of values pushes the
/// collection past this ceiling, where the framework's own count summary stands again.
///
/// It is ALSO the ceiling one LEAF value is quoted up to, because the shared walk holds a
/// composite's rendering and a single value to the one figure — and that is the figure this
/// service's own rule about a long scalar needs: a clause of this service quotes the value the
/// request carried, however long that value was (rule 5 of [`super`]), where the framework's
/// walk stored a 256-byte elision of it. The figure is far past twice the longest string this
/// model bounds (`AttributeValue`, `@length 0..4096`), so a value one character past its own
/// bound is quoted whole under it either way.
const QUOTED_RENDERING_BYTES: usize = 4 * QUOTED_ELEMENTS * BYTES_PER_QUOTED_ELEMENT;

/// Every violation that refuses `req` before `O`'s handler runs, each paired with how a clause
/// can state the value it is about.
///
/// Both halves are the tree's shared ones: the collecting walk
/// ([`refusing_violations_with_declared_echoes_rendering_up_to`]) and the positions whose modelled
/// `@pattern` that walk's own engine declares and does not apply ([`unapplied_violations`]),
/// stated together ([`stated_together`]) in the order one refusal states its clauses. So a
/// requirement the model states reaches a request whichever spelling the model wrote the
/// expression in, and this crate carries no second copy of either walk.
///
/// A request that breaks nothing the boundary skipped is handed back exactly as the shared
/// walk collected it: nothing is reordered for a refusal this seam has nothing to add to.
pub(crate) fn refusing_violations<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    let walked = refusing_violations_with_declared_echoes_rendering_up_to::<O>(
        protocol,
        req,
        MAX_ECHO_POSITIONS,
        QUOTED_RENDERING_BYTES,
    );
    let unapplied = unapplied_violations::<O>(protocol, req);
    if unapplied.is_empty() {
        return walked;
    }
    let stated = stated_together(
        O::INPUT_SCHEMA,
        walked
            .iter()
            .map(|(violation, _)| violation.clone())
            .collect(),
        unapplied,
    );
    // Each stated violation leaves with the echo it arrived with, matched by the violation
    // itself and taken out of the pool so two identical clauses cannot share one echo. The
    // pool is keyed ONCE and each stated violation takes from its own queue, so pairing is
    // linear in the clauses: the walk's own clause ceiling bounds how many there are, and the
    // cost of answering one refused request is not the square of that.
    let mut pool: HashMap<EchoKey, VecDeque<SubmittedEcho>> = HashMap::new();
    for (violation, echo) in walked {
        pool.entry(echo_key(&violation)).or_default().push_back(echo);
    }
    stated
        .into_iter()
        .map(|violation| {
            let echo = pool
                .get_mut(&echo_key(&violation))
                .and_then(VecDeque::pop_front)
                .unwrap_or(SubmittedEcho::Unrendered);
            (violation, echo)
        })
        .collect()
}

/// What two violations are the SAME violation by, for the pairing above: the clause the
/// violation states — which carries its member path and its requirement — beside the two
/// fields that clause does not distinguish on its own, the value it holds and whether the
/// walk withheld it.
///
/// A key rather than the violation itself because the framework's `Violation` is comparable
/// but not hashable, and this stands for exactly its equality: two violations with the same
/// key state the same clause about the same member and hold the same value, which is the one
/// thing the echo is looked up by.
type EchoKey = (String, Option<String>, bool);

/// [`EchoKey`] of one violation.
fn echo_key(violation: &Violation) -> EchoKey {
    (
        violation.message(),
        violation.value.clone(),
        violation.sensitive,
    )
}
