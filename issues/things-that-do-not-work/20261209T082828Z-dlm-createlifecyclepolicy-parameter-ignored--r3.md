Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# A create naming DefaultPolicy beside PolicyDetails.PolicyLanguage STANDARD silently discards the stated language, while the sibling PolicyType contradiction and the update path both refuse it

_Filed: 2026-12-09T08:28:28Z_
_Operation: CreateLifecyclePolicy | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PolicyDetails$PolicyLanguage` is documented as the member that states WHICH KIND of policy to create. When one create request states both `DefaultPolicy` (a default policy) and `PolicyDetails.PolicyLanguage: STANDARD` ("To create a custom policy"), the handler resolves `is_default = true` from `DefaultPolicy` alone and then OVERWRITES the stated language with the one the resolved kind names: the request is answered HTTP 200 and every later read reports `PolicyLanguage: SIMPLIFIED`. The member the caller stated is never stored and never reported, and nothing tells the caller it was dropped.

The crate treats the SAME class of self-contradiction two other ways, in its own code:

1. In this very handler, a configuration whose `PolicyType` contradicts the kind of default policy asked for is REFUSED (`crate::state::default_policy_kind`), with a message naming the member, the kind asked for and the type stated — it is not quietly re-stamped. `PolicyLanguage` and `PolicyType` are stamped by the same `materialized_policy_details`, so the two members are handled asymmetrically for one and the same kind of contradiction.
2. `UpdateLifecyclePolicy` refuses exactly this pairing: a replacement configuration stating `PolicyLanguage: STANDARD` for a default policy is answered HTTP 400 `InvalidRequestException` "The following parameter(s) cannot be updated: PolicyLanguage" (`immutable_member_changed`). So the body a create accepted-and-rewrote is REFUSED when the same structure is sent back as an update — a read-modify-write of the caller's own request text changes verdict between the two write paths.

The create handler's own comment admits the gap and names where the rule belongs: the question of refusing the pair "belongs to the request-body/structure alternatives rule ([`crate::state::configuration_stated_twice`]), which this path leaves as it stands".

NOTE FOR A FIXER: this does NOT reverse the rule that the stored materialization follows the policy's KIND (the rule a previously fixed issue introduced) — every non-contradicting request keeps its current verdict and its current stored configuration. What changes is only the request that states two kinds at once: it should be refused before anything is stored, the way the `PolicyType` contradiction already is. One existing row pins the current acceptance and has to be revised with the rule: `tests/all/create_policy_kind_materialization.rs:314-317` ("naming DefaultPolicy beside a structure stating the custom language"), together with the sentence in that file's header that states the reason (lines 6-15). No other row states `DefaultPolicy` beside a STANDARD structure (`grep -n STANDARD tests/all` shows the rest are custom-policy rows, update rows, or SIMPLIFIED rows).

## Evidence

MODEL — the member documents itself as stating the kind of policy to create; `smithy_query(query="doc", shape="PolicyDetails", member="PolicyLanguage")`:
"The type of policy to create. Specify one of the following: SIMPLIFIED To create a default or MultiAvailabilityZone policy. STANDARD To create a custom policy."

THE HANDLER IGNORES IT — services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:235-237:
```
        let is_default = !multi_availability_zone
            && (input.default_policy.is_some()
                || states_simplified_policy_language(input.policy_details.as_ref()));
```
and services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:547-558, which ADMITS the gap:
```
        // request naming it and no MultiAvailabilityZone class creates a default
        // policy whichever language the structure beside it states, and the
        // configuration stored for it is a default policy's. A request naming it
        // BESIDE that class describes no single kind of policy and never reaches
        // here: it is refused above, with the rest of the
        // `[Default policies only]` parameters it states. Whether a request
        // naming the two ways round each other should instead be refused as a
        // pair that cannot be provided together belongs to the
        // request-body/structure alternatives rule
        // ([`crate::state::configuration_stated_twice`]), which this path leaves
        // as it stands; what is fixed here is that no record is left holding a
        // configuration whose language or type contradicts its kind.
```
THE STATED VALUE IS OVERWRITTEN — create_lifecycle_policy.rs:559-561:
```
        let mut policy_details = input
            .policy_details
            .map(|details| crate::state::materialized_policy_details(details, kind));
```
services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:676-680:
```
    // The language the policy's configuration is written in, which every kind of
    // policy carries: stamped once, from the kind's own derivation of the member
    // ([`PolicyKind::policy_language`]), so no stored configuration's language
    // contradicts the policy holding it.
    details.policy_language = Some(kind.policy_language().to_string());
```

THE SIBLING MEMBER'S CONTRADICTION IS REFUSED IN THE SAME HANDLER — src/state.rs:569-580 (reached from create_lifecycle_policy.rs:349-359):
```
    match (stated_resource_type, stated_policy_type) {
        (Some(resource_type), Some(policy_type)) => {
            let managed = default_policy_managed_type(Some(resource_type));
            if policy_type != managed {
                return Err(default_policy_manages_another_type(
                    resource_type,
                    managed,
                    policy_type,
                ));
            }
```
with src/state.rs:598-601:
```
    invalid_request(format!(
        "The parameter {POLICY_DETAILS_PREFIX}{POLICY_TYPE_MEMBER} must be {managed} for a \
         default policy that targets {resource_type}, but {stated} was requested."
    ))
```

THE SIBLING WRITE PATH REFUSES THE PolicyLanguage CONTRADICTION — src/state.rs:2141-2147 (reached from src/ops/update_lifecycle_policy.rs:323-329):
```
    if details
        .policy_language
        .as_deref()
        .is_some_and(|stated| stated != policy.policy_language())
    {
        return Some(POLICY_LANGUAGE_MEMBER);
    }
```
message at src/state.rs:1663-1668:
```
pub fn parameters_cannot_be_updated(parameters: &[&str]) -> InvalidRequestException {
    invalid_request(format!(
        "The following parameter(s) cannot be updated: {}",
        parameters.join(", ")
    ))
```

TEST COVERAGE — the update refusal is pinned at tests/all/validation_refusal_message_templates.rs:707-720:
```
    rows.push(Immutable {
        case: format!("a default policy asked to be a {STANDARD} configuration"),
        ...
        parameters: vec!["PolicyLanguage"],
```
while the create acceptance is pinned at tests/all/create_policy_kind_materialization.rs:314-317:
```
                "naming DefaultPolicy beside a structure stating the custom language".to_string(),
                json!({
                    "DefaultPolicy": default_type,
                    "PolicyDetails": {"PolicyLanguage": CUSTOM_POLICY_LANGUAGE},
                }),
```
(`CUSTOM_POLICY_LANGUAGE = "STANDARD"`, create_policy_kind_materialization.rs:57; that file's `create()` helper asserts HTTP 200 at :158-162).

## Steps to Reproduce

1. POST /policies signed for us-east-1 with {"ExecutionRoleArn": "arn:aws:iam::<emulator account>:role/AWSDataLifecycleManagerDefaultRole", "Description": "two kinds at once", "State": "ENABLED", "DefaultPolicy": "VOLUME", "PolicyDetails": {"PolicyLanguage": "STANDARD"}} — the body states a default policy and, through the member documented "The type of policy to create ... STANDARD To create a custom policy", a custom one
2. Observe HTTP 200 and a PolicyId: the contradiction is accepted
3. GET /policies/{PolicyId} and observe Policy.PolicyDetails.PolicyLanguage = "SIMPLIFIED" and Policy.DefaultPolicy = true — the STANDARD the request stated is nowhere in the stored record or the response
4. Compare the sibling member: POST the same request with "PolicyDetails": {"PolicyType": "IMAGE_MANAGEMENT"} instead and observe HTTP 400 InvalidRequestException "The parameter PolicyDetails.PolicyType must be EBS_SNAPSHOT_MANAGEMENT for a default policy that targets VOLUME, but IMAGE_MANAGEMENT was requested." — the same class of contradiction is refused for PolicyType and silently rewritten for PolicyLanguage
5. Compare the sibling write path: PATCH /policies/{PolicyId} with {"PolicyDetails": {"PolicyLanguage": "STANDARD"}} and observe HTTP 400 InvalidRequestException "The following parameter(s) cannot be updated: PolicyLanguage" — the update refuses the very pairing the create accepted and rewrote
