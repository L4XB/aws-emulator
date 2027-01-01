// SPDX-License-Identifier: CC0-1.0

//! What ONE ELEMENT of an experiment template has to be, and the sentence FIS refuses it
//! with.
//!
//! FIS judges an experiment-template write element by element — the name a template gives a
//! target or an action, the description of an action, the value a stop condition carries,
//! the members of an experiment report configuration — and words each refusal after the
//! ELEMENT it is about: the message names the action, target or member at fault and the
//! limit or the form that member has to satisfy, so a caller can find the offending entry in
//! a template that declares many. This module is the ONE place those sentences are written
//! and the rules behind them are stated, so every call that builds or changes a template
//! (`CreateExperimentTemplate`, `UpdateExperimentTemplate`) refuses one and the same element
//! in one and the same words.
//!
//! Two kinds of rule live here:
//!
//! * the rules the MODEL cannot express — a name's format, what a report configuration's
//!   bucket name and dashboard identifier have to be — which are applied to the stored
//!   record ([`super::template_refusal`]), so a created and an updated template are judged
//!   alike;
//! * the wording of a modelled constraint this service applies itself, either because the
//!   boundary validator does not reach it (a map's KEY, and a member of a structure inside a
//!   LIST) or because the refusal it raised is reworded into the element's own sentence
//!   ([`crate::service`]).

use super::*;

/// How FIS words the refusal of a name a template gives one of its elements: the rejected
/// name, then the format rule itself.
///
/// The variable part is the name, copied from the request; everything else is fixed text.
pub fn element_name_not_valid(name: &str) -> ValidationException {
    invalid_input(format!(
        "The name \"{name}\" is not in valid format, only alphanumeric characters, hyphen, \
         and underscore are allowed, and it must start with a letter."
    ))
}

/// Whether `name` is written the way FIS requires of the name a template gives one of its
/// elements: "only alphanumeric characters, hyphen, and underscore are allowed, and it must
/// start with a letter" ([`element_name_not_valid`], the sentence that states the rule).
///
/// An EMPTY name starts with no character at all, so it is outside the rule too — and is
/// already outside the key target's `@length` floor, which is applied before this
/// ([`super::map_key_refusal`]).
pub fn is_element_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && characters
            .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_')
}

/// How FIS words the refusal of an over-long DESCRIPTION of one action: the action the
/// description belongs to, and the most characters such a description may carry.
///
/// The variable parts are the action's name, taken from the request's `actions` map key, and
/// the maximum the model declares for the member
/// (`ExperimentTemplateActionDescription`, `@length(min: 0, max: 512)`), which is read off
/// the constraint that was broken rather than written down a second time.
pub fn action_description_too_long(action_name: &str, max_length: i64) -> String {
    format!("Description for action \"{action_name}\" cannot be more than {max_length} characters.")
}

/// How FIS words the refusal of a member of an experiment report configuration whose value it
/// cannot use: the member, the configuration it belongs to, and then what to send in its
/// place.
///
/// The ONE sentence of that family, so the report configuration's duration windows, its
/// output bucket and its dashboard data sources are each refused alike. Nothing in it is
/// taken from the request: the member is the model's own name for the position and
/// `instruction` says what that position takes.
fn report_configuration_member_message(member: &str, instruction: &str) -> String {
    format!(
        "The {member} parameter value for the experimentReportConfiguration is invalid. \
         {instruction}"
    )
}

/// The sentence for a report window (`preExperimentDuration`, `postExperimentDuration`) that
/// is no duration — whether the value is outside the member's own modelled constraints or is
/// a word this service cannot read as a span.
pub fn report_duration_message(member: &str) -> String {
    report_configuration_member_message(member, "Specify a valid duration value and try again.")
}

/// The sentence for the `bucketName` of a report configuration's S3 output that is outside the
/// length an Amazon S3 bucket name carries — the rule that sentence itself names.
pub fn report_bucket_name_message() -> String {
    report_configuration_member_message(
        "bucketName",
        &format!(
            "Specify an Amazon S3 bucket name with a length between {} and {} characters and \
             try again.",
            ::service_common::s3_bucket_name::MIN_BUCKET_NAME_CHARS,
            ::service_common::s3_bucket_name::MAX_BUCKET_NAME_CHARS
        ),
    )
}

/// The sentence for a `dashboardIdentifier` that names no CloudWatch dashboard.
pub fn report_dashboard_identifier_message() -> String {
    report_configuration_member_message(
        "dashboardIdentifier",
        "Specify a valid Amazon CloudWatch dashboard ARN and try again.",
    )
}

/// What a report configuration's `dashboardIdentifier` has to name: "the Amazon Resource
/// Name (ARN) of the CloudWatch dashboard to include in the experiment report"
/// (`smithy_query(query="doc", shape="ReportConfigurationCloudWatchDashboardInput", member="dashboardIdentifier", model_path="services/service-com-amazonaws-fis-faultinjectionsimulator/smithy-model/com-amazonaws-fis-faultinjectionsimulator.json")`),
/// so the value is a `cloudwatch` ARN whose resource is a `dashboard`.
const CLOUD_WATCH_DASHBOARD: ::service_common::arn::Requirement =
    ::service_common::arn::Requirement {
        vendor: "cloudwatch",
        resource_type: Some(DASHBOARD_RESOURCE_TYPE),
        label: "a CloudWatch dashboard",
    };

/// The most characters a `dashboardIdentifier` may carry:
/// `ReportConfigurationCloudWatchDashboardIdentifier` is `@length(min: 0, max: 512)` with
/// `pattern ^[\S]+$`
/// (`smithy_query(query="shape", shape="ReportConfigurationCloudWatchDashboardIdentifier", model_path="services/service-com-amazonaws-fis-faultinjectionsimulator/smithy-model/com-amazonaws-fis-faultinjectionsimulator.json")`).
///
/// A dashboard is an element of a LIST, and the boundary validator reaches no member of a
/// structure inside one, so this modelled bound is applied by this service — exactly as a
/// map's KEY target's bounds are ([`super::map_key_refusal`]).
pub const DASHBOARD_IDENTIFIER_MAX_LENGTH: usize = 512;

/// The fewest characters the `bucketName` of a report configuration's S3 output may carry, and
/// the most: `S3BucketName` is `@length(min: 3, max: 63)`
/// (`smithy_query(query="shape", shape="ReportConfigurationS3OutputInput", model_path="services/service-com-amazonaws-fis-faultinjectionsimulator/smithy-model/com-amazonaws-fis-faultinjectionsimulator.json")`),
/// which is the published length rule for a general purpose bucket name — the rule the
/// member's own refusal sentence names ([`report_bucket_name_message`]), read from the one
/// place this workspace keeps it.
const BUCKET_NAME_LENGTH: ::std::ops::RangeInclusive<usize> =
    ::service_common::s3_bucket_name::MIN_BUCKET_NAME_CHARS
        ..=::service_common::s3_bucket_name::MAX_BUCKET_NAME_CHARS;

/// `None` when the OUTPUTS of the report configuration a template carries name a destination
/// the report can be written to; otherwise the `ValidationException` that refuses the
/// request.
///
/// `bucketName` is "the name of the S3 bucket where the experiment report will be stored", so
/// the value is an instruction to write an object into that bucket, and a name outside the
/// length Amazon S3 holds a bucket name to ([`BUCKET_NAME_LENGTH`]) names no bucket at all.
/// That is the rule FIS's own sentence for this member states, so it is the rule applied
/// here.
pub fn report_outputs_refusal(
    outputs: Option<&ExperimentTemplateReportConfigurationOutputs>,
) -> Option<ValidationException> {
    let bucket_name = outputs?.s3_configuration.as_ref()?.bucket_name.as_deref()?;
    (!BUCKET_NAME_LENGTH.contains(&bucket_name.chars().count()))
        .then(|| invalid_input(report_bucket_name_message()))
}

/// `None` when every DATA SOURCE of the report configuration a template carries is one the
/// report can be drawn from; otherwise the `ValidationException` that refuses the request.
///
/// A dashboard data source is named by the ARN of the CloudWatch dashboard it is
/// ([`CLOUD_WATCH_DASHBOARD`]), within the length the member declares
/// ([`DASHBOARD_IDENTIFIER_MAX_LENGTH`]) — a bound this service applies itself, because the
/// member of a structure inside a LIST is a position the boundary validator does not reach at
/// all. The dashboards are judged in the order the request declares them, so a configuration
/// naming several unusable ones always earns the same refusal.
pub fn report_data_sources_refusal(
    data_sources: Option<&ExperimentTemplateReportConfigurationDataSources>,
) -> Option<ValidationException> {
    let dashboards = data_sources?.cloud_watch_dashboards.as_ref()?;
    dashboards
        .iter()
        .any(|dashboard| {
            !names_a_dashboard(dashboard.dashboard_identifier.as_deref().unwrap_or_default())
        })
        .then(|| invalid_input(report_dashboard_identifier_message()))
}

/// Whether `identifier` names a CloudWatch dashboard the experiment report can be drawn from:
/// the dashboard's ARN, naming a dashboard CLOUDWATCH ITSELF can hold, within the modelled
/// constraints of the member that carries it — the length
/// ([`DASHBOARD_IDENTIFIER_MAX_LENGTH`]) and the expression `^[\S]+$`, neither of which the
/// boundary validator reaches inside a list.
///
/// Which names a dashboard can have is CloudWatch's question, not this service's, so it is
/// asked of the store that HOLDS dashboards: its own reading of an ARN of one of its resources
/// ([`cloud_watch_resource`]) answers both the kind and the name in one, so FIS cannot admit a
/// data source naming a dashboard `PutDashboard` would refuse.
fn names_a_dashboard(identifier: &str) -> bool {
    !identifier.is_empty()
        && identifier.chars().count() <= DASHBOARD_IDENTIFIER_MAX_LENGTH
        && !identifier.chars().any(char::is_whitespace)
        && CLOUD_WATCH_DASHBOARD.admits(identifier)
        && cloud_watch_resource(identifier).is_some_and(|resource| {
            resource.kind == ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::TaggableKind::Dashboard
        })
}

/// The CloudWatch resource `value` names, as the store that holds CloudWatch's resources reads
/// one — `None` for a value that is no ARN of a resource CloudWatch could hold, including one
/// whose NAME is outside what that kind admits.
///
/// The question "is there a resource this could name" belongs to the service that owns the
/// resource, so it is asked there rather than restated here.
fn cloud_watch_resource(
    value: &str,
) -> Option<
    ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::TaggableResource<'_>,
> {
    ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::parse_taggable_arn(
        value,
    )
}

/// The resource type the ARN of a CloudWatch dashboard names it under.
const DASHBOARD_RESOURCE_TYPE: &str = "dashboard";

/// The most characters the CloudWatch alarm a stop condition names may carry in its NAME:
/// CloudWatch's own bound on an alarm name, read from the store that holds alarms
/// (`MAX_ALARM_NAME_LEN`, which that service states from `AlarmName`, `@length 1..255`), so a
/// stop condition whose value names a longer alarm names no alarm CloudWatch can hold.
///
/// A stop condition is an element of a LIST, and the boundary validator reaches no member of a
/// structure inside one, so what a stop condition's `value` may be is settled by this service —
/// as a map's KEY target's bounds are ([`super::map_key_refusal`]).
pub const STOP_CONDITION_ALARM_NAME_MAX_LENGTH: usize =
    ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::MAX_ALARM_NAME_LEN;

/// What the ARN of a CloudWatch ALARM names: vendor `cloudwatch`, resource type `alarm` — the
/// value a stop condition whose source is the CloudWatch alarm carries ("the Amazon Resource
/// Name (ARN) of the CloudWatch alarm").
const CLOUD_WATCH_ALARM: ::service_common::arn::Requirement = ::service_common::arn::Requirement {
    vendor: "cloudwatch",
    resource_type: Some(ALARM_RESOURCE_TYPE),
    label: "a CloudWatch alarm",
};

/// The most characters the ARN of a CloudWatch alarm may carry:
/// `com.amazonaws.cloudwatch#AlarmArn` is `@length(min: 1, max: 1600)`
/// (`smithy_query(query="shape", shape="AlarmArn", model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`),
/// so a longer value is no alarm ARN at all — whatever its shape.
pub const ALARM_ARN_MAX_LENGTH: usize = 1600;

/// How FIS words the refusal of a stop-condition value that is no CloudWatch alarm ARN.
pub const STOP_CONDITION_VALUE_NOT_AN_ARN: &str =
    "Value for CloudWatch alarm StopCondition is not a valid ARN.";

/// `None` when the `value` of an alarm-sourced stop condition names an alarm CloudWatch can
/// hold; otherwise the `ValidationException` that refuses the request.
///
/// Two rules, each with FIS's own sentence, in the order FIS applies them:
///
/// * the value IS the alarm's ARN, so one that is no CloudWatch alarm ARN — including one
///   longer than any ARN CloudWatch writes for an alarm ([`ALARM_ARN_MAX_LENGTH`]) — names no
///   alarm at all;
/// * the alarm it names is one CloudWatch can hold, whose name is bounded by CloudWatch itself
///   ([`STOP_CONDITION_ALARM_NAME_MAX_LENGTH`]).
///
/// FIS words the second sentence after the VALUE's length while the bound it applies is the
/// alarm's NAME: a long ARN naming a short alarm is admitted, and a short ARN naming an alarm
/// past the bound is not. Neither sentence echoes the value: a caller-supplied string of that
/// size has no place in a message.
pub fn stop_condition_alarm_refusal(value: Option<&str>) -> Option<ValidationException> {
    let value = value?;
    let Some(alarm_name) = alarm_name(value) else {
        return Some(invalid_input(STOP_CONDITION_VALUE_NOT_AN_ARN));
    };
    (alarm_name.chars().count() > STOP_CONDITION_ALARM_NAME_MAX_LENGTH).then(|| {
        invalid_input(format!(
            "StopCondition value length can't be greater than \
             {STOP_CONDITION_ALARM_NAME_MAX_LENGTH}."
        ))
    })
}

/// The alarm NAME `value` names, or `None` when `value` is no ARN CloudWatch writes for an
/// alarm: one of another service or another resource type, one that is no ARN at all, or one
/// longer than such an ARN can be ([`ALARM_ARN_MAX_LENGTH`]).
///
/// The id is read by the one shared reading of an ARN's resource
/// (`service_common::arn::resource_id_of_type`), which ends the resource type at either
/// separator AWS writes one with.
fn alarm_name(value: &str) -> Option<&str> {
    if value.chars().count() > ALARM_ARN_MAX_LENGTH || !CLOUD_WATCH_ALARM.admits(value) {
        return None;
    }
    ::service_common::arn::resource_id_of_type(value, ALARM_RESOURCE_TYPE)
}

/// The resource type the ARN of a CloudWatch alarm names it under.
const ALARM_RESOURCE_TYPE: &str = "alarm";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the name a template gives one of its elements carries only alphanumeric
    /// characters, hyphens and underscores, and begins with a letter.
    ///
    /// The rows differ along WHICH part of the rule a name breaks — the first character, the
    /// character set, and the separators the rule admits — rather than along the name itself.
    #[test]
    fn an_element_name_is_alphanumeric_with_hyphen_and_underscore() {
        // (case, the name, whether the format admits it)
        let rows: &[(&str, &str, bool)] = &[
            ("a plain lowercase name", "hold", true),
            ("a name that starts with an uppercase letter", "Hold", true),
            ("digits after the first letter", "hold2", true),
            ("a hyphen inside", "hold-the-instance", true),
            ("an underscore inside", "hold_the_instance", true),
            ("hyphen and underscore together", "a-b_c1", true),
            ("a space inside", "stop step", false),
            ("a dot inside", "pause.step", false),
            ("a colon inside", "pause:step", false),
            ("a name that starts with a digit", "1hold", false),
            ("a name that starts with a hyphen", "-hold", false),
            ("a name that starts with an underscore", "_hold", false),
            ("a trailing space", "hold ", false),
            ("a non-ASCII letter", "環境", false),
            ("empty", "", false),
        ];
        for (case, name, expected) in rows {
            let admitted = is_element_name(name);
            assert_eq!(
                admitted, *expected,
                "case {case:?}: expected the name format to admit = {expected}, got {admitted} \
                 for {name:?}"
            );
        }
    }

    /// RULE: a `dashboardIdentifier` names a CloudWatch dashboard by its ARN — one CloudWatch
    /// itself could hold — and a report configuration carrying anything else is refused with
    /// the sentence FIS words that member's refusal with.
    ///
    /// The rows differ along WHICH part of the rule a value breaks: the ARN form (no ARN, the
    /// wrong namespace, the wrong resource type), the name CloudWatch admits (each side of its
    /// own bound, and a character set it does not hold a dashboard under), and the length the
    /// member declares.
    #[test]
    fn a_dashboard_data_source_is_named_by_a_dashboard_arn() {
        // The dashboard name bound is CloudWatch's own, read from the store that holds
        // dashboards rather than restated here.
        let name_ceiling =
            ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::MAX_DASHBOARD_NAME_LEN;
        let prefix = "arn:aws:cloudwatch::000000000000:dashboard/";
        let dashboard_arn = |characters: usize| format!("{prefix}{}", "d".repeat(characters));
        // (case, the identifier, whether it names a dashboard)
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "a dashboard ARN as CloudWatch writes one",
                "arn:aws:cloudwatch::000000000000:dashboard/fis".to_string(),
                true,
            ),
            (
                "another partition",
                "arn:aws-us-gov:cloudwatch::000000000000:dashboard/fis".to_string(),
                true,
            ),
            (
                "another resource type of the same service",
                "arn:aws:cloudwatch:us-east-1:000000000000:alarm:fis".to_string(),
                false,
            ),
            (
                "an ARN of another namespace",
                "arn:aws:s3:::fis-dashboards".to_string(),
                false,
            ),
            ("a bare dashboard name", "fis".to_string(), false),
            (
                "a name carrying a character CloudWatch holds no dashboard under",
                format!("{prefix}fis.dashboard"),
                false,
            ),
            (
                "a name at CloudWatch's own bound",
                dashboard_arn(name_ceiling),
                true,
            ),
            (
                "a name one character past it",
                dashboard_arn(name_ceiling + 1),
                false,
            ),
            (
                "an ARN at the member's published ceiling",
                dashboard_arn(DASHBOARD_IDENTIFIER_MAX_LENGTH - prefix.len()),
                false,
            ),
            (
                "an ARN one character past it",
                dashboard_arn(DASHBOARD_IDENTIFIER_MAX_LENGTH + 1 - prefix.len()),
                false,
            ),
            (
                "a value at the member's published ceiling that is no ARN",
                "d".repeat(DASHBOARD_IDENTIFIER_MAX_LENGTH),
                false,
            ),
            (
                "a value one character past it",
                "d".repeat(DASHBOARD_IDENTIFIER_MAX_LENGTH + 1),
                false,
            ),
            ("empty", String::new(), false),
        ];
        for (case, identifier, expected) in rows {
            let sources = ExperimentTemplateReportConfigurationDataSources {
                cloud_watch_dashboards: Some(vec![
                    ExperimentTemplateReportConfigurationCloudWatchDashboard {
                        dashboard_identifier: Some(identifier.clone()),
                    },
                ]),
            };
            let refusal = report_data_sources_refusal(Some(&sources));
            assert_eq!(
                refusal.is_none(),
                expected,
                "case {case:?}: expected admitted = {expected}, got the refusal {:?}",
                refusal.and_then(|refusal| refusal.message)
            );
        }
    }

    /// RULE: the `bucketName` of a report configuration's S3 output is within the length
    /// Amazon S3 holds a bucket name to, and anything else is refused with that member's own
    /// sentence.
    ///
    /// The rows differ along the SIZE of the name, on each side of both published bounds — the
    /// rule that member's sentence names.
    #[test]
    fn a_report_output_names_a_bucket_amazon_s3_can_hold() {
        let floor = *BUCKET_NAME_LENGTH.start();
        let ceiling = *BUCKET_NAME_LENGTH.end();
        // (case, the bucket name, whether Amazon S3 holds a bucket name of that length)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a plain name", "fis-reports".to_string(), true),
            ("a name with labels", "fis.reports.2026".to_string(), true),
            ("at the published floor", "b".repeat(floor), true),
            ("one character below it", "b".repeat(floor - 1), false),
            ("at the published ceiling", "b".repeat(ceiling), true),
            ("one character past it", "b".repeat(ceiling + 1), false),
            ("empty", String::new(), false),
        ];
        for (case, bucket_name, expected) in rows {
            let outputs = ExperimentTemplateReportConfigurationOutputs {
                s3_configuration: Some(ReportConfigurationS3Output {
                    bucket_name: Some(bucket_name.clone()),
                    prefix: None,
                }),
            };
            let refusal = report_outputs_refusal(Some(&outputs));
            assert_eq!(
                refusal.is_none(),
                expected,
                "case {case:?}: expected admitted = {expected}, got the refusal {:?}",
                refusal.and_then(|refusal| refusal.message)
            );
        }
    }

    /// RULE: the value of an alarm-sourced stop condition IS the alarm's ARN, and the alarm it
    /// names is one CloudWatch can hold — so a value that is no CloudWatch alarm ARN and one
    /// naming an alarm past CloudWatch's own bound on a name are each refused, with the
    /// sentence FIS words that rule with.
    ///
    /// The rows differ along WHICH rule a value breaks: the ARN form (no ARN at all, another
    /// service, another resource type) and each side of the name bound, with both separators an
    /// ARN writes a resource with.
    #[test]
    fn a_stop_condition_value_names_an_alarm_cloudwatch_can_hold() {
        let ceiling = STOP_CONDITION_ALARM_NAME_MAX_LENGTH;
        // An alarm ARN naming an alarm of `characters` characters.
        let alarm_arn = |characters: usize| {
            format!(
                "arn:aws:cloudwatch:us-west-2:000000000000:alarm:{}",
                "a".repeat(characters)
            )
        };
        let not_an_arn = "Value for CloudWatch alarm StopCondition is not a valid ARN.";
        let too_long = format!("StopCondition value length can't be greater than {ceiling}.");
        // (case, the value, the sentence it earns)
        let rows: Vec<(&str, Option<String>, Option<&str>)> = vec![
            ("no value at all", None, None),
            ("a short alarm ARN", Some(alarm_arn(20)), None),
            ("an alarm name at the bound", Some(alarm_arn(ceiling)), None),
            (
                "the slash separator, which an ARN also writes",
                Some("arn:aws:cloudwatch:us-west-2:000000000000:alarm/cpu".to_string()),
                None,
            ),
            (
                "an alarm name one character past the bound",
                Some(alarm_arn(ceiling + 1)),
                Some(&too_long),
            ),
            (
                "a slash-separated name past the bound",
                Some(format!(
                    "arn:aws:cloudwatch:us-west-2:000000000000:alarm/{}",
                    "a".repeat(ceiling + 1)
                )),
                Some(&too_long),
            ),
            ("a bare alarm name", Some("cpu-high".to_string()), Some(not_an_arn)),
            (
                "a bare name past the bound, which is no ARN either",
                Some("a".repeat(ceiling + 1)),
                Some(not_an_arn),
            ),
            (
                "an alarm ARN longer than any ARN CloudWatch writes for an alarm",
                Some(alarm_arn(ALARM_ARN_MAX_LENGTH)),
                Some(not_an_arn),
            ),
            (
                "an ARN of another service",
                Some("arn:aws:sns:us-west-2:000000000000:alarm:cpu".to_string()),
                Some(not_an_arn),
            ),
            (
                "another resource type of the same service",
                Some("arn:aws:cloudwatch::000000000000:dashboard/cpu".to_string()),
                Some(not_an_arn),
            ),
            ("an empty value", Some(String::new()), Some(not_an_arn)),
        ];
        for (case, value, expected) in rows {
            let refusal =
                stop_condition_alarm_refusal(value.as_deref()).and_then(|refusal| refusal.message);
            assert_eq!(
                refusal.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }
}
