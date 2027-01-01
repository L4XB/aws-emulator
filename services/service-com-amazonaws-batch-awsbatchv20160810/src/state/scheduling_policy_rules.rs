// SPDX-License-Identifier: CC0-1.0

//! What a SCHEDULING POLICY a request names, and the policy body it carries, are held to.
//!
//! The identifier rules (which names and ARNs name a policy this endpoint serves) and the
//! body rules (which kind of policy a create or update may carry, and the ranges and share
//! identifiers its fair-share policy states) of one resource, in one place: every one of them
//! is a fact of the REQUEST, answered before anything is resolved or stored.

use super::*;

/// Whether `value` is a scheduling policy `name` the service accepts: up to
/// [`MAX_SCHEDULING_POLICY_NAME_LEN`] letters, numbers, hyphens and underscores
/// (the member's own doc). See [`is_valid_resource_name`].
pub fn is_valid_scheduling_policy_name(value: &str) -> bool {
    is_valid_resource_name(value, MAX_SCHEDULING_POLICY_NAME_LEN)
}

/// Whether `value` is the ARN of a scheduling policy this endpoint serves.
///
/// The ARN is `arn:<partition>:batch:<region>:<account>:scheduling-policy/<name>`, the
/// form `SchedulingPolicyDetail$arn` documents, and it is served only when it is the one
/// this service mints for that name in `region` ([`scheduling_policy_arn`]): a policy in
/// another region, account or partition is not this endpoint's to describe. An ARN of
/// another resource kind, or of no kind, names no policy at all.
pub fn is_scheduling_policy_arn(region: &str, value: &str) -> bool {
    parse_scheduling_policy_arn(value).is_some_and(|name| {
        is_valid_scheduling_policy_name(name) && value == scheduling_policy_arn(region, name)
    })
}

/// Whether `value` can name a scheduling policy this endpoint serves.
///
/// Either shape a scheduling-policy identifier has: the ARN
/// ([`is_scheduling_policy_arn`]) or the `<name>` inside it. Anything else — an ARN of
/// another resource kind or of no kind, an empty identifier, a value outside the charset
/// the `name` member documents — names no policy at all, which is a DIFFERENT answer from
/// an identifier of the right shape naming nothing stored (that one is reported as absent,
/// or is already deleted); the refusal is [`scheduling_policy_arn_not_valid`].
///
/// The WRITERS (`DeleteSchedulingPolicy`, `UpdateSchedulingPolicy`) resolve both shapes,
/// the way every other identifier in this service resolves: their `arn` member is
/// documented as an ARN, but no recorded response refuses a bare name there, and this
/// service resolves "name or ARN" everywhere a refusal is not recorded.
/// `DescribeSchedulingPolicies` is the exception: its `arns` is "a list of up to 100
/// scheduling policy Amazon Resource Name (ARN) entries" AND a describe naming a policy by
/// name is recorded as refused, so that reader checks [`is_scheduling_policy_arn`] instead
/// of this.
pub fn is_scheduling_policy_reference(region: &str, value: &str) -> bool {
    is_scheduling_policy_arn(region, value) || is_valid_scheduling_policy_name(value)
}

/// Every `QuotaShareIdleResourceAssignmentStrategy` the model declares
/// (`smithy_query(query="shape", shape="QuotaShareIdleResourceAssignmentStrategy")`).
/// The generated input types carry the member as a plain `String`, so the value is
/// checked here by every operation that accepts a quota-share policy.
pub const QUOTA_SHARE_IDLE_RESOURCE_ASSIGNMENT_STRATEGIES: [&str; 1] = ["FIFO"];

/// The member a quota-share policy's idle-resource assignment strategy arrives on, which
/// is the member an enum-membership refusal of it names ([`enum_membership_detail`]).
pub const IDLE_RESOURCE_ASSIGNMENT_STRATEGY_MEMBER: &str = "idleResourceAssignmentStrategy";

/// The name of the member a fair-share scheduling policy is carried on, which is the name
/// AWS Batch uses for that policy KIND in the refusal of a type change
/// ([`policy_kind_change_message`]).
pub const FAIRSHARE_POLICY_KIND: &str = "fairsharePolicy";

/// The name of the member a quota-share scheduling policy is carried on — the other kind
/// a scheduling policy can have ([`FAIRSHARE_POLICY_KIND`]).
pub const QUOTA_SHARE_POLICY_KIND: &str = "quotaSharePolicy";

/// What an update that would change a scheduling policy's KIND is refused with: the kind
/// the stored policy has, the kind the request asked for, and what to do instead.
///
/// "Once set during creation, a fairsharePolicy cannot be removed or changed to a
/// quotaSharePolicy" (`UpdateSchedulingPolicy$fairsharePolicy`), and the mirror sentence on
/// `$quotaSharePolicy`: the kind a policy was created with is the kind it keeps, and the
/// only way to the other kind is a new policy. The refusal is built from the request, so it
/// states WHICH direction was refused rather than the rule in the abstract.
pub fn policy_kind_change_message(from: &str, to: &str) -> String {
    format!(
        "Cannot change scheduling policy type from {from} to {to}. Create a new scheduling \
         policy instead."
    )
}

/// The detail AWS Batch refuses a scheduling policy carrying BOTH kinds with: the fixed
/// sentence for the rule its two members' docs state ("Only one of fairsharePolicy or
/// quotaSharePolicy can be set"), naming the two members and nothing from the request.
pub const POLICY_KINDS_EXCLUSIVE: &str =
    "A scheduling policy can have either fairsharePolicy or quotaSharePolicy, but not both.";

/// The refusal when a request carries a policy of neither kind or of both, or a policy
/// outside the bounds its own members document.
///
/// "Only one of fairsharePolicy or quotaSharePolicy can be set" — the doc of
/// `CreateSchedulingPolicy$fairsharePolicy` and `$quotaSharePolicy`. Shared by every
/// operation that accepts the pair (`CreateSchedulingPolicy`, `UpdateSchedulingPolicy`).
///
/// Every refusal here is one Batch's FRONTEND raises by checking a value the request
/// carries, before any lookup, so all of them carry that layer's envelope
/// ([`client_exception_enveloped`]) — the exclusivity rule, an enum-membership refusal and
/// the fair-share bounds alike.
pub fn validate_policy_kinds(
    fairshare: Option<&FairsharePolicy>,
    quota_share: Option<&QuotaSharePolicy>,
) -> Result<(), ClientException> {
    if fairshare.is_some() && quota_share.is_some() {
        return Err(client_exception_enveloped(POLICY_KINDS_EXCLUSIVE));
    }
    if let Some(quota_share) = quota_share {
        validate_quota_share_policy(quota_share)?;
    }
    if let Some(fairshare) = fairshare {
        validate_fairshare_policy(fairshare).map_err(client_exception_enveloped)?;
    }
    Ok(())
}

/// The detail a SCHEDULING POLICY member outside its published range is refused with: the
/// member named as AWS names it in prose, and the closed range it admits.
///
/// Recorded for `UpdateSchedulingPolicy`'s `fairsharePolicy.computeReservation`, and the
/// form every published range of a scheduling policy is stated in: the bounds are part of the
/// fixed text and the value the request carried is NOT echoed, so two callers that broke one
/// bound with different values read one sentence.
pub fn scheduling_policy_range_message(member: &str, low: &str, high: &str) -> String {
    format!("Scheduling policy {member} must be within valid range [{low}, {high}].")
}

/// Refuse a `quotaSharePolicy` whose `idleResourceAssignmentStrategy` is not one the
/// model declares ([`QUOTA_SHARE_IDLE_RESOURCE_ASSIGNMENT_STRATEGIES`]), with the sentence
/// and the frontend envelope every enum-membership refusal of this service carries
/// ([`enum_membership_detail`]).
///
/// A value sent on the WIRE is refused by the boundary validator before any handler runs —
/// the member is an enum in the model, so the generated schema carries its value set — and
/// the refusal seam (`crate::service`) words that one from the same builder. This check is
/// what refuses a policy reaching the rule from anywhere else.
pub fn validate_quota_share_policy(policy: &QuotaSharePolicy) -> Result<(), ClientException> {
    if !QUOTA_SHARE_IDLE_RESOURCE_ASSIGNMENT_STRATEGIES
        .contains(&policy.idle_resource_assignment_strategy.as_str())
    {
        return Err(client_exception_enveloped(enum_membership_detail(
            IDLE_RESOURCE_ASSIGNMENT_STRATEGY_MEMBER,
            &QUOTA_SHARE_IDLE_RESOURCE_ASSIGNMENT_STRATEGIES,
        )));
    }
    Ok(())
}

/// Refuse a `fairsharePolicy` outside the bounds its members document:
/// `shareDecaySeconds` ([`MAX_SHARE_DECAY_SECONDS`]), `computeReservation`
/// ([`MAX_COMPUTE_RESERVATION`]), each `shareIdentifier`'s charset and length
/// ([`MAX_SHARE_IDENTIFIER_LEN`]), each `weightFactor` ([`MIN_WEIGHT_FACTOR`]), and the
/// no-overlap rule between share identifiers.
///
/// The model types every one of these members as a plain `Integer`/`Float`/`String`, so
/// the framework admits anything and the rule is applied by every operation that accepts
/// the policy (`CreateSchedulingPolicy`, `UpdateSchedulingPolicy`).
pub fn validate_fairshare_policy(policy: &FairsharePolicy) -> Result<(), String> {
    if let Some(decay) = policy.share_decay_seconds {
        if !(MIN_SHARE_DECAY_SECONDS..=MAX_SHARE_DECAY_SECONDS).contains(&decay) {
            return Err(scheduling_policy_range_message(
                "share decay seconds",
                &MIN_SHARE_DECAY_SECONDS.to_string(),
                &MAX_SHARE_DECAY_SECONDS.to_string(),
            ));
        }
    }
    if let Some(reservation) = policy.compute_reservation {
        if !(MIN_COMPUTE_RESERVATION..=MAX_COMPUTE_RESERVATION).contains(&reservation) {
            return Err(scheduling_policy_range_message(
                "compute reservation",
                &MIN_COMPUTE_RESERVATION.to_string(),
                &MAX_COMPUTE_RESERVATION.to_string(),
            ));
        }
    }
    let distribution = policy.share_distribution.as_deref().unwrap_or_default();
    // The ENTRY COUNT is bounded before any work proportional to it: the list comes
    // straight from the request, so a longer one is refused rather than walked. The same
    // sentence every other stored list is kept to ([`validate_stored_list_length`]), so the
    // wording cannot drift between them.
    validate_stored_list_length(
        "fairsharePolicy shareDistribution",
        distribution.len(),
        MAX_SHARE_DISTRIBUTION_ENTRIES,
    )?;
    for share in distribution {
        if !is_valid_share_identifier(&share.share_identifier) {
            return Err(format!(
                "shareIdentifier {} must be 1 to {MAX_SHARE_IDENTIFIER_LEN} alphanumeric characters, optionally followed by an asterisk (*)",
                share.share_identifier
            ));
        }
        if let Some(weight) = share.weight_factor {
            if !(MIN_WEIGHT_FACTOR..=MAX_WEIGHT_FACTOR).contains(&weight) {
                return Err(scheduling_policy_range_message(
                    "weight factor",
                    &MIN_WEIGHT_FACTOR.to_string(),
                    &MAX_WEIGHT_FACTOR.to_string(),
                ));
            }
        }
    }
    if let Some((left, right)) = overlapping_share_identifiers(distribution) {
        return Err(format!(
            "The list of share identifiers in a fair-share policy can't overlap: {left} and {right}"
        ));
    }
    Ok(())
}

/// Whether `value` is a `shareIdentifier` the service accepts: at most
/// [`MAX_SHARE_IDENTIFIER_LEN`] alphanumeric characters, optionally followed by a single
/// asterisk which makes the entry a PREFIX (the member's own doc).
pub fn is_valid_share_identifier(value: &str) -> bool {
    let prefix = value.strip_suffix('*').unwrap_or(value);
    !prefix.is_empty()
        && prefix.chars().count() <= MAX_SHARE_IDENTIFIER_LEN
        && prefix.chars().all(|c| c.is_ascii_alphanumeric())
}

/// A pair of overlapping share identifiers in `distribution`, or `None`.
///
/// Two entries overlap when one selects everything the other does: the same identifier
/// twice, or a prefix entry (`<prefix>*`) and any entry that starts with that prefix —
/// the example the `shareIdentifier` doc gives ("you can't have one that specifies a
/// shareIdentifier of UserA* and another that specifies a shareIdentifier of UserA1").
///
/// SORTED rather than pairwise, so the cost is `n log n` comparisons and not `n²`: in
/// identifier order every entry that starts with a given prefix follows it contiguously,
/// so an overlapping pair always leaves an ADJACENT overlapping pair behind — if `a` is a
/// prefix of `c` then every `b` between them has `a` as a prefix too, and an overlap
/// between two different identifiers is only ever an earlier PREFIX entry against a later
/// one. Checking neighbours therefore finds an overlap exactly when one exists.
pub(super) fn overlapping_share_identifiers(
    distribution: &[ShareAttributes],
) -> Option<(String, String)> {
    // The identifier an entry selects on: the string without the `*` that makes it a
    // prefix. The full string breaks ties so the answer does not depend on input order.
    let sort_key = |value: &str| {
        (
            value.strip_suffix('*').unwrap_or(value).to_string(),
            value.to_string(),
        )
    };
    let mut sorted: Vec<&str> = distribution
        .iter()
        .map(|share| share.share_identifier.as_str())
        .collect();
    sorted.sort_unstable_by_key(|value| sort_key(value));
    sorted.windows(2).find_map(|pair| {
        share_identifiers_overlap(pair[0], pair[1])
            .then(|| (pair[0].to_string(), pair[1].to_string()))
    })
}

/// Whether two `shareIdentifier` entries select a common share identifier.
pub(super) fn share_identifiers_overlap(left: &str, right: &str) -> bool {
    match (left.strip_suffix('*'), right.strip_suffix('*')) {
        // Two prefixes overlap when either contains the other.
        (Some(left), Some(right)) => left.starts_with(right) || right.starts_with(left),
        // A prefix and an exact identifier overlap when the identifier matches it.
        (Some(prefix), None) => right.starts_with(prefix),
        (None, Some(prefix)) => left.starts_with(prefix),
        // Two exact identifiers overlap only when they are the same.
        (None, None) => left == right,
    }
}
