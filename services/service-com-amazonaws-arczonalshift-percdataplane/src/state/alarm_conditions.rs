// SPDX-License-Identifier: CC0-1.0

//! The ALARM a practice run's control condition names: asked of Amazon CloudWatch, which
//! owns it.
//!
//! A practice run configuration names the alarms ARC watches for a resource, and a
//! `ControlCondition` names one of them by its source (`type`) and its identifier
//! (`alarmIdentifier`, "The Amazon Resource Name (ARN) for an Amazon CloudWatch alarm that
//! you specify as a control condition for a practice run"). Neither is ARC's record: the
//! alarm belongs to the CloudWatch control plane, nothing outside it creates one, and a
//! copy kept beside this store would be a claim about a resource this service does not own.
//! So a write of a configuration RESOLVES each condition where the alarm lives, over the
//! emulator's own in-process transport
//! ([`smithy_server_runtime::OperationContext::callback`]), through the reader that plane
//! binds for one (`DescribeAlarms`), and refuses a condition that plane ANSWERED it holds
//! no alarm for.
//!
//! Two things are decided here and nothing else:
//!
//! * what a condition's `type` NAMES — the source the identifier is resolved against. The
//!   service admits one token beyond the `CLOUDWATCH` the public model publishes (see
//!   `crate::ops::types::control_condition_types`), and no alarm source answers to it: an
//!   identifier handed to no resolver resolves to nothing, which is what ARC states as an
//!   invalid resource identifier ([`INVALID_CONDITION_IDENTIFIER_MESSAGE`]);
//! * what that plane ANSWERS about one identifier ([`ResolvedAlarms`]) — it holds an alarm
//!   of that name, it answered that it holds none, or it answered nothing at all. The last
//!   is every other case: a request that could not be built or signed, an answer that could
//!   not be read, and an assembly with no CloudWatch mounted to ask. A refusal is grounded
//!   in what the owning plane said, never in this process's silence, so an identifier that
//!   plane was never asked about — a condition a change leaves exactly as the resource
//!   already held it — grounds nothing.
//!
//! Nothing here reads or writes this service's store or the clock, and the configuration
//! itself is persisted by the operation that asked, after this answer comes back.

use std::collections::BTreeSet;

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;
use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::ControlCondition;

/// The one alarm source ARC resolves a control condition's identifier against
/// (`ControlConditionType`: "You can only specify Amazon CloudWatch alarms for practice
/// runs, so the only valid value is `CLOUDWATCH`").
pub const CLOUDWATCH_CONDITION_TYPE: &str = "CLOUDWATCH";

/// The message ARC answers for a control condition whose `type` names no alarm source it
/// resolves an identifier against.
///
/// The condition is admitted by the service's own enum validation and is then refused when
/// the identifier is RESOLVED: with no source to resolve it against there is no alarm for
/// it to name, which ARC states as the identifier being invalid. Fixed text in full, with
/// no variable part — neither the token the request wrote, nor the identifier beside it,
/// nor the resource the caller already named appears in it. The class a client branches on
/// is the modelled `ValidationException$reason`, carried beside it.
pub const INVALID_CONDITION_IDENTIFIER_MESSAGE: &str = "Invalid resource identifier.";

/// The `ValidationExceptionReason` the model names for an identifier that resolves to
/// nothing (`smithy_query(query="shape", shape="ValidationExceptionReason")`).
pub const INVALID_CONDITION_IDENTIFIER_REASON: &str = "InvalidResourceIdentifier";

/// The message ARC answers for a control condition whose identifier CloudWatch holds no
/// alarm for.
///
/// One sentence for the whole class: what is wrong with the condition, then what to provide
/// instead. Fixed text in full, with no variable part — the identifier the request carried,
/// the list it sat in and the resource the caller already named all stay out of it, so a
/// typo'd ARN and an alarm that was deleted are stated the same way.
pub const INVALID_ALARM_CONDITION_MESSAGE: &str = "Invalid alarm condition: 'Provide a \
     valid Amazon Cloudwatch alarm ARN or other valid supported alarm'";

/// The `ValidationExceptionReason` the model names for that refusal
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`): the one value of
/// that enum about an alarm condition.
pub const INVALID_ALARM_CONDITION_REASON: &str = "InvalidAlarmCondition";

/// The kinds of alarm a `DescribeAlarms` answer reports, which is what ARC asks about: "If
/// you omit this parameter, only metric alarms are returned, even if composite alarms or
/// log alarms exist in the account" (`DescribeAlarmsInput$AlarmTypes`), and a composite
/// alarm is as much a CloudWatch alarm as a metric one.
const ASKED_ALARM_TYPES: [&str; 2] = ["MetricAlarm", "CompositeAlarm"];

/// What Amazon CloudWatch answered about the alarm identifiers one write of a practice run
/// configuration named.
///
/// `asked` are the identifiers the question was PUT for and answered; `held` are those of
/// them that plane reports an alarm for. An identifier outside `asked` is one nothing was
/// said about, so it grounds no refusal — which is also what an assembly with no CloudWatch
/// to ask leaves behind ([`Self::default`], nothing asked).
#[derive(Debug, Default)]
pub struct ResolvedAlarms {
    asked: BTreeSet<String>,
    held: BTreeSet<String>,
}

impl ResolvedAlarms {
    /// Whether CloudWatch ANSWERED that it holds no alarm for `identifier`.
    ///
    /// The one grounded refusal: `false` for an identifier it holds an alarm for, and for
    /// every identifier nothing was answered about.
    #[must_use]
    pub fn answered_absent(&self, identifier: &str) -> bool {
        self.asked.contains(identifier) && !self.held.contains(identifier)
    }
}

/// What Amazon CloudWatch answers about the alarms `conditions` name, asked through the
/// reader that plane binds for them (`DescribeAlarms`).
///
/// `region` is the Region the alarms are read in — CloudWatch holds its alarms per Region,
/// and the alarms of a practice run configuration are those of the Region the resource
/// lives in. A Region that is no Region label addresses no endpoint, and a request that
/// cannot be put or read answers nothing at all, which is the asymmetry the module header
/// states.
///
/// Only a condition of the source ARC resolves ([`CLOUDWATCH_CONDITION_TYPE`]) is asked
/// about: a condition of any other source names no alarm there to ask for.
pub async fn resolved_alarms(
    callback: &EmbeddedEmulator,
    region: &str,
    conditions: &[&ControlCondition],
) -> ResolvedAlarms {
    let identifiers: BTreeSet<String> = conditions
        .iter()
        .filter(|condition| condition.r#type == CLOUDWATCH_CONDITION_TYPE)
        .map(|condition| condition.alarm_identifier.clone())
        .collect();
    if identifiers.is_empty() {
        return ResolvedAlarms::default();
    }
    let Some(region) = ::service_common::arn::region_label(region) else {
        return ResolvedAlarms::default();
    };
    let client = ::service_common::cloudwatch_client::cloudwatch_client(callback, region);
    let mut asked = client.describe_alarms();
    for identifier in &identifiers {
        asked = asked.alarm_names(alarm_name_of(identifier).to_string());
    }
    for alarm_type in ASKED_ALARM_TYPES {
        asked = asked.alarm_types(alarm_type.into());
    }
    let Ok(answered) = asked.send().await else {
        // Nothing was answered: a fact about this process rather than about the alarms.
        return ResolvedAlarms::default();
    };
    let named: BTreeSet<&str> = answered
        .metric_alarms()
        .iter()
        .filter_map(|alarm| alarm.alarm_name())
        .chain(
            answered
                .composite_alarms()
                .iter()
                .filter_map(|alarm| alarm.alarm_name()),
        )
        .collect();
    let held = identifiers
        .iter()
        .filter(|identifier| named.contains(alarm_name_of(identifier)))
        .cloned()
        .collect();
    ResolvedAlarms {
        asked: identifiers,
        held,
    }
}

/// The alarm NAME a control condition's identifier names, read the ONE way the plane that
/// owns the alarm reads a reference to one
/// ([`cloudwatch::state::alarm_rule_reference_name`]): the `alarm:<name>` tail of an alarm
/// ARN, and the value itself otherwise — "You can use either alarm names or ARNs to
/// reference the other alarms that are to be evaluated"
/// (`PutCompositeAlarmInput$AlarmRule`).
#[must_use]
pub fn alarm_name_of(identifier: &str) -> &str {
    cloudwatch::state::alarm_rule_reference_name(identifier)
}

/// The Region the alarms of the resource `resource_identifier` are read in: the Region its
/// own ARN carries.
///
/// A `resourceIdentifier` is the resource's ARN and nothing else ("The identifier is the
/// Amazon Resource Name (ARN) for the resource"), so the Region a resource's alarms live in
/// is that ARN's Region field; `None` for a value that names no Region, which addresses no
/// endpoint at all.
#[must_use]
pub fn alarm_region(resource_identifier: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse(resource_identifier)?;
    ::service_common::arn::region_label(arn.region)
}
