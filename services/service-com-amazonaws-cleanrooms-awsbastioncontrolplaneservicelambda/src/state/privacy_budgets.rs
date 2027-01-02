// SPDX-License-Identifier: CC0-1.0

//! The PRIVACY BUDGETS a collaboration holds: what a privacy budget TEMPLATE opens, and
//! what each open budget is worth.
//!
//! A privacy budget template "defines the privacy budget" of one `PrivacyBudgetType` for a
//! collaboration, and the budget it governs is a resource of its OWN: the modelled
//! `CollaborationPrivacyBudgetSummary` carries an `id`, a `creatorAccountId` and
//! `createTime`/`updateTime` that are the BUDGET's and not the template's, beside the
//! `privacyBudgetTemplateId`/`privacyBudgetTemplateArn` of the template that configures it.
//! So creating a template OPENS one here ([`CleanRoomsState::open_privacy_budget`]) and
//! deleting that template CLOSES it ([`CleanRoomsState::close_privacy_budget`]) — a
//! collaboration's budgets are exactly the budgets its templates opened.
//!
//! What a budget is WORTH is not stored a second time: it is derived from the parameters of
//! the template that configures it, every time it is read ([`privacy_budget_of_template`]).
//! The parameters ARE the configuration, so an update of the template is an update of the
//! budget rather than of a copy of its numbers, and only what the parameters do not say —
//! the budget's identity, its creator and its instants — is persisted, in
//! [`PrivacyBudgetRecord`].
//!
//! Nothing in this emulator SPENDS a privacy budget: a differential-privacy aggregation and
//! an access-budget use are both charged by a protected query that runs under the budget,
//! and this service runs none against one. A budget therefore reports its whole utility as
//! remaining, which is the state it is in — not an assertion that spending leaves it there.

use ::aws_smithy_types::DateTime;
use super::*;

use crate::ops::types::{
    AccessBudget, AccessBudgetDetails, AccessBudgetsPrivacyTemplateParametersOutput,
    CollaborationPrivacyBudgetSummary, DIFFERENTIAL_PRIVACY_AGGREGATION_TYPE_VALUES,
    DifferentialPrivacyPreviewAggregation, DifferentialPrivacyPrivacyBudget,
    DifferentialPrivacyPrivacyBudgetAggregation, DifferentialPrivacyPrivacyImpact,
    DifferentialPrivacyTemplateParametersOutput, PrivacyBudget, PrivacyBudgetSummary,
    PrivacyBudgetTemplate, PrivacyBudgetTemplateParametersOutput,
};

/// The `AccessBudgetType` a budget parameter carries (model shape `AccessBudgetType`:
/// CALENDAR_DAY | CALENDAR_WEEK | CALENDAR_MONTH | LIFETIME, as
/// `ACCESS_BUDGET_TYPE_VALUES` lists them). The three CALENDAR_ values are documented as
/// "Limit table usage per day / per week / per month", and LIFETIME as "Limit total table
/// usage for the collaboration duration" — so the first three bound a budget to the
/// calendar period it names and the last one bounds it to nothing.
pub const ACCESS_BUDGET_TYPE_CALENDAR_DAY: &str = "CALENDAR_DAY";
/// See [`ACCESS_BUDGET_TYPE_CALENDAR_DAY`].
pub const ACCESS_BUDGET_TYPE_CALENDAR_WEEK: &str = "CALENDAR_WEEK";
/// See [`ACCESS_BUDGET_TYPE_CALENDAR_DAY`].
pub const ACCESS_BUDGET_TYPE_CALENDAR_MONTH: &str = "CALENDAR_MONTH";
/// See [`ACCESS_BUDGET_TYPE_CALENDAR_DAY`].
pub const ACCESS_BUDGET_TYPE_LIFETIME: &str = "LIFETIME";

/// One OPEN privacy budget of a collaboration: everything about a budget that its
/// template's parameters do not already say.
///
/// Keyed in the store by the template that opened it, because a template configures the
/// budget of exactly one `PrivacyBudgetType` for exactly one collaboration — the pair
/// `privacy_budget_template_by_collaboration` is keyed by — so the template is what both a
/// listing and a delete resolve a budget through.
#[derive(Debug, Clone)]
pub struct PrivacyBudgetRecord {
    /// `CollaborationPrivacyBudgetSummary$id`: the budget's own identifier, minted when
    /// the template opened it and stable for as long as it stays open.
    pub id: String,
    /// The template that opened it (`privacyBudgetTemplateId`), which is the record every
    /// derived member of the budget is computed from.
    pub privacy_budget_template_id: String,
    /// `creatorAccountId`, "the unique identifier of the account that created this privacy
    /// budget": the account whose membership created the template that opened it.
    pub creator_account_id: String,
    /// `createTime`, "the time at which the privacy budget was created".
    pub create_time: DateTime,
    /// `updateTime`, "the most recent time at which the privacy budget was updated": the
    /// instant its configuration last moved, which is when the template's parameters last
    /// changed.
    pub update_time: DateTime,
}

impl CleanRoomsState {
    /// Open the privacy budget the template `template_id` configures, as the account
    /// `creator_account_id`, at `at`.
    ///
    /// Idempotent per template: a template configures ONE budget, so a template that
    /// already opened one keeps it rather than opening a second under the same
    /// configuration.
    pub fn open_privacy_budget(
        &mut self,
        template_id: &str,
        creator_account_id: &str,
        at: DateTime,
    ) -> &PrivacyBudgetRecord {
        self.privacy_budgets
            .entry(template_id.to_string())
            .or_insert_with(|| PrivacyBudgetRecord {
                id: new_uuid(),
                privacy_budget_template_id: template_id.to_string(),
                creator_account_id: creator_account_id.to_string(),
                create_time: at,
                update_time: at,
            })
    }

    /// Close the privacy budget the template `template_id` opened, answering the record
    /// that was removed.
    ///
    /// A budget exists because a template configures it, so it does not outlive that
    /// template: whatever takes the template out of the store — the delete of the template
    /// itself, or the delete of the collaboration that holds it — takes the budget with it
    /// rather than leaving one behind whose configuration nothing can report.
    pub fn close_privacy_budget(&mut self, template_id: &str) -> Option<PrivacyBudgetRecord> {
        self.privacy_budgets.remove(template_id)
    }

    /// The privacy budget the template `template_id` opened, if it holds one.
    pub fn privacy_budget_of(&self, template_id: &str) -> Option<&PrivacyBudgetRecord> {
        self.privacy_budgets.get(template_id)
    }

    /// Every OPEN privacy budget of `privacy_budget_type` that `collaboration_id` holds,
    /// each paired with the template that configures it, in the order those templates were
    /// created.
    ///
    /// `budgeted_resource_arn` is the `accessBudgetResourceArn` filter — "the ARN of the
    /// Configured Table Association used to filter privacy budgets" — so a request carrying
    /// one reports only the budgets of that resource, and a differential-privacy budget,
    /// which budgets no single resource, is none of them.
    ///
    /// This is the one selection both privacy budget listings read: a collaboration's
    /// budgets are exactly the budgets its templates opened, whether they are reached
    /// through the collaboration or through a membership in it.
    fn open_privacy_budgets_of<'a>(
        &'a self,
        collaboration_id: &'a str,
        privacy_budget_type: &'a str,
        budgeted_resource_arn: Option<&'a str>,
    ) -> impl Iterator<Item = (&'a PrivacyBudgetRecord, &'a PrivacyBudgetTemplate)> + 'a {
        self.privacy_budget_template_order
            .iter()
            .filter_map(|template_id| self.privacy_budget_templates.get(template_id))
            .filter(move |template| {
                template.collaboration_id == collaboration_id
                    && template.privacy_budget_type == privacy_budget_type
            })
            .filter(move |template| match budgeted_resource_arn {
                None => true,
                Some(wanted) => budgeted_resource_of(&template.parameters) == Some(wanted),
            })
            .filter_map(|template| Some((self.privacy_budget_of(&template.id)?, template)))
    }

    /// The modelled `CollaborationPrivacyBudgetSummary` of every budget of
    /// `privacy_budget_type` that `collaboration_id` holds, in the order the templates that
    /// opened them were created. See [`CleanRoomsState::open_privacy_budgets_of`] for the
    /// selection and for `budgeted_resource_arn`.
    pub fn collaboration_privacy_budget_summaries(
        &self,
        collaboration_id: &str,
        privacy_budget_type: &str,
        budgeted_resource_arn: Option<&str>,
        now: DateTime,
    ) -> Vec<CollaborationPrivacyBudgetSummary> {
        self.open_privacy_budgets_of(collaboration_id, privacy_budget_type, budgeted_resource_arn)
            .map(|(budget, template)| collaboration_privacy_budget_summary(budget, template, now))
            .collect()
    }

    /// The modelled `PrivacyBudgetSummary` of every budget of `privacy_budget_type` that
    /// `collaboration_id` holds, in the order the templates that opened them were created.
    ///
    /// The same budgets the collaboration-scoped listing reports — the privacy budget a
    /// membership reads is "retrieved from the collaboration that this membership belongs
    /// to" (`ListPrivacyBudgetsInput$membershipIdentifier`) — narrowed to the shape that
    /// also names the membership that holds each budget's template. See
    /// [`CleanRoomsState::open_privacy_budgets_of`] for `budgeted_resource_arn`.
    pub fn privacy_budget_summaries(
        &self,
        collaboration_id: &str,
        privacy_budget_type: &str,
        budgeted_resource_arn: Option<&str>,
        now: DateTime,
    ) -> Vec<PrivacyBudgetSummary> {
        self.open_privacy_budgets_of(collaboration_id, privacy_budget_type, budgeted_resource_arn)
            .map(|(budget, template)| privacy_budget_summary(budget, template, now))
            .collect()
    }
}

/// The modelled `CollaborationPrivacyBudgetSummary` of one open budget: the stored record,
/// the template that configures it, and what that configuration is worth at `now`.
pub fn collaboration_privacy_budget_summary(
    budget: &PrivacyBudgetRecord,
    template: &PrivacyBudgetTemplate,
    now: DateTime,
) -> CollaborationPrivacyBudgetSummary {
    CollaborationPrivacyBudgetSummary {
        id: budget.id.clone(),
        privacy_budget_template_id: template.id.clone(),
        privacy_budget_template_arn: template.arn.clone(),
        collaboration_id: template.collaboration_id.clone(),
        collaboration_arn: template.collaboration_arn.clone(),
        creator_account_id: budget.creator_account_id.clone(),
        r#type: template.privacy_budget_type.clone(),
        create_time: budget.create_time,
        update_time: budget.update_time,
        budget: privacy_budget_of_template(template, budget.create_time, now),
    }
}

/// The modelled `PrivacyBudgetSummary` of one open budget: the stored record, the template
/// that configures it — which is also the membership the summary reports, since a template
/// is created through one membership of the collaboration — and what that configuration is
/// worth at `now`.
pub fn privacy_budget_summary(
    budget: &PrivacyBudgetRecord,
    template: &PrivacyBudgetTemplate,
    now: DateTime,
) -> PrivacyBudgetSummary {
    PrivacyBudgetSummary {
        id: budget.id.clone(),
        privacy_budget_template_id: template.id.clone(),
        privacy_budget_template_arn: template.arn.clone(),
        membership_id: template.membership_id.clone(),
        membership_arn: template.membership_arn.clone(),
        collaboration_id: template.collaboration_id.clone(),
        collaboration_arn: template.collaboration_arn.clone(),
        r#type: template.privacy_budget_type.clone(),
        create_time: budget.create_time,
        update_time: budget.update_time,
        budget: privacy_budget_of_template(template, budget.create_time, now),
    }
}

/// What the budget a template configures is worth: the member of the modelled
/// `PrivacyBudget` union that answers the member of the template's parameters union.
///
/// `opened_at` is when the budget was opened, which is where a budget bounded by nothing but
/// the collaboration's own life starts; `now` is the instant the budget is being read at,
/// which is what places a budget bounded by a calendar period in one.
pub fn privacy_budget_of_template(
    template: &PrivacyBudgetTemplate,
    opened_at: DateTime,
    now: DateTime,
) -> PrivacyBudget {
    match &template.parameters {
        PrivacyBudgetTemplateParametersOutput::differentialPrivacy(parameters) => {
            PrivacyBudget::differentialPrivacy(differential_privacy_budget(parameters))
        }
        PrivacyBudgetTemplateParametersOutput::accessBudget(parameters) => {
            PrivacyBudget::accessBudget(access_budget(parameters, opened_at, now))
        }
    }
}

/// The resource a template's parameters budget, if they budget one.
///
/// Only an access budget names one (`AccessBudgetsPrivacyTemplateParametersOutput$resourceArn`,
/// "the ARN of the resource associated with this privacy budget template"); a
/// differential-privacy budget is the collaboration's and names none.
pub fn budgeted_resource_of(parameters: &PrivacyBudgetTemplateParametersOutput) -> Option<&str> {
    match parameters {
        PrivacyBudgetTemplateParametersOutput::differentialPrivacy(_) => None,
        PrivacyBudgetTemplateParametersOutput::accessBudget(parameters) => {
            Some(parameters.resource_arn.as_str())
        }
    }
}

/// The differential-privacy budget the epsilon and noise parameters of a template
/// configure: the configured epsilon, and the utility it buys for each aggregation
/// function.
///
/// One entry per `DifferentialPrivacyAggregationType` the model declares (AVG | COUNT |
/// COUNT_DISTINCT | STDDEV | SUM): the budget governs the aggregation functions the member
/// who can query may run, so every one of them has a count under it.
pub fn differential_privacy_budget(
    parameters: &DifferentialPrivacyTemplateParametersOutput,
) -> DifferentialPrivacyPrivacyBudget {
    let max_count = aggregations_admitted(parameters.epsilon, parameters.users_noise_per_query);
    DifferentialPrivacyPrivacyBudget {
        epsilon: parameters.epsilon,
        aggregations: DIFFERENTIAL_PRIVACY_AGGREGATION_TYPE_VALUES
            .iter()
            .map(|aggregation| DifferentialPrivacyPrivacyBudgetAggregation {
                r#type: (*aggregation).to_string(),
                max_count,
                // Nothing has been charged against this budget — see the module docs — so
                // every aggregation it admits is still available.
                remaining_count: max_count,
            })
            .collect(),
    }
}

/// The privacy impact a pair of differential-privacy parameters would have: what each
/// aggregation function would be able to run under a budget configured with them.
///
/// The same utility the budget itself reports ([`aggregations_admitted`]), under the shape
/// the PREVIEW answers with (`DifferentialPrivacyPrivacyImpact`, whose aggregations carry
/// `maxCount` and no remaining count). A preview reads nothing of the collaboration's own
/// budgets and writes nothing — "this does not change the privacy budget"
/// (`PreviewPrivacyImpactOutput$privacyImpact`) — so the parameters in the request are the
/// whole input to it, and previewing the parameters a template already carries reports
/// what that template's budget reports.
pub fn differential_privacy_privacy_impact(
    epsilon: i32,
    users_noise_per_query: i32,
) -> DifferentialPrivacyPrivacyImpact {
    let max_count = aggregations_admitted(epsilon, users_noise_per_query);
    DifferentialPrivacyPrivacyImpact {
        aggregations: DIFFERENTIAL_PRIVACY_AGGREGATION_TYPE_VALUES
            .iter()
            .map(|aggregation| DifferentialPrivacyPreviewAggregation {
                r#type: (*aggregation).to_string(),
                max_count,
            })
            .collect(),
    }
}

/// How many aggregation functions a differential-privacy budget admits.
///
/// `epsilon` is the whole budget and `usersNoisePerQuery` "governs the rate at which the
/// privacy budget is depleted" (the model's own doc on
/// `DifferentialPrivacyTemplateParametersInput$usersNoisePerQuery`: noise is "measured in
/// terms of the number of users whose contributions you want to obscure"), so more of
/// either buys more queries and the utility is stated as their product.
///
/// The factor is the EMULATOR's own: AWS publishes the two parameters and the fact that
/// they decide the utility, not the arithmetic between them. It is computed from those two
/// parameters and from nothing else, so a template configured with more epsilon or more
/// noise reports more utility, a template whose parameters are updated reports the utility
/// of its new ones, and a PREVIEW of a pair of parameters reports what a budget configured
/// with them would be worth. Both parameters are bounded by the model (epsilon 1..20, users
/// noise 10..100), so the product is bounded too.
fn aggregations_admitted(epsilon: i32, users_noise_per_query: i32) -> i32 {
    epsilon.saturating_mul(users_noise_per_query)
}

/// The access budget the budget parameters of a template configure: one detail per budget
/// parameter, and the remaining budget across them.
pub fn access_budget(
    parameters: &AccessBudgetsPrivacyTemplateParametersOutput,
    opened_at: DateTime,
    now: DateTime,
) -> AccessBudget {
    let details: Vec<AccessBudgetDetails> = parameters
        .budget_parameters
        .iter()
        .map(|parameter| {
            let (start_time, end_time) = access_budget_period(&parameter.r#type, opened_at, now);
            AccessBudgetDetails {
                start_time,
                end_time,
                // Nothing has been charged against this budget — see the module docs — so
                // the whole allocation is still available.
                remaining_budget: parameter.budget,
                budget: parameter.budget,
                budget_type: parameter.r#type.clone(),
                // "The value is null when `budgetType` is set to LIFETIME"
                // (`AccessBudgetDetails$autoRefresh`): a budget that spans the whole
                // collaboration has no period to refresh at.
                auto_refresh: if parameter.r#type == ACCESS_BUDGET_TYPE_LIFETIME {
                    None
                } else {
                    parameter.auto_refresh.clone()
                },
            }
        })
        .collect();
    AccessBudget {
        resource_arn: parameters.resource_arn.clone(),
        // "The total remaining budget across all budget parameters, showing the LOWER value
        // between the per-period budget and lifetime budget"
        // (`AccessBudget$aggregateRemainingBudget`): a use is charged against every
        // parameter, so what is left is what the tightest of them still allows.
        aggregate_remaining_budget: details
            .iter()
            .map(|detail| detail.remaining_budget)
            .min()
            .unwrap_or(0),
        details,
    }
}

/// The period an access budget of `budget_type` is reported for: its start, and its end
/// where it has one.
///
/// A LIFETIME budget "limits total table usage for the collaboration duration", so it
/// starts when the budget was opened and never ends — `AccessBudgetDetails$endTime` is the
/// one optional member of that shape. A CALENDAR_ budget limits usage "per day" / "per
/// week" / "per month", so it is reported for the calendar period that holds the instant it
/// is read at, from the start of that period to the start of the next one. The week is the
/// ISO one, which starts on Monday.
fn access_budget_period(
    budget_type: &str,
    opened_at: DateTime,
    now: DateTime,
) -> (DateTime, Option<DateTime>) {
    if budget_type == ACCESS_BUDGET_TYPE_LIFETIME {
        return (opened_at, None);
    }
    // A period the calendar cannot place (an instant outside the range a date is defined
    // for) reports the budget's own start and no end, rather than a boundary nothing
    // computed.
    calendar_period(budget_type, now).unwrap_or((opened_at, None))
}

/// The calendar period of `budget_type` that holds `at`: `[start, next start)`.
///
/// The boundaries are the CALENDAR's, so they are computed with the calendar
/// implementation this workspace already carries rather than with a fixed number of
/// seconds, which no month has.
fn calendar_period(budget_type: &str, at: DateTime) -> Option<(DateTime, Option<DateTime>)> {
    use ::chrono::{Datelike, Days, Months, NaiveDate};

    let at = ::chrono::DateTime::from_timestamp(at.secs(), 0)?.date_naive();
    let (start, end) = match budget_type {
        ACCESS_BUDGET_TYPE_CALENDAR_DAY => (at, at.checked_add_days(Days::new(1))?),
        ACCESS_BUDGET_TYPE_CALENDAR_WEEK => {
            let start =
                at.checked_sub_days(Days::new(u64::from(at.weekday().num_days_from_monday())))?;
            (start, start.checked_add_days(Days::new(7))?)
        }
        ACCESS_BUDGET_TYPE_CALENDAR_MONTH => {
            let start = NaiveDate::from_ymd_opt(at.year(), at.month(), 1)?;
            (start, start.checked_add_months(Months::new(1))?)
        }
        _ => return None,
    };
    Some((
        DateTime::from_secs(start.and_hms_opt(0, 0, 0)?.and_utc().timestamp()),
        Some(DateTime::from_secs(
            end.and_hms_opt(0, 0, 0)?.and_utc().timestamp(),
        )),
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::ops::types::DIFFERENTIAL_PRIVACY_AGGREGATION_TYPE_VALUES;
    use crate::state as st;
    use crate::state::test_emulator::{at, error_code, is_model_uuid, Emulator};

    /// Every `PrivacyBudgetType` the model declares (shape `PrivacyBudgetType`:
    /// DIFFERENTIAL_PRIVACY | ACCESS_BUDGET), so the listing is exercised over the catalog
    /// rather than over one type.
    const ALL_PRIVACY_BUDGET_TYPES: [&str; 2] = [
        st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY,
        st::PRIVACY_BUDGET_TYPE_ACCESS_BUDGET,
    ];

    /// The published bounds of `ListCollaborationPrivacyBudgetsInput$maxResults` (model
    /// shape `MaxResults`, range 1..100).
    const MAX_RESULTS_MIN: i64 = 1;
    const MAX_RESULTS_MAX: i64 = 100;

    /// A collaboration id in the form the model's `CollaborationIdentifier` pattern
    /// declares that no create in these tests mints.
    const ABSENT_UUID: &str = "00000000-0000-0000-0000-000000000000";

    /// A collaboration and the caller's membership in it.
    struct Party {
        collaboration_id: String,
        collaboration_arn: String,
        membership_id: String,
        membership_arn: String,
    }

    async fn party(emulator: &Emulator, name: &str) -> Party {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "budget-owner",
                    "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateCollaboration answered {collaboration}"
        );
        let collaboration_id = at(&collaboration, "/collaboration/id").to_string();
        let collaboration_arn = at(&collaboration, "/collaboration/arn").to_string();

        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": collaboration_id,
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateMembership answered {membership}"
        );
        Party {
            collaboration_id,
            collaboration_arn,
            membership_id: at(&membership, "/membership/id").to_string(),
            membership_arn: at(&membership, "/membership/arn").to_string(),
        }
    }

    async fn create_template(emulator: &Emulator, membership_id: &str, body: Value) -> (u16, Value) {
        emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/privacybudgettemplates"),
                Some(body),
            )
            .await
    }

    async fn list_budgets(
        emulator: &Emulator,
        collaboration_id: &str,
        query: &str,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "GET",
                &format!("/collaborations/{collaboration_id}/privacybudgets?{query}"),
                None,
            )
            .await
    }

    /// Differential-privacy parameters.
    fn differential_privacy(epsilon: i64, users_noise_per_query: i64) -> Value {
        json!({
            "differentialPrivacy": {
                "epsilon": epsilon,
                "usersNoisePerQuery": users_noise_per_query,
            }
        })
    }

    /// Access-budget parameters for a configured table association of `membership_arn`, in
    /// the form the model's `BudgetedResourceArn` pattern declares.
    fn access_budget(membership_arn: &str, budget_parameters: Value) -> Value {
        json!({
            "accessBudget": {
                "budgetParameters": budget_parameters,
                "resourceArn": format!("{membership_arn}/configuredtableassociation/0a1b2c3d"),
            }
        })
    }

    /// One row of the "a template opens the budget the listing reports" table.
    struct BudgetCase {
        label: &'static str,
        privacy_budget_type: &'static str,
        /// Builds the template's `parameters` from the membership ARN (the access-budget
        /// rows budget a resource of that membership).
        parameters: fn(&str) -> Value,
    }

    /// The rows span what the rule generalises over: both `PrivacyBudgetType` values, the
    /// published bounds of the differential-privacy parameters, every `AccessBudgetType`
    /// the model declares (shape `AccessBudgetType`: CALENDAR_DAY | CALENDAR_WEEK |
    /// CALENDAR_MONTH | LIFETIME), one and two budget parameters, and both
    /// `AutoRefreshMode` values beside absent.
    fn budget_cases() -> Vec<BudgetCase> {
        vec![
            BudgetCase {
                label: "differential privacy at the lower published bounds",
                privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
                parameters: |_| differential_privacy(1, 10),
            },
            BudgetCase {
                label: "differential privacy mid-range",
                privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
                parameters: |_| differential_privacy(7, 42),
            },
            BudgetCase {
                label: "differential privacy at the upper published bounds",
                privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
                parameters: |_| differential_privacy(20, 100),
            },
            BudgetCase {
                label: "access budget: one LIFETIME parameter at the budget minimum",
                privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
                parameters: |membership_arn| {
                    access_budget(
                        membership_arn,
                        json!([{ "type": st::ACCESS_BUDGET_TYPE_LIFETIME, "budget": 0 }]),
                    )
                },
            },
            BudgetCase {
                label: "access budget: a LIFETIME parameter asked to refresh",
                privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
                parameters: |membership_arn| {
                    access_budget(
                        membership_arn,
                        json!([{
                            "type": st::ACCESS_BUDGET_TYPE_LIFETIME,
                            "budget": 1_000_000,
                            "autoRefresh": "ENABLED",
                        }]),
                    )
                },
            },
            BudgetCase {
                label: "access budget: a daily and a weekly parameter",
                privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
                parameters: |membership_arn| {
                    access_budget(
                        membership_arn,
                        json!([
                            {
                                "type": st::ACCESS_BUDGET_TYPE_CALENDAR_DAY,
                                "budget": 11,
                                "autoRefresh": "ENABLED",
                            },
                            {
                                "type": st::ACCESS_BUDGET_TYPE_CALENDAR_WEEK,
                                "budget": 7,
                                "autoRefresh": "DISABLED",
                            },
                        ]),
                    )
                },
            },
            BudgetCase {
                label: "access budget: one monthly parameter",
                privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
                parameters: |membership_arn| {
                    access_budget(
                        membership_arn,
                        json!([{
                            "type": st::ACCESS_BUDGET_TYPE_CALENDAR_MONTH,
                            "budget": 25,
                        }]),
                    )
                },
            },
        ]
    }

    /// The summaries a listing reported.
    fn summaries<'a>(label: &str, body: &'a Value) -> &'a Vec<Value> {
        body["collaborationPrivacyBudgetSummaries"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {label:?}: no collaborationPrivacyBudgetSummaries in {body}")
            })
    }

    /// The one summary a listing reported.
    fn only_summary(label: &str, body: &Value) -> Value {
        let reported = summaries(label, body);
        assert_eq!(
            reported.len(),
            1,
            "case {label:?}: expected exactly one privacy budget, got {body}"
        );
        reported[0].clone()
    }

    /// A timestamp member, as this protocol carries one (epoch seconds).
    fn instant(label: &str, value: &Value, pointer: &str) -> f64 {
        value
            .pointer(pointer)
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {label:?}: no instant at {pointer} in {value}"))
    }

    fn count(label: &str, value: &Value, pointer: &str) -> i64 {
        value
            .pointer(pointer)
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {label:?}: no number at {pointer} in {value}"))
    }

    /// The reported `budget` must be the budget the template's `parameters` configure.
    fn assert_budget_follows_parameters(
        label: &str,
        parameters: &Value,
        budget: &Value,
        create_time: f64,
    ) {
        if let Some(configured) = parameters.get("differentialPrivacy") {
            let reported = budget.get("differentialPrivacy").unwrap_or_else(|| {
                panic!("case {label:?}: expected a differentialPrivacy budget, got {budget}")
            });
            assert_eq!(
                reported["epsilon"], configured["epsilon"],
                "case {label:?}: expected the configured epsilon {}, got {budget}",
                configured["epsilon"]
            );
            let aggregations = reported["aggregations"]
                .as_array()
                .unwrap_or_else(|| panic!("case {label:?}: no aggregations in {budget}"));
            let mut reported_types: Vec<&str> = aggregations
                .iter()
                .map(|aggregation| aggregation["type"].as_str().unwrap_or("<absent>"))
                .collect();
            reported_types.sort_unstable();
            let mut catalog: Vec<&str> = DIFFERENTIAL_PRIVACY_AGGREGATION_TYPE_VALUES.to_vec();
            catalog.sort_unstable();
            assert_eq!(
                reported_types, catalog,
                "case {label:?}: expected one entry per aggregation function, got {budget}"
            );
            for aggregation in aggregations {
                let max_count = count(label, aggregation, "/maxCount");
                let remaining = count(label, aggregation, "/remainingCount");
                assert!(
                    max_count > 0,
                    "case {label:?}: expected a positive maxCount, got {aggregation}"
                );
                assert_eq!(
                    remaining, max_count,
                    "case {label:?}: nothing was charged, so expected remainingCount \
                     {max_count}, got {aggregation}"
                );
            }
            return;
        }

        let configured = parameters.get("accessBudget").unwrap_or_else(|| {
            panic!("case {label:?}: the template carries no parameters: {parameters}")
        });
        let reported = budget.get("accessBudget").unwrap_or_else(|| {
            panic!("case {label:?}: expected an accessBudget budget, got {budget}")
        });
        assert_eq!(
            reported["resourceArn"], configured["resourceArn"],
            "case {label:?}: expected the budgeted resource {}, got {budget}",
            configured["resourceArn"]
        );
        let configured_parameters = configured["budgetParameters"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label:?}: no budgetParameters in {parameters}"));
        let details = reported["details"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label:?}: no details in {budget}"));
        assert_eq!(
            details.len(),
            configured_parameters.len(),
            "case {label:?}: expected one detail per budget parameter, got {budget}"
        );
        let mut lowest = i64::MAX;
        for (detail, parameter) in details.iter().zip(configured_parameters) {
            assert_eq!(
                detail["budgetType"], parameter["type"],
                "case {label:?}: expected budgetType {}, got {detail}",
                parameter["type"]
            );
            assert_eq!(
                detail["budget"], parameter["budget"],
                "case {label:?}: expected budget {}, got {detail}",
                parameter["budget"]
            );
            assert_eq!(
                detail["remainingBudget"], parameter["budget"],
                "case {label:?}: nothing was charged, so expected remainingBudget {}, got \
                 {detail}",
                parameter["budget"]
            );
            let start_time = instant(label, detail, "/startTime");
            let end_time = detail.get("endTime").and_then(Value::as_f64);
            if detail["budgetType"] == json!(st::ACCESS_BUDGET_TYPE_LIFETIME) {
                assert_eq!(
                    end_time, None,
                    "case {label:?}: a lifetime budget ends with the collaboration, so \
                     expected no endTime, got {detail}"
                );
                assert_eq!(
                    detail.get("autoRefresh").and_then(Value::as_str),
                    None,
                    "case {label:?}: a lifetime budget has no period to refresh at, so \
                     expected no autoRefresh, got {detail}"
                );
                assert!(
                    start_time <= create_time,
                    "case {label:?}: expected a lifetime budget to start no later than the \
                     budget itself ({create_time}), got {detail}"
                );
            } else {
                let end_time = end_time.unwrap_or_else(|| {
                    panic!("case {label:?}: a calendar period ends, so expected an endTime in {detail}")
                });
                assert!(
                    start_time <= create_time && create_time < end_time,
                    "case {label:?}: expected the calendar period to hold the budget's own \
                     instant ({create_time}), got {detail}"
                );
                assert_eq!(
                    detail.get("autoRefresh"),
                    parameter.get("autoRefresh"),
                    "case {label:?}: expected the configured autoRefresh {:?}, got {detail}",
                    parameter.get("autoRefresh")
                );
            }
            lowest = lowest.min(count(label, detail, "/remainingBudget"));
        }
        assert_eq!(
            count(label, reported, "/aggregateRemainingBudget"),
            lowest,
            "case {label:?}: expected the lowest remaining budget {lowest}, got {budget}"
        );
    }

    /// RULE: creating a privacy budget template OPENS the privacy budget it configures in
    /// the collaboration, and the collaboration's privacy budget listing reports one
    /// summary per open budget of the requested type — its own id, creator and instants,
    /// the template that configures it, and the budget those parameters are worth.
    #[tokio::test]
    async fn a_template_opens_the_budget_the_collaboration_listing_reports() {
        let emulator = Emulator::new();

        for (index, case) in budget_cases().into_iter().enumerate() {
            let label = case.label;
            let held = party(&emulator, &format!("opens-a-budget-{index}")).await;
            let (status, created) = create_template(
                &emulator,
                &held.membership_id,
                json!({
                    "privacyBudgetType": case.privacy_budget_type,
                    "parameters": (case.parameters)(&held.membership_arn),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: CreatePrivacyBudgetTemplate answered {created}"
            );
            let template = created["privacyBudgetTemplate"].clone();

            let (status, listed) = list_budgets(
                &emulator,
                &held.collaboration_id,
                &format!("privacyBudgetType={}", case.privacy_budget_type),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {listed}"
            );
            let summary = only_summary(label, &listed);

            assert!(
                is_model_uuid(at(&summary, "/id")),
                "case {label:?}: expected the budget's id in the modelled UUID form, got \
                 {summary}"
            );
            assert_ne!(
                at(&summary, "/id"),
                at(&template, "/id"),
                "case {label:?}: the budget is a resource of its own, so expected an id \
                 other than its template's, got {summary}"
            );
            assert_eq!(
                at(&summary, "/privacyBudgetTemplateId"),
                at(&template, "/id"),
                "case {label:?}: expected the template that opened it, got {summary}"
            );
            assert_eq!(
                at(&summary, "/privacyBudgetTemplateArn"),
                at(&template, "/arn"),
                "case {label:?}: expected the template's ARN, got {summary}"
            );
            assert_eq!(
                at(&summary, "/collaborationId"),
                held.collaboration_id,
                "case {label:?}: expected the collaboration that holds it, got {summary}"
            );
            assert_eq!(
                at(&summary, "/collaborationArn"),
                held.collaboration_arn,
                "case {label:?}: expected the collaboration's ARN, got {summary}"
            );
            assert_eq!(
                at(&summary, "/creatorAccountId"),
                st::caller_account_id(),
                "case {label:?}: expected the creating account, got {summary}"
            );
            assert_eq!(
                at(&summary, "/type"),
                case.privacy_budget_type,
                "case {label:?}: expected the requested budget type, got {summary}"
            );
            let create_time = instant(label, &summary, "/createTime");
            assert_eq!(
                instant(label, &summary, "/updateTime"),
                create_time,
                "case {label:?}: nothing has updated the budget, so expected updateTime to \
                 be createTime, got {summary}"
            );
            assert_budget_follows_parameters(
                label,
                &template["parameters"],
                &summary["budget"],
                create_time,
            );
            assert_eq!(
                listed.get("nextToken"),
                None,
                "case {label:?}: one budget fits one page, got {listed}"
            );

            // A read reports the same budget again, and reports it under NO other budget
            // type: the collaboration holds one template, of one type.
            let (_, again) = list_budgets(
                &emulator,
                &held.collaboration_id,
                &format!("privacyBudgetType={}", case.privacy_budget_type),
            )
            .await;
            assert_eq!(
                again, listed,
                "case {label:?}: a read changed what the next caller sees"
            );
            let other = ALL_PRIVACY_BUDGET_TYPES
                .iter()
                .find(|known| **known != case.privacy_budget_type)
                .expect("another budget type");
            let (status, listed) =
                list_budgets(&emulator, &held.collaboration_id, &format!("privacyBudgetType={other}"))
                    .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200 for {other}, got {status}: {listed}"
            );
            assert!(
                summaries(label, &listed).is_empty(),
                "case {label:?}: the collaboration holds no {other} template, so expected \
                 no budget of that type, got {listed}"
            );
        }
    }

    /// RULE: the utility a differential-privacy budget reports rises with the epsilon and
    /// the noise its template configures, so a budget configured with more of both admits
    /// more aggregation functions than one configured with less.
    #[tokio::test]
    async fn more_epsilon_and_noise_admit_more_aggregations() {
        let emulator = Emulator::new();

        // Strictly rising parameters, each at or inside the published bounds (epsilon
        // 1..20, usersNoisePerQuery 10..100).
        let mut admitted: Vec<(String, i64)> = Vec::new();
        for (index, (epsilon, noise)) in [(1, 10), (2, 20), (7, 42), (20, 100)]
            .into_iter()
            .enumerate()
        {
            let label = format!("epsilon {epsilon}, users noise {noise}");
            let held = party(&emulator, &format!("budget-utility-{index}")).await;
            let (status, created) = create_template(
                &emulator,
                &held.membership_id,
                json!({
                    "privacyBudgetType": st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY,
                    "parameters": differential_privacy(epsilon, noise),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: CreatePrivacyBudgetTemplate answered {created}"
            );
            let (_, listed) = list_budgets(
                &emulator,
                &held.collaboration_id,
                &format!(
                    "privacyBudgetType={}",
                    st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY
                ),
            )
            .await;
            let summary = only_summary(&label, &listed);
            admitted.push((
                label,
                count(
                    "utility",
                    &summary,
                    "/budget/differentialPrivacy/aggregations/0/maxCount",
                ),
            ));
        }

        for pair in admitted.windows(2) {
            let (lower, fewer) = &pair[0];
            let (higher, more) = &pair[1];
            assert!(
                more > fewer,
                "case {higher:?}: expected more aggregations than {lower:?} ({fewer}), got \
                 {more}"
            );
        }
    }

    /// RULE: `accessBudgetResourceArn` filters the listing to the budgets OF that resource,
    /// so a budget of another resource and a differential-privacy budget — which budgets no
    /// single resource — are both left out.
    #[tokio::test]
    async fn the_budgeted_resource_filters_the_listing() {
        let emulator = Emulator::new();
        let held = party(&emulator, "budgeted-resource-filter").await;
        let budgeted = format!(
            "{}/configuredtableassociation/0a1b2c3d",
            held.membership_arn
        );
        let other_resource = format!(
            "{}/configuredtableassociation/9f8e7d6c",
            held.membership_arn
        );

        // One budget per type, so the filter is checked against a collaboration that holds
        // both a budget OF a resource and one of none.
        for parameters in [
            differential_privacy(4, 40),
            access_budget(
                &held.membership_arn,
                json!([{ "type": st::ACCESS_BUDGET_TYPE_CALENDAR_DAY, "budget": 9 }]),
            ),
        ] {
            let privacy_budget_type = if parameters.get("accessBudget").is_some() {
                st::PRIVACY_BUDGET_TYPE_ACCESS_BUDGET
            } else {
                st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY
            };
            let (status, created) = create_template(
                &emulator,
                &held.membership_id,
                json!({
                    "privacyBudgetType": privacy_budget_type,
                    "parameters": parameters,
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "setup {privacy_budget_type:?}: CreatePrivacyBudgetTemplate answered {created}"
            );
        }

        // (budget type, the filter, how many rows it must report).
        let cases: [(&str, Option<&str>, usize); 5] = [
            (st::PRIVACY_BUDGET_TYPE_ACCESS_BUDGET, None, 1),
            (
                st::PRIVACY_BUDGET_TYPE_ACCESS_BUDGET,
                Some(&budgeted),
                1,
            ),
            (
                st::PRIVACY_BUDGET_TYPE_ACCESS_BUDGET,
                Some(&other_resource),
                0,
            ),
            (st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY, None, 1),
            (
                st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY,
                Some(&budgeted),
                0,
            ),
        ];
        for (privacy_budget_type, filter, expected) in cases {
            let label = format!("{privacy_budget_type} filtered by {filter:?}");
            let mut query = format!("privacyBudgetType={privacy_budget_type}");
            if let Some(filter) = filter {
                query.push_str(&format!("&accessBudgetResourceArn={filter}"));
            }
            let (status, listed) = list_budgets(&emulator, &held.collaboration_id, &query).await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {listed}"
            );
            let reported = summaries(&label, &listed);
            assert_eq!(
                reported.len(),
                expected,
                "case {label:?}: expected {expected} budget(s), got {listed}"
            );
            for summary in reported {
                if privacy_budget_type == st::PRIVACY_BUDGET_TYPE_ACCESS_BUDGET {
                    assert_eq!(
                        at(summary, "/budget/accessBudget/resourceArn"),
                        budgeted,
                        "case {label:?}: expected only the budget of that resource, got \
                         {listed}"
                    );
                }
            }
        }
    }

    /// RULE: a budget is what its template configures, so updating the template's
    /// parameters updates that same budget — its id and `createTime` stay, its
    /// configuration and `updateTime` follow — and deleting the template closes it.
    #[tokio::test]
    async fn a_budget_follows_and_outlives_nothing_but_its_template() {
        let emulator = Emulator::new();
        let held = party(&emulator, "budget-follows-its-template").await;
        let query = format!(
            "privacyBudgetType={}",
            st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY
        );

        let (status, created) = create_template(
            &emulator,
            &held.membership_id,
            json!({
                "privacyBudgetType": st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY,
                "parameters": differential_privacy(2, 20),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: CreatePrivacyBudgetTemplate answered {created}"
        );
        let template_id = at(&created, "/privacyBudgetTemplate/id").to_string();

        let (_, listed) = list_budgets(&emulator, &held.collaboration_id, &query).await;
        let opened = only_summary("the opened budget", &listed);
        let opened_id = at(&opened, "/id").to_string();
        let opened_create_time = instant("the opened budget", &opened, "/createTime");
        let opened_max_count = count(
            "the opened budget",
            &opened,
            "/budget/differentialPrivacy/aggregations/0/maxCount",
        );

        let (status, updated) = emulator
            .cleanrooms(
                "PATCH",
                &format!(
                    "/memberships/{}/privacybudgettemplates/{template_id}",
                    held.membership_id
                ),
                Some(json!({
                    "privacyBudgetType": st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY,
                    "parameters": {
                        "differentialPrivacy": { "epsilon": 20, "usersNoisePerQuery": 100 }
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "UpdatePrivacyBudgetTemplate answered {status}: {updated}"
        );

        let (status, listed) = list_budgets(&emulator, &held.collaboration_id, &query).await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {listed}");
        let after = only_summary("the updated budget", &listed);
        assert_eq!(
            at(&after, "/id"),
            opened_id,
            "case {:?}: an update configures the SAME budget, got {after}",
            "the updated budget"
        );
        assert_eq!(
            instant("the updated budget", &after, "/createTime"),
            opened_create_time,
            "case {:?}: the budget was not created again, got {after}",
            "the updated budget"
        );
        assert!(
            instant("the updated budget", &after, "/updateTime") >= opened_create_time,
            "case {:?}: expected updateTime to follow the update, got {after}",
            "the updated budget"
        );
        assert_eq!(
            count("the updated budget", &after, "/budget/differentialPrivacy/epsilon"),
            20,
            "case {:?}: expected the updated epsilon, got {after}",
            "the updated budget"
        );
        assert!(
            count(
                "the updated budget",
                &after,
                "/budget/differentialPrivacy/aggregations/0/maxCount"
            ) > opened_max_count,
            "case {:?}: expected the updated parameters to admit more aggregations than \
             {opened_max_count}, got {after}",
            "the updated budget"
        );

        let (status, deleted) = emulator
            .cleanrooms(
                "DELETE",
                &format!(
                    "/memberships/{}/privacybudgettemplates/{template_id}",
                    held.membership_id
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 204,
            "DeletePrivacyBudgetTemplate answered {status}: {deleted}"
        );
        let (status, listed) = list_budgets(&emulator, &held.collaboration_id, &query).await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {listed}");
        assert!(
            summaries("the closed budget", &listed).is_empty(),
            "case {:?}: the template that configured it is gone, so expected no budget, \
             got {listed}",
            "the closed budget"
        );
    }

    /// RULE: the listing reports the budgets of the collaboration in the path and of no
    /// other, and a collaboration the caller is not a party to is refused the way every
    /// other collaboration-scoped read of this service refuses one.
    #[tokio::test]
    async fn the_listing_is_scoped_to_one_collaboration() {
        let emulator = Emulator::new();
        let first = party(&emulator, "budget-scope-first").await;
        let second = party(&emulator, "budget-scope-second").await;

        for (label, held) in [("first", &first), ("second", &second)] {
            let (status, created) = create_template(
                &emulator,
                &held.membership_id,
                json!({
                    "privacyBudgetType": st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY,
                    "parameters": differential_privacy(3, 30),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: CreatePrivacyBudgetTemplate answered {created}"
            );
        }

        for (label, held) in [("first", &first), ("second", &second)] {
            let (status, listed) = list_budgets(
                &emulator,
                &held.collaboration_id,
                &format!(
                    "privacyBudgetType={}",
                    st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY
                ),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {listed}"
            );
            let summary = only_summary(label, &listed);
            assert_eq!(
                at(&summary, "/collaborationId"),
                held.collaboration_id,
                "case {label:?}: expected only this collaboration's budget, got {listed}"
            );
        }

        let (status, refused) = list_budgets(
            &emulator,
            ABSENT_UUID,
            &format!(
                "privacyBudgetType={}",
                st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY
            ),
        )
        .await;
        assert_eq!(
            status, 403,
            "case {:?}: expected HTTP 403, got {status}: {refused}",
            "a collaboration the caller is not a party to"
        );
        assert_eq!(
            error_code(&refused),
            "AccessDeniedException",
            "case {:?}: expected AccessDeniedException, got {refused}",
            "a collaboration the caller is not a party to"
        );
    }

    /// RULE: the listing pages on `maxResults`/`nextToken` — a page never carries more rows
    /// than asked, and a `nextToken` the service never handed out is refused as invalid
    /// input rather than silently restarting the listing.
    #[tokio::test]
    async fn page_sizes_and_tokens_follow_the_model() {
        let emulator = Emulator::new();
        let held = party(&emulator, "budget-paging").await;
        let (status, created) = create_template(
            &emulator,
            &held.membership_id,
            json!({
                "privacyBudgetType": st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY,
                "parameters": differential_privacy(5, 50),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: CreatePrivacyBudgetTemplate answered {created}"
        );

        // The bounds the model declares on `MaxResults` (range 1..100) and a size between
        // them: the collaboration holds one budget of this type, so every page carries it
        // and none hands out a token.
        for page_size in [MAX_RESULTS_MIN, 2, MAX_RESULTS_MAX] {
            let (status, listed) = list_budgets(
                &emulator,
                &held.collaboration_id,
                &format!(
                    "privacyBudgetType={}&maxResults={page_size}",
                    st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY
                ),
            )
            .await;
            let label = format!("maxResults={page_size}");
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {listed}"
            );
            assert_eq!(
                summaries(&label, &listed).len(),
                1,
                "case {label:?}: expected the collaboration's one budget, got {listed}"
            );
            assert_eq!(
                listed.get("nextToken"),
                None,
                "case {label:?}: the page held every row, so expected no nextToken, got \
                 {listed}"
            );
        }

        let (status, refused) = list_budgets(
            &emulator,
            &held.collaboration_id,
            &format!(
                "privacyBudgetType={}&nextToken=deadbeef",
                st::PRIVACY_BUDGET_TYPE_DIFFERENTIAL_PRIVACY
            ),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {refused}",
            "a token this listing never handed out"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {:?}: expected ValidationException, got {refused}",
            "a token this listing never handed out"
        );
    }
}
