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
use crate::ops::types::{Rule, RulesetItem, Threshold};

/// The resource kind a ruleset's `TargetArn` names: "the Amazon Resource Name (ARN) of a
/// resource (dataset) that the ruleset is associated with" (model:
/// `CreateRulesetRequest$TargetArn`), so the ARN's resource part is a DataBrew dataset.
const TARGET_RESOURCE_KIND: &str = "dataset";

/// The name of the DATASET `target_arn` names, or `None` when the value is not the ARN of
/// a DataBrew dataset at all.
///
/// A ruleset is associated with a dataset by ARN rather than by name, while a dataset is
/// stored under its NAME (model: `DescribeDataset` takes `Name` as its only identifier),
/// so an operation that resolves the target reads the name out of the ARN's resource part.
/// WHICH resource an ARN addresses is read in ONE place for this service
/// ([`super::addressed_resource`], itself built on the one parse every service in this tree
/// shares), so this function states only WHICH kind the target has to be: both resource
/// forms AWS writes (`dataset/<name>` and `dataset:<name>`) name the same dataset, and the
/// partition, Region and account fields are not matched, because that is what the shared
/// reading says an ARN addresses.
pub fn targeted_dataset_name(target_arn: &str) -> Option<&str> {
    let addressed = super::addressed_resource(target_arn)?;
    (addressed.kind == super::ResourceKind::Dataset).then_some(addressed.name)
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

/// The prefix a SUBSTITUTION VARIABLE of a check expression carries: "column and value
/// references are substitution variables that should start with the ':' symbol" (model:
/// `Rule$CheckExpression`).
const SUBSTITUTION_PREFIX: char = ':';

/// The call an AGGREGATE check expression names its aggregate function with (model:
/// `Rule$CheckExpression`, whose aggregate examples read `AGG(COUNT_DISTINCT, :col1)`).
///
/// An aggregate expression is evaluated over the whole column rather than per row, so it
/// decides on its own whether the validation succeeded and carries no threshold
/// ([`DEFAULT_THRESHOLD_VALUE`]).
const AGGREGATE_CALL: &str = "agg(";

/// The share of rows a NON-AGGREGATE rule that supplies no threshold is checked against:
/// the whole sample, since a check applied "to each row in a specific column" (model:
/// `Threshold`) that nothing narrows has to hold for every row for the validation to
/// succeed.
const DEFAULT_THRESHOLD_VALUE: f64 = 100.0;

/// How a non-aggregate rule's row count is compared against its threshold value when the
/// rule supplies no comparison: at or above it (model: `ThresholdType`), which with
/// [`DEFAULT_THRESHOLD_VALUE`] of [`DEFAULT_THRESHOLD_UNIT`] is "every row satisfies the
/// check".
const DEFAULT_THRESHOLD_TYPE: &str = "GREATER_THAN_OR_EQUAL";

/// What a threshold value counts when the rule supplies no unit: a share of "the full
/// sample size used for validation" (model: `Threshold$Unit`) rather than a row count, so
/// the default threshold is a proportion and holds whatever the sample's size.
const DEFAULT_THRESHOLD_UNIT: &str = "PERCENTAGE";

/// The rule list a ruleset WRITE stores: each rule as the request carried it, with the
/// threshold a non-aggregate rule is validated by materialised, so every read of the
/// ruleset reports the rule DataBrew will apply.
///
/// A non-aggregate check expression "will be applied to each row in a specific column. Then
/// the threshold will be used to determine whether the validation succeeds" (model:
/// `Threshold`), so such a rule is only decidable with a threshold: the service completes
/// the one the write left out, and completes a partial one's comparison members, rather
/// than storing a rule no run could evaluate. An AGGREGATE expression decides on its own
/// and keeps whatever the write carried.
pub fn stored_rules(rules: Vec<Rule>) -> Vec<Rule> {
    rules.into_iter().map(stored_rule).collect()
}

/// One rule as it is stored: [`stored_rules`] for a single rule.
fn stored_rule(mut rule: Rule) -> Rule {
    if is_aggregate_expression(&rule.check_expression) {
        return rule;
    }
    let threshold = rule.threshold.get_or_insert(Threshold {
        value: DEFAULT_THRESHOLD_VALUE,
        r#type: None,
        unit: None,
    });
    if threshold.r#type.is_none() {
        threshold.r#type = Some(DEFAULT_THRESHOLD_TYPE.to_string());
    }
    if threshold.unit.is_none() {
        threshold.unit = Some(DEFAULT_THRESHOLD_UNIT.to_string());
    }
    rule
}

/// Whether `expression` aggregates over the column it checks rather than checking each row
/// of it: an expression naming the aggregate call (model: `Rule$CheckExpression`). The call
/// is matched without regard to case, because the expression's modelled character set
/// (`^[<>0-9A-Za-z_.,:)(!= ]+$`) admits either spelling.
fn is_aggregate_expression(expression: &str) -> bool {
    expression.to_ascii_lowercase().contains(AGGREGATE_CALL)
}

/// The substitution variables `expression` references: every `:`-prefixed reference it
/// makes, in the order it makes them and without repeats.
///
/// "Column and value references are substitution variables that should start with the ':'
/// symbol" (model: `Rule$CheckExpression`), so a reference runs from a `:` to the end of its
/// name, and the operators and separators the expression's modelled character set admits
/// (`^[<>0-9A-Za-z_.,:)(!= ]+$`) end it.
fn referenced_substitution_variables(expression: &str) -> Vec<String> {
    let mut referenced: Vec<String> = Vec::new();
    let mut rest = expression;
    while let Some(start) = rest.find(SUBSTITUTION_PREFIX) {
        let tail = &rest[start + SUBSTITUTION_PREFIX.len_utf8()..];
        let end = tail
            .find(|character: char| !is_variable_name_character(character))
            .unwrap_or(tail.len());
        let (name, remainder) = tail.split_at(end);
        if !name.is_empty() {
            let variable = format!("{SUBSTITUTION_PREFIX}{name}");
            if !referenced.contains(&variable) {
                referenced.push(variable);
            }
        }
        rest = remainder;
    }
    referenced
}

/// Whether `character` continues a substitution variable's NAME: the word characters the
/// expression's modelled character set admits, which is what separates `:col1` from the
/// operators and separators around it.
fn is_variable_name_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

/// The message a ruleset WRITE is refused with when one of its rules references a
/// substitution variable that rule's own `SubstitutionMap` gives no value for, or `None`
/// when every rule provides a value for everything it references.
///
/// A check expression's "column and value references are substitution variables that should
/// start with the ':' symbol ... These values are defined in the SubstitutionMap" (model:
/// `Rule$CheckExpression`), so the values a rule substitutes come from that rule's own map:
/// a reference with no value in it has nothing to substitute and the rule cannot be
/// evaluated, which the write is refused for rather than storing a rule no profile job
/// could run. The sentence names the offending rule and the references left without a
/// value, in the order the expression makes them, which is what a client needs in order to
/// know what to add; the rules are examined in the order the request carried them, so the
/// first unevaluable rule is the one reported.
pub fn unbound_substitution_message(rules: &[Rule]) -> Option<String> {
    rules.iter().find_map(|rule| {
        let provided = rule.substitution_map.as_ref();
        let unbound: Vec<String> = referenced_substitution_variables(&rule.check_expression)
            .into_iter()
            .filter(|variable| provided.is_none_or(|map| !map.contains_key(variable)))
            .collect();
        (!unbound.is_empty()).then(|| {
            format!(
                "Rule {} is invalid. Values for the following keys weren't provided: {}.",
                rule.name,
                unbound.join(", ")
            )
        })
    })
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
