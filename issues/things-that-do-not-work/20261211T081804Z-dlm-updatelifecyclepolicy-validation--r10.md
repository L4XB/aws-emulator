Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 3e867866af13ca549dba1d9044d715d163d0423b

# A replacement configuration that omits ResourceLocations but creates snapshots outside the Region is accepted, and the write then materializes ResourceLocations [CLOUD] — the very pairing the same handler refuses when a request spells it out

_Filed: 2026-12-11T08:18:04Z_
_Operation: UpdateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `3e867866af13ca549dba1d9044d715d163d0423b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`creation_destination_violation` judges a schedule's `CreateRule$Location` against `PolicyDetails$ResourceLocations` only when the REQUEST states that member (`src/state/creation_destination.rs:136` bails on `details.resource_locations.as_deref()?`). The write path that follows it then STAMPS `ResourceLocations: ["CLOUD"]` onto any custom snapshot/AMI configuration that stated none (`src/state.rs:808-810`). The two together leave a policy holding, and every read reporting, the one combination the rule exists to refuse: `ResourceLocations: ["CLOUD"]` beside `CreateRule.Location: "OUTPOST_LOCAL"` (or `"LOCAL_ZONE"`).

Two concrete defects follow, both on the update path (the create shares the helper):

1. ACCEPTED UPDATE STORES THE REFUSED PAIR. The handler's own comment says "a schedule of the replacement configuration may create its snapshots only where that configuration's own `ResourceLocations` allows" (`src/ops/update_lifecycle_policy.rs:419-425`). After the write, that configuration's own `ResourceLocations` is `[CLOUD]`, which the crate's table allows only the `CLOUD` destination for (`src/state/creation_destination.rs:98-103`) — so the stored configuration breaks the very sentence the comment above it cites.

2. READ-MODIFY-WRITE IS BROKEN. The configuration `GetLifecyclePolicy` reports for such a policy is refused when fed straight back to `UpdateLifecyclePolicy`: the reported body states `ResourceLocations: ["CLOUD"]` explicitly, so the rule now fires and answers `InvalidRequestException` 400. The crate declares the opposite an invariant for exactly this situation — "so the configuration a read REPORTS is one the create and the update accept back unchanged" (`src/state.rs:2608-2610`, where the sibling materialized filler `CreateRule$Interval` is deliberately read as 'not stated' for that reason). The same claim is made for THIS rule by the test that pins the acceptance (`tests/all/creation_destination_resource_location.rs:518-524`: "which is what keeps the configuration a read of such a policy reports one the update accepts back") — and that same test file proves it false, because it asserts the stored `ResourceLocations` is `[CLOUD]` for the very rows whose destination is not `CLOUD`.

Also note the shape of the hole relative to its siblings: the target-resource-type and policy-type dimensions judge a request against the configuration the policy ALREADY holds when the request states none (`WrittenConfiguration::stored_details` / `judged_details`, `src/state/configuration_members.rs:62-77` and `:127-129`), which is the fix a previous issue made for body-level `Exclusions`. `creation_destination_violation` consults neither the stored configuration nor the value the write is about to materialize.

DISCLOSURE for whoever fixes this: the fixed issue `20261208T101301Z-dlm-updatelifecyclepolicy-validation--r9`, which introduced this rule, instructed "judge only what the request STATED" and that rows stating a non-CLOUD `Location` with no `ResourceLocations` "must stay accepted". This report does not ask to reverse the refusal of a STATED mismatch; it reports that the pair the service itself materializes is self-contradictory and not round-trippable. Either side can carry the fix (judge the location the policy will hold, or stop inventing a `[CLOUD]` location for a schedule that creates outside the Region); whichever is chosen, the stored configuration must stop contradicting the sentence the handler enforces.

## Evidence

MODEL (the sentence the stored state breaks) — `smithy_query(query="doc", shape="CreateRule", member="Location")`: "The allowed destinations depend on the location of the targeted resources. If the policy targets resources in a Region, then you must create snapshots in the same Region as the source resource." with `smithy_query(query="doc", shape="PolicyDetails", member="ResourceLocations")`: "If the source resources are located in a Region, specify CLOUD".

SIDE A — the rule only ever looks at what the request stated: services/service-com-amazonaws-dlm-dlm-20180112/src/state/creation_destination.rs:132-136
```
pub fn creation_destination_violation(
    details: Option<&PolicyDetails>,
) -> Option<InvalidRequestException> {
    let details = details?;
    let location = stated_resource_location(details.resource_locations.as_deref()?)?;
```
and its module doc, src/state/creation_destination.rs:40-46: "The in-Region location the service MATERIALIZES onto a stored snapshot policy that stated none ... is the filler a read reports rather than a location the caller chose, so it is not read here as a statement either".

SIDE B — the write stamps that location onto the stored configuration anyway: src/state.rs:808-810
```
    details
        .resource_locations
        .get_or_insert_with(|| vec![CLOUD_LOCATION.to_string()]);
```
and the table that allows `CLOUD` only the in-Region destination, src/state/creation_destination.rs:98-103
```
    ResourceLocation {
        stated: CLOUD_LOCATION,
        allowed: &[CLOUD_LOCATION],
        sentence: "If the policy targets resources in a Region, then you must create snapshots in \
                   the same Region as the source resource.",
    },
```

THE HANDLER COMMENT THE RESULT BREAKS — src/ops/update_lifecycle_policy.rs:419-432
```
        // And, as at create, the other sentences about that same destination:
        // the allowed destinations "depend on the location of the targeted
        // resources", so a schedule of the replacement configuration may create
        // its snapshots only where that configuration's own `ResourceLocations`
        // allows.
        if let Some(refusal) =
            crate::state::creation_destination_violation(input.policy_details.as_ref())
```

THE CRATE'S OWN ROUND-TRIP INVARIANT — src/state.rs:2604-2610 (doc of `stated_create_interval`): "[`UNSET_RULE_INTERVAL`] is the value this service itself materializes ... Every check that judges what a request asked for reads the interval through here, so the configuration a read REPORTS is one the create and the update accept back unchanged."

TEST COVERAGE — the crate's own test pins BOTH halves, and its stated reason is the one the pinned values refute.
Stated reason, tests/all/creation_destination_resource_location.rs:518-524:
```
/// RULE, for the halves a request can leave out: a schedule that states no
/// destination asks for `CreateRule$Location`'s documented default, `CLOUD`,
/// ... and a
/// configuration that states no resource location states nothing for a
/// destination to be judged against, so every destination stays accepted —
/// which is what keeps the configuration a read of such a policy reports one
/// the update accepts back.
```
the accepted rows it builds (:541-548): `format!("a schedule creating in {location} with no ResourceLocations")` for every member of `LOCATION_VALUES = ["CLOUD", "OUTPOST_LOCAL", "LOCAL_ZONE"]` (:63), `owed: Owed::Accepted`;
what it then asserts is STORED for those rows (:423-428):
```
                    assert_eq!(
                        at(&stored, "/ResourceLocations"),
                        json!([row.resource_location.unwrap_or(IN_REGION_LOCATION)]),
                        "case {case:?}: the stored configuration must report where its \
                         resources live, got {stored:?}"
                    );
```
(`IN_REGION_LOCATION` is `CLOUD`), beside the Location assertion at :414-422 that the stored schedule reports `OUTPOST_LOCAL`;
and the same file's pairing function proving that exact stored pair is refused on create AND update (:476-483):
```
fn allows(resource_location: &str, location: &str) -> bool {
    match resource_location {
        "CLOUD" => location == IN_REGION_LOCATION,
```
used at :504-511 to mark `resource_location = CLOUD` with `location = OUTPOST_LOCAL` as `Owed::Refused`.

## Steps to Reproduce

1. POST /policies signed for us-east-1 with {"ExecutionRoleArn": "arn:aws:iam::<emulator account>:role/AWSDataLifecycleManagerDefaultRole", "Description": "round trip subject", "State": "ENABLED", "PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["VOLUME"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 2}}]}} — note the request states no ResourceLocations; observe HTTP 200 and a PolicyId
2. PATCH /policies/{PolicyId} with a replacement configuration that still omits ResourceLocations but creates outside the Region: {"PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["VOLUME"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS", "Location": "OUTPOST_LOCAL"}, "RetainRule": {"Count": 2}}]}} — observe HTTP 200 (the rule saw no stated ResourceLocations)
3. GET /policies/{PolicyId} — observe PolicyDetails.ResourceLocations == ["CLOUD"] (materialized by src/state.rs:808-810) beside PolicyDetails.Schedules[0].CreateRule.Location == "OUTPOST_LOCAL": the stored policy says its resources are in a Region while its schedule creates their snapshots on an Outpost
4. PATCH /policies/{PolicyId} again, sending back the PolicyDetails that read just returned verbatim (the ordinary read-modify-write flow) — observe HTTP 400 InvalidRequestException naming CreateRule.Location and PolicyDetails.ResourceLocations, i.e. the service refuses the configuration it just reported, breaking the invariant stated at src/state.rs:2608-2610
5. For contrast, send the same replacement with ResourceLocations spelled out as ["CLOUD"] on the FIRST update — observe HTTP 400 for the identical stored outcome, which is the inconsistency: whether the pair is refused depends only on whether the caller typed the member the service fills in anyway
