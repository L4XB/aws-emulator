// SPDX-License-Identifier: CC0-1.0

//! The rules ONE attribute of a topic is held to.
//!
//! Every name in [`super::TOPIC_ATTRIBUTE_NAMES`] carries a value SNS documents a domain
//! for — a closed value set, a numeric range, a policy document, a resource ARN, a
//! length — and some of them apply only to a topic of one KIND or to a topic whose
//! subscriptions can carry what the attribute asks for
//! (`SetTopicAttributesInput$AttributeName` doc). A value outside that domain is refused
//! with `InvalidParameterException`, and the topic is left exactly as it was.
//!
//! The rules live here, beside the state they judge, because they are SHARED: an
//! attribute value `CreateTopic` accepts cannot be one `SetTopicAttributes` refuses, and
//! both calls therefore state the same sentence for the same condition.

use std::collections::HashMap;

use super::{
    delivery_policy_refusal, flag_attribute_refusal, flag_attribute_value, json_object,
    AttributeMember, TopicRecord, ARCHIVE_POLICY_ATTRIBUTE, CONTENT_BASED_DEDUPLICATION_ATTRIBUTE,
    DEFAULT_MAXIMUM_MESSAGE_SIZE, DELIVERY_POLICY_ATTRIBUTE, DISPLAY_NAME_ATTRIBUTE,
    FEEDBACK_ROLE_ARN_SUFFIX, FIFO_THROUGHPUT_SCOPE_ATTRIBUTE, FIFO_THROUGHPUT_SCOPE_MESSAGE_GROUP,
    FIFO_TOPIC_ATTRIBUTE, KMS_MASTER_KEY_ID_ATTRIBUTE, MAXIMUM_MESSAGE_SIZE_ATTRIBUTE,
    MAX_MAXIMUM_MESSAGE_SIZE, MIN_MAXIMUM_MESSAGE_SIZE, POLICY_ATTRIBUTE, TopicPolicyDocument,
};

/// The longest display name SNS accepts: a topic's display name is at most 100
/// characters, and a longer one is refused rather than truncated.
pub const MAX_DISPLAY_NAME_CHARS: usize = 100;

/// How many statements a topic's access policy may hold: the published quota for an
/// Amazon SNS topic policy ("Policy statements per topic: 100", Amazon SNS service
/// quotas), so a document at the quota is stored and one past it is refused with the
/// previously stored policy left in place.
pub const MAX_POLICY_STATEMENTS: usize = 100;

/// The sentence SNS refuses a topic policy holding more than [`MAX_POLICY_STATEMENTS`]
/// statements with: the condition alone, with neither the count sent nor the quota in it.
const TOO_MANY_STATEMENTS_REFUSAL: &str = "Policy contains too many statements!";

/// The refusal a write that would leave the topic's access policy holding more than
/// [`MAX_POLICY_STATEMENTS`] statements answers, under the member that write arrived in.
///
/// Shared by every call that writes the document — the two that carry a whole `Policy`
/// value, and the grant that appends ONE statement to it — so the quota a policy is held
/// to does not depend on which call filled it.
pub fn too_many_statements_refusal(member: AttributeMember) -> String {
    member.whole_sentence_refusal(TOO_MANY_STATEMENTS_REFUSAL)
}

/// How large a topic's access policy may be: the published size quota for an Amazon SNS
/// topic policy (30 KiB, "Topic policy", Amazon SNS service quotas), measured in BYTES of
/// the document as the caller sent it.
///
/// A document at the ceiling is stored and one byte past it is refused, with the policy the
/// topic already holds left in place.
pub const MAX_POLICY_BYTES: usize = 30 * 1024;

/// The sentence SNS refuses a topic policy past [`MAX_POLICY_BYTES`] with: the condition
/// alone, with neither the size sent nor the ceiling in it.
const POLICY_TOO_LARGE_REFUSAL: &str = "Policy is too large";

/// How many DISTINCT principals ONE statement of a topic's access policy may name: the
/// published per-statement quota ("Principals per topic policy statement: 200", Amazon SNS
/// service quotas), so a statement at the quota is stored and one past it is refused with
/// the stored policy left in place.
pub const MAX_PRINCIPALS_PER_STATEMENT: usize = 200;

/// The sentence SNS refuses a statement naming more than [`MAX_PRINCIPALS_PER_STATEMENT`]
/// principals with: the condition alone, with neither the count nor the quota in it.
const TOO_MANY_PRINCIPALS_REFUSAL: &str = "Policy statement with too many principals!";

/// The refusal a write of a topic access policy larger than [`MAX_POLICY_BYTES`] answers,
/// under the member that write arrived in, or `None` when the document fits.
///
/// Shared by every call that writes the document — the two that carry a whole `Policy`
/// value, and the grant that appends ONE statement to it — so the size a policy is held to
/// does not depend on which call wrote it. Nothing of the document is echoed back.
pub fn policy_size_refusal(document: &str, member: AttributeMember) -> Option<String> {
    (document.len() > MAX_POLICY_BYTES)
        .then(|| member.whole_sentence_refusal(POLICY_TOO_LARGE_REFUSAL))
}

/// The sentence SNS refuses a policy whose statements are not each identified by an ID of
/// their own with: the condition alone, naming neither the statement at fault nor the ID it
/// shares.
const STATEMENT_ID_NOT_UNIQUE_REFUSAL: &str = "Every policy statement must have a unique ID";

/// Whether every statement of this document is identified by an ID of its OWN.
///
/// A policy statement is addressed by its `Sid` — it is the label a grant gives the
/// statement it appends and the one a revoke takes back out ([`super::TopicPolicyDocument`]),
/// so two statements the document identifies alike are two statements neither of them can be
/// addressed as. A statement stating no `Sid` states the same (absent) identity as every
/// other statement stating none, so a document is refused exactly where two of its statements
/// carry one identity between them — a single statement, with or without a `Sid`, is
/// identified unambiguously and is accepted.
fn every_statement_is_identified(document: &super::TopicPolicyDocument) -> bool {
    let mut identified: std::collections::BTreeSet<Option<&str>> =
        std::collections::BTreeSet::new();
    document
        .statement
        .iter()
        .all(|statement| identified.insert(statement.sid.as_deref()))
}

/// How many DISTINCT principals one policy statement names.
///
/// A statement's `Principal` is one principal, or the principals of each kind it names
/// (`{"AWS": ["…", "…"], "Service": "…"}`), and the same principal named twice is the ONE
/// principal the statement grants to: the copies collapse, so a document repeating one
/// principal is as large as a document naming it once.
fn distinct_principals(statement: &super::TopicPolicyStatement) -> usize {
    let mut named: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    if let Some(principal) = statement.principal.as_ref() {
        collect_principals(principal, &mut named);
    }
    named.len()
}

/// Every principal `value` names, however the statement spells them: one principal, a list
/// of them, or the lists one per principal kind.
fn collect_principals<'a>(
    value: &'a serde_json::Value,
    named: &mut std::collections::BTreeSet<&'a str>,
) {
    match value {
        serde_json::Value::String(one) => {
            named.insert(one.as_str());
        }
        serde_json::Value::Array(many) => {
            for one in many {
                collect_principals(one, named);
            }
        }
        serde_json::Value::Object(kinds) => {
            for of_kind in kinds.values() {
                collect_principals(of_kind, named);
            }
        }
        _ => {}
    }
}

/// The tracing modes SNS defines: "By default TracingConfig is set to PassThrough …
/// If set to Active" (`SetTopicAttributesInput$AttributeName` doc).
pub const TRACING_CONFIG_ATTRIBUTE: &str = "TracingConfig";

/// The mode a topic nobody configured one for is run under: "By default `TracingConfig` is
/// set to `PassThrough`, and the topic passes through the tracing header it receives from an
/// Amazon SNS publisher to its subscriptions" (`SetTopicAttributesInput$AttributeName` doc).
/// It is the value the topic HOLDS for the attribute, so every topic reports it until its
/// owner sets the other mode ([`reported_topic_attribute`]).
pub const TRACING_CONFIG_PASS_THROUGH: &str = "PassThrough";

/// The mode under which the topic RECORDS work of its own: "If set to Active, Amazon SNS will
/// vend X-Ray segment data" (`SetTopicAttributesInput$AttributeName` doc).
pub const TRACING_CONFIG_ACTIVE: &str = "Active";

const TRACING_CONFIG_VALUES: &[&str] = &[TRACING_CONFIG_PASS_THROUGH, TRACING_CONFIG_ACTIVE];

/// The signature versions SNS defines: "The signature version corresponds to the
/// hashing algorithm used while creating the signature … By default SignatureVersion
/// is set to 1" (`SetTopicAttributesInput$AttributeName` doc); SNS publishes 1 (SHA1)
/// and 2 (SHA256).
pub const SIGNATURE_VERSION_ATTRIBUTE: &str = "SignatureVersion";
const SIGNATURE_VERSION_VALUES: &[&str] = &["1", "2"];

/// The deduplication scopes SNS defines for a FIFO topic: "`Topic` – The scope of
/// message deduplication is across the entire topic … `MessageGroup` – The scope of
/// deduplication is within each individual message group"
/// (`SetTopicAttributesInput$AttributeName` doc).
const FIFO_THROUGHPUT_SCOPE_TOPIC: &str = "Topic";
const FIFO_THROUGHPUT_SCOPE_VALUES: &[&str] = &[
    FIFO_THROUGHPUT_SCOPE_TOPIC,
    FIFO_THROUGHPUT_SCOPE_MESSAGE_GROUP,
];

/// The value changes SNS does not perform: `(attribute, from, to)` triples a write is
/// refused for, whatever the value's own domain says.
///
/// Some attribute values are one-way. The throughput scope is one: moving a FIFO topic's
/// deduplication (and its throughput) from the whole topic down into each message group
/// is a change SNS makes, and moving it back up is not — the message groups the topic has
/// been publishing under cannot be re-gathered into one scope. Recorded evidence:
/// `FifoThroughputScope` written back to `Topic` after `MessageGroup` answers `400
/// InvalidParameter` with [`unsupported_change_refusal`]'s sentence, and the topic keeps
/// the scope it held.
const UNSUPPORTED_VALUE_CHANGES: &[(&str, &str, &str)] = &[(
    FIFO_THROUGHPUT_SCOPE_ATTRIBUTE,
    FIFO_THROUGHPUT_SCOPE_MESSAGE_GROUP,
    FIFO_THROUGHPUT_SCOPE_TOPIC,
)];

/// The bounds of a delivery-status sample rate: "the sample rate percentage (0-100)"
/// (`SetTopicAttributesInput$AttributeName` doc).
const MIN_SAMPLE_RATE: i64 = 0;
const MAX_SAMPLE_RATE: i64 = 100;

/// The suffix of every delivery-status sample-rate attribute
/// (`HTTPSuccessFeedbackSampleRate`, `SQSSuccessFeedbackSampleRate`, …).
const SAMPLE_RATE_SUFFIX: &str = "SampleRate";

/// The resource part an IAM ROLE's ARN carries (`arn:aws:iam::<account>:role/<name>`),
/// which is the form every delivery-status feedback role is named by.
const ROLE_RESOURCE_PREFIX: &str = "role/";

/// The service an IAM role's ARN names.
const IAM_SERVICE: &str = "iam";

/// The subscription protocols a message larger than [`DEFAULT_MAXIMUM_MESSAGE_SIZE`] can
/// be delivered over: "each subscription must be an Amazon SQS, Amazon Data Firehose, or
/// Lambda subscription" (`SetTopicAttributesInput$AttributeName` doc, of a
/// `MaximumMessageSize` above 256 KiB).
pub const LARGE_PAYLOAD_PROTOCOLS: &[&str] = &["sqs", "firehose", "lambda"];

/// How many subscriptions a topic raising its `MaximumMessageSize` above 256 KiB may
/// hold: "A topic with a MaximumMessageSize above 256 KiB must have 100 or fewer
/// subscriptions" (`SetTopicAttributesInput$AttributeName` doc).
pub const MAX_LARGE_PAYLOAD_SUBSCRIPTIONS: usize = 100;

/// The attributes SNS documents for a FIFO topic alone: "The following attribute applies
/// only to FIFO topics: ArchivePolicy … ContentBasedDeduplication"
/// (`SetTopicAttributesInput$AttributeName` doc), and the deduplication scope that only
/// a FIFO topic deduplicates by.
pub const FIFO_ONLY_ATTRIBUTES: &[&str] = &[
    ARCHIVE_POLICY_ATTRIBUTE,
    CONTENT_BASED_DEDUPLICATION_ATTRIBUTE,
    FIFO_THROUGHPUT_SCOPE_ATTRIBUTE,
];

/// The value `topic` REPORTS for the attribute `name`, or `None` for an attribute it
/// reports no value for at all.
///
/// Not every value a topic holds was written by its owner: SNS answers an attribute it
/// documents a DEFAULT for whether or not anyone set it — a topic with no display name
/// reports an empty one, a topic whose owner set no access policy reports the document
/// SNS generates for it, and "By default, ContentBasedDeduplication is set to false" for
/// a FIFO topic (`GetTopicAttributesResponse$Attributes` doc). That default IS the value
/// the topic holds for the attribute, which is why the read reports it and why a
/// `CreateTopic` asking for a different value of it conflicts with the topic exactly as
/// one asking for a different value of a written attribute does.
pub fn reported_topic_attribute(topic: &TopicRecord, name: &str) -> Option<String> {
    if let Some(held) = topic.attributes.get(name) {
        return Some(held.clone());
    }
    match name {
        DISPLAY_NAME_ATTRIBUTE => Some(String::new()),
        POLICY_ATTRIBUTE => Some(topic.policy_attribute()),
        // Every topic is run under a tracing mode whether or not anyone set one: "By
        // default TracingConfig is set to PassThrough"
        // (`SetTopicAttributesInput$AttributeName` doc), so the read answers that default
        // rather than nothing and a client indexing the map by the name finds the mode the
        // topic passes headers through under.
        TRACING_CONFIG_ATTRIBUTE => Some(TRACING_CONFIG_PASS_THROUGH.to_string()),
        // It applies to FIFO topics alone, so only they report it.
        CONTENT_BASED_DEDUPLICATION_ATTRIBUTE if topic.is_fifo => {
            Some(super::attribute_flag(false))
        }
        _ => None,
    }
}

/// The sentence a write of the create-only attribute `name` to `topic` is refused with.
///
/// Which of the two refusals it takes is a property of the TOPIC, because a create-only
/// attribute is one SNS fixes when the topic is minted and reports only where the topic's
/// kind gives it meaning ([`reported_topic_attribute`]): a topic that REPORTS the attribute
/// has one, so the write is refused by naming that attribute and the change SNS does not
/// support ([`super::topic_type_not_modifiable_refusal`]) — the caller named a real
/// attribute of this topic and what it cannot do is move it. A topic that reports it NOT has
/// no such attribute at all, which is the condition SNS refuses the way it refuses any name
/// this call does not write: the bare sentence naming the request member
/// ([`super::INVALID_ATTRIBUTE_NAME_REFUSAL`]), the same one a name it defines only for the
/// other kind of topic takes ([`kind_refusal`]).
pub fn create_only_attribute_refusal(topic: &TopicRecord, name: &str) -> String {
    if reported_topic_attribute(topic, name).is_some() {
        return super::topic_type_not_modifiable_refusal(name);
    }
    super::INVALID_ATTRIBUTE_NAME_REFUSAL.to_string()
}

/// The topic a write is judged against: what the attribute map the write would leave
/// has to be consistent WITH, as against the value's own domain.
///
/// It is the topic as it will be once the write lands — its kind, and the subscriptions
/// it holds — so a create judges the kind it is creating and an update the kind the
/// topic already is.
#[derive(Debug, Clone, Copy)]
pub struct TopicSubject<'a> {
    /// Whether this is (or is being created as) a FIFO topic.
    pub is_fifo: bool,
    /// The delivery protocol of every subscription the topic holds.
    pub subscription_protocols: &'a [String],
}

impl<'a> TopicSubject<'a> {
    /// The subject a write to the topic `topic` holding the subscriptions of
    /// `subscription_protocols` is judged against.
    pub fn of(topic: &TopicRecord, subscription_protocols: &'a [String]) -> Self {
        Self {
            is_fifo: topic.is_fifo,
            subscription_protocols,
        }
    }
}

/// Why a write of ONE topic attribute is refused: the sentence, and which modelled
/// error the service states it with.
///
/// Nearly every condition is a parameter fault (`InvalidParameterException`), but a role
/// SNS could not use on the caller's behalf is an AUTHORIZATION fault
/// (`AuthorizationErrorException`): the value names a real role in the real form, and
/// what fails is the service's ability to act as it.
#[derive(Debug, Clone)]
pub enum TopicAttributeRefusal {
    /// The value is not one the attribute takes.
    InvalidParameter(String),
    /// The value names a resource this account's SNS may not act as.
    Unauthorized(String),
}

impl TopicAttributeRefusal {
    /// The sentence this refusal states.
    pub fn message(&self) -> &str {
        match self {
            Self::InvalidParameter(message) | Self::Unauthorized(message) => message,
        }
    }
}

/// The value a topic STORES for the attribute `name` a write asks to set to `value`.
///
/// Every attribute is kept as the caller wrote it, bar the access policy: a statement
/// grants to the principals it NAMES, so repeated copies of one principal collapse to that
/// single principal ([`super::TopicPolicyDocument::collapse_principals`]) and the document
/// reads back naming each of them once. A document that already names each principal once
/// is kept byte for byte, so a policy only reads back rewritten where a repeat was dropped.
///
/// Shared by every operation that writes a topic attribute, so one call does not store
/// what another would not. The value is judged FIRST
/// ([`topic_attribute_refusal`]) — against the document as the caller SENT it, its size
/// included — so nothing canonicalized here was refusable.
pub fn stored_topic_attribute_value(name: &str, value: &str) -> String {
    if name != POLICY_ATTRIBUTE {
        return value.to_string();
    }
    let Ok(mut document) = serde_json::from_str::<TopicPolicyDocument>(value) else {
        return value.to_string();
    };
    let as_read = document.to_json();
    document.collapse_principals();
    let collapsed = document.to_json();
    if collapsed == as_read {
        return value.to_string();
    }
    collapsed
}

/// The refusal a write of the topic attribute `name` to `value` answers, or `None` when
/// the value is one the attribute accepts on this topic.
///
/// Each message is the whole sentence SNS states for that condition — the attribute as
/// the service names it, and the value and the bounds only where that sentence carries
/// them — rather than a diagnostic a caller wraps.
///
/// `member` is the input member the write arrived in ([`AttributeMember`]), which frames a
/// condition SNS states as a SENTENCE OF ITS OWN ([`value_refusal`] says what that decides and
/// what it does not): a write carried in an `Attributes` MAP is told which member of the
/// request holds the value at fault, while one that was given the attribute BY NAME needs no
/// such frame — the name being the whole input. Recorded evidence: a `TracingConfig` of
/// `Sampled` answers `400 InvalidParameter` with `Invalid parameter: Attributes Reason: Invalid
/// tracing config value: Sampled` through `CreateTopic`, and with `Invalid parameter: Invalid
/// tracing config value: Sampled` through `SetTopicAttributes`; a `MaximumMessageSize` outside
/// its range and a `DisplayName` past its bound are framed the same way through `CreateTopic`.
///
/// Two refusals take their wording from the member rather than from the value: an attribute
/// name this topic's KIND defines nothing for ([`kind_refusal`]) is worded as a name the
/// member carried that is no attribute of this topic, and a value SNS reports as a role it
/// could not use states the attribute and the value it was given
/// ([`feedback_role_refusal`], shared with the platform-application write path).
pub fn topic_attribute_refusal(
    name: &str,
    value: &str,
    subject: TopicSubject<'_>,
    member: AttributeMember,
) -> Option<TopicAttributeRefusal> {
    if let Some(message) = kind_refusal(name, subject.is_fifo, member) {
        return Some(TopicAttributeRefusal::InvalidParameter(message));
    }
    if name.ends_with(FEEDBACK_ROLE_ARN_SUFFIX) {
        return feedback_role_refusal(name, value);
    }
    value_refusal(name, value, subject, member).map(TopicAttributeRefusal::InvalidParameter)
}

/// The sentence SNS refuses a value CHANGE it does not perform with: the attribute, the
/// value it holds and the value the write asks for.
///
/// Fixed text around the three names, all of them the service's own: the attribute and
/// the two values are what a caller has to act on, and nothing else of the request is
/// echoed.
fn unsupported_change_refusal(name: &str, from: &str, to: &str) -> String {
    format!("Invalid parameter: Modifying {name} from {from} to {to} is not supported")
}

/// The refusal a write of the topic attribute `name` to `value` answers because of the
/// value the topic ALREADY holds for it, or `None` when the change is one SNS performs.
///
/// A value's own domain is not the whole rule: a one-way attribute
/// ([`UNSUPPORTED_VALUE_CHANGES`]) takes a value the domain admits only from the values
/// it can still be reached from, so the write is judged against the attribute map the
/// topic holds now. A write that lands the value the attribute already holds changes
/// nothing and is not a transition at all.
pub fn topic_attribute_change_refusal(
    name: &str,
    value: &str,
    held: &HashMap<String, String>,
) -> Option<TopicAttributeRefusal> {
    let holds = held.get(name)?.as_str();
    UNSUPPORTED_VALUE_CHANGES
        .iter()
        .find(|(attribute, from, to)| *attribute == name && *from == holds && *to == value)
        .map(|(attribute, from, to)| {
            TopicAttributeRefusal::InvalidParameter(unsupported_change_refusal(attribute, from, to))
        })
}

/// The sentence SNS refuses a policy document it cannot READ with, naming the attribute that
/// carried it and nothing else.
///
/// Stated by the POLICY READER rather than by the attribute stage: a document the reader could
/// not parse is reported before anything about the request's shape is, so the sentence carries no
/// `Attributes` member frame whichever member the document arrived in — unlike every refusal
/// about an attribute VALUE's domain, which is framed by that member ([`value_refusal`]).
/// Recorded evidence: a `Policy` of `[]` answers `400 InvalidParameter` with `Invalid parameter:
/// Policy Error: null` through `CreateTopic`, the frameless sentence `SetTopicAttributes` answers
/// it with. The conditions a document that DOES parse is held to — its size, the statements it
/// carries and the principals one of them names — are judged by this service and stay framed.
fn policy_parse_refusal(name: &str) -> String {
    format!("Invalid parameter: {name} Error: null")
}

/// The sentence a value outside the attribute's own documented domain is refused with,
/// or `None` when the attribute accepts it.
///
/// A sentence SNS states as ONE OF ITS OWN is reported under the member the write arrived in
/// ([`AttributeMember::whole_sentence_refusal`], and see [`topic_attribute_refusal`]): a write
/// carried in the `Attributes` MAP is told which member of the request holds the value at
/// fault, while one that was given the attribute BY NAME needs no such frame — the name being
/// the whole input. Whether that sentence NAMES the attribute does not decide it: the frame
/// says where the value came from, which the sentence says either way. Recorded evidence: a
/// `MaximumMessageSize` outside its range — whose sentence names the attribute — and a
/// `DisplayName` past its bound — whose sentence IS the attribute's name, SNS wording no reason
/// clause for it at all — are both answered `400 InvalidParameter` through `CreateTopic` framed
/// `Invalid parameter: Attributes Reason: …`, where the first reached through
/// `SetTopicAttributes` carries no frame.
fn value_refusal(
    name: &str,
    value: &str,
    subject: TopicSubject<'_>,
    member: AttributeMember,
) -> Option<String> {
    match name {
        // SNS reports a `Policy` it cannot read as a policy document by naming the
        // attribute and the parse that failed, not the document the caller sent; one it
        // reads is then held to the size a topic's access policy may be, to the number of
        // statements it may carry and to the principals one statement may name — each a
        // condition the service states as a sentence of its own.
        POLICY_ATTRIBUTE => {
            // The SIZE is a fact about the document rather than about what it says, so it
            // is judged before the parse: a document past the ceiling is refused for its
            // size whether or not it reads as a policy at all.
            if let Some(refusal) = policy_size_refusal(value, member) {
                return Some(refusal);
            }
            match serde_json::from_str::<TopicPolicyDocument>(value) {
                // The POLICY READER's own refusal, which is not a refusal of the member
                // the document arrived in at all ([`policy_parse_refusal`]).
                Err(_) => Some(policy_parse_refusal(name)),
                Ok(document) => {
                    if document.statement.len() > MAX_POLICY_STATEMENTS {
                        return Some(too_many_statements_refusal(member));
                    }
                    // Each statement has to be addressable as itself
                    // ([`every_statement_is_identified`]): SNS states this one as a
                    // sentence of its own, naming neither the statement nor the identity
                    // two of them share.
                    if !every_statement_is_identified(&document) {
                        return Some(
                            member.whole_sentence_refusal(STATEMENT_ID_NOT_UNIQUE_REFUSAL),
                        );
                    }
                    document
                        .statement
                        .iter()
                        .any(|statement| {
                            distinct_principals(statement) > MAX_PRINCIPALS_PER_STATEMENT
                        })
                        .then(|| member.whole_sentence_refusal(TOO_MANY_PRINCIPALS_REFUSAL))
                }
            }
        }
        DELIVERY_POLICY_ATTRIBUTE => {
            // A delivery policy is a JSON DOCUMENT whose members the effective policy
            // is computed from, so the value is refused unless THAT read can honour it:
            // a bare scalar names no member, and a member of the wrong type would be
            // stored only to be left out of the effective policy.
            delivery_policy_refusal(value)
                .map(|reason| member.refusal(name, &reason))
                // …then the numbers IN that document: each member's own documented
                // bounds, which one catalog states for both documents a retry policy is
                // written in ([`super::retry_policy_bounds`])…
                .or_else(|| {
                    super::retry_policy_bounds::topic_delivery_policy_bounds_refusal(
                        value, member,
                    )
                })
                // …and the rules those members hold EACH OTHER to, which no single
                // member's bound decides.
                .or_else(|| {
                    super::delivery_policy_member_agreement_reason(value)
                        .map(|reason| member.refusal(name, &reason))
                })
        }
        ARCHIVE_POLICY_ATTRIBUTE => archive_policy_refusal(name, value, member),
        MAXIMUM_MESSAGE_SIZE_ATTRIBUTE => {
            maximum_message_size_refusal(name, value, subject, member)
        }
        // A display name past the bound is refused with the attribute's own name and nothing
        // else: SNS states no reason clause for it, so the whole sentence it words is that name
        // — and it is framed by the member the write arrived in exactly as every other sentence
        // of this stage is.
        DISPLAY_NAME_ATTRIBUTE => (value.chars().count() > MAX_DISPLAY_NAME_CHARS)
            .then(|| member.whole_sentence_refusal(name)),
        TRACING_CONFIG_ATTRIBUTE => (!TRACING_CONFIG_VALUES.contains(&value)).then(|| {
            member.whole_sentence_refusal(&format!("Invalid tracing config value: {value}"))
        }),
        SIGNATURE_VERSION_ATTRIBUTE => (!SIGNATURE_VERSION_VALUES.contains(&value))
            .then(|| member.refusal(name, &format!("Invalid value '[{value}]'. Must be 1 or 2."))),
        FIFO_THROUGHPUT_SCOPE_ATTRIBUTE => (!FIFO_THROUGHPUT_SCOPE_VALUES.contains(&value))
            .then(|| member.whole_sentence_refusal(&format!("Invalid {name}: {value}"))),
        // The two flag-valued attributes: a word, in either case, because SNS carries
        // every attribute value as a string. The sentence is the one every flag-valued
        // attribute of either record kind is refused with
        // ([`super::flag_attribute_refusal`]), reported under the member the write arrived
        // in exactly as every other sentence of this stage is: a write carried in an
        // `Attributes` MAP is told which member of the request holds the value at fault.
        FIFO_TOPIC_ATTRIBUTE | CONTENT_BASED_DEDUPLICATION_ATTRIBUTE => {
            flag_attribute_value(value)
                .is_none()
                .then(|| flag_attribute_refusal(name, value, member))
        }
        name if name.ends_with(SAMPLE_RATE_SUFFIX) => match value.parse::<i64>() {
            Ok(rate) if (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&rate) => None,
            _ => Some(member.refusal(
                name,
                &format!(
                    "{value} value provided is not an integer between \
                     {MIN_SAMPLE_RATE}-{MAX_SAMPLE_RATE}"
                ),
            )),
        },
        // `KmsMasterKeyId` is "the ID of an Amazon Web Services managed customer master
        // key (CMK) for Amazon SNS or a custom CMK" — a key id, an alias or an ARN, so
        // SNS documents no form for it beyond its being a value at all (an empty one
        // REMOVES the attribute, see [`super::clears_attribute`]).
        KMS_MASTER_KEY_ID_ATTRIBUTE => None,
        _ => None,
    }
}

/// The sentence an attribute SNS documents for ONE KIND of topic is refused with when
/// the topic is of the other kind, or `None` when the attribute applies to this topic.
///
/// The names scoped to a kind are the ones `SetTopicAttributesInput$AttributeName` groups
/// under that kind — "the following attribute applies only to FIFO topics" — and NOT a name
/// the doc lists among the attributes of every topic: a sentence about what the service DOES
/// with a value on one kind of topic (the X-Ray segments only a standard topic vends) scopes
/// the behaviour, not the attribute, so every topic takes the name and reports it. Recorded
/// evidence: `TracingConfig` through `SetTopicAttributes` on a FIFO topic answers `200`.
///
/// An attribute the topic's kind gives no meaning to is not an attribute of THAT topic at
/// all, so SNS refuses it the way it refuses a name it defines for nothing — which is
/// worded by the MEMBER the name arrived in, the one thing a caller has to go back to: a
/// write given the attribute BY NAME is refused with the bare sentence naming that member
/// ([`super::INVALID_ATTRIBUTE_NAME_REFUSAL`]), while one carrying an attribute MAP is told
/// the member and WHICH key of it was not an attribute of this topic
/// ([`super::unknown_attribute_refusal`]) — the map holding every attribute the request
/// sent. Recorded evidence: `FifoThroughputScope` through `SetTopicAttributes` on a standard
/// topic answers `400 InvalidParameter` with exactly
/// [`super::INVALID_ATTRIBUTE_NAME_REFUSAL`], where an `ArchivePolicy` in a standard
/// `CreateTopic`'s `Attributes` map answers `Invalid parameter: Attributes Reason: Unknown
/// attribute ArchivePolicy`.
///
/// Only the FIFO attributes are scoped this way: a FIFO topic withholds no attribute of a
/// standard one. Tracing in particular applies to either kind — recorded evidence has a
/// `TracingConfig` of `Active` written on a FIFO topic accepted, and the topic reporting that
/// mode afterwards — so a kind-scoped name is one of [`FIFO_ONLY_ATTRIBUTES`] and nothing
/// else.
fn kind_refusal(name: &str, is_fifo: bool, member: AttributeMember) -> Option<String> {
    (!is_fifo && FIFO_ONLY_ATTRIBUTES.contains(&name)).then(|| match member {
        AttributeMember::Map => super::unknown_attribute_refusal(super::ATTRIBUTES_MEMBER, name),
        AttributeMember::Named => super::INVALID_ATTRIBUTE_NAME_REFUSAL.to_string(),
    })
}

/// The message a `MaximumMessageSize` is refused with, or `None` when the topic may take
/// it: the documented range, and — above the default ceiling — the subscriptions the
/// topic has to hold for a message that large to be deliverable at all.
///
/// Each sentence is reported under the member the write arrived in
/// ([`AttributeMember::whole_sentence_refusal`]): SNS states these conditions as
/// sentences of its own, so a write carried in the `Attributes` MAP is told which member
/// of the request holds the value at fault. Recorded evidence: a `MaximumMessageSize` of
/// `1023` through `CreateTopic` answers `400 InvalidParameter` with `Invalid parameter:
/// Attributes Reason: MaximumMessageSize: 1023 is not an integer between 1024 and 1048576
/// bytes`.
fn maximum_message_size_refusal(
    name: &str,
    value: &str,
    subject: TopicSubject<'_>,
    member: AttributeMember,
) -> Option<String> {
    let size = match value.parse::<u64>() {
        Ok(size) if (MIN_MAXIMUM_MESSAGE_SIZE..=MAX_MAXIMUM_MESSAGE_SIZE).contains(&size) => size,
        _ => {
            return Some(member.whole_sentence_refusal(&format!(
                "{name}: {value} is not an integer between \
                 {MIN_MAXIMUM_MESSAGE_SIZE} and {MAX_MAXIMUM_MESSAGE_SIZE} bytes"
            )))
        }
    };
    if size <= DEFAULT_MAXIMUM_MESSAGE_SIZE as u64 {
        return None;
    }
    // "A topic with a MaximumMessageSize above 256 KiB must have 100 or fewer
    // subscriptions, and each subscription must be an Amazon SQS, Amazon Data Firehose,
    // or Lambda subscription … If the topic doesn't meet these requirements when you set
    // a value above 256 KiB, Amazon SNS returns an InvalidParameter error." The sentence
    // names the bound and the protocols of the topic that cannot carry a message that
    // large, which is what the owner has to unsubscribe.
    let held = subject.subscription_protocols.len();
    if held > MAX_LARGE_PAYLOAD_SUBSCRIPTIONS {
        return Some(member.whole_sentence_refusal(&format!(
            "{name} greater than {DEFAULT_MAXIMUM_MESSAGE_SIZE} bytes \
             is not supported for a topic with more than \
             {MAX_LARGE_PAYLOAD_SUBSCRIPTIONS} subscriptions"
        )));
    }
    let mut ineligible: Vec<&str> = subject
        .subscription_protocols
        .iter()
        .map(String::as_str)
        .filter(|protocol| !LARGE_PAYLOAD_PROTOCOLS.contains(protocol))
        .collect();
    ineligible.sort_unstable();
    ineligible.dedup();
    (!ineligible.is_empty()).then(|| {
        member.whole_sentence_refusal(&format!(
            "{name} greater than {DEFAULT_MAXIMUM_MESSAGE_SIZE} bytes \
             is not supported for the following protocol: [{}]",
            ineligible.join(", ")
        ))
    })
}

/// The sentence an archive policy document is refused with, or `None` when the document
/// configures an archive SNS can keep.
///
/// "ArchivePolicy – The policy that sets the retention period for messages stored in the
/// message archive of an Amazon SNS FIFO topic" (`SetTopicAttributesInput$AttributeName`
/// doc), and that period is the document's one member: a policy whose
/// `MessageRetentionPeriod` states no period an archive can have
/// ([`super::retention_days`] — a value that is not a whole count of days, or one outside
/// the published range) configures an archive that cannot exist, so it is refused and the
/// topic keeps the policy it holds. The sentence NAMES the attribute and the member at
/// fault and reproduces none of the value: there is one thing for the caller to fix
/// whichever way the member was wrong.
///
/// A document that states NO retention period is not that fault: it is the policy a caller
/// writes to stop archiving, which keeps no message and leaves the archive inactive
/// ([`super::TopicRecord::archive_is_active`]).
fn archive_policy_refusal(name: &str, value: &str, member: AttributeMember) -> Option<String> {
    let Some(members) = json_object(value) else {
        return Some(format!(
            "Invalid parameter: AttributeValue Reason: {name} - the value must be \
             an archive policy document: a JSON object"
        ));
    };
    let stated = members.get(super::MESSAGE_RETENTION_PERIOD_MEMBER)?;
    super::retention_days(stated).is_none().then(|| {
        member.refusal(
            name,
            &format!(
                "{} value is invalid",
                super::MESSAGE_RETENTION_PERIOD_MEMBER
            ),
        )
    })
}

/// The sentence SNS states for a value it cannot use as a delivery-status logging role: the
/// attribute the value arrived in, and the value itself.
///
/// ONE sentence for the whole condition, because the caller has one thing to fix — the role
/// the attribute names — whichever half of the rule the value broke: the ARN's own form, read
/// here, or the trust relationship the account's IAM holds for the role it names, read in
/// [`super::feedback_role`].
pub fn not_a_valid_logging_role(name: &str, value: &str) -> String {
    format!(
        "Invalid parameter: {name}: {value} is not a valid role to allow SNS to write to \
         Cloudwatch Logs"
    )
}

/// The refusal a delivery-status feedback role ARN answers, or `None` when the value is
/// a role this account's SNS could write a delivery's status record as.
///
/// "The <ENDPOINT>SuccessFeedbackRoleArn and <ENDPOINT>FailureFeedbackRoleArn attributes
/// are used to give Amazon SNS write access to use CloudWatch Logs on your behalf"
/// (`SetTopicAttributesInput$AttributeName` doc), so the value names an IAM ROLE and the
/// two ways it can fail are different faults:
///
/// * a value that is not a role ARN at all is a PARAMETER fault, and SNS names the
///   attribute and the value it could not use as a logging role;
/// * a role ARN of ANOTHER ACCOUNT is an AUTHORIZATION fault — the role is real and well
///   formed, and what fails is this account's SNS being able to assume it.
///
/// Those are the two faults the VALUE itself carries. The third — a role of this account whose
/// trust policy does not let this service assume it — is a fact about the role rather than
/// about the ARN, so it is resolved against IAM in [`super::feedback_role`] and stated with the
/// same parameter sentence.
fn feedback_role_refusal(name: &str, value: &str) -> Option<TopicAttributeRefusal> {
    let account = super::owner_account_id();
    // An IAM role's ARN is `arn:<partition>:iam::<account-id>:role/<name>`: IAM is a
    // GLOBAL service, so the region field of one of its ARNs is empty — which is why the
    // shape is read here rather than through the regional ARN reader.
    let fields: Vec<&str> = value.splitn(6, ':').collect();
    let named_account = match fields[..] {
        ["arn", partition, IAM_SERVICE, "", named_account, resource]
            if !partition.is_empty()
                && !named_account.is_empty()
                && resource
                    .strip_prefix(ROLE_RESOURCE_PREFIX)
                    .is_some_and(|role| !role.is_empty()) =>
        {
            named_account
        }
        _ => {
            return Some(TopicAttributeRefusal::InvalidParameter(
                not_a_valid_logging_role(name, value),
            ))
        }
    };
    (named_account != account).then(|| {
        // A role of another account is one SNS would have to be PASSED to act as, which
        // this account's SNS is not allowed to do — the sentence states that condition
        // and nothing of the request.
        TopicAttributeRefusal::Unauthorized("Cross-account pass role is not allowed.".to_string())
    })
}
