Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 262182ada373df84c7bd9d5aa0f73f1b1ceb9aed

# utilizationPreferences accepts two entries for one metric and an unbounded number of them, against the rule the writer states for its sibling list member

_Filed: 2026-12-20T18:06:06Z_
_Operation: PutRecommendationPreferences | Class: validation_

> _Note: this issue was identified against the code base at commit `262182ada373df84c7bd9d5aa0f73f1b1ceb9aed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutRecommendationPreferences` takes two list-valued preference members, `preferredResources` and `utilizationPreferences`. The writer applies a duplicate-name refusal to the first and states WHY in its own comment: one name holds ONE list, so naming it twice "states two include/exclude sets for it", and that refusal is "also what bounds a later read — the entries one record holds ... cannot exceed the `PreferredResourceName` values the model declares".

`utilizationPreferences` is the same shape of member: one entry customizes ONE metric (`UtilizationPreference$metricName` is a `CustomizableMetricName`, whose whole value set is `CpuUtilization | MemoryUtilization`) with that metric's threshold and headroom, and the request member itself describes exactly three settings ("the resource's CPU utilization threshold, CPU utilization headroom, and memory utilization headroom"). Yet `request_rejection` checks only each entry's (metric, parameter) value pair; it applies no duplicate-metric rule and no bound on how many entries the list carries.

Two consequences follow from that omission:

1. A request carrying two entries for the SAME metric that state conflicting parameters is accepted with 200 and stored whole. `PreferenceRecord::apply` writes the caller's list verbatim, and the resolution then silently takes the FIRST entry that states each parameter and ignores the rest (`metric_setting` filters to the metric and `find_map`s the parameter). So `{CpuUtilization, threshold P90}` beside `{CpuUtilization, threshold P95}` is accepted, one of the two is silently dropped from every sizing decision, and both `GetRecommendationPreferences` and `GetEffectiveRecommendationPreferences` report both conflicting entries back as the preference in force for one metric — the exact "two sets for one name" outcome the sibling member is refused for.

2. Nothing bounds the entry count, so one stored record's utilization list is sized by the request. `MAX_PREFERENCE_RECORDS` bounds the number of RECORDS only, while `AnalysisInputs::snapshot` clones the whole preference map on every recommendation read — which contradicts that module's own stated invariant that the copy "is bounded by a number THIS service states rather than by anything a caller sends".

This is the same defect shape the crate already fixed for the export surface ("Export admission skips the crate's identifier-list bound for accountIds, so a request sizes stored state").

## Evidence

The rule the writer states for the sibling member, services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/put_recommendation_preferences.rs:567-572:
```
    // An entry names a preferred resource LIST ("The name of the preferred resource list",
    // `EffectivePreferredResource$name`), so one name holds ONE list: a request naming the
    // same list twice states two include/exclude sets for it and is refused rather than
    // stored as two records of one name. That is also what bounds a later read — the entries
    // one record holds, and so the candidate sets one response resolves, cannot exceed the
    // `PreferredResourceName` values the model declares.
```
and the refusal it introduces, :591-599:
```
        let name = resource.name.as_deref().unwrap_or_default();
        if named.contains(&name) {
            return Some(
                "The value supplied for parameter preferredResources is not valid: each entry \
                 must name a different preferred resource list."
                    .to_string(),
            );
        }
        named.push(name);
```

The `utilizationPreferences` loop in the SAME function, which judges only each entry's value pair and carries no duplicate-metric or count rule — src/ops/put_recommendation_preferences.rs:521-527:
```
    for preference in input.utilization_preferences.iter().flatten() {
        let Some(metric_name) = preference.metric_name.as_deref() else {
            continue;
        };
        let Some(parameters) = preference.metric_parameters.as_ref() else {
            continue;
        };
```
(the loop body, :528-559, only checks `threshold`/`headroom` against `crate::state::metric_parameter_values`, then `request_rejection` returns `None` at :602).

The whole caller list is stored verbatim — src/state.rs:811-814:
```
        if let Some(preferences) = stated_preference_list(input.utilization_preferences.as_deref())
        {
            self.utilization_preferences = preferences.to_vec();
        }
```

The silent merge a duplicate metric produces — src/state/utilization_preferences.rs:226-234:
```
        let stated = |preferences: &[UtilizationPreference]| {
            preferences
                .iter()
                .filter(|preference| preference.metric_name.as_deref() == Some(customizable))
                .find_map(|preference| preference.metric_parameters.as_ref().and_then(read))
        };
        stated(&self.utilization_preferences)
            .or_else(|| stated(&default_utilization_preferences()))
```

The model side: `smithy_query query="shape" shape="CustomizableMetricName"` is the two-value set `CpuUtilization | MemoryUtilization`; `UtilizationPreference$metricName` is "The name of the resource utilization metric name to customize"; `PutRecommendationPreferencesRequest$utilizationPreferences` is "The preference to control the resource’s CPU utilization threshold, CPU utilization headroom, and memory utilization headroom."

The bound this breaks, src/state/analysis_inputs.rs:23-26:
```
//! What is copied is bounded by what this store can hold — at most
//! [`MAX_PREFERENCE_RECORDS`] preference records beside the analyses the store was built
//! with — so the copy behind one read is bounded by a number THIS service states rather than
//! by anything a caller sends.
```
and the copy itself, src/state/analysis_inputs.rs:62 (`preferences: store.preferences.clone()`), taken by every recommendation reader (e.g. src/ops/get_ec2_instance_recommendations.rs:287).

Test coverage: tests/all/reported_defaults_and_preference_validation.rs:834-893 drives "the FORMS a request carries its entries in" over multi-entry requests, but every admitted row names DISTINCT metrics (:839-846, :873-876) — no row sends two entries for one metric, and :678-688 asserts `entries.len() == 1` only for single-entry writes. So nothing pins duplicates being accepted and adding the refusal leaves every existing assertion unchanged.

## Steps to Reproduce

1. Start the emulator with the Compute Optimizer service mounted and call UpdateEnrollmentStatus with {"status":"Active","includeMemberAccounts":false} so the account is opted in.
2. Call PutRecommendationPreferences with {"resourceType":"Ec2Instance","utilizationPreferences":[{"metricName":"CpuUtilization","metricParameters":{"threshold":"P90"}},{"metricName":"CpuUtilization","metricParameters":{"threshold":"P95"}}]}. Expected, by the rule the same handler states for preferredResources (one name holds ONE list): a 400 InvalidParameterValueException, since the request states two threshold settings for one metric. Actual: HTTP 200.
3. Call GetRecommendationPreferences with {"resourceType":"Ec2Instance"}: the stored record reports BOTH entries for CpuUtilization, so a client reads two conflicting thresholds for one metric.
4. Call GetEffectiveRecommendationPreferences for an instance ARN: `utilizationPreferences` again carries both entries, while the sizing used by GetEC2InstanceRecommendations silently applies only the first (P90), because `metric_setting` find_maps the first entry stating the parameter.
5. Call PutRecommendationPreferences with {"resourceType":"Ec2Instance","utilizationPreferences":[ <N copies of {"metricName":"CpuUtilization","metricParameters":{"headroom":"PERCENT_20"}}> ]} for a large N. All N entries are stored in one record, and every later GetEC2InstanceRecommendations / GetRecommendationSummaries call clones them through AnalysisInputs::snapshot — the copy is sized by the request, which src/state/analysis_inputs.rs:23-26 states it never is.
