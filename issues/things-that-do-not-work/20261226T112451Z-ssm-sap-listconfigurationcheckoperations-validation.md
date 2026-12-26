Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: cdba6db6ff02efde3fdbe1345343f6d8cbdfd154

# The refusal-ordering suite's census of which rows answer a 404 names two listings, while only ListConfigurationCheckOperations can answer one

_Filed: 2026-12-26T11:24:51Z_
_Operation: ListConfigurationCheckOperations | Class: validation_

> _Note: this issue was identified against the code base at commit `cdba6db6ff02efde3fdbe1345343f6d8cbdfd154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/request_shape_refusal_order.rs` is the suite that pins this crate's rule "a refusal about what the request CARRIES ... is answered before any refusal about the resource the request NAMES". Both its module header and the header of its cross-operation test state a census of the rows that its own row table and the handlers it drives contradict.

The cross-operation test drives FIVE rows. Its header says the ordering is observable "as a status" for "the two listings whose own resource refusal is a 404 ... and the other two as the sentence they state" — four rows in total, so one row of the five is accounted for by neither half. Worse, only ONE of the three listings among the rows can answer a 404 at all: `ListConfigurationCheckOperations` is the only one whose model declares `ResourceNotFoundException`, and it is the only one whose handler constructs one. `ListOperations` and `ListOperationEvents` both answer their resource refusal with the modelled `ValidationException` (HTTP 400) — the same status and shape as the request-shape refusal the rows assert — so for those two rows the ordering is in fact observable only as the sentence stated, which is the opposite of what the census claims. The module header repeats the same claim ("the two sibling listings whose own resource refusal carries a different status, so the ordering is observable and not only a difference of wording").

The effect is that the suite advertises status-level coverage of the ordering rule for two listings while it really has it for one; a reader checking whether the rule is pinned observably for a listing is told the wrong thing about which listings those are.

## Evidence

The census, `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/request_shape_refusal_order.rs:474-477`:
```rust
/// RULE, across the operations it holds for: every handler of this crate that re-states a
/// constraint on what the request CARRIES answers that refusal before the resource the
/// request names is resolved — the two listings whose own resource refusal is a 404 making
/// the order observable as a status, and the other two as the sentence they state.
```
and the same claim in the module header, `tests/all/request_shape_refusal_order.rs:22-26`:
```rust
//! a conditional-requirement refusal), how far past the bound the request is, and WHICH
//! operation answers it (`StartConfigurationChecks`, three filtered listings and
//! `UpdateApplicationSettings`) — including the two sibling listings whose own resource
//! refusal carries a different status, so the ordering is observable and not only a
//! difference of wording.
```
The rows the census is about — FIVE of them — at `tests/all/request_shape_refusal_order.rs:486-524`: `StartConfigurationChecks`, `ListOperations`, `ListConfigurationCheckOperations`, `ListOperationEvents`, `UpdateApplicationSettings`.

The only listing row whose resource refusal is a 404, `src/ops/list_configuration_check_operations.rs:205-214`:
```rust
        if !region_state.applications.contains_key(&input.application_id) {
            return Err(
                ListConfigurationCheckOperationsErrorModeled::ResourceNotFoundException(
                    crate::state::not_found(crate::state::application_not_found_message(
```
The two listing rows whose resource refusal is a 400, contradicting "the two listings ... is a 404" — `src/ops/list_operations.rs:187-192`:
```rust
        if !region_state.applications.contains_key(&input.application_id) {
            return Err(ListOperationsErrorModeled::ValidationException(
                crate::state::application_does_not_exist(&input.application_id),
            )
```
and `src/ops/list_operation_events.rs:198-201`:
```rust
            return Err(ListOperationEventsErrorModeled::ValidationException(
                crate::state::validation(crate::state::no_operation_message(&input.operation_id)),
            )
```
Neither operation can answer a 404 at all: `services/service-com-amazonaws-ssmsap-ssmsap/OPERATIONS.md:141` for ListOperations — "**Errors:** `InternalServerException (HTTP 500)`, `ValidationException (HTTP 400)`" — and `OPERATIONS.md:133` for ListOperationEvents, the same two. The crate states the same thing at the construction sites it uses: `src/state.rs:4160-4163` ("`ListOperations` models no `ResourceNotFoundException` ... so the condition is the 400 it does model") and `src/state.rs:4195-4196` ("The operations that take one (`GetOperation`, `ListOperationEvents`) model no 404").

Test coverage: the suite itself is the coverage — `assert_refused_for_the_request` (`tests/all/request_shape_refusal_order.rs:234-249`) asserts only `(400, VALIDATION_EXCEPTION)` for every row, so nothing in the file asserts a 404 for any listing and the census rests on no assertion.

## Steps to Reproduce

1. Open services/service-com-amazonaws-ssmsap-ssmsap/tests/all/request_shape_refusal_order.rs and read the header at :474-477 ("the two listings whose own resource refusal is a 404 ... and the other two")
2. Count the rows the test it documents drives, at :486-524 — five, not four
3. For each listing row, read the handler's resource refusal: list_configuration_check_operations.rs:205-214 answers ResourceNotFoundException (404), while list_operations.rs:187-192 and list_operation_events.rs:198-201 answer ValidationException (400)
4. Confirm from OPERATIONS.md:133 and :141 that neither ListOperations nor ListOperationEvents declares ResourceNotFoundException, so no 404 is reachable for either
5. Conclude that exactly one listing row answers a 404, not two, and that one of the five rows is described by neither half of the census
