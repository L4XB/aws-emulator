Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: fdf86b4e801112640c91a8b23bc2a853e28ae933

# ComputeSavingsPlans accountScope is reported as "Payer", a value its own member doc does not name (PAYER | LINKED)

_Filed: 2026-12-08T13:02:31Z_
_Operation: GetRecommendation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `fdf86b4e801112640c91a8b23bc2a853e28ae933`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every Savings Plans recommendation this emulator serves reports `accountScope` as the string "Payer". The member's own model documentation states the two values this member takes — `PAYER` and `LINKED` — and "Payer" is neither of them, so a client that branches on the documented value (`accountScope == "PAYER"`, or `"LINKED"`) matches nothing and cannot tell a payer-scoped commitment recommendation from a linked-account one.

The value is hard-coded in `crate::state::resource_details`, the one place the modelled `ResourceDetails` union is built, and reaches the wire through `GetRecommendation`'s `currentResourceDetails` / `recommendedResourceDetails`. Nothing in the crate justifies the spelling: there is no comment about it and no test asserts it (the only occurrence of `account_scope` in `src/` outside the generated types is the single literal, and `tests/` never mentions `accountScope`), so this is not a deliberate divergence the crate records a reason for.

## Evidence

Smithy, `smithy_query(query="doc", shape="ComputeSavingsPlansConfiguration", member="accountScope")`, verbatim:
  "The account scope for which you want recommendations. Amazon Web Services calculates recommendations including the management account and member accounts if the value is set to `PAYER`. If the value is `LINKED`, recommendations are calculated for individual member accounts only."

What the crate emits — services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/src/state.rs:931-937:
```
        } => ResourceDetails::computeSavingsPlans(ComputeSavingsPlans {
            configuration: Some(ComputeSavingsPlansConfiguration {
                account_scope: Some("Payer".to_string()),
                term: Some(term.clone()),
                payment_option: Some(payment_option.clone()),
                hourly_commitment: Some(hourly_commitment.clone()),
            }),
```

How it reaches the response — src/state.rs:553-559:
```
    pub fn current_resource_details(&self) -> ResourceDetails {
        resource_details(&self.current_resource_config, &self.current_pricing)
    }

    pub fn recommended_resource_details(&self) -> ResourceDetails {
        resource_details(&self.recommended_resource_config, &self.recommended_pricing)
    }
```
and src/ops/get_recommendation.rs:267-268:
```
            current_resource_details: Some(row.current_resource_details()),
            recommended_resource_details: Some(row.recommended_resource_details()),
```

The catalog row this is served for — src/state.rs:1723-1724 (`current_resource_type: "ComputeSavingsPlans"`, `recommended_resource_type: "ComputeSavingsPlans"`), reachable by any enrolled account.

No justification in the crate: `grep -n 'accountScope|account_scope' services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice` returns only the literal at src/state.rs:933, the generated members in src/ops/types/get_recommendation_types.rs (228, 271, 300, …) and unrelated test-module names (`tests/all/enrollment_read_scope_gate.rs:22`, `tests/all/recommendation_read_scope_gate.rs:421`) — no test pins "Payer" and no comment explains it.

## Steps to Reproduce

1. Boot the emulator and call UpdateEnrollmentStatus {"status":"Active"}, then wait for the recommendation catalog to become readable.
2. Call ListRecommendations {"includeAllRecommendations": true} and take the recommendationId of the row whose currentResourceType is "ComputeSavingsPlans".
3. Call GetRecommendation with that recommendationId and read currentResourceDetails.computeSavingsPlans.configuration.accountScope (and the same member under recommendedResourceDetails).
4. Observe "Payer"; the member's model doc names only `PAYER` and `LINKED`, so a client comparing against either documented value matches neither.
