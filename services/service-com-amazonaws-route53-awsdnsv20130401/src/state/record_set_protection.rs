// SPDX-License-Identifier: CC0-1.0

//! The PROTECTION a hosted zone holds for the resource record sets with one name and type,
//! and what a change to a protected record set is refused with.
//!
//! `ResourceRecordSetProtection`'s own documentation: "A protection for the resource record
//! sets in a hosted zone that have the specified name and type. While the protection exists,
//! Route 53 rejects `ChangeResourceRecordSets` requests that create, update, or delete those
//! resource record sets."
//!
//! A protection is keyed by the (name, type) pair it protects, so a zone holds at most one
//! per pair — which is what makes a second create of the same pair the modelled
//! `ProtectionAlreadyExists` rather than a duplicate — and the key's order is the order the
//! record sets themselves list in (name, then type), so the listing pages over it directly.

use std::collections::BTreeMap;

use crate::ops::types::{ProtectionError, ResourceRecordSetProtection};
use crate::state::{
    canonical_dns_name, dns_name_fault, dns_name_fault_clause, dns_sort_key, name_is_in_zone,
    DnsNameKey, StoredZone, MAX_RECORD_SETS_PER_ZONE,
};

/// The most protections one hosted zone may hold.
///
/// A protection names one (name, type) pair of the zone, and a zone holds at most
/// [`MAX_RECORD_SETS_PER_ZONE`] record sets, so a zone cannot usefully protect more pairs
/// than it can hold record sets — and `LimitsExceeded` is the modelled refusal past it.
pub const MAX_PROTECTIONS_PER_ZONE: usize = MAX_RECORD_SETS_PER_ZONE;

/// The `ProtectionErrorCode` of an entry that is not a valid entry at all: "the name isn't a
/// valid DNS name, the name isn't in the hosted zone, the record type can't be protected, or
/// the same name and type appear more than once in the request".
pub const PROTECTION_ERROR_INVALID_INPUT: &str = "InvalidInput";
/// The `ProtectionErrorCode` of an entry the zone already holds a protection for.
pub const PROTECTION_ERROR_ALREADY_EXISTS: &str = "ProtectionAlreadyExists";
/// The `ProtectionErrorCode` of an entry the zone holds no protection for.
pub const PROTECTION_ERROR_NOT_FOUND: &str = "ProtectionNotFound";

/// The most entries one create or delete batch may carry.
///
/// `CreateResourceRecordSetProtections`'s own documentation: "You can specify up to 100
/// protections in one request", and `ResourceRecordSetProtectionConfigBatch` repeats it ("The
/// list must contain at least one entry and can contain up to 100 entries"). The model bounds
/// the list's MINIMUM only (`@length min 1`), so the maximum is stated here, from the
/// sentence that publishes it — and it is what bounds the per-entry walk, the refusal that
/// names each failing entry, and the write, all of which are O(batch).
pub const MAX_PROTECTIONS_PER_BATCH: usize = 100;

/// The most failing entries one refusal reports.
///
/// A refusal names the entries that failed, and a batch may be [`MAX_PROTECTIONS_PER_BATCH`]
/// entries long, so the list is capped the way the change-batch refusal caps its own
/// problems ([`crate::state::MAX_REPORTED_CHANGE_PROBLEMS`]): the error body cannot be
/// amplified by the batch size, and the message says how many entries failed in all.
pub const MAX_REPORTED_PROTECTION_ERRORS: usize = crate::state::MAX_REPORTED_CHANGE_PROBLEMS;

/// The refusal text the protections LISTING answers a `StartRecordName` that is no usable
/// DNS name with (`InvalidInput`, HTTP 400).
///
/// The listing judges the SAME rule of the domain-name format every other path that takes a
/// name judges ([`dns_name_fault`], through [`unusable_start_record_name`]) and words it this
/// API's own way for this operation: a protections listing states the name it could not use
/// and nothing else, where the record-set paths state the rule token and the part that broke
/// it. A refusal's text belongs to the operation that answers it, so this sentence is not
/// substituted for the other and neither for this one.
pub fn invalid_dns_name_message(name: &str) -> String {
    format!("Invalid DNS name: {name}")
}

/// The refusal a `StartRecordName` earns from the domain-name format, or `None` when the
/// name is usable — which includes a request that names no position at all.
///
/// A `DNSName` member's modelled `@length` bounds the request FIELD (up to 1024 characters),
/// which is far looser than the names DNS admits, so a value inside that bound can still be
/// no domain name at all: such a value positions nothing, and is refused rather than read as
/// "start from the beginning".
pub fn unusable_start_record_name(name: Option<&str>) -> Option<String> {
    let name = name?;
    dns_name_fault(name).map(|_| invalid_dns_name_message(name))
}

/// The refusal text a batch longer than [`MAX_PROTECTIONS_PER_BATCH`] is answered with.
///
/// The sentence states the bound the API publishes for one request ("You can specify up to
/// 100 protections in one request") and how many the request carried: the COUNT is its only
/// request-derived part.
pub fn batch_too_long_message(entries: usize) -> String {
    format!(
        "A request may contain at most {MAX_PROTECTIONS_PER_BATCH} protections; {entries} were \
         provided."
    )
}

/// The refusal text a batch with one or more failing entries is answered with
/// (`InvalidResourceRecordSetProtectionBatch`, HTTP 400).
///
/// FIXED TEXT but for the COUNT of entries that failed: the entries themselves, and the
/// reason each one failed, are carried by the refusal's `Errors` list rather than restated in
/// the sentence, so a client reads how many failed off the message and WHICH failed off the
/// list.
pub fn batch_refusal_message(failed: usize) -> String {
    format!("{failed} of the requested RRSet protection changes failed")
}

/// The per-entry sentence of an entry the zone already holds a protection for.
///
/// A CONSTANT: the entry's own `RecordName` and `RecordType` members name the record the
/// entry was about, so the sentence states the reason alone and interpolates nothing.
pub const ALREADY_EXISTS_ENTRY_MESSAGE: &str = "A protection already exists for this record";

/// The per-entry sentence of an entry the zone holds no protection for — the delete's mirror
/// of [`ALREADY_EXISTS_ENTRY_MESSAGE`], and a CONSTANT for the same reason.
pub const NOT_FOUND_ENTRY_MESSAGE: &str = "No protection exists for this record";

/// The refusal text `DeleteHostedZone` answers a zone that still holds a protection with.
///
/// ONE variable part, the zone the request named: the sentence states which zone is still in
/// use, that protections are what hold it, and the call that lifts them —
/// `CreateResourceRecordSetProtections`'s own documentation states the rule ("You can't
/// delete a hosted zone that has protections. To delete the hosted zone, first delete all of
/// its protections by using `DeleteResourceRecordSetProtections`").
pub fn zone_holds_protections_message(zone_id: &str) -> String {
    format!(
        "Hosted Zone HostedZoneId:{zone_id} has resource record set protections. All resource \
         record set protections need to be deleted (DeleteResourceRecordSetProtections) before \
         deleting hosted zone."
    )
}

/// The identity of a protection within one zone: the record name and the record type it
/// protects.
///
/// The name is compared through [`DnsNameKey`], so every spelling of one name names one
/// protection, and the derived order is name-then-type — the order
/// `ListResourceRecordSets` reports record sets in, and therefore the order
/// `ListResourceRecordSetProtections` resumes at a `(StartRecordName, StartRecordType)`
/// position in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProtectionKey {
    /// The protected name's sort position, which is also its identity.
    pub name_sort_key: DnsNameKey,
    /// The protected `RRType`.
    pub rr_type: String,
}

impl ProtectionKey {
    /// The key for one (name, type) pair, however the request spelled the name.
    pub fn of(record_name: &str, rr_type: &str) -> Self {
        Self {
            name_sort_key: dns_sort_key(record_name),
            rr_type: rr_type.to_string(),
        }
    }
}

/// One protection a zone holds, as the create persisted it and the listing reports it.
#[derive(Debug, Clone)]
pub struct StoredProtection {
    /// The protected record name, in the canonical form every name this service reports is
    /// in ([`canonical_dns_name`]).
    pub record_name: String,
    /// The protected `RRType`.
    pub rr_type: String,
    /// The comment the create was given, when it was given one. Reported by the listing and
    /// named in the refusal of a change to the protected record sets, which is why
    /// `ResourceRecordSetProtectionConfig$Comment` warns against putting sensitive
    /// information in it.
    pub comment: Option<String>,
}

impl StoredProtection {
    /// The modelled `ResourceRecordSetProtection` for this protection.
    pub fn to_protection(&self) -> ResourceRecordSetProtection {
        ResourceRecordSetProtection {
            record_name: self.record_name.clone(),
            record_type: self.rr_type.clone(),
            comment: self.comment.clone(),
        }
    }
}

/// One entry of a create or delete batch that could not be processed, as the modelled
/// `ProtectionError` reports it: the entry's name and type, the code that says why, and the
/// sentence that explains it.
pub fn protection_error(
    record_name: &str,
    rr_type: &str,
    code: &str,
    message: String,
) -> ProtectionError {
    ProtectionError {
        record_name: record_name.to_string(),
        record_type: rr_type.to_string(),
        code: code.to_string(),
        message,
    }
}

/// Why one entry of a CREATE batch cannot be processed, or `None` when it can.
///
/// `seen` carries the (name, type) pairs earlier entries of the same request already named,
/// so "the same name and type appear more than once in the request" is judged across the
/// whole batch rather than per entry.
pub fn create_entry_problem(
    zone: &StoredZone,
    record_name: &str,
    rr_type: &str,
    seen: &mut Vec<ProtectionKey>,
) -> Option<ProtectionError> {
    if let Some(problem) = entry_shape_problem(zone, record_name, rr_type, seen) {
        return Some(problem);
    }
    let key = ProtectionKey::of(record_name, rr_type);
    if zone.protections.contains_key(&key) {
        return Some(protection_error(
            record_name,
            rr_type,
            PROTECTION_ERROR_ALREADY_EXISTS,
            ALREADY_EXISTS_ENTRY_MESSAGE.to_string(),
        ));
    }
    seen.push(key);
    None
}

/// Why one entry of a DELETE batch cannot be processed, or `None` when it can.
///
/// The mirror of [`create_entry_problem`]: the entry has to be a valid entry, and the zone
/// has to hold the protection it names.
pub fn delete_entry_problem(
    zone: &StoredZone,
    record_name: &str,
    rr_type: &str,
    seen: &mut Vec<ProtectionKey>,
) -> Option<ProtectionError> {
    if let Some(problem) = entry_shape_problem(zone, record_name, rr_type, seen) {
        return Some(problem);
    }
    let key = ProtectionKey::of(record_name, rr_type);
    if !zone.protections.contains_key(&key) {
        return Some(protection_error(
            record_name,
            rr_type,
            PROTECTION_ERROR_NOT_FOUND,
            NOT_FOUND_ENTRY_MESSAGE.to_string(),
        ));
    }
    seen.push(key);
    None
}

/// What both batches judge about an entry before they look at the protections the zone
/// holds: the name has to be a usable DNS name inside this zone, and the pair must not
/// already have been named by an earlier entry of the same request.
fn entry_shape_problem(
    zone: &StoredZone,
    record_name: &str,
    rr_type: &str,
    seen: &[ProtectionKey],
) -> Option<ProtectionError> {
    if let Some(fault) = dns_name_fault(record_name) {
        return Some(protection_error(
            record_name,
            rr_type,
            PROTECTION_ERROR_INVALID_INPUT,
            format!(
                "FATAL problem: {} encountered with '{record_name}'",
                dns_name_fault_clause(fault)
            ),
        ));
    }
    // "The name must be the name of the hosted zone or a subdomain of it"
    // (`ResourceRecordSetProtectionConfig$RecordName`).
    if !name_is_in_zone(record_name, &zone.name) {
        return Some(protection_error(
            record_name,
            rr_type,
            PROTECTION_ERROR_INVALID_INPUT,
            format!(
                "RRSet with DNS name {} is not permitted in zone {}",
                canonical_dns_name(record_name),
                zone.name
            ),
        ));
    }
    let key = ProtectionKey::of(record_name, rr_type);
    if seen.contains(&key) {
        return Some(protection_error(
            record_name,
            rr_type,
            PROTECTION_ERROR_INVALID_INPUT,
            format!(
                "Name {} and type {rr_type} appear more than once in the request",
                canonical_dns_name(record_name)
            ),
        ));
    }
    None
}

/// The problem a change to a PROTECTED record set is refused with, or `None` when the record
/// set the change names is not protected.
///
/// "While the protection exists, Route 53 rejects `ChangeResourceRecordSets` requests that
/// create, update, or delete those resource record sets" — whatever the change's action is,
/// because all three write the record sets with that name and type. The sentence states the
/// protected pair, why the change cannot be made, the protection's comment when it has one
/// ("When Route 53 rejects a `ChangeResourceRecordSets` request because of this protection,
/// the error message includes the comment") and the call that lifts the protection, so the
/// operator reading it learns both why the set is pinned and what to do about it. The name,
/// the type and the comment are the variable parts: the first two name the record set the
/// change was about and the third is the stored protection's own.
pub fn change_problem(zone: &StoredZone, record_name: &str, rr_type: &str) -> Option<String> {
    let protection = zone.protections.get(&ProtectionKey::of(record_name, rr_type))?;
    let comment = protection
        .comment
        .as_ref()
        .map_or_else(String::new, |comment| {
            format!(" Protection comment: \"{comment}\".")
        });
    Some(format!(
        "RRSet with DNS name {}, type {rr_type} is protected and cannot be changed.{comment} \
         Call DeleteResourceRecordSetProtections for this record set before changing it.",
        protection.record_name
    ))
}

/// The protections a zone holds, in the order the listing reports them: by record name, then
/// by record type.
pub fn in_listing_order(
    protections: &BTreeMap<ProtectionKey, StoredProtection>,
) -> Vec<&StoredProtection> {
    protections.values().collect()
}
