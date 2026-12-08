Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 30b9d60e82a3db68472fe9446ec89186e71d2ff0

# The enrollment-gate census claims to list every gated operation but omits seven of them

_Filed: 2026-12-07T14:35:19Z_
_Operation: DeleteOrganizationEnrollmentConfiguration | Class: error-response_

> _Note: this issue was identified against the code base at commit `30b9d60e82a3db68472fe9446ec89186e71d2ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/enrollment_gate.rs` owns the service-wide OptInRequiredException (403) gate: its `gated_calls()` table is the single census every test in that suite iterates (`an_unenrolled_account_is_refused_every_action`, `opting_in_opens_the_gate_and_opting_out_closes_it`). Its doc comment states the table IS every operation of the service except the two enrollment-configuration operations. It is not: the table holds 18 rows, while 25 handlers in `src/ops/` call `guard.opt_in_required()`. Seven gated operations are absent from the census — TagResource, RollbackAutomationEvent, ListRecommendedActionSummaries, ListOrganizationalUnits, ListOrganizationEnrollmentConfigurations, PutOrganizationEnrollmentConfiguration and DeleteOrganizationEnrollmentConfiguration — so the crate's own stated rule ("every operation that performs one of this service's actions refuses a caller whose account is not opted in ... BEFORE it resolves the resource the request names") is asserted for none of them. Two of the seven are the organization-configuration WRITES, where losing the gate would let an unenrolled caller store an organization enrollment configuration (and, through `put_organization_enrollment_configuration`, enable Automation for member accounts); a third, TagResource, is a mutation of a stored rule. Either the census sentence is false or those seven rows are missing; today the suite would keep passing if any of the seven dropped its `opt_in_required()` call.

## Evidence

The claim, tests/all/enrollment_gate.rs:50-57:
```
/// Every operation the gate covers, with a well-formed request for it and the
/// status it answers once the account IS opted in and the store is empty — the
/// operation's own outcome, which the gate is what stands in front of.
///
/// This is every operation of the service except
/// `GetEnrollmentConfiguration` and `UpdateEnrollmentConfiguration`, the two the
/// gate does not cover.
fn gated_calls() -> Vec<(&'static str, Value, u16)> {
```
The table it introduces (tests/all/enrollment_gate.rs:59-118) names exactly 18 operations: GetAutomationEvent, GetAutomationRule, ListAutomationEvents, ListAutomationEventSummaries, ListAccounts, ListAutomationEventSteps, ListAutomationRules, ListRecommendedActions, ListAutomationRulePreview, ListAutomationRulePreviewSummaries, ListTagsForResource, CreateAutomationRule, UpdateAutomationRule, DeleteAutomationRule, StartAutomationEvent, UntagResource, AssociateAccounts, DisassociateAccounts. `grep -n 'TagResource|Rollback|RecommendedActionSummaries|OrganizationalUnits|OrganizationEnrollmentConfigurations' tests/all/enrollment_gate.rs` -> "No matches."

The seven omitted operations DO apply the gate, so they belong in a census that claims to be complete:
- src/ops/tag_resource.rs:226 `        if let Some(refusal) = guard.opt_in_required() {`
- src/ops/rollback_automation_event.rs:218 `        if let Some(refusal) = guard.opt_in_required() {`
- src/ops/list_recommended_action_summaries.rs:266 `        if let Some(refusal) = guard.opt_in_required() {`
- src/ops/list_organizational_units.rs:242 `        if let Some(refusal) = guard.opt_in_required() {`
- src/ops/list_organization_enrollment_configurations.rs:229 `        if let Some(refusal) = guard.opt_in_required() {`
- src/ops/put_organization_enrollment_configuration.rs:250 `        if let Some(refusal) = guard.opt_in_required() {`
- src/ops/delete_organization_enrollment_configuration.rs:230 `        if let Some(refusal) = guard.opt_in_required() {`

The rule the census is supposed to cover, src/state.rs:3795-3805:
```
/// Every
/// operation that performs one of this service's ACTIONS therefore refuses a
/// caller whose account is not opted in, BEFORE it resolves a resource or
/// evaluates a filter ...
/// The two enrollment-configuration operations are the exception, and are the
/// only ones that do not call this
```
That sentence names TWO exceptions, i.e. 25 gated operations, against the 18 the census lists.

## Steps to Reproduce

1. Read `gated_calls()` in services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/enrollment_gate.rs:50-118 and count its rows: 18.
2. Count the handlers that call the gate: `grep -rn 'opt_in_required()' services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/` -> 25 handler files (every operation except GetEnrollmentConfiguration and UpdateEnrollmentConfiguration).
3. Diff the two lists: TagResource, RollbackAutomationEvent, ListRecommendedActionSummaries, ListOrganizationalUnits, ListOrganizationEnrollmentConfigurations, PutOrganizationEnrollmentConfiguration and DeleteOrganizationEnrollmentConfiguration are gated but absent from the census the doc calls complete.
4. Delete the `opt_in_required()` guard from src/ops/put_organization_enrollment_configuration.rs:250 (or from any of the other six) and run the `all` test suite: it still passes, because no case drives that operation through the gate.
