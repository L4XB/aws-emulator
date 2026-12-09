Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 3589fe5ceddecc0a83d4cec8ac4703da89dd53ac

# PolicyDetails.ResourceType is refused for a MultiAvailabilityZone policy, although that member's own documentation carries a [MultiAvailabilityZone policies only] sentence

_Filed: 2026-12-09T10:44:30Z_
_Operation: UpdateLifecyclePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3589fe5ceddecc0a83d4cec8ac4703da89dd53ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate decides which members of the `[Default policies only]` set a MultiAvailabilityZone policy may state from ONE table, `DefaultPolicyOnlyParameters::MULTI_AVAILABILITY_ZONE_ADMITTED`, and states the criterion for membership explicitly: "The members of this set whose own `[... only]` sentence names the MultiAvailabilityZone class BESIDE the default policies, so a policy of that class states them as well". `CopyTags` and `Exclusions` are admitted by that criterion.

`PolicyDetails$ResourceType` carries exactly such a sentence in the model — a dedicated `[MultiAvailabilityZone policies only]` paragraph saying the value "is always VOLUME" for a policy of that class — but the table sets `resource_type: false`, and the justification written beside it quotes only the member's FIRST sentence ("the resource type is the member that states which kind of DEFAULT policy to create"). The second sentence is simply not read.

Consequence on the update path: `UpdateLifecyclePolicy` builds `DefaultPolicyOnlyRequest` with `multi_availability_zone` taken from the STORED policy's class and `default_policy: policy.default_policy` (false for a MultiAvailabilityZone policy — the crate itself notes such a policy is not a default policy). `violation()` then collects every member of the set the policy admits nowhere, with `admitted_nowhere` subtracting only `MULTI_AVAILABILITY_ZONE_ADMITTED`, so a replacement `PolicyDetails` that restates `ResourceType: "VOLUME"` on a stored MultiAvailabilityZone policy — the very value the model says such a policy always has — is answered HTTP 400 `InvalidRequestException` with `Message` "The parameter PolicyDetails.ResourceType is supported for default policies only." and the stored policy is left untouched.

The refusal has no ground on this operation in particular: `UpdateLifecyclePolicyRequest$PolicyDetails` carries no sentence excluding the configuration structure for that class (its whole doc is "The configuration of the lifecycle policy. You cannot update the policy type or the resource type"), so the structure is the legal — and the only — place an update can state the member.

Same-class second symptom: because the member is refused instead of admitted, no MultiAvailabilityZone policy ever holds a resource type, so `LifecyclePolicyRecord::effective_policy_details` reports no `ResourceType` for one and the ordinary read-modify-write round trip of a MultiAvailabilityZone policy's configuration (read the reported `PolicyDetails`, send it back as the replacement) cannot include the documented "always VOLUME" value at all.

## Evidence

MODEL — the sentence the table does the opposite of, `smithy_query(query="shape", shape="PolicyDetails")`, member `ResourceType`:
```
"ResourceType": { "target": "ResourceTypeValues", "doc":
  "<p><b>[Default policies only]</b> Specify the type of default policy to create.</p> ...
   <p><b>[MultiAvailabilityZone policies only]</b> For MultiAvailabilityZone policies, this value is always <code>VOLUME</code>.</p>" }
```

THE CRATE'S OWN CRITERION FOR THE TABLE — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1707-1718:
```
    /// The members of this set whose own `[... only]` sentence names the
    /// MultiAvailabilityZone class BESIDE the default policies, so a policy of
    /// that class states them as well: `CopyTags` ("[Default and
    /// MultiAvailabilityZone policies only] ...") and
    /// `Exclusions` ("[Default and MultiAvailabilityZone policies only] ...")
```

THE ENTRY THAT CONTRADICTS IT, with the justification that quotes only the member's first sentence — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1720-1735:
```
    /// Every other member of the set is refused for such a policy:
    /// `CreateInterval`, `RetainInterval` and `ExtendDeletion` name the default
    /// policies alone, the resource type is the member that states which kind of
    /// DEFAULT policy to create, ...
    pub const MULTI_AVAILABILITY_ZONE_ADMITTED: Self = Self {
        resource_type: false,
        ...
        copy_tags: true,
        ...
        exclusions: true,
    };
```

HOW THE REFUSAL IS REACHED — services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:255-273:
```
        if let Some(refusal) = (crate::state::DefaultPolicyOnlyRequest {
            default_policy: policy.default_policy,
            body: input.default_policy_only_body_parameters(),
            details: input.policy_details.as_ref(),
            // The class of the policy ADDRESSED ...
            multi_availability_zone: crate::state::multi_availability_zone_policy(
                policy.policy_class.as_deref(),
            ),
            ..Default::default()
        })
        .violation()
        {
            return Err(
                UpdateLifecyclePolicyErrorModeled::InvalidRequestException(refusal).into(),
            );
        }
```
with services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1960-1963 collecting the structure half:
```
        stated.extend(
            self.admitted_nowhere(self.in_details())
                .stated_names(POLICY_DETAILS_PREFIX),
        );
```
services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1971-1979 (the only subtraction applied):
```
    fn admitted_nowhere(
        &self,
        stated: DefaultPolicyOnlyParameters,
    ) -> DefaultPolicyOnlyParameters {
        if self.multi_availability_zone {
            return stated.without(&DefaultPolicyOnlyParameters::MULTI_AVAILABILITY_ZONE_ADMITTED);
        }
        stated
    }
```
services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1743 (`in_policy_details` reads the member) and :1793 (`stated_names` emits it):
```
            resource_type: details.resource_type.is_some(),
...
            (RESOURCE_TYPE_MEMBER, self.resource_type),
```
and the wording it answers with — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2268-2272:
```
    let (parameter, is) = plural(parameters.len());
    invalid_request(format!(
        "The {parameter} {} {is} supported for {policy_kind} policies only.",
```

THE READ SIDE, same cause — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:950-964: for a policy that is not a default policy, `effective_policy_details` reports the stored structure plus only `cross_region_copy_configuration`, `exclusions` and `copy_tags`; `details.resource_type = self.default_policy_type.clone()` lives in the `default_policy` branch alone (state.rs:975), and `either_place_configuration_members!` (state.rs:859-869) deliberately omits `resource_type` from the member list every write path applies, so a MultiAvailabilityZone record has nowhere to carry one.

TEST COVERAGE — the behaviour is pinned by NO assertion, and the module doc that would justify it restates the stale reading: services/service-com-amazonaws-dlm-dlm-20180112/tests/all/configuration_member_own_sentence_admission.rs:25-29:
```
//! * `CopyTags` and `Exclusions` — "[Default and MultiAvailabilityZone policies
//!   only]", against the rest of that set (`CreateInterval`, `RetainInterval`,
//!   `ExtendDeletion`, `CrossRegionCopyTargets`, and the member that states
//!   which kind of default policy to create), which names the default policies
//!   alone.
```
and the row that actually asserts those refusals, tests/all/configuration_member_own_sentence_admission.rs:526-534, lists only four members:
```
    let members: Vec<(&str, Value)> = vec![
        ("CreateInterval", json!(2)),
        ("RetainInterval", json!(7)),
        ("ExtendDeletion", json!(true)),
        (
            "CrossRegionCopyTargets",
            json!([{"TargetRegion": "us-west-2"}]),
        ),
    ];
```
No row sends `PolicyDetails.ResourceType` for a policy of the class, on the create or on the update.

## Steps to Reproduce

1. POST /policies signed for us-east-1 with {"ExecutionRoleArn": "arn:aws:iam::<emulator account>:role/AWSDataLifecycleManagerDefaultRole", "Description": "maz policy", "State": "ENABLED", "PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY", "PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["VOLUME"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 7}}]}} and note the returned PolicyId
2. GET /policies/{PolicyId} and observe that the reported PolicyDetails carries no ResourceType member at all, although PolicyDetails$ResourceType documents "[MultiAvailabilityZone policies only] For MultiAvailabilityZone policies, this value is always VOLUME"
3. PATCH /policies/{PolicyId} with {"PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceType": "VOLUME", "ResourceTypes": ["VOLUME"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 7}}]}} — i.e. the replacement configuration restating the one value the model says this class always has
4. Observe HTTP 400 InvalidRequestException with Message "The parameter PolicyDetails.ResourceType is supported for default policies only.", and GET /policies/{PolicyId} reporting the policy unchanged
5. Compare with the same PATCH carrying "CopyTags" or "Exclusions" inside PolicyDetails instead — those are accepted (HTTP 200) because MULTI_AVAILABILITY_ZONE_ADMITTED lists them, although their documented sentence has the same shape as ResourceType's second paragraph
