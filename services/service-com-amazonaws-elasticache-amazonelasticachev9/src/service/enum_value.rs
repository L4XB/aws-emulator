// SPDX-License-Identifier: CC0-1.0

//! How this service words a value outside a modelled enum.
//!
//! A member that targets one of this model's enums is walked by the framework while the
//! request is validated, so a value outside the enum is refused BEFORE the handler runs —
//! structurally, as a [`Refusal::Invalid`] carrying a [`ViolationKind::EnumValue`] at the
//! member's path. The framework's own wording for that violation names the constraint
//! (`Member must satisfy enum value set: [...]`) under the generic validation code, which is
//! a code NO operation of this service models: a client catching the modelled
//! `InvalidParameterValueException` never catches it. ElastiCache states such a value as the
//! bad parameter value it is — HTTP 400, `InvalidParameterValue` — with the sentence it
//! words for THAT member.
//!
//! The CODE is the same for every such value, because the fault is: every operation of this
//! API that takes an enum-valued member declares `InvalidParameterValueException` for a value
//! it cannot take (`smithy_query(query="operation", operation="CreateReplicationGroup")` and
//! its siblings), and no operation declares the generic validation code, so naming it is the
//! defect rather than a wording choice.
//!
//! The SENTENCE is per member, because the service words them that way: one lists the
//! vocabulary it serves and interpolates nothing, the status filters name the value the request
//! sent, and the rest state the member and the value the request sent in one template. So this
//! module is a TABLE ([`WORDED_MEMBERS`]) keyed by the member the violation is at, over the
//! template [`invalid_parameter_value`] holds for every member the table does not name — which
//! is how the service states two of this API's enum members (`NetworkType` and
//! `TransitEncryptionMode`, recorded independently of each other), and so is read as the
//! wording of the class rather than of either member. The member it names is the member as the
//! MODEL spells it ([`modelled_member`]), which is how the request spelled it too: the lowerCamel
//! path the framework reports a violation at is this API's member name with its first letter
//! lowercased.
//!
//! Not every enum-valued member of this API is walked here: one whose value a HANDLER reads —
//! because the service resolves it rather than holding it to the enum's lexical spelling —
//! carries `skip_validation` and raises no violation at all, and states a value outside the
//! enum itself, through this module's own template where that is the sentence
//! (`crate::state::normalize_transit_encryption_mode`) and in its own words where it is not
//! (`crate::state::normalize_integration_type`,
//! `crate::state::unknown_tls_mode_refusal`).

use smithy_server_runtime::{Refusal, Refused, ViolationKind};

/// The awsQuery error code ElastiCache names a bad parameter value with, which is what the
/// `InvalidParameterValueException` the operations taking these members model renders as.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// One member whose enum refusal this service words itself.
///
/// A named record rather than a tuple, so each part says what it is where it is read.
struct WordedMember {
    /// The member, as [`super::member_path::member_path`] spells the position the violation is
    /// at: lowerCamel, a member nested in a structure following its parents, and the step into
    /// a collection spelled `member`.
    member: &'static str,
    /// The sentence the refusal carries, built from the value the request sent — which a
    /// wholly fixed sentence ignores.
    sentence: fn(&str) -> String,
}

/// Every member of this API whose enum refusal ElastiCache words OTHERWISE than the class's own
/// template ([`invalid_parameter_value`]).
///
/// `sourceType` is `DescribeEvents$SourceType`, the one member targeting the `SourceType`
/// enum; the two status filters are `ServiceUpdateStatus` and `UpdateActionStatus`, which
/// `DescribeServiceUpdates` and `DescribeUpdateActions` take as lists of enum members, so a
/// violation at either arrives at `<member>.member`. `cacheUsageLimits.dataStorage.unit` is
/// `CreateServerlessCache` and `ModifyServerlessCache`'s `CacheUsageLimits.DataStorage.Unit`,
/// "the unit that the storage is measured in" — a required member of a nested structure whose
/// enum holds the single value `GB` (`smithy_query(query="shape", shape="DataStorageUnit")`),
/// so the service states that one value rather than the request's.
const WORDED_MEMBERS: &[WordedMember] = &[
    WordedMember {
        member: "sourceType",
        sentence: invalid_event_source_type,
    },
    WordedMember {
        member: "serviceUpdateStatus.member",
        sentence: invalid_service_update_status,
    },
    WordedMember {
        member: "updateActionStatus.member",
        sentence: invalid_update_action_status,
    },
    WordedMember {
        member: "cacheUsageLimits.dataStorage.unit",
        sentence: invalid_data_storage_unit,
    },
];

/// `DescribeEvents$SourceType`: the whole sentence is fixed text
/// ([`super::event_source_type`]), so the rejected value is not named at all.
fn invalid_event_source_type(_value: &str) -> String {
    super::event_source_type::INVALID_EVENT_SOURCE_TYPE.to_string()
}

/// `ServiceUpdateStatus`: fixed text around the status the request sent.
fn invalid_service_update_status(value: &str) -> String {
    format!("The input service update status {value} is not valid.")
}

/// `UpdateActionStatus`: the same shape of sentence as its sibling status filter
/// ([`invalid_service_update_status`]), naming the status the request sent.
///
/// INFERRED from that sibling rather than observed: what is recorded for this member is the
/// parameter-combination refusal it gets without a `ServiceUpdateName`
/// ([`super::parameter_combination`]), which is answered first and is what a request naming no
/// update reads. A later recording of this member's own refusal corrects the wording here.
fn invalid_update_action_status(value: &str) -> String {
    format!("The input update action status {value} is not valid.")
}

/// `DataStorage$Unit`: fixed text stating the one unit the member takes, naming neither the
/// value the request sent nor the wire path it arrived at — the same shape of sentence the
/// service states the other `CacheUsageLimits` rules in
/// (compare [`crate::state::validate_cache_usage_limits`]).
fn invalid_data_storage_unit(_value: &str) -> String {
    format!(
        "Invalid value for DataStorage unit. Must be {}.",
        crate::ops::types::DATA_STORAGE_UNIT_VALUES.join(" or ")
    )
}

/// How ElastiCache words a value outside a modelled enum at every member [`WORDED_MEMBERS`]
/// does not name: fixed text around the member as the model spells it and the value the
/// request sent.
///
/// Public because the sentence belongs to the CLASS rather than to this seam: a member whose
/// value a handler reads itself (`crate::state::normalize_transit_encryption_mode`) states a
/// value outside its enum the same way, and one template is what keeps the two from drifting.
pub fn invalid_parameter_value(member: &str, value: &str) -> String {
    format!("Invalid parameter value for {member}:{value}.")
}

/// The member `member_path` is at, as the MODEL spells it: the last segment that names a
/// member, with its first letter upper-cased again.
///
/// The framework spells a violation's path in lowerCamel and spells the step into a collection
/// `member` ([`super::member_path`]), so the member a value arrived at is the last segment that
/// is not that step, and this API's own name for it is that segment with the one letter the
/// framework lowercased restored.
fn modelled_member(member_path: &str) -> String {
    let named = member_path
        .split('.')
        .rfind(|segment| *segment != COLLECTION_STEP)
        .unwrap_or(member_path);
    let mut characters = named.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// How this service words `refusal` when it is a value outside a modelled enum, or `None` to
/// leave it to the renderer that would otherwise answer.
///
/// Only an ENUM violation is reworded: a request refused for anything else keeps the diagnosis
/// that names what it failed.
pub fn enum_value_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The FIRST such violation, which is the value a caller fixing the request changes next.
    let violation = violations
        .iter()
        .find(|violation| matches!(violation.kind, ViolationKind::EnumValue(_)))?;
    let member = super::member_path::member_path(violation);
    // A `@sensitive` member carries no value in the violation; none of this API's enum members
    // is sensitive, and a sentence that interpolates nothing does not read one anyway.
    let value = violation.value.as_deref().unwrap_or_default();
    Some(Refused {
        code: INVALID_PARAMETER_VALUE.to_string(),
        message: match worded_member(&member) {
            Some(worded) => (worded.sentence)(value),
            None => invalid_parameter_value(&modelled_member(&member), value),
        },
    })
}

/// The step into a collection, as the framework spells that position in a violation's path.
const COLLECTION_STEP: &str = "member";

/// The table row for `member`, or `None` when the service words that member with the class's
/// own template instead.
fn worded_member(member: &str) -> Option<&'static WordedMember> {
    WORDED_MEMBERS.iter().find(|worded| worded.member == member)
}
