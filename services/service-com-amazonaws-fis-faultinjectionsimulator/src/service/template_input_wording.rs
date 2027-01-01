// SPDX-License-Identifier: CC0-1.0

//! How this service words the refusal of a value an EXPERIMENT TEMPLATE write carries that a
//! modelled constraint rejected.
//!
//! The framework's validating walk refuses such a value before any handler runs and hands
//! this service the violations it found ([`crate::service::EmulatedService::override_refusal`]).
//! What FIS answers there is not the generic constraint report, and not this service's own
//! per-member length sentence either: it is the sentence FIS words that ELEMENT of a template
//! with — the action whose description is too long, the member of the report configuration
//! whose value it cannot use — so the message names the element at fault rather than only the
//! member name, and a caller can find the offending entry in a template that declares many.
//!
//! The sentences themselves live with the rest of this service's template wording
//! ([`crate::state`]), so a value refused at the boundary and the same value refused over the
//! stored record — which is where the positions the boundary validator does not reach are
//! judged — read identically.
//!
//! Only the member POSITION is read here. Which sentence a position earns follows from the
//! model: the path the walk reports names the member, so every operation that carries that
//! member is covered, the create and the update alike.

use smithy_server_runtime::{Violation, ViolationKind};

/// The member an experiment-template write carries its actions in, with the `.` that opens
/// the path of one entry of that map.
const ACTIONS_PREFIX: &str = "actions.";

/// The segment the validating walk puts between a map entry's KEY and the member of the value
/// at that key (`actions.<name>.member.<member>`), with the `.` on each side.
const ENTRY_STEP: &str = ".member.";

/// The member an experiment-template write carries its report configuration in, with the `.`
/// that opens the path of one of its members.
const REPORT_CONFIGURATION_PREFIX: &str = "experimentReportConfiguration.";

/// The member the report configuration's OUTPUTS are carried in, with the `.` that opens the
/// path of one of their members.
const OUTPUTS_PREFIX: &str = "outputs.";

/// The member the report configuration's DATA SOURCES are carried in, with the `.` that opens
/// the path of one of their members.
const DATA_SOURCES_PREFIX: &str = "dataSources.";

/// The member of the report configuration's S3 output that names the bucket, with the `.` that
/// closes the path in front of it.
const BUCKET_NAME: &str = ".bucketName";

/// The member of one of the report configuration's dashboard data sources that names the
/// dashboard, with the `.` that closes the path in front of it.
const DASHBOARD_IDENTIFIER: &str = ".dashboardIdentifier";

/// The member an experiment-template write carries its stop conditions in, with the `.` that
/// opens the path of one element of that list.
const STOP_CONDITIONS_PREFIX: &str = "stopConditions.";

/// The member of one stop condition that names the alarm, with the list step and the `.` on
/// each side of it.
const STOP_CONDITION_VALUE: &str = ".member.value";

/// `Some(message)` when `violation` is one FIS words after the element of the template it is
/// about; `None` for every other violation, which keeps whatever this service words that
/// class with.
pub(crate) fn template_element_message(violation: &Violation) -> Option<String> {
    over_long_action_description(violation)
        .or_else(|| unusable_stop_condition_value(violation))
        .or_else(|| unusable_report_member(violation))
}

/// `Some(message)` when `violation` is the `value` of a stop condition, worded as FIS words
/// that element: the value IS the ARN of the CloudWatch alarm the condition watches, so
/// whichever modelled constraint it broke, what the caller is told is which of that element's
/// own rules it is outside ([`crate::state::stop_condition_alarm_refusal`]).
fn unusable_stop_condition_value(violation: &Violation) -> Option<String> {
    let element = violation.path.strip_prefix(STOP_CONDITIONS_PREFIX)?;
    let position = element.strip_suffix(STOP_CONDITION_VALUE)?;
    // The position is the element's 1-based index, which is all that stands between the
    // member and the list; anything else is another path entirely.
    if position.is_empty() || !position.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // A value past the member's own `@length` maximum is longer than any ARN CloudWatch
    // writes for an alarm ([`crate::state::ALARM_ARN_MAX_LENGTH`], the shorter bound), so it
    // names no alarm whatever it holds — and the value the walk reports is elided, so its
    // own length is read from the constraint that refused it rather than from the text.
    if matches!(violation.kind, ViolationKind::MaxLength(_)) {
        return Some(crate::state::STOP_CONDITION_VALUE_NOT_AN_ARN.to_string());
    }
    crate::state::stop_condition_alarm_refusal(violation.value.as_deref())
        .and_then(|refusal| refusal.message)
}

/// `Some(message)` when `violation` is an action DESCRIPTION past the maximum its member
/// declares, worded as FIS words it: the action the description belongs to, and that maximum.
///
/// The action's name is the map KEY the walk reports the position under, which is the key the
/// request itself carried — so a name holding a `.` is read whole rather than split into
/// path segments.
fn over_long_action_description(violation: &Violation) -> Option<String> {
    let ViolationKind::MaxLength(max_length) = violation.kind else {
        return None;
    };
    let action_name = map_entry_member(&violation.path, ACTIONS_PREFIX, "description")?;
    Some(crate::state::action_description_too_long(
        action_name,
        max_length,
    ))
}

/// `Some(message)` when `path` names a member of the experiment REPORT CONFIGURATION, worded
/// as FIS words that member's refusal: the member, the configuration it belongs to, and what
/// to send instead.
///
/// The two report windows are members of the configuration itself; the bucket name is a member
/// of its outputs and a dashboard identifier a member of one of its data sources, each read by
/// the member the path ENDS at beneath that part of the configuration — so a position nested
/// in a list is named as surely as one that is not, and a `bucketName` belonging to the
/// template's LOG configuration, which is another member entirely, is not read here at all.
fn unusable_report_member(violation: &Violation) -> Option<String> {
    let member = violation.path.strip_prefix(REPORT_CONFIGURATION_PREFIX)?;
    match member {
        "preExperimentDuration" | "postExperimentDuration" => {
            Some(crate::state::report_duration_message(member))
        }
        // The bucket name's sentence states the LENGTH rule, so it words the refusal of a
        // value outside that rule and of nothing else: a value the member's expression
        // rejects broke another rule, which FIS does not word this way.
        _ if member.starts_with(OUTPUTS_PREFIX)
            && member.ends_with(BUCKET_NAME)
            && is_length_violation(&violation.kind) =>
        {
            Some(crate::state::report_bucket_name_message())
        }
        _ if member.starts_with(DATA_SOURCES_PREFIX) && member.ends_with(DASHBOARD_IDENTIFIER) => {
            Some(crate::state::report_dashboard_identifier_message())
        }
        _ => None,
    }
}

/// Whether `kind` is a value outside the `@length` its member declares, at either end.
fn is_length_violation(kind: &ViolationKind) -> bool {
    matches!(
        kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    )
}

/// The KEY of the map entry `path` names, when that path names `member` of a value held in
/// the map `prefix` opens; `None` for every other path.
pub(crate) fn map_entry_member<'a>(
    path: &'a str,
    prefix: &str,
    member: &str,
) -> Option<&'a str> {
    let entry = path.strip_prefix(prefix)?;
    let key = entry.strip_suffix(member)?.strip_suffix(ENTRY_STEP)?;
    // A key carrying the step itself would otherwise be read as a key and a member; the key
    // the request carried is everything in front of the LAST step, which `strip_suffix`
    // leaves.
    (!key.is_empty()).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` at `path`, as the validating walk reports one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        violation_of(path, kind, None)
    }

    /// A violation of `kind` at `path` over `value`, as the validating walk reports one for a
    /// value the request carried.
    fn violation_of(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: a violation at a position FIS words after the element it belongs to earns that
    /// element's own sentence, and a violation anywhere else earns none from this layer.
    ///
    /// The rows span each position this layer reads — an action's description, both report
    /// windows, the report output's bucket name, a dashboard identifier nested in a list —
    /// plus the positions that must NOT be read: the same member names under another part of
    /// the template, and a member this layer says nothing about.
    #[test]
    fn a_position_earns_the_sentence_fis_words_that_element_with() {
        // (case, the violation, the message this layer words it with)
        let rows: Vec<(&str, Violation, Option<String>)> = vec![
            (
                "an action description past its maximum",
                violation("actions.hold.member.description", ViolationKind::MaxLength(512)),
                Some(crate::state::action_description_too_long("hold", 512)),
            ),
            (
                "an action whose name carries a dot",
                violation(
                    "actions.pause.step.member.description",
                    ViolationKind::MaxLength(512),
                ),
                Some(crate::state::action_description_too_long("pause.step", 512)),
            ),
            (
                "an action description below its minimum, which is not that sentence",
                violation("actions.hold.member.description", ViolationKind::MinLength(1)),
                None,
            ),
            (
                "the pre-experiment window",
                violation(
                    "experimentReportConfiguration.preExperimentDuration",
                    ViolationKind::Pattern("^[\\S]+$".to_string()),
                ),
                Some(crate::state::report_duration_message("preExperimentDuration")),
            ),
            (
                "the post-experiment window",
                violation(
                    "experimentReportConfiguration.postExperimentDuration",
                    ViolationKind::MaxLength(32),
                ),
                Some(crate::state::report_duration_message("postExperimentDuration")),
            ),
            (
                "the report output's bucket name outside its length",
                violation(
                    "experimentReportConfiguration.outputs.s3Configuration.bucketName",
                    ViolationKind::MinLength(3),
                ),
                Some(crate::state::report_bucket_name_message()),
            ),
            (
                "the report output's bucket name outside its expression, another rule",
                violation(
                    "experimentReportConfiguration.outputs.s3Configuration.bucketName",
                    ViolationKind::Pattern("^[\\S]+$".to_string()),
                ),
                None,
            ),
            (
                "a dashboard identifier nested in the data-source list",
                violation(
                    "experimentReportConfiguration.dataSources.cloudWatchDashboards.1.member.dashboardIdentifier",
                    ViolationKind::MaxLength(512),
                ),
                Some(crate::state::report_dashboard_identifier_message()),
            ),
            (
                "the LOG configuration's bucket name, which is another member entirely",
                violation(
                    "logConfiguration.s3Configuration.bucketName",
                    ViolationKind::MinLength(3),
                ),
                None,
            ),
            (
                "a target's resource type, which this layer says nothing about",
                violation(
                    "targets.web.member.resourceType",
                    ViolationKind::MaxLength(128),
                ),
                None,
            ),
            (
                "a stop condition's value, below the length its member declares",
                violation_of(
                    "stopConditions.1.member.value",
                    ViolationKind::MinLength(20),
                    Some("cpu-high"),
                ),
                Some(
                    "Value for CloudWatch alarm StopCondition is not a valid ARN.".to_string(),
                ),
            ),
            (
                "a stop condition's value naming an alarm past CloudWatch's own bound",
                violation_of(
                    "stopConditions.1.member.value",
                    ViolationKind::MinLength(20),
                    Some(&format!(
                        "arn:aws:cloudwatch:us-east-1:000000000000:alarm:{}",
                        "a".repeat(256)
                    )),
                ),
                Some("StopCondition value length can't be greater than 255.".to_string()),
            ),
            (
                "a stop condition's value past the member's own maximum",
                violation_of(
                    "stopConditions.1.member.value",
                    ViolationKind::MaxLength(2048),
                    Some("arn:aws:cloudwatch:us-east-1:000000000000:alarm:aaa... [4096 bytes]"),
                ),
                Some(
                    "Value for CloudWatch alarm StopCondition is not a valid ARN.".to_string(),
                ),
            ),
            (
                "a stop condition's SOURCE, which this layer says nothing about",
                violation_of(
                    "stopConditions.1.member.source",
                    ViolationKind::MaxLength(64),
                    Some("none"),
                ),
                None,
            ),
            (
                "the template's own description",
                violation("description", ViolationKind::MaxLength(512)),
                None,
            ),
        ];
        for (case, violation, expected) in rows {
            let actual = template_element_message(&violation);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
