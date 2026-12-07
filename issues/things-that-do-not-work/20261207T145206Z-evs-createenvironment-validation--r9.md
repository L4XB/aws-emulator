Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: f2df2c9d47a6ed45cf57c106c440c3a82a612144

# CreateEnvironment accepts a request that uses dedicatedHostId on one hosts entry and placementGroupId on another, although the operation's own documented rule is scoped to the whole action

_Filed: 2026-12-07T14:52:06Z_
_Operation: CreateEnvironment | Class: validation_

> _Note: this issue was identified against the code base at commit `f2df2c9d47a6ed45cf57c106c440c3a82a612144`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model states the placement-mechanism exclusion TWICE, at two different scopes: `HostInfoForCreate` states it per OBJECT, and the `CreateEnvironment` operation states it per ACTION. The handler implements only the per-object scope.

`host_failures` (the only placement-conflict check `CreateEnvironment` runs) filters the `hosts` list for entries that name BOTH members and refuses those entries one by one. A request whose four `hosts` entries each name at most one mechanism, but which names `placementGroupId` on one entry and `dedicatedHostId` on another, uses both parameters together in the same `CreateEnvironment` action and is nevertheless accepted with HTTP 200: the environment is created and its hosts are launched on the two different mechanisms.

The handler's own module doc reproduces the action-scoped sentence verbatim (create_environment.rs:229-231), so the rule the code under it is supposed to enforce is stated right there. The state module then asserts the opposite scope as the crate's reading — "The rule is the SHAPE's, not one operation's" (state.rs:485-487) — a sentence that cites only the `HostInfoForCreate` doc and never addresses the `CreateEnvironment` doc that scopes the same rule to the action. The refusal the helper words is itself request-scoped ("cannot use dedicatedHostId and placementGroupId together in the same request", state.rs:491) while the check behind it is entry-scoped, so the sentence a caller reads already claims the broader rule the code does not apply.

This is not a missing feature: the refusal path, its `fieldList` entry and its wording all already exist and are already applied unconditionally (including in SELF_DEPLOYED mode, where the `hosts` member is otherwise inert). What is missing is the scope the operation's own documentation gives the rule.

`CreateEnvironmentHost` is unaffected: it takes a single `host`, so its action-scoped sentence and the shape's object-scoped sentence coincide, and create_environment_host.rs:306-309 implements both.

## Evidence

MODEL, the operation's own rule — `smithy_query(query="doc", shape="CreateEnvironment")`:
"You cannot use the <code>dedicatedHostId</code> and <code>placementGroupId</code> parameters together in the same <code>CreateEnvironment</code> action. This results in a <code>ValidationException</code> response."

MODEL, the shape's narrower rule — `smithy_query(query="shape", shape="HostInfoForCreate")` (shape doc):
"You cannot use <code>dedicatedHostId</code> and <code>placementGroupId</code> together in the same <code>HostInfoForCreate</code>object. This results in a <code>ValidationException</code> response."

THE HANDLER REPRODUCES THE ACTION-SCOPED SENTENCE — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:229-231:
```
//! Lifecycle Manager. You cannot use the dedicatedHostId and placementGroupId parameters
//! together in the same CreateEnvironment action. This results in a ValidationException
//! response.
```

THE CODE UNDER IT CHECKS ONE ENTRY AT A TIME — src/ops/create_environment.rs:1200-1207:
```
fn host_failures(hosts: &[HostInfoForCreate]) -> Vec<ValidationExceptionField> {
    hosts
        .iter()
        .enumerate()
        .filter(|(_, host)| host.dedicated_host_id.is_some() && host.placement_group_id.is_some())
        .map(|(index, _)| crate::state::placement_conflict_failure(&format!("hosts[{index}]")))
        .collect()
}
```
called once, at src/ops/create_environment.rs:467:
```
        failures.extend(host_failures(input.hosts.as_deref().unwrap_or_default()));
```
No other place in the handler compares the placement members ACROSS entries: the only other cross-entry walk, src/ops/create_environment.rs:506-527, merely skips an entry that names both while resolving the references of the others.

THE CRATE ASSERTS THE NARROWER SCOPE AS THE RULE, CITING ONLY THE SHAPE DOC — src/state.rs:480-491:
```
/// The failure of the precondition that a host object names at most one placement
/// mechanism: "You cannot use the `dedicatedHostId` and `placementGroupId` parameters
/// together in the same `HostInfoForCreate` object. This results in a
/// `ValidationException` response." (`HostInfoForCreate` doc.)
///
/// The rule is the SHAPE's, not one operation's, so every operation that accepts a
/// `HostInfoForCreate` refuses the pair through this one helper: `CreateEnvironment`
/// (per `hosts` entry) and `CreateEnvironmentHost` (for its single `host`).
pub fn placement_conflict_failure(member: &str) -> crate::ops::types::ValidationExceptionField {
    field_failure(
        member,
        "cannot use dedicatedHostId and placementGroupId together in the same request",
```
The wording it hands the caller says "in the same request"; the check behind it is per entry.

TEST COVERAGE: tests/all/create_environment_validation.rs:226-230 pins only the per-entry case ("two of four hosts name both placement mechanisms" -> `hosts[1]`, `hosts[3]`), and tests/all/hosts.rs:297 / tests/all/self_deployed_host_placement_inertness.rs:409 pin the single-entry case. The mixed-entry case is accepted today by tests/all/host_placement_references.rs:489-504, whose stated RULE (lines 439-443) is about placement references being "resolved against the same store" and says nothing about the exclusion rule — it happens to send `placementGroupId` on hosts[0]/hosts[1] and `dedicatedHostId` on hosts[2] and asserts HTTP 200:
```
    accepted["hosts"][1]["placementGroupId"] = json!(held_group);
    accepted["hosts"][2]["dedicatedHostId"] = json!(held_host);
    let (status, body) = call(&emulator.router, "CreateEnvironment", &accepted).await;
    assert_eq!(status, 200, ...);
```
That row would have to move to a single mechanism for its stated rule to keep holding.

## Steps to Reproduce

1. Create a placement group and a Dedicated Host in the account's EC2 store, plus a VPC and a service access subnet EVS accepts.
2. Call CreateEnvironment with vcfVersion VCF-5.2.1, termsAccepted true, ten non-overlapping /28 initialVlans, and four hosts entries where entry 0 carries only "placementGroupId": "<the held group>" and entry 2 carries only "dedicatedHostId": "<the held host>" (no entry names both).
3. Observe HTTP 200 and a created environment: the request used the dedicatedHostId and placementGroupId parameters together in the same CreateEnvironment action, which the operation's own documentation says "results in a ValidationException response".
4. Call ListEnvironmentHosts for the new environment: one host reports placementGroupId and another reports dedicatedHostId, so both mechanisms were really applied.
5. Contrast with the per-entry case: the same request with ONE entry carrying both members is refused HTTP 400 with a fieldList entry for that entry (tests/all/create_environment_validation.rs:226-230), so the refusal machinery exists and only its scope differs.
