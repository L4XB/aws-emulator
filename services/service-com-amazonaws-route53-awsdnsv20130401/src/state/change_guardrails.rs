// SPDX-License-Identifier: CC0-1.0

//! The CHANGE GUARDRAILS a hosted zone has turned on, which of them apply to a zone at all,
//! which of them the zone's TIER offers, and how a change batch is held against the ones
//! that are on.
//!
//! `ChangeGuardrail`'s own documentation: "A Change Guardrail and its status. A Change
//! Guardrail checks each change to the records in a hosted zone, and rejects the change if
//! the check fails. … When you submit a `ChangeResourceRecordSets` request, Route 53 checks
//! each change against every guardrail that is turned on. If a check fails, Route 53 rejects
//! the whole request and returns an error that identifies the guardrail. If every check
//! passes, Route 53 applies the changes." So a guardrail is not decoration: which ones are
//! ON is per-zone state, and the change path reads that state to decide.
//!
//! Which guardrails exist is the SERVICE's catalog ([`crate::state::CHANGE_GUARDRAILS`]);
//! which of them a zone MAY turn on is decided by the zone's tier
//! ([`ADVANCED_TIER_GUARDRAILS`]); which of them ARE on is per-zone state, and
//! `CreateHostedZone$ChangeGuardrails` and `UpdateHostedZoneFeatures$ChangeGuardrails` are
//! the two requests that set it.
//!
//! Three properties of the catalog are the service's rather than the caller's, and every
//! projection and every write reads them from here:
//!
//! * which guardrails a NEW zone has on ([`on_a_new_zone`]) — the ones its TIER includes,
//!   which Route 53 turns on itself, over which the create's own list is applied;
//! * which guardrails apply to a zone of that kind at all ([`applies_to_zone`]) — a check
//!   documented as applying only to public hosted zones is no guardrail of a private one;
//! * which guardrails the SERVICE manages itself ([`ALWAYS_ON`]) — a check over Route 53's
//!   own delegation data is one no request may configure and one every tier includes
//!   ([`managed_on_zone`]), so every zone it applies to holds it ON in its own set and every
//!   projection of such a zone reports it `ENABLED`;
//! * which guardrails the zone's TIER lets a request turn on or off ([`available_in_tier`]) —
//!   "The tier of the hosted zone determines which guardrails it includes and which ones you
//!   can turn on" (`ChangeGuardrail$Name`).
//!
//! A request names SOME guardrails and a status for each, so it is applied to the set the
//! zone holds rather than replacing it: a guardrail the request does not name keeps the
//! status it had. The whole request is validated before anything is committed, so a request
//! naming one unusable entry leaves the zone exactly as it was.
//!
//! [`change_problems`] evaluates the four guardrails whose subject is state this store holds:
//! `NS_FORMAT_CHECK` and `NS_DELEGATION_AUTHORITY_CHECK` judge the NS values a change
//! CARRIES against Route 53's own name-server namespace and the hosted zones those name
//! servers serve, `NS_OCCLUSION_CHECK` judges where a record set STANDS in the zone's name
//! tree, and `ALIAS_TARGET_CHECK` judges what an alias of the zone still routes to. The
//! remaining two reject a DELETE because of LIVE TRAFFIC — whether a record still receives
//! queries, and whether resolvers are still referred to a delegation — which no state this
//! emulator holds records, so a zone that has turned one of those on reports it on and still
//! sees its changes applied. Every guardrail this module DOES evaluate is evaluated for every
//! zone that has turned it on.

use std::collections::{BTreeMap, BTreeSet};

use crate::ops::types::{ChangeGuardrail, ResourceRecordSet};
use crate::state::zone_tree::{self, RECORD_TYPE_NS};
use crate::state::{
    canonical_dns_name, dns_sort_key, name_server_form, normalize_zone_id, DnsNameKey, RecordKey,
    StoredZone, CHANGE_GUARDRAILS, CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED,
    HOSTED_ZONE_TIER_ADVANCED,
};

/// The guardrail that "rejects an NS record whose value looks like a Route 53 name server
/// but isn't one" (`ChangeGuardrail$Name`).
pub const NS_FORMAT_CHECK: &str = "NS_FORMAT_CHECK";

/// The guardrail that "rejects an NS record that delegates a subdomain to Route 53 name
/// servers that don't host it" and that, by the same documentation, "applies only to public
/// hosted zones".
pub const NS_DELEGATION_AUTHORITY_CHECK: &str = "NS_DELEGATION_AUTHORITY_CHECK";

/// The guardrails that apply only to PUBLIC hosted zones.
///
/// `ChangeGuardrail$Name`'s own documentation closes the delegation-authority check with
/// "This guardrail applies only to public hosted zones", and a private hosted zone is
/// "visible only in the VPCs that you specify" (`HostedZoneConfig$PrivateZone`), so the
/// check has no subject there: no projection of a private zone reports an entry for it
/// ([`applies_to_zone`]) and no request may name it for one
/// ([`public_zone_only_message`]). Every other guardrail judges what a change does to the
/// zone's OWN name tree, which a private zone has exactly as a public one does.
pub const PUBLIC_ZONE_ONLY: &[&str] = &[NS_DELEGATION_AUTHORITY_CHECK];

/// Whether the guardrail `name` applies to a hosted zone at all: every guardrail applies to
/// a public zone, and a private zone carries every guardrail but the public-only ones
/// ([`PUBLIC_ZONE_ONLY`]).
pub fn applies_to_zone(name: &str, private_zone: bool) -> bool {
    !private_zone || !PUBLIC_ZONE_ONLY.contains(&name)
}

/// How the service words the refusal of a request naming, for a private hosted zone, a
/// guardrail that applies only to public ones: the zone the request addressed and the
/// guardrail it named are the variable parts, read from the request.
pub fn public_zone_only_message(zone_id: &str, guardrail: &str) -> String {
    format!(
        "Invalid features for hosted zone {zone_id}: {guardrail} applies only to public hosted \
         zones"
    )
}

/// The guardrails Route 53 MANAGES for every hosted zone, which no request may turn on or
/// off.
///
/// These are the two checks over the DELEGATION data Route 53 is authoritative for: the
/// format check "rejects an NS record whose value looks like a Route 53 name server but
/// isn't one" and the delegation-authority check "rejects an NS record that delegates a
/// subdomain to Route 53 name servers that don't host it" (`ChangeGuardrail$Name`). What
/// each of them guards is Route 53's OWN name-server namespace rather than anything about
/// the zone, so EVERY TIER includes them: a zone they apply to is created with them turned on
/// ([`on_a_new_zone`]) and a request naming either, whichever status it asks for, asks to
/// configure a check that is not the zone's to configure and is refused
/// ([`always_on_message`]) with the zone's whole guardrail set left as it was. Being held on
/// in such a zone's own set, they are the guardrails every projection of it reports `ENABLED`
/// ([`StoredZone::change_guardrail_status`]) and the ones every change against it is held to
/// ([`armed`]).
pub const ALWAYS_ON: &[&str] = &[NS_DELEGATION_AUTHORITY_CHECK, NS_FORMAT_CHECK];

/// Whether `guardrail` is one Route 53 manages itself ([`ALWAYS_ON`]).
pub fn is_always_on(guardrail: &str) -> bool {
    ALWAYS_ON.contains(&guardrail)
}

/// Whether the SERVICE itself manages `guardrail` for a zone of this kind: a guardrail
/// Route 53 manages ([`ALWAYS_ON`]) that applies to a zone of that kind at all
/// ([`applies_to_zone`]).
///
/// The one reading of "this one is Route 53's": it is the check every tier includes, so a zone
/// of that kind is created with it turned on ([`on_a_new_zone`]) and no request may move it
/// ([`always_on_message`]).
pub fn managed_on_zone(guardrail: &str, private_zone: bool) -> bool {
    is_always_on(guardrail) && applies_to_zone(guardrail, private_zone)
}

/// The guardrails Route 53 turns on ITSELF for a hosted zone it creates: the ones every tier
/// INCLUDES ([`managed_on_zone`]) and that apply to a zone of that kind, over which the
/// create's own list is applied.
///
/// "Route 53 turns on the guardrails that the tier of the hosted zone includes, so you don't
/// need to specify them" (`CreateHostedZone$ChangeGuardrails`): those are the ones a new zone
/// starts with, and every other guardrail is the caller's to turn on ("the optional Change
/// Guardrails to turn on for the hosted zone", same member) and starts off.
///
/// Kept as the one place that set is named, so a create and this module cannot disagree about
/// what a zone starts with.
pub fn on_a_new_zone(private_zone: bool) -> BTreeSet<String> {
    CHANGE_GUARDRAILS
        .iter()
        .filter(|guardrail| managed_on_zone(guardrail, private_zone))
        .map(|guardrail| (*guardrail).to_string())
        .collect()
}

/// How the service words the refusal of a request naming a guardrail Route 53 manages
/// itself: the zone the request asked about, and the guardrail it named.
///
/// The ONE place that refusal is worded, so the create and the features update state it
/// identically. Both variable parts are read from the request: the hosted zone it addressed
/// and the guardrail it named.
pub fn always_on_message(zone_id: &str, guardrail: &str) -> String {
    format!(
        "Invalid features for hosted zone {zone_id}: {guardrail} is managed by Route 53 and \
         cannot be enabled or disabled for a hosted zone"
    )
}

/// The Change Guardrails only the `ADVANCED` tier offers.
///
/// `ChangeGuardrail$Name`'s own documentation closes with "The tier of the hosted zone
/// determines which guardrails it includes and which ones you can turn on", so the catalog
/// splits by tier. The split is the one the per-guardrail documentation draws: the three
/// `NS_…` checks judge the NS record a change CARRIES ("rejects an NS record whose value
/// looks like a Route 53 name server but isn't one", "rejects an NS record that delegates a
/// subdomain to Route 53 name servers that don't host it", "rejects a change that leaves
/// records under a delegated subdomain"), so every zone includes them, while these three
/// reject a DELETE because of what ELSE still relies on the record — an alias record
/// pointing at it, queries still arriving for it, resolvers still being referred to it —
/// which is the kind of per-zone usage knowledge the `ADVANCED` tier is the tier of
/// ("`ADVANCED` is a tier that includes Change History and offers more optional features").
pub const ADVANCED_TIER_GUARDRAILS: &[&str] = &[
    ALIAS_TARGET_CHECK,
    "ACTIVE_RECORD_CHECK",
    "ACTIVE_DELEGATION_CHECK",
];

/// The guardrail that refuses a change leaving records under a delegated subdomain.
///
/// `ChangeGuardrail$Name`'s own documentation for it: "This guardrail rejects a change that
/// leaves records under a delegated subdomain, where resolvers never use them."
pub const NS_OCCLUSION_CHECK: &str = "NS_OCCLUSION_CHECK";

/// The guardrail that "rejects deleting a record that an alias record in the same hosted
/// zone points to" (`ChangeGuardrail$Name`).
pub const ALIAS_TARGET_CHECK: &str = "ALIAS_TARGET_CHECK";

/// Whether the tier `tier` offers the guardrail `name`.
pub fn available_in_tier(name: &str, tier: &str) -> bool {
    tier == HOSTED_ZONE_TIER_ADVANCED || !ADVANCED_TIER_GUARDRAILS.contains(&name)
}

/// How the service words the refusal of a request asking for a feature the zone's tier does
/// not offer: the feature's name and the tier the zone is in are the variable parts.
///
/// A change guardrail is named in that sentence as `Feature <NAME>`; the shape of the
/// sentence itself is the one every tier-restricted feature is refused with
/// ([`super::tier_features::not_available_for_tier_message`]).
pub fn feature_not_available_message(feature: &str, tier: &str) -> String {
    super::tier_features::not_available_for_tier_message(&format!("Feature {feature}"), tier)
}

/// Drop from `enabled` every guardrail the tier `tier` does not offer.
///
/// A zone only ever reaches a tier that offers every guardrail it has on — the tier update
/// refuses a move that would leave one behind ([`enabled_outside_tier`]) — so this is the
/// backstop that keeps the stored set within the stored tier whatever puts a zone in one.
pub fn retain_available_in_tier(enabled: &mut BTreeSet<String>, tier: &str) {
    enabled.retain(|name| available_in_tier(name, tier));
}

/// The `RRType` of the DNSSEC delegation signer, which stands in the PARENT zone at the
/// delegated name: it is what lets a resolver that follows a delegation authenticate the
/// child, so it is published beside the delegation's `NS` record set rather than below it —
/// and so belongs to the delegation rather than to the zone that is delegated.
pub const RECORD_TYPE_DS: &str = "DS";

/// The guardrails `enabled` holds that the tier `tier` does NOT offer, in the order the
/// service publishes them ([`CHANGE_GUARDRAILS`]).
///
/// A guardrail is a feature of the tiers that offer it, so a zone cannot be in a tier
/// without one while it has that one on: the move is refused and the caller is told which
/// guardrail stands in its way ([`disable_before_tier_change_message`]).
pub fn enabled_outside_tier(enabled: &BTreeSet<String>, tier: &str) -> Vec<String> {
    CHANGE_GUARDRAILS
        .iter()
        .filter(|name| enabled.contains(**name) && !available_in_tier(name, tier))
        .map(|name| (*name).to_string())
        .collect()
}

/// How the service words the refusal of a tier change the zone's own feature state stands in
/// the way of: the hosted zone the request addressed, and the feature that is still on.
///
/// The ONE place that refusal is worded, so every tier-restricted feature is reported the
/// same way. Both variable parts are read from the request and the zone.
pub fn disable_before_tier_change_message(zone_id: &str, feature: &str) -> String {
    format!(
        "Hosted zone {zone_id} cannot change tier while {feature} is still enabled. Disable it \
         before changing the tier."
    )
}

/// Apply the guardrail statuses `requested` asks for to the set of guardrails the zone
/// `zone_id` has turned on, or report why the request cannot be applied.
///
/// `enabled` is the set of guardrails the zone has ON, which is what a projection reports a
/// guardrail's status from ([`StoredZone::change_guardrail_status`]). It is written only once
/// every entry of the request has been accepted, so a request naming one unusable entry
/// leaves it exactly as it was.
///
/// `tier` is the tier the zone is in ([`StoredZone::hosted_zone_tier`]), which every hosted
/// zone has — "Route 53 always returns this value" (`HostedZoneConfig$HostedZoneTier`) — and
/// which decides the guardrails a request may name at all.
///
/// `private_zone` is whether the zone is a PRIVATE one, which decides whether a guardrail
/// documented as applying only to public hosted zones is a guardrail of this zone at all
/// ([`applies_to_zone`]).
///
/// `Err` carries the refusal text for the caller's `InvalidInput`: a name outside the
/// service's catalog names no guardrail, a guardrail outside the zone's tier is no feature
/// of that zone ([`feature_not_available_message`]), a guardrail that applies only to public
/// hosted zones is no guardrail of a private one ([`public_zone_only_message`]), a guardrail
/// Route 53 keeps armed cannot be turned off ([`always_on_message`]), a
/// status outside the modelled pair is no status for one, and naming the same guardrail
/// twice asks for two statuses at once.
pub fn apply(
    enabled: &mut BTreeSet<String>,
    requested: &[ChangeGuardrail],
    tier: &str,
    zone_id: &str,
    private_zone: bool,
) -> Result<(), String> {
    let mut updated = enabled.clone();
    let mut named: Vec<&str> = Vec::with_capacity(requested.len());
    for guardrail in requested {
        if !CHANGE_GUARDRAILS.contains(&guardrail.name.as_str()) {
            return Err(format!(
                "Invalid request: {} is not a change guardrail",
                guardrail.name
            ));
        }
        // A guardrail the zone's tier does not offer is not a feature of that zone, so a
        // request naming it asks for something the zone cannot have — whichever status it
        // asks for.
        if !available_in_tier(&guardrail.name, tier) {
            return Err(feature_not_available_message(&guardrail.name, tier));
        }
        // A guardrail that applies only to public hosted zones checks nothing on a private
        // one, which no projection of that zone reports an entry for either.
        if !applies_to_zone(&guardrail.name, private_zone) {
            return Err(public_zone_only_message(zone_id, &guardrail.name));
        }
        if named.contains(&guardrail.name.as_str()) {
            return Err(format!(
                "Invalid request: the change guardrail {} is named more than once",
                guardrail.name
            ));
        }
        named.push(guardrail.name.as_str());
        // A guardrail Route 53 keeps armed for every zone is on and stays on, so neither
        // status can be asked for it.
        if is_always_on(&guardrail.name) {
            return Err(always_on_message(zone_id, &guardrail.name));
        }
        match guardrail.status.as_str() {
            CHANGE_GUARDRAIL_ENABLED => {
                updated.insert(guardrail.name.clone());
            }
            CHANGE_GUARDRAIL_DISABLED => {
                updated.remove(&guardrail.name);
            }
            other => {
                return Err(format!(
                    "Invalid request: {other} is not a status of the change guardrail {}",
                    guardrail.name
                ));
            }
        }
    }
    *enabled = updated;
    Ok(())
}

/// The problems the guardrails ARMED for `zone` find in a change batch, one per RRSet
/// the batch writes or removes that a guardrail refuses — empty when no armed guardrail
/// refuses anything, and empty for a zone with no guardrail armed.
///
/// `staged` is the batch as an OVERLAY on the zone's record sets (`Some` to write, `None` to
/// remove), so every check is judged over the state the batch would LEAVE: a record set the
/// same batch removes is not there to be occluded, and a delegation the same batch removes
/// does not occlude.
///
/// `name_servers_hosting` answers, for each name the batch DELEGATES, which name servers a
/// hosted zone of this account serves that name with — the fact the delegation-authority
/// check needs and the only one no record set of this zone can supply. It is resolved by the
/// caller, from the store, for the names the (bounded) batch names.
pub fn change_problems(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    name_servers_hosting: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if armed(zone, NS_FORMAT_CHECK) {
        problems.extend(ns_format_problems(staged));
    }
    if armed(zone, NS_DELEGATION_AUTHORITY_CHECK) {
        problems.extend(delegation_authority_problems(
            zone,
            staged,
            name_servers_hosting,
        ));
    }
    if armed(zone, NS_OCCLUSION_CHECK) {
        problems.extend(occlusion_problems(zone, staged));
    }
    if armed(zone, ALIAS_TARGET_CHECK) {
        problems.extend(alias_target_problems(zone, staged));
    }
    problems
}

/// Whether the guardrail `guardrail` is ARMED for `zone`, i.e. whether the service applies it
/// to a change against that zone.
///
/// A guardrail is armed exactly while it applies to a zone of that kind at all
/// ([`applies_to_zone`]) and the zone has it turned ON — the checks over Route 53's own
/// delegation data among them, which every tier includes, so a zone they apply to holds them
/// on from its first moment ([`on_a_new_zone`]). That is the same reading of the zone's state
/// a projection of it reports ([`StoredZone::change_guardrail_status`]), so a client is never
/// told a check is off that the service is about to apply.
fn armed(zone: &StoredZone, guardrail: &str) -> bool {
    applies_to_zone(guardrail, zone.private_zone)
        && zone.enabled_change_guardrails.contains(guardrail)
}

/// The `RRType`s a GLUE record carries: the address a resolver needs to reach a delegation's
/// own name server, which can only be published in the parent zone when that name server
/// stands inside the delegated name.
const GLUE_RR_TYPES: &[&str] = &["A", "AAAA"];

/// The record sets a delegation ADMITS at or under the delegated name: the delegation's own
/// `NS`, the `DS` that authenticates the child, and the glue addresses of the delegation's
/// OWN name servers.
///
/// These three are what makes a delegation publishable at all. The `NS` set IS the
/// delegation; the `DS` "at the delegated name" is the parent's signed pointer to the child's
/// key; and a name server named INSIDE the delegated name can be reached in no other way
/// than from the parent — a resolver asking the child for that address would have to reach
/// the child first — so the parent publishes its address. Every other record set at or under
/// the delegated name is served by the delegated name servers and never by this zone, which
/// is the change the occlusion guardrail rejects.
fn admitted_by_the_delegation(
    record: &ResourceRecordSet,
    delegation: &str,
    name_servers: &BTreeSet<String>,
) -> bool {
    let at_the_delegation = canonical_dns_name(&record.name) == *delegation;
    let is_the_delegation_or_its_signer =
        at_the_delegation && matches!(record.r#type.as_str(), RECORD_TYPE_NS | RECORD_TYPE_DS);
    let is_glue = GLUE_RR_TYPES.contains(&record.r#type.as_str())
        && name_servers.contains(&canonical_dns_name(&record.name));
    is_the_delegation_or_its_signer || is_glue
}

/// What `NS_OCCLUSION_CHECK` refuses: one message per RRSet the batch WRITES that would
/// stand on either side of an occlusion — the NS record set that delegates a name away from
/// this zone, and a record set at or under such a delegation that the delegation does not
/// admit ([`admitted_by_the_delegation`]).
///
/// An NS record set at a name other than the zone's apex hands that name and everything
/// below it to another zone's name servers ([`crate::state::zone_tree::delegation_cut`]), so
/// a record set there is never reached: a resolver follows the delegation instead. That is
/// the change this guardrail rejects — "a change that leaves records under a delegated
/// subdomain, where resolvers never use them" — and it is judged from the changes the batch
/// WRITES, because a batch that removes one of the two sides leaves no occlusion behind.
fn occlusion_problems(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
) -> Vec<String> {
    let apex = dns_sort_key(&zone.name);
    let mut problems = Vec::new();
    for (key, record) in staged
        .iter()
        .filter_map(|(key, pending)| pending.as_ref().map(|record| (key, record)))
    {
        // The written record set IS a delegation: everything the batch would leave at or
        // below it, bar what the delegation itself admits, becomes unreachable. The zone's
        // own apex NS record set is not a delegation — it is the zone's own authority — so it
        // occludes nothing.
        if record.r#type == RECORD_TYPE_NS && key.name_sort_key != apex {
            let delegated = canonical_dns_name(&record.name);
            let name_servers = surviving_name_servers(zone, staged, &key.name_sort_key);
            if let Some(occluded) =
                first_surviving_below(&zone.records, staged, &key.name_sort_key, |below| {
                    !admitted_by_the_delegation(below, &delegated, &name_servers)
                })
            {
                problems.push(occluding_delegation_message(record, occluded));
                continue;
            }
        }
        // The written record set stands AT or UNDER a delegation the batch would leave: the
        // closest one at or above it is the delegation that would occlude it, unless that
        // delegation admits this record set.
        if let Some(delegation) = delegation_at_or_above(zone, staged, &record.name) {
            let name_servers =
                surviving_name_servers(zone, staged, &dns_sort_key(&delegation));
            if !admitted_by_the_delegation(record, &delegation, &name_servers) {
                problems.push(occluded_record_message(record, &delegation));
            }
        }
    }
    problems
}

/// What `NS_FORMAT_CHECK` refuses: one message per `NS` RRSet the batch WRITES that carries a
/// value standing in Route 53's own name-server namespace without being one of the names
/// Route 53 publishes.
///
/// "This guardrail rejects an NS record whose value looks like a Route 53 name server but
/// isn't one" (`ChangeGuardrail$Name`). Which names claim that namespace and which of them
/// Route 53 publishes is read through the one statement of that form
/// ([`crate::state::name_server_form`]), so the check and the name servers a zone is created
/// with cannot disagree about it. A value naming some other operator's name server claims
/// nothing about Route 53 and is no subject of this check.
fn ns_format_problems(staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>) -> Vec<String> {
    written_delegations(staged)
        .filter_map(|record| {
            let offending = record_values(record).find(|value| {
                name_server_form::in_the_namespace(value) && !name_server_form::is_well_formed(value)
            })?;
            Some(guardrail_message(
                record,
                NS_FORMAT_CHECK,
                // `ChangeGuardrail$Name` states the rule this sentence is: the guardrail
                // "rejects an NS record whose value looks like a Route 53 name server but
                // isn't one". The refusal then states WHICH forms are accepted — the
                // grammar Route 53 publishes its name servers under
                // ([`name_server_form::VALID_FORMATS`]) — and what to do about it, which is
                // the actionable half of the message.
                &format!(
                    "The {RECORD_TYPE_NS} record value '{offending}' looks like a Route 53 \
                     nameserver name with a format error. Valid formats: {}. Resubmit with a \
                     Route 53 nameserver in the valid format.",
                    name_server_form::VALID_FORMATS
                ),
            ))
        })
        .collect()
}

/// What `NS_DELEGATION_AUTHORITY_CHECK` refuses: one message per `NS` RRSet the batch WRITES
/// that delegates a name to a Route 53 name server which hosts no hosted zone for that name.
///
/// "This guardrail rejects an NS record that delegates a subdomain to Route 53 name servers
/// that don't host it" (`ChangeGuardrail$Name`). A delegation to Route 53's own name servers
/// resolves only if one of the hosted zones those servers are the delegation set of IS the
/// delegated name, so the check is the zone lookup `name_servers_hosting` answers — and a
/// value naming some other operator's name server is outside Route 53's authority and outside
/// this check.
///
/// The zone's own apex `NS` record set is the zone's own authority rather than a delegation,
/// so it is no subject of the check either.
fn delegation_authority_problems(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    name_servers_hosting: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<String> {
    let apex = dns_sort_key(&zone.name);
    // The delegation set of the zone the change is published in, which is authoritative for
    // every name inside that zone ([`authoritative_for_the_delegation`]).
    let own_name_servers: BTreeSet<String> = zone
        .name_servers
        .iter()
        .map(|name| canonical_dns_name(name))
        .collect();
    written_delegations(staged)
        .filter(|record| dns_sort_key(&record.name) != apex)
        .filter_map(|record| {
            let delegated = canonical_dns_name(&record.name);
            let hosting = name_servers_hosting.get(&delegated);
            record_values(record)
                .filter(|value| name_server_form::is_well_formed(value))
                .any(|value| {
                    !authoritative_for_the_delegation(value, hosting, &own_name_servers)
                })
                .then(|| {
                    guardrail_message(
                        record,
                        NS_DELEGATION_AUTHORITY_CHECK,
                        // `ChangeGuardrail$Name` states the rule this sentence is: the
                        // guardrail "rejects an NS record that delegates a subdomain to
                        // Route 53 name servers that don't host it". The refusal names the
                        // name servers the change SUBMITTED, in the order it submitted them,
                        // since they are what the caller has to correct, and says what to
                        // correct them to.
                        &format!(
                            "The {RECORD_TYPE_NS} record delegates to Route 53 nameserver \
                             value(s) [{}], one or more of which are not authoritative for this \
                             domain. Verify the delegation set and point the delegation at the \
                             Route 53 nameservers assigned to the child hosted zone.",
                            record_values(record).collect::<Vec<_>>().join(", ")
                        ),
                    )
                })
        })
        .collect()
}

/// Whether the Route 53 name server `value` is AUTHORITATIVE for the name a change delegates:
/// it belongs to the delegation set of a hosted zone that serves that name.
///
/// Two delegation sets serve a name inside a hosted zone, and a value in either resolves:
///
/// * the delegation set of a hosted zone standing AT the delegated name (`hosting`, the zone
///   lookup the caller resolved) — the child zone the delegation hands the name to;
/// * the delegation set of the zone the record is published IN (`own_name_servers`) — those
///   name servers answer for every name inside that zone, the delegated name included, so an
///   `NS` record set naming them publishes a delegation to servers that DO host it.
///
/// A value belonging to neither is a name server that hosts no zone for this name, which is
/// what the guardrail "rejects an NS record that delegates a subdomain to Route 53 name
/// servers that don't host it" (`ChangeGuardrail$Name`) is about.
fn authoritative_for_the_delegation(
    value: &str,
    hosting: Option<&BTreeSet<String>>,
    own_name_servers: &BTreeSet<String>,
) -> bool {
    let name = canonical_dns_name(value);
    own_name_servers.contains(&name) || hosting.is_some_and(|servers| servers.contains(&name))
}

/// What `ALIAS_TARGET_CHECK` refuses: one message per RRSet the batch REMOVES that an alias
/// record of the same hosted zone would still route to.
///
/// "This guardrail rejects deleting a record that an alias record in the same hosted zone
/// points to" (`ChangeGuardrail$Name`): an alias routes to "the value of the `Name` element
/// for a resource record set in the current hosted zone" of the alias's own type, so removing
/// that record set leaves the alias routing nowhere. Judged over the state the batch would
/// LEAVE, so a batch that removes the alias as well removes nothing an alias still names.
///
/// What an alias names is a NAME AND TYPE, not one record set: several record sets may answer
/// there, told apart by their `SetIdentifier` ("differentiates among multiple resource record
/// sets that have the same combination of name and type"), and the alias still routes to the
/// name as long as ANY of them survives the batch. So removing one member of a routing group
/// an alias fronts is no deletion of what the alias points to, and only the delete that would
/// leave the name and type with NO record set at all is refused.
///
/// The surviving record sets are walked ONCE per batch, whatever the batch removes, so the
/// work is one pass over the zone rather than one per removed record set; the per-removal
/// survival test walks the removed record set's OWN (name, type) group and stops at the first
/// survivor, so it is bounded by that group.
fn alias_target_problems(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
) -> Vec<String> {
    // The record sets the batch REMOVES, each with the key it stood at, in the order the zone
    // holds them: the key carries the name and type the alias would have named it by.
    let removed: Vec<(&RecordKey, &ResourceRecordSet)> = staged
        .iter()
        .filter(|(_, pending)| pending.is_none())
        .filter_map(|(key, _)| zone.records.get(key).map(|record| (key, record)))
        .collect();
    if removed.is_empty() {
        return Vec::new();
    }
    // Which address each surviving alias of this zone still routes to, and the NAME of that
    // alias record set: the refusal names the alias that is blocking the delete, which is the
    // record set the caller has to retarget or remove. Where several aliases name one address
    // the first in the order the zone holds its record sets in is the one named.
    let mut still_pointed_at: BTreeMap<(String, String), String> = BTreeMap::new();
    for record in surviving_records(zone, staged) {
        let Some(alias) = record.alias_target.as_ref() else {
            continue;
        };
        // An alias names the hosted zone its target stands in; one naming another zone
        // routes to that zone's record set, not to this one's.
        if normalize_zone_id(&alias.hosted_zone_id) != zone.id {
            continue;
        }
        still_pointed_at
            .entry((
                canonical_dns_name(&alias.dns_name),
                record.r#type.clone(),
            ))
            .or_insert_with(|| record.name.clone());
    }
    removed
        .into_iter()
        .filter_map(|(key, record)| {
            // A sibling of the same name and type surviving the batch leaves the alias
            // routing to a record set that is still there, so this delete removes nothing
            // the alias points to.
            if surviving_group_exists(&zone.records, staged, &key.name_sort_key, &key.rr_type) {
                return None;
            }
            let referencing = still_pointed_at.get(&(
                canonical_dns_name(&record.name),
                record.r#type.clone(),
            ))?;
            Some(guardrail_message(
                record,
                ALIAS_TARGET_CHECK,
                // `ChangeGuardrail$Name` states the rule this sentence is: the guardrail
                // "rejects deleting a record that an alias record in the same hosted zone
                // points to". The refusal NAMES that alias record set — it is the only place
                // the service says which one is blocking the delete — and states the three
                // ways to unblock it.
                &format!(
                    "The requested change cannot be completed because it would delete a record \
                     that is still referenced by alias record '{referencing}'. Remove or \
                     retarget the referencing alias record(s), or delete them in the same \
                     batch, before deleting this record."
                ),
            ))
        })
        .collect()
}

/// The record sets the state the batch would LEAVE holds: every stored one the overlay does
/// not touch, and every one the overlay writes.
fn surviving_records<'a>(
    zone: &'a StoredZone,
    staged: &'a BTreeMap<RecordKey, Option<ResourceRecordSet>>,
) -> impl Iterator<Item = &'a ResourceRecordSet> {
    zone.records
        .iter()
        .filter(|(key, _)| !staged.contains_key(*key))
        .map(|(_, record)| record)
        .chain(staged.values().flatten())
}

/// The `NS` record sets the batch WRITES, in the order it staged them.
fn written_delegations(
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
) -> impl Iterator<Item = &ResourceRecordSet> {
    staged
        .values()
        .flatten()
        .filter(|record| record.r#type == RECORD_TYPE_NS)
}

/// The record data values one record set carries.
fn record_values(record: &ResourceRecordSet) -> impl Iterator<Item = &str> {
    record
        .resource_records
        .iter()
        .flatten()
        .map(|resource_record| resource_record.value.as_str())
}

/// The name servers the state the batch would leave delegates `delegation` to: the values of
/// the `NS` record sets standing at that name, in the ONE canonical form every name of this
/// store is held in.
fn surviving_name_servers(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    delegation: &DnsNameKey,
) -> BTreeSet<String> {
    let from = RecordKey {
        name_sort_key: delegation.clone(),
        rr_type: RECORD_TYPE_NS.to_string(),
        set_identifier: None,
    };
    let is_group =
        |key: &RecordKey| key.name_sort_key == *delegation && key.rr_type == RECORD_TYPE_NS;
    zone.records
        .range(from.clone()..)
        .take_while(|(key, _)| is_group(key))
        .filter(|(key, _)| !staged.contains_key(*key))
        .map(|(_, record)| record)
        .chain(
            staged
                .range(from..)
                .take_while(|(key, _)| is_group(key))
                .filter_map(|(_, pending)| pending.as_ref()),
        )
        .flat_map(|record| record_values(record).map(canonical_dns_name).collect::<Vec<_>>())
        .collect()
}

/// How a guardrail words one refused RRSet: the RRSet it is about, the guardrail that refused
/// it, and why.
fn guardrail_message(record: &ResourceRecordSet, guardrail: &str, explanation: &str) -> String {
    // A member of a routing group is told from its siblings by its `SetIdentifier`
    // (`ResourceRecordSet$SetIdentifier` "differentiates among multiple resource record sets
    // that have the same combination of name and type"), so the refusal of one names it:
    // without that clause a caller cannot tell WHICH member of a group was refused, and two
    // refused siblings read as one sentence twice.
    let set_identifier = record
        .set_identifier
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(|id| format!(", SetIdentifier {id}"))
        .unwrap_or_default();
    format!(
        "RRSet with DNS name {}, type {}{set_identifier}. {guardrail}: {explanation}",
        record.name, record.r#type
    )
}

/// The refusal of the NS record set that would occlude `occluded`.
fn occluding_delegation_message(
    delegation: &ResourceRecordSet,
    occluded: &ResourceRecordSet,
) -> String {
    guardrail_message(
        delegation,
        NS_OCCLUSION_CHECK,
        &format!(
            "The {RECORD_TYPE_NS} record at '{}' cannot be created because it would occlude \
             existing record '{}' ({}). This record would become unreachable as queries would \
             be delegated to the new nameservers. Verify intended records to keep exist in the \
             delegation target zone and delete the records in this change batch or opt out once \
             you are sure it is safe.",
            delegation.name, occluded.name, occluded.r#type
        ),
    )
}

/// The refusal of a record set that would stand under the delegation at `delegation`.
fn occluded_record_message(record: &ResourceRecordSet, delegation: &str) -> String {
    guardrail_message(
        record,
        NS_OCCLUSION_CHECK,
        &format!(
            "The {} record '{}' cannot be created because it would be occluded by the \
             {RECORD_TYPE_NS} delegation at '{delegation}'. Records below an \
             {RECORD_TYPE_NS} delegation are served by the delegated nameservers, not this \
             hosted zone. Create the records in the child zone or remove the parent \
             {RECORD_TYPE_NS} in the same batch if safe.",
            record.r#type, record.name
        ),
    )
}

/// The DELEGATION `name` would stand at or under in the state the batch would leave: the name
/// of the closest `NS` record set at or above it, other than the zone's own apex.
///
/// Walked through the ONE reading of the delegation tree every caller takes
/// ([`zone_tree::nearest_delegation`]), with this caller's difference: the record sets are
/// read through the batch's overlay. A delegation AT the name counts, because the delegated
/// name itself is served by the delegated name servers — bar the record sets the delegation
/// admits there ([`admitted_by_the_delegation`]).
fn delegation_at_or_above(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    name: &str,
) -> Option<String> {
    zone_tree::nearest_delegation(&zone.name, name, true, |ancestor| {
        surviving_group_exists(
            &zone.records,
            staged,
            &dns_sort_key(ancestor),
            RECORD_TYPE_NS,
        )
    })
}

/// Whether the state the batch would leave holds a record set of `rr_type` at `name`: a
/// stored one the overlay does not touch, or one the overlay writes.
fn surviving_group_exists(
    stored: &BTreeMap<RecordKey, ResourceRecordSet>,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    name: &DnsNameKey,
    rr_type: &str,
) -> bool {
    let from = RecordKey {
        name_sort_key: name.clone(),
        rr_type: rr_type.to_string(),
        set_identifier: None,
    };
    let is_group = |key: &RecordKey| key.name_sort_key == *name && key.rr_type == rr_type;
    stored
        .range(from.clone()..)
        .take_while(|(key, _)| is_group(key))
        .any(|(key, _)| !staged.contains_key(key))
        || staged
            .range(from..)
            .take_while(|(key, _)| is_group(key))
            .any(|(_, pending)| pending.is_some())
}

/// The record set the state the batch would leave holds at the first name strictly BELOW
/// `delegation` that `refused` holds against the delegation, in the order
/// `ListResourceRecordSets` reports names in.
///
/// `refused` is what the delegation does NOT admit below itself
/// ([`admitted_by_the_delegation`]), so a delegation whose only records below it are its own
/// glue occludes nothing.
///
/// Both walks are a CONTIGUOUS `BTreeMap` range: a name's whole subtree shares its sort
/// position's prefix ([`DnsNameKey`] opens with the reversed labels), so the work is bounded
/// by that subtree rather than by the zone.
fn first_surviving_below<'a>(
    stored: &'a BTreeMap<RecordKey, ResourceRecordSet>,
    staged: &'a BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    delegation: &DnsNameKey,
    refused: impl Fn(&ResourceRecordSet) -> bool,
) -> Option<&'a ResourceRecordSet> {
    // The subtree opens at the delegation's own sort position, since every name below it
    // sorts after that: the delegation's own record sets are in the range and are dropped by
    // the exact `is_below` test.
    let from = RecordKey {
        name_sort_key: delegation.clone(),
        // Every modelled `RRType` sorts after the empty string, so the range opens before
        // the first type at this name.
        rr_type: String::new(),
        set_identifier: None,
    };
    let in_subtree = |key: &RecordKey| key.name_sort_key.shares_subtree_prefix(delegation);
    let stored_first = stored
        .range(from.clone()..)
        .take_while(|(key, _)| in_subtree(key))
        .filter(|(key, _)| !staged.contains_key(*key))
        .filter(|(_, record)| refused(record))
        .find(|(key, _)| key.name_sort_key.is_below(delegation));
    let staged_first = staged
        .range(from..)
        .take_while(|(key, _)| in_subtree(key))
        .filter_map(|(key, pending)| pending.as_ref().map(|record| (key, record)))
        .filter(|(_, record)| refused(record))
        .find(|(key, _)| key.name_sort_key.is_below(delegation));
    match (stored_first, staged_first) {
        (Some(stored_hit), Some(staged_hit)) => Some(if stored_hit.0 <= staged_hit.0 {
            stored_hit.1
        } else {
            staged_hit.1
        }),
        (Some(stored_hit), None) => Some(stored_hit.1),
        (None, staged_hit) => staged_hit.map(|(_, record)| record),
    }
}
