// SPDX-License-Identifier: CC0-1.0

//! What this service reads an identifier a request ADDRESSES a resource by as, before it
//! consults the store, and the fixed sentence a value it could not resolve to a resource of
//! this endpoint is refused with.
//!
//! # The rule
//!
//! An identifier is READ before it is looked up. A value this endpoint cannot resolve to a
//! resource — an ARN whose partition is not the one this endpoint mints ARNs in, or a
//! resource id outside the form that resource's own ids take — names nothing the store could
//! hold, so it is refused with 400 `ValidationException` and that family's own fixed
//! sentence, and the 404 `ResourceNotFoundException` is kept for an identifier this service
//! COULD read that names no resource. The two say different things to a client: the first
//! reports a request to fix, the second a resource that may appear or may have gone, and a
//! client that branches on the status or the error code takes the wrong branch when one
//! arrives where the other belongs.
//!
//! WHICH values each family's read covers follows from the FORM its own ids take, which the
//! model states — `GuardrailId`'s `@length` for a guardrail, the `prompt-router/[a-z0-9]{12}`
//! `TaggableResourcesArn` spells for a router of the account — and from the catalogue this
//! service publishes for the resources it publishes itself. The sentences, and which families
//! are read this way, are RECORDED (`simparity-wire-aws-v1`) rather than modelled: nothing in
//! the model marks the difference, which is why each is stated here once and read by every
//! operation that resolves that family's identifier.
//!
//! The sentence a value OUTSIDE a member's own modelled form draws is
//! [`super::self_read_identifiers`]' rule, and the layer that answers it is
//! `crate::service`'s refusal seam: this module is about the values a member's form ADMITS,
//! which reach the operation.

use super::*;

/// What this service answers for an identifier it read and could not resolve to a resource of
/// this endpoint: a `guardrailIdentifier` naming no guardrail id, and a policy ARN of a
/// partition this endpoint does not serve.
///
/// RECORDED behaviour, and wholly FIXED text: Amazon Bedrock reports that the ARN is not one
/// it will take and carries no part of the request in it — not the value, not the member that
/// carried it, not the resource type. The batch inference job family answers the same words
/// for an identifier it could not read ([`super::JOB_ARN_INVALID`]), which is stated beside
/// that family's own identifier rules; the two are recorded independently, so neither is
/// evidence about the other and each keeps its own constant.
pub const PROVIDED_ARN_INVALID: &str = "The provided ARN is invalid.";

/// The longest a `guardrailId` may be, as `GuardrailId` declares it
/// (`@length(max: 64)`, `^[a-z0-9]+$`,
/// `smithy_query(query="shape",shape="GuardrailId")`).
///
/// `GuardrailIdentifier` — the member every guardrail operation addresses a guardrail by —
/// admits a far longer value than any guardrail id can be: its own `@length(max: 2048)` bounds
/// the whole identifier, which has to hold the guardrail's ARN as well as the bare id. So a
/// value inside that member's form can still carry an id no guardrail could have, which is
/// what this bound decides ([`unreadable_guardrail_identifier`]).
pub const GUARDRAIL_ID_MAX_LENGTH: usize = 64;

/// The sentence a `guardrailIdentifier` naming no guardrail id is refused with, or `None`
/// when this service read the value as one.
///
/// The id is the bare identifier, or the resource half of the guardrail's ARN
/// ([`guardrail_id_of`]) — the two spellings `GuardrailIdentifier` admits — and a guardrail id
/// is bounded by [`GUARDRAIL_ID_MAX_LENGTH`], so a longer one names no guardrail this service
/// could hold whatever the store contains. The CHARACTERS an id may hold are the member's own
/// expression, which the modelled walk ahead of every handler already refuses, so they are not
/// read again here.
#[must_use]
pub fn unreadable_guardrail_identifier(guardrail_identifier: &str) -> Option<&'static str> {
    let id = guardrail_id_of(guardrail_identifier);
    (id.is_empty() || id.len() > GUARDRAIL_ID_MAX_LENGTH).then_some(PROVIDED_ARN_INVALID)
}

/// `GuardrailIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="GuardrailIdentifier")`): the `guardrailIdentifier` of
/// every operation that addresses a guardrail, on a URI label and in a listing's filter alike.
/// Admits the guardrail's ARN and the bare id beside it.
pub const GUARDRAIL_IDENTIFIER_PATTERN: &str =
    "^(([a-z0-9]+)|(arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:guardrail/[a-z0-9]+))$";

/// The sentence a value submitted to the member form `declared_pattern` is refused with when
/// this service reads that form's identifier AHEAD of the member's own modelled constraints
/// and could not read this value.
///
/// Keyed by the `@pattern` the model declares for the SHAPE reached at the member, the way
/// [`SELF_READ_IDENTIFIER_SHAPES`] is, so one entry reaches every operation, member path and
/// binding that reaches that shape rather than the one operation a recording cites.
///
/// ONE entry today: `GuardrailIdentifier`, whose read the corpus records ahead of the member's
/// own `@length` — an identifier PAST that length is refused with the guardrail family's
/// sentence rather than with the length clause, so the read cannot be deferred to the values
/// the member admits. A family whose corpus records the member's own clause there keeps it,
/// which is why the prompt router's read is taken where that operation resolves the router
/// ([`unreadable_prompt_router_identifier`]) rather than here.
#[must_use]
pub fn unreadable_addressed_identifier(
    declared_pattern: &str,
    value: &str,
) -> Option<&'static str> {
    if declared_pattern != GUARDRAIL_IDENTIFIER_PATTERN {
        return None;
    }
    unreadable_guardrail_identifier(value)
}

/// What this service answers for a `promptRouterArn` whose resource id names no prompt router
/// of either kind.
///
/// RECORDED behaviour, and wholly FIXED text: Amazon Bedrock names the resource as a "smart
/// router" — the name the feature is published under — and carries no part of the request in
/// it, so the whole sentence is the requirement.
pub const PROMPT_ROUTER_IDENTIFIER_INVALID: &str =
    "The provided smart router identifier is invalid.";

/// The length of the id a prompt router OF THE ACCOUNT carries, as `TaggableResourcesArn`
/// spells it (`…:prompt-router/[a-z0-9]{12}$`,
/// `smithy_query(query="shape",shape="TaggableResourcesArn")`) — the id
/// [`super::ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::mint_prompt_router_id`]
/// mints.
pub const ACCOUNT_PROMPT_ROUTER_ID_LENGTH: usize = 12;

/// The longest a `promptRouterArn` may be, as `PromptRouterArn` declares it
/// (`@length(min: 1, max: 2048)`, `smithy_query(query="shape",shape="PromptRouterArn")`) —
/// the bound the member's own form answers for, ahead of the read below.
pub const PROMPT_ROUTER_ARN_MAX_LENGTH: usize = 2048;

/// The sentence a `promptRouterArn` naming no prompt router id is refused with, or `None` when
/// this service read the value as one.
///
/// A prompt router's id is one of exactly two forms, and this service can mint or publish
/// nothing else: the `[a-z0-9]{12}` of a router OF THE ACCOUNT
/// ([`ACCOUNT_PROMPT_ROUTER_ID_LENGTH`], the id `CreatePromptRouter` mints) and the
/// `<provider>.<family>:<n>` of a router Amazon Bedrock PUBLISHES itself, which is read off
/// the published catalogue ([`DEFAULT_PROMPT_ROUTERS`]) rather than guessed from its spelling.
/// An id of neither form — the `[a-zA-Z0-9-:.]+` the ARN's own pattern admits is far wider
/// than both — names no router this service could hold, whichever region or resource type the
/// ARN spells.
///
/// A value past the member's own modelled bound is left to that bound
/// ([`PROMPT_ROUTER_ARN_MAX_LENGTH`]): the corpus records this family answering the member's
/// length clause there, so the read judges the values the member's form ADMITS.
#[must_use]
pub fn unreadable_prompt_router_identifier(prompt_router_arn: &str) -> Option<&'static str> {
    if prompt_router_arn.len() > PROMPT_ROUTER_ARN_MAX_LENGTH {
        return None;
    }
    let id = prompt_router_id_of(prompt_router_arn);
    let of_the_account = id.len() == ACCOUNT_PROMPT_ROUTER_ID_LENGTH
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    let published = DEFAULT_PROMPT_ROUTERS.iter().any(|router| router.id == id);
    (!(of_the_account || published)).then_some(PROMPT_ROUTER_IDENTIFIER_INVALID)
}

/// Whether `policy_arn` is a well-formed ARN of this service's own namespace naming an
/// Automated Reasoning policy of a REGION other than the one the request addresses, as
/// [`request_region`] reads that off the request's SigV4 credential scope.
///
/// An ARN carrying no region names none to disagree with, which is how a partition-global
/// resource is written, so only a region field that is there and differs is another region's.
/// The parse is `service_common::arn`'s one parse, so no two services disagree about what an
/// ARN is or which one is theirs.
#[must_use]
pub fn policy_arn_names_another_region(policy_arn: &str, region: &str) -> bool {
    ::service_common::arn::parse_of(policy_arn, ARN_NAMESPACE).is_some_and(|arn| {
        arn.resource_type() == AUTOMATED_REASONING_POLICY_RESOURCE_TYPE
            && !arn.region.is_empty()
            && arn.region != region
    })
}

/// The ARN resource types whose PARTITION this service reads itself, refusing an ARN of a
/// partition this endpoint does not serve before anything is resolved.
///
/// A CATALOG, read off the corpus, for the reason
/// [`SELF_VALIDATED_RESOURCE_TYPES`] is one: nothing in the model marks the difference, and
/// the corpus records the answer per resource. `simparity-wire-aws-v1` records the export of a
/// policy version and the update of a policy both refusing a well-formed
/// `automated-reasoning-policy` ARN whose partition field is not this endpoint's — a value
/// inside the member's whole form, so no modelled constraint refuses it — with 400
/// `ValidationException` ahead of the lookup. A resource type NOT listed here keeps the answer
/// its own operations give such an ARN.
pub const PARTITION_READ_RESOURCE_TYPES: &[&str] = &[AUTOMATED_REASONING_POLICY_RESOURCE_TYPE];

/// Whether `value` is an ARN of this service's own namespace, of a resource type whose
/// partition this service reads ([`PARTITION_READ_RESOURCE_TYPES`]), naming a partition other
/// than the one this endpoint mints its own ARNs in.
///
/// The partition is compared against the one an ARN this emulator mints carries rather than
/// against a spelling written out here, so the two can never disagree about which partition
/// this endpoint serves. The parse is `service_common::arn`'s one parse, so no two services
/// disagree about what an ARN is or which one is theirs.
#[must_use]
pub fn arn_names_another_partition(value: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse_of(value, ARN_NAMESPACE) else {
        return false;
    };
    if !PARTITION_READ_RESOURCE_TYPES.contains(&arn.resource_type()) {
        return false;
    }
    let minted = ::engine::emulator_arn(ARN_NAMESPACE, "", "partition-probe");
    ::service_common::arn::parse(&minted).is_some_and(|served| served.partition != arn.partition)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guardrail read: every spelling `GuardrailIdentifier` admits, over ids inside the
    /// bound `GuardrailId` declares and past it.
    #[test]
    fn a_guardrail_identifier_is_read_as_a_guardrail_id_within_its_own_bound() {
        let arn_of = |id: &str| format!("arn:aws:bedrock:us-west-2:000000000000:guardrail/{id}");
        // (case, value, whether this service reads it as a guardrail id)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a minted bare id", "abcdef123456".to_string(), true),
            ("a minted id's ARN", arn_of("abcdef123456"), true),
            ("one character", "a".to_string(), true),
            (
                "a bare id at the bound GuardrailId declares",
                "a".repeat(GUARDRAIL_ID_MAX_LENGTH),
                true,
            ),
            (
                "an ARN whose id is at that bound",
                arn_of(&"a".repeat(GUARDRAIL_ID_MAX_LENGTH)),
                true,
            ),
            (
                "a bare id one character past that bound",
                "a".repeat(GUARDRAIL_ID_MAX_LENGTH + 1),
                false,
            ),
            (
                "an ARN whose id is one character past it",
                arn_of(&"a".repeat(GUARDRAIL_ID_MAX_LENGTH + 1)),
                false,
            ),
            (
                "a bare id at the member's own length bound",
                "h3".repeat(1024),
                false,
            ),
            ("no identifier at all", String::new(), false),
        ];
        for (case, value, read) in rows {
            let refusal = unreadable_guardrail_identifier(&value);
            assert_eq!(
                refusal.is_none(),
                read,
                "case {case:?}: expected read {read}, got {refusal:?}"
            );
            if !read {
                assert_eq!(
                    refusal,
                    Some(PROVIDED_ARN_INVALID),
                    "case {case:?}: expected this service's own sentence, got {refusal:?}"
                );
            }
        }
    }

    /// The prompt router read: the two id forms a router carries, and the wider set the ARN's
    /// own pattern admits.
    #[test]
    fn a_prompt_router_arn_is_read_as_an_id_of_one_of_the_two_router_kinds() {
        let account = |id: &str| {
            format!("arn:aws:bedrock:us-west-2:000000000000:prompt-router/{id}")
        };
        let published = |id: &str| {
            format!("arn:aws:bedrock:us-west-2:000000000000:default-prompt-router/{id}")
        };
        // Every published router's id is read, including one no test names explicitly.
        let first_published = DEFAULT_PROMPT_ROUTERS
            .first()
            .expect("the published catalogue carries a router")
            .id;
        // (case, value, whether this service reads it as a router id)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a minted account router id", account("abcdef123456"), true),
            (
                "a minted id under the published resource type",
                published("abcdef123456"),
                true,
            ),
            ("a published router id", published(first_published), true),
            (
                "a published router id under the account resource type",
                account(first_published),
                true,
            ),
            (
                "an account id one character short",
                account("abcdef12345"),
                false,
            ),
            (
                "an account id one character long",
                account("abcdef1234567"),
                false,
            ),
            (
                "an id of the wrong case",
                account("ABCDEF123456"),
                false,
            ),
            (
                "a published id with a version the catalogue does not carry",
                published(&format!("{first_published}00")),
                false,
            ),
            (
                "an id filling the member's whole length bound",
                format!(
                    "arn:aws:bedrock:none:000000000000:prompt-router/{}",
                    "0".repeat(
                        PROMPT_ROUTER_ARN_MAX_LENGTH
                            - "arn:aws:bedrock:none:000000000000:prompt-router/".len()
                    )
                ),
                false,
            ),
        ];
        for (case, value, read) in rows {
            let refusal = unreadable_prompt_router_identifier(&value);
            assert_eq!(
                refusal.is_none(),
                read,
                "case {case:?}: expected read {read}, got {refusal:?}"
            );
            if !read {
                assert_eq!(
                    refusal,
                    Some(PROMPT_ROUTER_IDENTIFIER_INVALID),
                    "case {case:?}: expected this service's own sentence, got {refusal:?}"
                );
            }
        }
        // Past the member's own bound the member's length clause answers, so the read
        // declines rather than stating the identifier sentence.
        let past_the_bound = account(&"0".repeat(PROMPT_ROUTER_ARN_MAX_LENGTH));
        assert_eq!(
            unreadable_prompt_router_identifier(&past_the_bound),
            None,
            "case \"past the member's length bound\": the member's own bound answers it"
        );
    }

    /// The partition read: the partition this endpoint serves, every other partition, and the
    /// resource types the read does not cover.
    #[test]
    fn an_arn_of_another_partition_is_read_off_its_partition_field() {
        let policy = |partition: &str| {
            format!("arn:{partition}:bedrock:us-west-2:000000000000:automated-reasoning-policy/abcdef123456")
        };
        let served = ::service_common::arn::parse(&::engine::emulator_arn(
            ARN_NAMESPACE,
            "",
            "partition-probe",
        ))
        .expect("an ARN this emulator mints parses")
        .partition
        .to_string();
        // (case, value, whether the value names another partition)
        let rows: Vec<(&str, String, bool)> = vec![
            ("the partition this endpoint serves", policy(&served), false),
            (
                "the same partition with a version suffix",
                format!("{}:3", policy(&served)),
                false,
            ),
            ("another published partition", policy("aws-cn"), true),
            ("a partition no vendor publishes", policy("aws-zzz"), true),
            (
                "a partition padded past every published one",
                policy(&format!("aws-{}", "p".repeat(64))),
                true,
            ),
            (
                "a guardrail ARN of another partition, a type this read does not cover",
                "arn:aws-cn:bedrock:us-west-2:000000000000:guardrail/abcdef123456".to_string(),
                false,
            ),
            (
                "another vendor's ARN",
                "arn:aws-cn:iam::000000000000:role/automated-reasoning-policy".to_string(),
                false,
            ),
            ("no ARN at all", "abcdef123456".to_string(), false),
        ];
        for (case, value, another) in rows {
            assert_eq!(
                arn_names_another_partition(&value),
                another,
                "case {case:?}: expected another partition {another}, got {}",
                arn_names_another_partition(&value)
            );
        }
    }
}
