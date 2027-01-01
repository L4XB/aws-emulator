Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: f71cdd21e7f52cd113df44810093bdd092e900ed

# The preference-restriction census exempts InferredWorkloadTypes by a criterion it refuses to apply to EnhancedInfrastructureMetrics, whose member doc is worded identically

_Filed: 2027-01-01T22:14:01Z_
_Operation: PutRecommendationPreferences | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f71cdd21e7f52cd113df44810093bdd092e900ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/preference_admission.rs` declares ONE rule for which `ResourceType` values a recommendation preference may be created for: the types the member's own documentation enumerates, OR — "where the member enumerates none" — the types whose effective-recommendation-preferences shape in the model carries the preference. The module applies that fallback to `EnhancedInfrastructureMetrics` (whose `PutRecommendationPreferencesRequest$enhancedInfrastructureMetrics` doc enumerates no resource type) and therefore restricts it to `Ec2Instance | AutoScalingGroup | RdsDBInstance | AuroraDBClusterStorage`, refusing e.g. `EcsService` — it says so explicitly.

It then EXEMPTS `InferredWorkloadTypes` from the table entirely on the ground that its "documentation describes only the Active/Inactive semantics of the feature" — which is exactly and only what `enhancedInfrastructureMetrics`'s own documentation does too (both read "Specify the `Active` status to activate the preference, or specify `Inactive` to deactivate the preference" plus a user-guide link, and neither names a resource type). Applying the module's OWN stated fallback to `InferredWorkloadTypes` gives `Ec2Instance | AutoScalingGroup`: the model carries `inferredWorkloadTypes` on `EffectiveRecommendationPreferences` (the instance and Auto Scaling group shape) and on NONE of `RDSEffectiveRecommendationPreferences`, `EBSEffectiveRecommendationPreferences`, `ECSEffectiveRecommendationPreferences` or `LambdaEffectiveRecommendationPreferences`. The crate's own test header restates the shape census for `savingsEstimationMode` in the same breath ("every resource type's own effective-preferences shape in the model ... carries it") and then switches criteria for `inferredWorkloadTypes`.

Because `request_rejection`'s preference/member table names only five preferences and omits `inferredWorkloadTypes`, `PutRecommendationPreferences` answers 200 and STORES an `InferredWorkloadTypes` preference for `EbsVolume`, `EcsService`, `LambdaFunction`, `License`, `Idle`, `RdsDBInstance`, `AuroraDBClusterStorage` and `NotApplicable`. `PreferenceRecord::apply` writes it, `holds_any_preference` lets it keep a slot of `MAX_PREFERENCE_RECORDS`, and `to_detail` reports it back through `GetRecommendationPreferences` — yet no recommendation of any of those types can ever carry the member it activates: only the EC2 instance and Auto Scaling group readers consult `infers_workload_types()`, and every other surface's projection hard-codes `inferred_workload_types: Vec::new()`. That is precisely the "a record no resource can ever inherit" condition the crate refuses for `EnhancedInfrastructureMetrics` on `EcsService`.

## Evidence

The rule the module states, and the fallback it applies to one of the two status switches — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/preference_admission.rs:23-27:
```
/// Each preference applies only to the `ResourceType` values that preference's own
/// documentation enumerates ("This preference can only be set for …", "You can only set this
/// preference for …"), or, where the member enumerates none, the ones whose
/// effective-recommendation-preferences shape in the model carries it
/// ([`preference_resource_types`]).
```

The exemption, with the criterion it substitutes — src/state/preference_admission.rs:47-53:
```
/// A preference that applies to every resource type is absent from the table:
/// `savingsEstimationMode`, carried by every effective-preferences shape in the model, and the
/// status switch `InferredWorkloadTypes`, whose documentation describes only the
/// Active/Inactive semantics of the feature.
```
and src/state/preference_admission.rs:57-75 (`preference_resource_types`), whose `match` has arms for `EnhancedInfrastructureMetrics`, `ExternalMetricsPreference`, `LookBackPeriodPreference`, `PreferredResources`, `UtilizationPreferences` and `_ => None` — no `InferredWorkloadTypes` arm.

The SAME fallback applied to the other status switch — src/state/preference_admission.rs:94-108:
```
/// The member's own documentation enumerates none, so the model's effective-preferences
/// shapes are what say which resources the preference applies to: it is carried by
/// `EffectiveRecommendationPreferences` … and by `RDSEffectiveRecommendationPreferences` …
/// the Amazon EBS volume, Amazon ECS service and Lambda function shapes do
/// not carry it … it serves this preference for a database resource type
/// and refuses it for an Amazon ECS service.
pub const ENHANCED_INFRASTRUCTURE_METRICS_RESOURCE_TYPES: &[&str] = &[
    RESOURCE_TYPE_EC2_INSTANCE,
    RESOURCE_TYPE_AUTO_SCALING_GROUP,
    RESOURCE_TYPE_RDS_DB_INSTANCE,
    RESOURCE_TYPE_AURORA_DB_CLUSTER_STORAGE,
];
```

The model, which makes the two members' documentation the same kind of sentence — `smithy_query(query="doc", shape="PutRecommendationPreferencesRequest", member="enhancedInfrastructureMetrics")`:
> "The status of the enhanced infrastructure metrics recommendation preference to create or update. Specify the `Active` status to activate the preference, or specify `Inactive` to deactivate the preference."

and `member="inferredWorkloadTypes"`:
> "The status of the inferred workload types recommendation preference to create or update. … Specify the `Inactive` status to deactivate the feature, or specify `Active` to activate it."

Neither names a resource type. And the shape census the module's fallback reads resolves `inferredWorkloadTypes` to ONE shape — `smithy_query(query="shape", shape="...#EffectiveRecommendationPreferences,...#RDSEffectiveRecommendationPreferences,...#EBSEffectiveRecommendationPreferences,...#ECSEffectiveRecommendationPreferences,...#LambdaEffectiveRecommendationPreferences")` returns `inferredWorkloadTypes` only under `EffectiveRecommendationPreferences` ("Describes the activation status of the inferred workload types preference"); `RDSEffectiveRecommendationPreferences` carries only `cpuVendorArchitectures | enhancedInfrastructureMetrics | lookBackPeriod | savingsEstimationMode`, and the EBS/ECS/Lambda shapes carry less still.

The writer that never judges it — src/ops/put_recommendation_preferences.rs:406-465, whose table is the five restricted preferences:
```
fn request_rejection(input: &PutRecommendationPreferencesInput) -> Option<String> {
...
    for (preference, is_set) in [
        (crate::state::PREFERENCE_ENHANCED_INFRASTRUCTURE_METRICS, input.enhanced_infrastructure_metrics.is_some()),
        (crate::state::PREFERENCE_EXTERNAL_METRICS, input.external_metrics_preference.is_some()),
        (crate::state::PREFERENCE_LOOK_BACK_PERIOD, input.look_back_period.is_some()),
        (crate::state::PREFERENCE_PREFERRED_RESOURCES, ...),
        (crate::state::PREFERENCE_UTILIZATION_PREFERENCES, ...),
    ] {
```

It is nonetheless stored and reported — src/state.rs:902-904 (`PreferenceRecord::apply`), :943 (`holds_any_preference`), :960 (`to_detail` reports `inferred_workload_types`). And it can be inherited by nothing: src/ops/get_ec2_instance_recommendations.rs:629-631 and src/ops/get_auto_scaling_group_recommendations.rs:632-634 are the only two readers that consult `preferences.infers_workload_types()`, while src/state/rds_inventory.rs:432, src/state/volumes.rs:346, src/state/functions.rs:733, src/state/ecs_recommendations.rs:361, src/state/licenses.rs:431 and src/state/idle_inventory.rs:724 all build their projection with `inferred_workload_types: Vec::new()`.

Test coverage, which states the substituted criterion rather than the module's rule — tests/all/unrestricted_preference_resource_types.rs:10-18:
```
//! * `savingsEstimationMode` — every resource type's own effective-preferences shape in the
//!   model (`EffectiveRecommendationPreferences`, `EBSEffectiveRecommendationPreferences`,
//!   `ECSEffectiveRecommendationPreferences`, `LambdaEffectiveRecommendationPreferences`,
//!   `RDSEffectiveRecommendationPreferences`) carries it …
//! * `inferredWorkloadTypes` — a status switch whose documentation describes only what Active
//!   and Inactive do …, which names no resource type, and whose refusal
//!   points at none either.
```
and the unit test that pins the behaviour — src/ops/put_recommendation_preferences.rs:751-758:
```
            // And the status switch the model restricts to no resource type is admitted for
            // the same resource type, whatever it is.
            input.inferred_workload_types = Some("Active".to_string());
            let rejection = request_rejection(&input);
            assert_eq!(rejection, None,
                "case {case:?}: inferredWorkloadTypes applies to every resource type, got {rejection:?}");
```
(`UNSUPPORTED_RESOURCE_TYPE` there is `"LambdaFunction"`, src/ops/put_recommendation_preferences.rs:650 — one of the types whose effective-preferences shape carries no `inferredWorkloadTypes` at all.)

## Steps to Reproduce

1. Boot the emulator and call UpdateEnrollmentStatus with {"status":"Active","includeMemberAccounts":false} so the opt-in gate passes.
2. Call PutRecommendationPreferences with {"resourceType":"EcsService","scope":{"name":"AccountId","value":"<the emulator account id>"},"enhancedInfrastructureMetrics":"Inactive"} — refused 400 InvalidParameterValueException ("The specified resource type is not valid for \"EnhancedInfrastructureMetrics\" preference..."), because the member's doc enumerates no resource type and the module falls back to the effective-preferences shape census.
3. Call PutRecommendationPreferences with {"resourceType":"EcsService","scope":{"name":"AccountId","value":"<the emulator account id>"},"inferredWorkloadTypes":"Inactive"} — answered 200 with an empty body, although `inferredWorkloadTypes` is likewise enumerated for no resource type by its own member doc and is carried by no `ECSEffectiveRecommendationPreferences`.
4. Repeat step 3 for resourceType EbsVolume, LambdaFunction, License, Idle, RdsDBInstance, AuroraDBClusterStorage and NotApplicable — every one is served and stored.
5. Call GetRecommendationPreferences with {"resourceType":"EcsService"} — the answer carries a recommendationPreferencesDetails entry reporting inferredWorkloadTypes for a resource type whose recommendations never report that member (GetECSServiceRecommendations' ECSServiceRecommendation declares none, and state/ecs_recommendations.rs builds inferred_workload_types as the empty list), so the record occupies a MAX_PREFERENCE_RECORDS slot that nothing can ever inherit.
