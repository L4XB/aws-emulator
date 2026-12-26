Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Commit: d9938e28d81aabc1823600147f7ce5afb4cf4963

# Drop the hand-rolled MaxResults @range re-check in ListRoutingControls, which the framework already enforces and whose refusal shape contradicts this crate's stated policy

_Filed: 2026-12-26T12:00:26Z_
_Operation: ListRoutingControls | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d9938e28d81aabc1823600147f7ce5afb4cf4963`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListRoutingControls`' handler re-implements the modelled `@range(min: 1)` bound on `MaxResults` by hand and builds its own member-level `ValidationException` for a value below it. That rule is already enforced, from the same model trait, by the constraint walk the framework runs before `handle` — the crate says so itself for this very member — so the hand-rolled branch is unreachable. Worse, the two copies disagree about the ANSWER: `src/service/refusal.rs` states that a `MaxResults` range refusal keeps the framework's constraint report, while the handler's copy would answer this API's own member-level shape (`Reason: fieldValidationFailed` plus `Fields: [MaxResults]`, message "MaxResults must be greater than or equal to 1"). Two statements of one rule in one crate that already answer it differently are exactly the pair that can drift; today only one of them can ever run, so removing the hand-rolled copy changes no response and no test.

## Evidence

Hand-rolled copy — services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/ops/list_routing_controls.rs:316-335:
```
        // `MaxResults` is modelled with `@range(min: 1)`, so a value below it is a
        // refusal, never a silent fall back to the default; the default is for the
        // member being ABSENT.
        let page_size = match input.max_results {
            None => DEFAULT_MAX_RESULTS,
            Some(requested) => usize::try_from(requested)
                .ok()
                .filter(|requested| *requested >= 1)
                .ok_or_else(|| {
                    ListRoutingControlsError::from(
                        ListRoutingControlsErrorModeled::ValidationException(
                            crate::service::handler_refusal::member_value_refused(
                                "MaxResults",
                                "MaxResults must be greater than or equal to 1".to_string(),
                                "Member must be greater than or equal to 1".to_string(),
```

The crate's own policy for this member — src/service/refusal.rs:18-20:
"Only the ARN members are reworded. Every other member this model constrains — a `NextToken`'s pattern, a `MaxResults` range, a `RoutingControlState` outside the enum — keeps the framework's wording, because nothing observed says this API states those any differently."

The crate's own statement that modelled constraints are settled before a handler runs — src/service/handler_refusal.rs:198-201 (said of the sibling `RoutingControlState` enum): "The modelled value set is enforced at the boundary before any handler runs, so the refusal answers no request the framework lets through; reading the value here is what keeps the stored state a switch rather than whatever string arrived." (For `MaxResults` there is no such second purpose — nothing typed is produced from the check.)

The framework copy that already answers it — vendor/smithy-schema-server/src/constraints.rs:292-300:
```
        if let Some(min) = self.min {
            if n < min {
                return Some(Violation {
                    path: path.to_string(),
                    kind: ViolationKind::MinValue(render_bound(min)),
```
and the model does carry the trait: `smithy_query(query="shape", shape="MaxResults")` -> `{"type": "integer", "range": {"min": 1}}`.

Test coverage, which neither pins the hand-rolled wording nor would change:
- tests/all/routing_control_toggle.rs:343-365 `max_results_outside_the_modelled_range_is_refused` asserts only `status == 400` and `error_code(&body) == "ValidationException"` for `MaxResults` 0, -1 and `i32::MIN`.
- tests/all/malformed_arn_refusal.rs:464-495 `a_refused_member_that_carries_no_arn_keeps_its_own_wording` sends `{"MaxResults": 0}` and asserts only `assert_ne!(actual, INVALID_RESOURCE_ARN, ...)` and `!actual.is_empty()`.
- src/service/refusal.rs:192-201 pins the framework path for the same input: the row "a page size outside its range" (`ViolationKind::MinValue("1")` at path `maxResults`) expects `reworded == false`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/ops/list_routing_controls.rs:316-335 and note the handler builds its own `ValidationException` (member-level `Reason`/`Fields`) for `MaxResults < 1`.
2. Read src/service/refusal.rs:18-20 and :192-201 and note the crate states that a `MaxResults` range refusal keeps the FRAMEWORK's wording, i.e. the framework is what answers that input.
3. Confirm the framework enforces the trait before `handle`: vendor/smithy-schema-server/src/constraints.rs:292-300 emits `ViolationKind::MinValue` for a value below `@range(min)`, and `smithy_query(query="shape", shape="MaxResults")` shows `range: {min: 1}` on the member's target.
4. Send `ListRoutingControls` with `{"MaxResults": 0}`: the refusal comes from the boundary, never from the handler branch — so the handler's sentence and its `Fields` entry are dead code stating the same rule a second time, in a shape the crate says this member does not use.
