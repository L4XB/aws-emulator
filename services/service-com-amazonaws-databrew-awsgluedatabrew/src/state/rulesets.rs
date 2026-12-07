// SPDX-License-Identifier: CC0-1.0

//! The data-quality RULESET a profile job validates a dataset against.
//!
//! A ruleset "can be used in a profile job to validate the data quality of a dataset"
//! (model: `CreateRuleset`), so it is a named resource of its own: it holds the rules to
//! check, the ARN of the dataset it is associated with, and the audit pair every DataBrew
//! resource reports. Everything the five ruleset operations answer with is computed from
//! the record below — the handlers hold nothing of their own.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{wire_date, wire_list, wire_tags, Audit};
use crate::ops::types::{Rule, RulesetItem};

/// The resource kind a ruleset's `TargetArn` names: "the Amazon Resource Name (ARN) of a
/// resource (dataset) that the ruleset is associated with" (model:
/// `CreateRulesetRequest$TargetArn`), so the ARN's resource part is a DataBrew dataset.
const TARGET_RESOURCE_KIND: &str = "dataset";

/// The service an ARN this service resolves a resource of names.
const TARGET_SERVICE: &str = "databrew";

/// The name of the DATASET `target_arn` names, or `None` when the value is not the ARN of
/// a DataBrew dataset at all.
///
/// A ruleset is associated with a dataset by ARN rather than by name, while a dataset is
/// stored under its NAME (model: `DescribeDataset` takes `Name` as its only identifier),
/// so an operation that resolves the target reads the name out of the ARN's resource part.
/// The reading itself is the ONE parse every service in this tree shares
/// (`service_common::arn`), so this module states only WHOSE ARN and WHICH resource type it
/// is after: both resource forms AWS writes (`dataset/<name>` and `dataset:<name>`) name
/// the same dataset, because that is what the shared parse says an ARN is.
///
/// The partition, Region and account fields are not matched: a client may address this
/// emulator's one account in any Region, and the Region an ARN was minted in is not part of
/// the dataset's identity here.
pub fn targeted_dataset_name(target_arn: &str) -> Option<&str> {
    if !::service_common::arn::is_resource_arn_of(target_arn, TARGET_SERVICE) {
        return None;
    }
    ::service_common::arn::resource_id_of_type(target_arn, TARGET_RESOURCE_KIND)
        .filter(|name| !name.is_empty())
}

/// The message `CreateRuleset` answers its `ValidationException` with for a `TargetArn`
/// that is not the ARN of a DataBrew dataset: the member that was refused and the form a
/// value of it takes, so a client can tell this 400 from a dataset that merely does not
/// exist (which is a 404 about that dataset).
///
/// The sentence the model documents on the error SHAPE ("The input parameters for this
/// request failed validation.") describes the error class, and the error carries no
/// per-member field, so the message is the only detail the client has about which value
/// was refused.
pub fn target_arn_not_a_dataset_message() -> String {
    format!(
        "TargetArn must be the Amazon Resource Name of a DataBrew {TARGET_RESOURCE_KIND}."
    )
}

/// A stored DataBrew ruleset: the rules it checks, the dataset it is associated with and
/// the description it carries. The ARN and the [`Audit`] are server-derived, never
/// client-supplied.
#[derive(Debug, Clone)]
pub struct RulesetRecord {
    pub name: String,
    pub description: Option<String>,
    /// The ARN of the dataset this ruleset validates, as the create carried it.
    pub target_arn: String,
    /// The rules the ruleset checks, in the order the write carried them: `RuleList` is
    /// an ordered list (model: `CreateRulesetRequest$Rules`, `len 1..`).
    pub rules: Vec<Rule>,
    pub tags: BTreeMap<String, String>,
    pub resource_arn: String,
    pub audit: Audit,
}

impl RulesetRecord {
    /// Apply an `UpdateRuleset` request's definition onto this record and stamp the
    /// audit's last-modified pair, so a later read serves what the update wrote.
    ///
    /// `UpdateRuleset` "updates specified ruleset" through a PUT carrying that ruleset's
    /// whole definition (model: `UpdateRuleset` `PUT /rulesets/{Name}`, with `Rules`
    /// required and `Description` optional), so each definition member is REPLACED by what
    /// the request carries: an omitted `Description` leaves the ruleset with none. The
    /// name, the ARN, the tags and the dataset the ruleset targets carry no member on this
    /// request at all and are therefore not the operation's to change — the same rule the
    /// other PUT updates of a stored definition apply
    /// ([`super::DatasetRecord::apply_update`]).
    pub fn apply_update(
        &mut self,
        description: Option<String>,
        rules: Vec<Rule>,
        at: SystemTime,
        principal: String,
    ) {
        self.description = description;
        self.rules = rules;
        self.audit.modified(at, principal);
    }

    /// This record as the modelled `RulesetItem` that `ListRulesets` returns.
    pub fn to_wire(&self) -> RulesetItem {
        RulesetItem {
            account_id: Some(::engine::emulator_account_id().to_string()),
            created_by: Some(self.audit.created_by.clone()),
            create_date: Some(wire_date(self.audit.create_date)),
            description: self.description.clone(),
            last_modified_by: self.audit.wire_last_modified_by(),
            last_modified_date: self.audit.wire_last_modified_date(),
            name: self.name.clone(),
            resource_arn: Some(self.resource_arn.clone()),
            // "The number of rules that are defined in the ruleset" (model:
            // `RulesetItem$RuleCount`): a count of what is stored, not a value the write
            // carried.
            rule_count: i32::try_from(self.rules.len()).unwrap_or(i32::MAX),
            tags: wire_tags(&self.tags),
            target_arn: self.target_arn.clone(),
        }
    }

    /// The `Rules` a READ of this ruleset reports: the stored list, absent rather than
    /// empty, because `RuleList` is modelled `len 1..`.
    pub fn wire_rules(&self) -> Option<Vec<Rule>> {
        wire_list(&self.rules)
    }
}
