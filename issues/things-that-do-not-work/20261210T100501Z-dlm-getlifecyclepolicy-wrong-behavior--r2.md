Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 4db6acbcff4da023391d30ac27a53746d7941f96

# A MultiAvailabilityZone policy that omits CopyTags reports no CopyTags at all, while the same member's one documented default is applied to a default policy

_Filed: 2026-12-10T10:05:01Z_
_Operation: GetLifecyclePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4db6acbcff4da023391d30ac27a53746d7941f96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`effective_policy_details` is the single read projection of a policy's configuration (`GetLifecyclePolicy` -> `to_policy()` -> `effective_policy_details()`). It has two branches, and it applies the documented default of the `[Default policies only]` configuration set in ONE of them:

- the DEFAULT-policy branch stamps `CreateInterval` 1, `RetainInterval` 7, `CopyTags` false and `ExtendDeletion` false onto what the read reports when the record holds no stated value (src/state.rs:976-979);
- the CUSTOM branch — which is the branch a MultiAvailabilityZone policy takes, because such a policy is not a default policy — reports `copy_tags` straight off the record with no default (src/state.rs:953-962), so a MultiAvailabilityZone policy created without `CopyTags` reports NO `CopyTags` member at all.

That asymmetry contradicts the member's own documentation, which publishes that default for BOTH kinds of policy in one sentence, and it contradicts this crate's own classification of the member: `DefaultPolicyOnlyParameters::MULTI_AVAILABILITY_ZONE_ADMITTED` sets `copy_tags: true`, i.e. the crate agrees a MultiAvailabilityZone policy carries this very member of that very set, and `effective_policy_details`' own doc says such a policy reports "its `CopyTags` and its `Exclusions`" from the record "as well". The read therefore reports one kind of policy's unstated `CopyTags` as `false` and the other kind's as absent, from the one sentence that states the default for both.

The practical effect is on the read-modify-write flow this crate otherwise protects (see the `skip_validation` boundary note in src/ops/types/policy_write_boundary.rs:11-13, "The configuration a read reports has to be one the create and the update accept back"): a client reading a MultiAvailabilityZone policy cannot tell "CopyTags is false" from "CopyTags was never configured" without a second source, where the same client reading a default policy can.

This is NOT the fixed `PolicyLanguage` issue (20261203T234417Z-dlm-getlifecyclepolicy-wrong-behavior): that one is about which language token a MultiAvailabilityZone policy's configuration is stored and reported with. This one is about the `CopyTags` member's documented default never reaching the read projection of such a policy, and it survives on a record whose language is already correct.

## Evidence

SMITHY — `smithy_query(query="doc", shape="CreateLifecyclePolicyRequest", member="CopyTags")` (identical text on `PolicyDetails$CopyTags` and `UpdateLifecyclePolicyRequest$CopyTags`):
  "[Default and MultiAvailabilityZone policies only] Indicates whether the policy should copy tags from the source resource to the snapshot or AMI. If you do not specify a value, the default is false." / "Default: false"
The sentence names BOTH kinds of policy and publishes the default once, for both.

CODE — the default applied in the default-policy branch only, services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:976-979:
```
        details.create_interval = Some(self.create_interval.unwrap_or(DEFAULT_CREATE_INTERVAL));
        details.retain_interval = Some(self.retain_interval.unwrap_or(DEFAULT_RETAIN_INTERVAL));
        details.copy_tags = Some(self.copy_tags.unwrap_or(DEFAULT_COPY_TAGS));
        details.extend_deletion = Some(self.extend_deletion.unwrap_or(DEFAULT_EXTEND_DELETION));
```

CODE — the branch a MultiAvailabilityZone policy takes, src/state.rs:951-963, which applies no default:
```
        if !self.default_policy {
            let mut details = self.policy_details.clone();
            if self.cross_region_copy_configuration.is_some()
                || self.exclusions.is_some()
                || self.copy_tags.is_some()
            {
                let reported = details.get_or_insert_with(PolicyDetails::default);
                reported.cross_region_copy_configuration =
                    self.cross_region_copy_configuration.clone();
                reported.exclusions = self.exclusions.clone();
                reported.copy_tags = self.copy_tags;
            }
            return details;
        }
```
(A MultiAvailabilityZone policy reaches this branch: `LifecyclePolicy$DefaultPolicy` is documented "false - the policy is a custom policy or a MultiAvailabilityZone policy", and the create sets `is_default = !multi_availability_zone && (...)` — src/ops/create_lifecycle_policy.rs:235-237.)

CODE — the crate's own statement that this member belongs to such a policy, src/state.rs:1727-1735:
```
    pub const MULTI_AVAILABILITY_ZONE_ADMITTED: Self = Self {
        resource_type: false,
        create_interval: false,
        retain_interval: false,
        copy_tags: true,
        cross_region_copy_targets: false,
        extend_deletion: false,
        exclusions: true,
    };
```
and its doc one line above (src/state.rs:1707-1715): "The members of this set whose own `[... only]` sentence names the MultiAvailabilityZone class BESIDE the default policies, so a policy of that class states them as well: `CopyTags` ... and `Exclusions`".

CODE — the read projection's own doc, src/state.rs:930-944, placing `CopyTags` in that set for a custom/MAZ policy while promising the default only for the default-policy half:
  "This reports THOSE, each with the default its member documents when nothing stated a value" ... "A CUSTOM policy therefore reports its stored structure, plus the members of that set a policy which is not a default policy can hold: a MultiAvailabilityZone policy's `CrossRegionCopyConfiguration`, and the members of the `[Default policies only]` set whose own sentence names that class beside the default ones — its `CopyTags` and its `Exclusions` ... so the one stored copy is reported from the record here as well."

TEST COVERAGE — the default-policy side is pinned, tests/all/lifecycle_policy_crud.rs:515-519:
```
                assert_eq!(
                    at(read.policy(), "/PolicyDetails/CopyTags"),
                    json!(false),
                    "case {case:?}: an unspecified CopyTags defaults to false"
                );
```
The only test that exercises the class, tests/all/policy_class.rs:697-724 (`a_policy_of_the_class_states_the_members_of_that_set_its_sentence_admits`), covers a MultiAvailabilityZone policy that STATES `CopyTags` (`("CopyTags", "us-west-1", json!(true))`, `("CopyTags", "eu-north-1", json!(false))`) and never one that omits it, so no test pins the omission case either way and no comment in the crate gives a reason for the divergence.

## Steps to Reproduce

1. POST /policies signed for us-east-1 with {"ExecutionRoleArn": "arn:aws:iam::000000000000:role/AWSDataLifecycleManagerDefaultRole", "Description": "maz policy", "State": "ENABLED", "PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY", "PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["VOLUME"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 7}}]}} — i.e. the accepted MultiAvailabilityZone create tests/all/policy_class.rs:708 builds — and note the PolicyId. CopyTags is stated nowhere.
2. GET /policies/{PolicyId} and observe that Policy.PolicyDetails carries NO CopyTags member, although Policy.PolicyClass is MULTI_AVAILABILITY_ZONE_POLICY and the member is documented "[Default and MultiAvailabilityZone policies only] ... If you do not specify a value, the default is false".
3. POST /policies in a fresh region with {"ExecutionRoleArn": "<same role>", "Description": "default policy", "State": "ENABLED", "DefaultPolicy": "VOLUME"} — also stating no CopyTags — and GET /policies/{PolicyId}: observe Policy.PolicyDetails.CopyTags = false, the default the same sentence publishes.
4. Compare the two reads: one kind of policy named by that sentence gets the documented default and the other gets no member at all.
