Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c

# Two documented cross-Region destination rules are never judged: a creation destination that contradicts the policy's ResourceLocations, and duplicate / self-Region CrossRegionCopyConfiguration destinations

_Filed: 2026-12-08T10:13:01Z_
_Operation: UpdateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both write paths run a long list of documented cross-member rules before the first write (schedule rule forms, the cadence domain, the deprecation magnitudes, the archive creation frequency, `CreateRule$Location` against the copy rules beside it). Two documented sentences about WHERE a policy puts its snapshots are missing from that list, so a configuration the model's own prose rules out is accepted, stored and reported by a later read.

CAUSE 1 — a creation destination that the policy's own resource location does not allow. `CreateRule$Location` documents that "The allowed destinations depend on the location of the targeted resources" and then enumerates the pairing: resources in a Region must have their snapshots created in the same Region (`CLOUD`), resources in a Local Zone may use `LOCAL_ZONE` or the parent Region, resources on an Outpost may use `OUTPOST_LOCAL` or the parent Region. `PolicyDetails$ResourceLocations` is the member that states where the targeted resources live (`CLOUD` | `OUTPOST` | `LOCAL_ZONE`). The crate reads `resource_locations` in exactly two places — to materialize `[CLOUD]` when the request states none, and as the "is it stated" predicate of the policy-type admission table — and never compares it with any schedule's `CreateRule$Location`. The only rule that reads `CreateRule$Location` judges it against the `CrossRegionCopyRules` beside it. So a custom snapshot policy stating `ResourceLocations: ["CLOUD"]` with a schedule whose `CreateRule.Location` is `LOCAL_ZONE` (or `OUTPOST_LOCAL`), and `ResourceLocations: ["LOCAL_ZONE"]` with `Location: "OUTPOST_LOCAL"`, are both created 200 and read back verbatim, although the quoted sentence allows neither. The crate's OWN test states the pairing as a rule it has to honour when it builds its rows, which is the half of the sentence nothing in `src/` enforces.

CAUSE 2 — a MultiAvailabilityZone policy's copy destinations are never examined. `CrossRegionCopyConfiguration$Destinations` documents "You can specify each Region only once, and you can't specify the Region in which the policy is created", and the list shape carries only `@length(min: 1, max: 3)` (no `uniqueItems`), so neither rule is modelled. The structure is never looked inside: both write paths only decide WHETHER the policy may carry it and in which of the two places it was stated (`MultiAvailabilityZoneOnlyRequest::violation`), then store it whole. So a MultiAvailabilityZone policy created in `us-east-1` with `Destinations: [{"TargetRegion": "us-east-1"}, {"TargetRegion": "us-east-1"}]` is accepted, persisted and reported by `GetLifecyclePolicy`.

Both causes are shared by `CreateLifecyclePolicy` and `UpdateLifecyclePolicy`, because both run the same `crate::state` helpers, so one check per rule covers both handlers. Note for whoever fixes cause 1: judge only what the request STATED, which is how the sibling rule already reads this member (`cross_region_copy_location.rs:32-38`, "The destination a request STATED is what is judged"). Existing accepted rows that state a non-`CLOUD` `Location` and no `ResourceLocations` at all (tests/all/policy_type_configuration_members.rs:409-429 via `details_for` at :299-308, tests/all/policy_read_projection.rs:352-360) must stay accepted; no existing row states a MISMATCHED pair, and none states a duplicate or self-Region destination.

## Evidence

MODEL, cause 1 — `smithy_query(query="doc", shape="CreateRule", member="Location")`:
  "[Custom snapshot policies only] Specifies the destination for snapshots created by the policy. The allowed destinations depend on the location of the targeted resources.
   - If the policy targets resources in a Region, then you must create snapshots in the same Region as the source resource.
   - If the policy targets resources in a Local Zone, you can create snapshots in the same Local Zone or in its parent Region.
   - If the policy targets resources on an Outpost, then you can create snapshots on the same Outpost or in its parent Region.
   Specify one of the following values: To create snapshots in the same Region as the source resource, specify CLOUD. To create snapshots in the same Local Zone as the source resource, specify LOCAL_ZONE. To create snapshots on the same Outpost as the source resource, specify OUTPOST_LOCAL."
with the member that states where the resources live — `smithy_query(query="doc", shape="PolicyDetails", member="ResourceLocations")`: "[Custom snapshot and AMI policies only] The location of the resources to backup. If the source resources are located in a Region, specify CLOUD ... If the source resources are located in a Local Zone, specify LOCAL_ZONE ... If the source resources are located on an Outpost in your account, specify OUTPOST" (`ResourceLocationValues` = CLOUD | OUTPOST | LOCAL_ZONE; `LocationValues` = CLOUD | OUTPOST_LOCAL | LOCAL_ZONE).

THE CRATE'S OWN STATEMENT OF THAT PAIRING (nothing in `src/` enforces it) — services/service-com-amazonaws-dlm-dlm-20180112/tests/all/cross_region_copy_creation_location.rs:60-69:
```
/// Every `LocationValues` member, from `smithy_query(query="shape",
/// shape="LocationValues")`, each paired with the `ResourceLocationValues`
/// member that names the same place (`smithy_query(query="shape",
/// shape="ResourceLocationValues")`), so a row's policy says its resources live
/// where its schedule creates their snapshots.
const LOCATIONS: [(&str, &str); 3] = [
    ("CLOUD", "CLOUD"),
    ("LOCAL_ZONE", "LOCAL_ZONE"),
    ("OUTPOST_LOCAL", "OUTPOST"),
];
```
and :263-264: "`resource_location` says where the targeted resources live, which is where their snapshots are created."

CODE, cause 1 — the ONLY rule that reads `CreateRule$Location`, which judges it against the copy rules and nothing else: services/service-com-amazonaws-dlm-dlm-20180112/src/state/cross_region_copy_location.rs:63-72:
```
        .find_map(|(position, schedule)| {
            let location = schedule.create_rule.as_ref()?.location.as_deref()?;
            if location == CLOUD_LOCATION {
                return None;
            }
            copies_cross_region(schedule).then(|| {
                let label = schedule_label(position, schedule);
                copy_rules_refused_for_location(&label, location)
            })
        })
```
and the only two readers of `ResourceLocations` in the whole crate — src/state.rs:730-732:
```
    details
        .resource_locations
        .get_or_insert_with(|| vec![CLOUD_LOCATION.to_string()]);
```
and src/state/configuration_members.rs:307-309:
```
pub(super) fn resource_locations_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_details(|details| details.resource_locations.is_some())
}
```
(`grep -n "resource_locations|OUTPOST|LOCAL_ZONE" src/` returns no other reader.) The two write paths that would have to run the missing check are src/ops/update_lifecycle_policy.rs:411-417 and src/ops/create_lifecycle_policy.rs:484-490, which call `cross_region_copy_location_violation` and nothing else about the destination.

MODEL, cause 2 — `smithy_query(query="doc", shape="CrossRegionCopyConfiguration", member="Destinations")`:
  "The destination Regions for the snapshot copies, specified as a list of CrossRegionCopyTarget. You can specify up to 3 destinations. You can specify each Region only once, and you can't specify the Region in which the policy is created."
and `smithy_query(query="shape", shape="CrossRegionCopyDestinationList")`: `{"type": "list", "length": {"min": 1, "max": 3}, "member": "CrossRegionCopyTarget"}` — no `uniqueItems`, so neither sentence is modelled.

CODE, cause 2 — the structure is only placed, never inspected: src/state/policy_class_configuration.rs:61-88 decides presence and place alone (`details.cross_region_copy_configuration.is_some()`), and the create stores it whole at src/ops/create_lifecycle_policy.rs:589 (`cross_region_copy_configuration: input.cross_region_copy_configuration,`) through src/state.rs:1032 (`self.cross_region_copy_configuration = configuration.cross_region_copy_configuration;`); the update writes it at src/ops/update_lifecycle_policy.rs:539-541:
```
        if let Some(cross_region_copy_configuration) = input.cross_region_copy_configuration {
            policy.cross_region_copy_configuration = Some(cross_region_copy_configuration);
            wrote_a_member = true;
        }
```
(`grep -n "Destinations" src/` matches only the field declaration at src/ops/types/shared_types.rs:216.)

TEST COVERAGE — no existing test states a mismatched or a duplicate destination, so no test pins the accepted behaviour: tests/all/policy_class.rs:492-500 builds `copy_configuration(interval, unit, destinations)` and its accepted rows at :518-531 use a policy in `us-east-1` copying to `us-west-2` and a policy in `us-west-2` copying to `us-east-1`, `eu-west-1`, `ap-northeast-1` (all distinct, none the policy's own Region); tests/all/either_place_configuration_one_mapping.rs:375 and :471 create in `ca-central-1` and copy to `eu-west-1`, `ap-northeast-1`. The paired-location rows are tests/all/cross_region_copy_creation_location.rs:65-69 and tests/all/policy_read_projection.rs:442-467 (`LOCATION_VALUES[index]` with `RESOURCE_LOCATION_VALUES[index]`).

## Steps to Reproduce

1. Cause 1 (create): POST /policies signed for us-east-1 with {"ExecutionRoleArn": "arn:aws:iam::<emulator account>:role/AWSDataLifecycleManagerDefaultRole", "Description": "mismatched destination", "State": "ENABLED", "PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["VOLUME"], "ResourceLocations": ["CLOUD"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS", "Location": "LOCAL_ZONE"}, "RetainRule": {"Count": 2}}]}} — observe HTTP 200 and a PolicyId, although CreateRule$Location documents "If the policy targets resources in a Region, then you must create snapshots in the same Region as the source resource" and ResourceLocations says the resources are in a Region (CLOUD)
2. Cause 1 (read-back): GET /policies/{PolicyId} and observe PolicyDetails.ResourceLocations == ["CLOUD"] beside PolicyDetails.Schedules[0].CreateRule.Location == "LOCAL_ZONE" — the combination the quoted sentence rules out is now persisted state
3. Cause 1 (update): create the same policy with Location omitted (accepted, Location materialized to CLOUD), then PATCH /policies/{PolicyId} with the same PolicyDetails replacement carrying ResourceLocations ["LOCAL_ZONE"] and CreateRule.Location "OUTPOST_LOCAL" — observe HTTP 200, and a read reporting a Local-Zone policy creating snapshots on an Outpost
4. Cause 2 (create): POST /policies signed for us-east-1 with {"ExecutionRoleArn": "arn:aws:iam::<emulator account>:role/AWSDataLifecycleManagerDefaultRole", "Description": "maz duplicate destinations", "State": "ENABLED", "PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY", "CrossRegionCopyConfiguration": {"CopyInterval": {"Interval": 1, "IntervalUnit": "HOURS"}, "Destinations": [{"TargetRegion": "us-east-1"}, {"TargetRegion": "us-east-1"}]}, "PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["VOLUME"], "TargetTags": [{"Key": "tier", "Value": "prod"}], "Schedules": [{"CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 3}}]}} — observe HTTP 200, although Destinations documents "You can specify each Region only once, and you can't specify the Region in which the policy is created" (the list is both repeated and names the policy's own Region)
5. Cause 2 (read-back and update): GET /policies/{PolicyId} reports the duplicated self-Region destination list verbatim; PATCH /policies/{PolicyId} with {"CrossRegionCopyConfiguration": {"CopyInterval": {"Interval": 1, "IntervalUnit": "HOURS"}, "Destinations": [{"TargetRegion": "us-east-1"}]}} is likewise accepted
