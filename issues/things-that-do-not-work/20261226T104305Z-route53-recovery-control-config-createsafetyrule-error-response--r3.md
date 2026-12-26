Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 179ffe4583d27c53c0ff200c27b587293a702d53

# Answer a reused ClientToken with different parameters as ConflictException, as the sibling creates do

_Filed: 2026-12-26T10:43:05Z_
_Operation: CreateSafetyRule | Class: error-response_

> _Note: this issue was identified against the code base at commit `179ffe4583d27c53c0ff200c27b587293a702d53`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All four creates of this crate decide a replayed `ClientToken` through the one shared helper `Store::token_outcome`, and all four refuse `TokenOutcome::Mismatch` — "The token already created a resource from a DIFFERENT request: refuse" (src/state.rs:738-739). Three of them answer that one condition with `ConflictException` (HTTP 409). `CreateSafetyRule` answers the SAME condition with `ValidationException` (HTTP 400) instead, by routing it through its `invalid(..)` helper.

That makes one condition of one crate answered in two classes, which is exactly what this handler's own error-channel comments say they exist to prevent: the file widens `AccessDeniedException` and `ServiceQuotaExceededException` in through `extra_errors` precisely because "This operation's own error list omits the shape, so it is widened in here rather than letting this create answer the same condition differently from the rest of the surface" (src/ops/create_safety_rule.rs:141-147). The identical reasoning applies to the token-mismatch refusal — a token already spent on another request is not a statement about what this request says — but `ConflictException` was not widened in, so the refusal falls back to the 400 class.

The existing test records the divergence without justifying it: the four rows of `a_token_replayed_with_different_parameters_is_refused_whatever_the_values_carry` pin `(409, "ConflictException")` for the cluster/control-panel rows and `(400, "ValidationException")` for the safety-rule row, and neither the test nor its doc comment states any reason for the two classes.

## Evidence

Same condition, two classes, in one crate:

- `services/.../src/ops/create_cluster.rs:245-252`:
```
crate::state::TokenOutcome::Mismatch => {
    return Err(CreateClusterErrorModeled::ConflictException(ConflictException {
        message: "ClientToken was already used for a CreateCluster request with \
                  different parameters"
```
- `services/.../src/ops/create_control_panel.rs:235-244`: `CreateControlPanelErrorModeled::ConflictException(... "ClientToken was already used for a CreateControlPanel request with different parameters" ...)`
- `services/.../src/ops/create_routing_control.rs:256-265`: `CreateRoutingControlErrorModeled::ConflictException(... "ClientToken was already used for a CreateRoutingControl request with different parameters" ...)`
- `services/.../src/ops/create_safety_rule.rs:364-370`:
```
crate::state::TokenOutcome::Mismatch => {
    return Err(invalid(
        "ClientToken was already used for a CreateSafetyRule request with different \
         parameters"
            .to_string(),
    ));
}
```
where `invalid` is defined at `create_safety_rule.rs:170-172` as `CreateSafetyRuleErrorModeled::ValidationException(ValidationException { message }).into()`.

The rule this crate states for exactly this situation — `services/.../src/ops/create_safety_rule.rs:141-147`:
```
// Widened in for the same reason: this SERVICE models the shape, and a create refused
// because the per-kind store is at its ceiling is refused for how many resources the
// account already holds rather than for anything the request says, which is the class
// the three other creates answer that condition in. This operation's own error list
// omits the shape, so it is widened in here rather than letting this create answer the
// same condition differently from the rest of the surface.
ServiceQuotaExceededException(ServiceQuotaExceededException),
```
and the widening seam it uses, `create_safety_rule.rs:127-130`: `extra_errors = ["AccessDeniedException", "ServiceQuotaExceededException"]` — `ConflictException` is absent from that list even though `ConflictException` is a shape this service models (it is the declared error of the three sibling creates, OPERATIONS.md:31, :38, :45).

The shared decision both sides run — `services/.../src/state.rs:733-740`:
```
pub enum TokenOutcome {
    /// The token is new: perform the create.
    Fresh,
    /// The token already created this resource with the same request: answer with it.
    Replay(String),
    /// The token already created a resource from a DIFFERENT request: refuse.
    Mismatch,
}
```

Test coverage (records the split, states no reason for it) — `services/.../tests/all/recovery_control_lifecycle.rs:720`, `:728`, `:744`, `:759` all `refusal: (409, "ConflictException")`, versus `:785` `refusal: (400, "ValidationException")` for the `/safetyrule` row.

## Steps to Reproduce

1. POST /cluster with `ClientToken: "t1"` and `{"ClusterName":"a","Tags":{"a":"b,c=d"}}` -> 200.
2. POST /cluster again with `ClientToken: "t1"` and `{"ClusterName":"a","Tags":{"a":"b","c":"d"}}` -> 409 `ConflictException`, "ClientToken was already used for a CreateCluster request with different parameters".
3. Create a cluster, a control panel and a routing control, then POST /safetyrule with `ClientToken: "t2"` and an `AssertionRule` plus `Tags: {"a":"b,c=d"}` -> 200.
4. POST /safetyrule again with `ClientToken: "t2"`, the same `AssertionRule` and `Tags: {"a":"b","c":"d"}` -> observed 400 `ValidationException`; the same condition on the three sibling creates answers 409 `ConflictException`.
