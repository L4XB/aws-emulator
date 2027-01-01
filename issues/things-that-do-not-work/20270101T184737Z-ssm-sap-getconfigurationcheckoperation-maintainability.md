Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 3fc24d99f34ebd7b5de52a707c9ec8e165bbbcaa

# Resolve an operation record by OperationId in one place instead of open-coding the lookup and its refusal in four handlers

_Filed: 2027-01-01T18:47:37Z_
_Operation: GetConfigurationCheckOperation | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3fc24d99f34ebd7b5de52a707c9ec8e165bbbcaa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other "does this reference name something this Region holds?" decision in this crate lives on `RegionState` and hands the handler a refusal to lift into its own error variant — `registered_application`, `existing_application`, `listed_applications`, `tagging_target` and `permission_target` are all built that way, and the crate states that convention repeatedly as a rule. The lookup of a RECORD by `OperationId` is the one that is not: the map access and the refusal are hand-copied into four handlers, two over `RegionState::operations` and two over `RegionState::configuration_check_operations`.

The four copies are byte-for-byte the same logic — take the Region's record map, `get(&input.operation_id)`, and on `None` return `validation(no_operation_message(&input.operation_id))` lifted into that operation's `ValidationException` variant — so they can drift: a fifth reader added later, or a change to which map a reader consults or to how the condition is worded, has to be made four times, and nothing holds them in step. (`ListSubCheckRuleResults` is the half-hoisted case: its lookup IS a state helper, `RegionState::sub_check_result`, but its refusal is still open-coded in the handler.)

The fix is a pure hoist — two `RegionState` methods answering `Result<&StoredOperation, ValidationException>` and `Result<&StoredConfigurationCheckOperation, ValidationException>`, each wording the refusal with the same `no_operation_message` the handlers already call — so every response body and status stays byte-identical and no existing test changes.

## Evidence

The crate's own stated convention — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2548-2552 (doc of `RegionState::registered_application`):
```
    /// The same convention [`Self::existing_application`] holds for the 404 family: ONE
    /// rule decides whether an `ApplicationId` names an application registered here and
    /// ONE place words the refusal, while the error channel stays the handler's — each
    /// call that models no `ResourceNotFoundException` lifts what comes back into its own
    /// modelled variant.
```
and services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2739-2747 (doc of `RegionState::tagging_target`):
```
    /// The same convention [`Self::permission_target`] holds for the resource-permission
    /// surface: ONE place decides whether a reference names a resource of this Region AND
    /// words the refusal, while the error channel stays the handler's — the three calls the
    /// model binds to `/tags/{resourceArn}` (`ListTagsForResource`, `TagResource`,
    /// `UntagResource`) each ask HERE and lift what comes back into their own error
    /// channel. So no one of them can come to resolve an ARN through a different
    /// predicate, nor to word its refusal differently, nor to report it on a different
    /// class or status
```

Copy 1 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_operation.rs:149-157:
```
        let Some(operation) = state.region(&region).operations.get(&input.operation_id) else {
            // This operation models no `ResourceNotFoundException`, so an id that names
            // no record of this account and Region is refused rather than answered with
            // a synthesized success.
            return Err(GetOperationErrorModeled::ValidationException(
                crate::state::validation(crate::state::no_operation_message(&input.operation_id)),
            )
            .into());
        };
```

Copy 2 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_operation_events.rs:193-202:
```
        let Some(operation) = state.region(&region).operations.get(&input.operation_id) else {
            // This operation models no `ResourceNotFoundException`, so an id that names
            // no record of this account and Region is refused rather than answered with
            // an empty list, which would report an operation that happened and passed no
            // milestone.
            return Err(ListOperationEventsErrorModeled::ValidationException(
                crate::state::validation(crate::state::no_operation_message(&input.operation_id)),
            )
            .into());
        };
```

Copy 3 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_configuration_check_operation.rs:156-169:
```
        let Some(check) = state
            .region(&region)
            .configuration_check_operations
            .get(&input.operation_id)
        else {
            return Err(
                GetConfigurationCheckOperationErrorModeled::ValidationException(
                    crate::state::validation(crate::state::no_operation_message(
                        &input.operation_id,
                    )),
                )
                .into(),
            );
        };
```

Copy 4 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_sub_check_results.rs:168-179:
```
        let Some(check) = state
            .region(&region)
            .configuration_check_operations
            .get(&input.operation_id)
        else {
            return Err(ListSubCheckResultsErrorModeled::ValidationException(
                crate::state::validation(crate::state::no_operation_message(
                    &input.operation_id,
                )),
            )
            .into());
        };
```

The refusal itself already has one construction site, which names these four callers — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4258-4266:
```
/// The operations that take one — the application-operation readers (`GetOperation`,
/// `ListOperationEvents`) and the configuration-check readers
/// (`GetConfigurationCheckOperation`, `ListSubCheckResults`) — model no 404, so an id
/// that resolves to nothing is the `ValidationException` they do model, and all four
/// refuse it in the same words ([`identifier_not_found_message`]), so a client reads one
/// wording for one condition whichever of them it called.
pub fn no_operation_message(operation_id: &str) -> String {
    identifier_not_found_message("Operation", operation_id)
}
```
so only the LOOKUP-and-lift step is uncollapsed, which is precisely the step the two convention docs above say belongs on `RegionState`.

The half-hoisted sibling that shows the intended shape — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:3168-3172 (`RegionState::sub_check_result`), used by services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_sub_check_rule_results.rs:167-175 with the refusal still written out in the handler.

Test coverage that pins the behaviour a hoist must not change: `tests/all/identifier_not_found_wording.rs` drives all five readers over the wire (its header at lines 10-18 states the rule and names `GetOperation,ListOperationEvents,GetConfigurationCheckOperation,ListSubCheckResults,ListSubCheckRuleResults`), plus `tests/all/operation_record_reachability.rs`, `tests/all/not_found_error_families.rs`, `tests/all/configuration_check_reads.rs` and `tests/all/sub_check_results.rs`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2548-2552 and :2739-2747 — the crate states that ONE place decides whether a reference names a resource of this Region AND words the refusal, with the error channel staying the handler's.
2. grep for `configuration_check_operations\n            .get(&input.operation_id)` and `operations.get(&input.operation_id)` under src/ops — four handlers open-code the lookup: get_operation.rs:149, list_operation_events.rs:193, get_configuration_check_operation.rs:156, list_sub_check_results.rs:168.
3. Observe each of the four then builds the identical refusal `crate::state::validation(crate::state::no_operation_message(&input.operation_id))` itself, so the decision and the wording are spelled four times.
4. Compare with the operation-record reader that does go through a state helper — list_sub_check_rule_results.rs:167 calls `RegionState::sub_check_result` (state.rs:3168) yet still words its own refusal, showing the same step only half hoisted.
5. Confirm a hoist is behaviour-preserving: `tests/all/identifier_not_found_wording.rs:10-18` pins the exact status, code and message for all five readers over the wire, and the message would still come from the one `no_operation_message` the handlers already call.
