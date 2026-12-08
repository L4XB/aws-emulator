// SPDX-License-Identifier: CC0-1.0

//! What an operation decides about a value ON ITS OWN FACE, before it resolves anything
//! against the store.
//!
//! An identifier that is not an identifier of the kind the member takes names no resource
//! that could exist, so the operation refuses it where it reads it rather than looking it up
//! and reporting whatever the lookup says: a client told the resource is missing retries or
//! re-creates, where a client told the parameter is wrong fixes its request.
//!
//! The QUESTIONS live here once — is this value an ARN at all, is it the ARN of a log group,
//! is this identifier's name form a name CloudWatch Logs holds — because several surfaces ask
//! the same one. The SENTENCE belongs to the surface that states it, so each sentence is
//! named for the surface whose refusals carry it: a member read as an ARN and handed no ARN
//! states [`INVALID_ARN_MESSAGE`], an ARN outside the form an anomaly detector's ARN is written
//! in is refused with the expression that form is published as
//! ([`anomaly_detector_arn_refusal`]), the key association states
//! [`failed_to_parse_arn_message`], and an identifier read as a log group name is held to the
//! bound the service states for both log names ([`log_group_identifier_length_refusal`]).

use super::*;

/// Whether `value` is an ARN at all: the `arn:<partition>:<service>:<region>:<account>`
/// segments every ARN opens with, whatever resource follows them
/// ([`arn_service_and_resource`]).
///
/// Only whether the value PARSES as one is asked here. A well-formed ARN naming another
/// Region, another account or another kind of resource names a resource that is not there,
/// which is a different answer under a different error class.
pub fn is_arn(value: &str) -> bool {
    arn_service_and_resource(value).is_some()
}

/// The sentence CloudWatch Logs refuses a member it reads as an ARN and was handed something
/// that is not one with.
///
/// FIXED text for the class: it names neither the member nor the value, so the same sentence
/// answers every member read that way.
pub const INVALID_ARN_MESSAGE: &str = "Invalid ARN";

/// [`INVALID_ARN_MESSAGE`] for a `value` that is not an ARN, and `None` for one that is.
pub fn invalid_arn_message(value: &str) -> Option<&'static str> {
    (!is_arn(value)).then_some(INVALID_ARN_MESSAGE)
}

/// The member every operation that addresses an anomaly detector carries that detector's ARN
/// on, as the clause of a refusal about it spells it. Source: the model — `anomalyDetectorArn`
/// of the detector read, delete and update, of the finding-suppression write and of the anomaly
/// enumeration, each targeting `AnomalyDetectorArn`
/// (`smithy_query(query="shape",shape="AnomalyDetectorArn")`).
pub const ANOMALY_DETECTOR_ARN_MEMBER: &str = "anomalyDetectorArn";

/// The expression CloudWatch Logs holds a value read as an ANOMALY DETECTOR's ARN to, and
/// states in the refusal of one outside it: an `anomaly-detector` resource of this service, in
/// a Region, of an account, identified by the detector's own id — the form this service writes
/// one in ([`anomaly_detector_arn`]).
///
/// It is not the expression the model declares on the member's shape: that one is the generic
/// identifier class (`^[\w#+=/:,.@-]*$`), which every ARN satisfies and so does a value that is
/// no ARN at all, while the live service holds the member to the ARN FORM above and states this
/// expression when it refuses one. Stated with the leading anchor the service states and no
/// trailing one, which is the form this service's pattern-rendering rule states for an
/// expression AWS publishes (see `requirement` in `crate::service`).
///
/// The ONE definition the refusal's text and the check itself both read
/// ([`is_anomaly_detector_arn_form`]), so the constraint a request is held to cannot drift from
/// the constraint the refusal states.
pub const ANOMALY_DETECTOR_ARN_PATTERN: &str =
    r"^arn:aws:logs:[a-z0-9-]+:\d{12}:anomaly-detector:[a-zA-Z0-9-]+";

/// [`ANOMALY_DETECTOR_ARN_PATTERN`] compiled once, anchored at BOTH ends: the service holds the
/// WHOLE value to the form — an ARN whose detector-id segment carries a character outside the
/// id's class is refused rather than read as the form with something appended — so the
/// expression is applied as a full match rather than as a search. The published expression is
/// wrapped rather than appended to, so the anchoring holds whether or not that expression is
/// itself stated with the leading anchor.
static ANOMALY_DETECTOR_ARN_FORM: ::std::sync::LazyLock<::regex::Regex> =
    ::std::sync::LazyLock::new(|| {
        ::regex::Regex::new(&format!("^(?:{ANOMALY_DETECTOR_ARN_PATTERN})$"))
            .expect("the published anomaly-detector ARN expression compiles")
    });

/// Whether `value` is written in the form of an anomaly detector's ARN
/// ([`ANOMALY_DETECTOR_ARN_PATTERN`]), over the whole of its text.
pub fn is_anomaly_detector_arn_form(value: &str) -> bool {
    ANOMALY_DETECTOR_ARN_FORM.is_match(value)
}

/// Why CloudWatch Logs refuses an `anomalyDetectorArn` BEFORE it resolves a detector, or `None`
/// for a value it resolves.
///
/// Two readings in the order the service applies them, both answered under the operation's
/// `InvalidParameterException`:
///
/// 1. a value that holds no ARN at all ([`is_arn`]) names no detector that could exist, and is
///    refused as the ARN it is not ([`INVALID_ARN_MESSAGE`]);
/// 2. an ARN outside the form an anomaly detector's ARN is written in
///    ([`ANOMALY_DETECTOR_ARN_PATTERN`]) — another kind of resource, another service's, or a
///    detector id carrying a character the id's class does not admit — is the single-constraint
///    validation failure it is, stating the member and the expression it failed
///    ([`validation_message`]) and nothing of the value submitted there.
///
/// Both precede the lookup, so only a value of the form reaches it and
/// [`anomaly_detector_not_found_message`] is reserved for a detector of that form the account
/// does not hold — the answer that tells a caller the delete already happened, where these two
/// tell it to fix its request. The member carries `skip_validation`, so this stands in for the
/// boundary walk's reading of it as well.
pub fn anomaly_detector_arn_refusal(value: &str) -> Option<String> {
    if let Some(message) = invalid_arn_message(value) {
        return Some(message.to_string());
    }
    (!is_anomaly_detector_arn_form(value)).then(|| {
        validation_message(
            ANOMALY_DETECTOR_ARN_MEMBER,
            &crate::service::pattern_requirement(ANOMALY_DETECTOR_ARN_PATTERN),
        )
    })
}

/// [`INVALID_ARN_MESSAGE`] for a `value` that is not the ARN of a LOG GROUP, and `None` for
/// one that is.
///
/// An ARN names a log group when every field of it is written the way a log group's ARN writes
/// one ([`is_log_group_arn_form`]) — so an ARN of another service, an ARN of another kind of
/// resource of this one, and an ARN whose Region, account or name segment is not one a log
/// group's ARN carries all name no log group, whatever else is well formed about them.
pub fn invalid_log_group_arn_message(value: &str) -> Option<&'static str> {
    (!is_log_group_arn_form(value)).then_some(INVALID_ARN_MESSAGE)
}

/// Whether `value` is written in the form of a log group's ARN,
/// `arn:<partition>:logs:<region>:<account>:log-group:<name>`.
///
/// Every field is held to the form this service WRITES such an ARN in ([`log_group_arn`]): the
/// partition its own ARNs carry, its own vendor, a Region LABEL
/// (`service_common::arn::region_label`), an account id of the twelve digits the model's
/// `AccountId` declares (`service_common::arn::is_account_id`), the `log-group` resource type
/// written with the colon it writes ([`is_log_group_arn`]), and a name CloudWatch Logs can
/// hold (`service_common::cloudwatch_logs::log_group_of_arn`). A value outside that form names
/// no log group of any account in any Region, so there is nothing for an operation to resolve
/// it to — unlike an ARN of the form naming a group this account does not hold, which is a
/// resource that is not there.
pub fn is_log_group_arn_form(value: &str) -> bool {
    let Some(parsed) = ::service_common::arn::parse(value) else {
        return false;
    };
    parsed.partition == emulator_arn_partition()
        && parsed.vendor == LOGS_ARN_VENDOR
        && ::service_common::arn::region_label(parsed.region).is_some()
        && ::service_common::arn::is_account_id(parsed.account)
        && is_log_group_arn(value)
        && ::service_common::cloudwatch_logs::log_group_of_arn(value).is_some()
}

/// The partition this service's own ARNs are written in, read off one it writes
/// ([`log_group_arn`]) rather than spelled again, so an ARN read as this service's is held to
/// the partition the ARNs it mints carry.
fn emulator_arn_partition() -> String {
    ::service_common::arn::parse(&log_group_arn("", "", false))
        .map(|minted| minted.partition.to_string())
        .unwrap_or_default()
}

/// AWS's sentence for an identifier a surface reads as an ARN and cannot parse into one, in
/// the wording the KMS-key association states it: fixed text around the one value it carries,
/// the identifier the request submitted.
pub fn failed_to_parse_arn_message(value: &str) -> String {
    format!("Failed to parse {value} to ARN")
}

/// The refusal for a `logGroupIdentifier` read as a log group NAME that is longer than a log
/// group name may be, or `None` for one this service would read.
///
/// `logGroupIdentifier` is "the name or ARN of the log group", and the operations that address
/// a group by it read the value as whichever of the two it is before they look anything up: a
/// NAME past the 512 characters a log group name may have names no log group, so it is
/// refused with the sentence the service states that bound with
/// (`crate::service::log_name_length_message`) rather than resolved and reported missing. The
/// member itself is bounded wider (`LogGroupIdentifier` is `@length(1, 2048)`, which an ARN
/// needs), so the modelled walk reports only a value past THAT bound.
pub fn log_group_identifier_length_refusal(identifier: &str) -> Option<String> {
    (!identifier.starts_with(crate::service::ARN_PREFIX)
        && identifier.chars().count()
            > ::service_common::cloudwatch_logs::MAX_LOG_GROUP_NAME_CHARS)
        .then(crate::service::log_name_length_message)
}
