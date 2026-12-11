Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: eb5811af5e1ecd02f1027d800202bf487c34d355

# Opting in does not create the service-linked role the operation documents

_Filed: 2026-12-11T02:16:48Z_
_Operation: UpdateEnrollmentStatus | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `eb5811af5e1ecd02f1027d800202bf487c34d355`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The modeled contract for `UpdateEnrollmentStatus` states that opting in has a cross-service side effect: Cost Optimization Hub creates a service-linked role in the account so it can access the account's data. The handler writes only this service's own `enrollments` map (status, member-account flag, timestamps, analysis-due instant) and touches no other store, so after a successful opt-in nothing in the emulator's IAM store records a role for Cost Optimization Hub: an IAM `ListRoles`/`GetRole` after the opt-in shows no such role, and opting out never removes one either. The crate already reaches IAM's store from this very crate (the authorization gate reads `store.roles`), so the fact is observable in the assembled emulator and the seam to write it already exists; the handler simply performs no part of the documented effect. The documented sentence is reproduced verbatim in the handler file's own `# Modeled contract` header, directly above the code that does not implement it.

## Evidence

Smithy, `smithy_query(query="doc", shape="UpdateEnrollmentStatus")`: "Updates the enrollment (opt in and opt out) status of an account to the Cost Optimization Hub service. ... You must have the appropriate permissions to opt in to Cost Optimization Hub and to view its recommendations. **When you opt in, Cost Optimization Hub automatically creates a service-linked role in your account to access its data.**" — the same sentence is carried in the handler: `src/ops/update_enrollment_status.rs:70-71`: "//! recommendations. When you opt in, Cost Optimization Hub automatically creates a" / "//! service-linked role in your account to access its data."

The handler's whole write is this service's own map and nothing else — `src/ops/update_enrollment_status.rs:199-245`:
```
        let stored_status = {
            let mut store = state.lock();
            ...
            for account in &addressed {
                let record = store
                    .enrollments
                    .entry(account.clone())
                    .or_insert_with(|| crate::state::Enrollment { ... });
                record.set_status(&input.status, now);
```
No IAM store is reached: `grep iam_store|roles` over `src/` matches only the authorization gate, which READS roles — `src/service/authorization.rs:93`: `use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;` and `src/service/authorization.rs:316-318`: `store` / `.roles` / `.get(&iam_store::name_key(role_name))`. Nothing in the crate writes a role: `grep -n "service-linked|ServiceRoleFor"` over the crate matches only the doc line above.

Test coverage: `tests/all/organization_enrollment.rs` asserts the enrollment records a write moves (statuses, created/lastUpdated instants, catalog visibility) and `tests/all/state_roundtrip.rs` the store round trip; no test asserts anything about a role, so the documented side effect is untested and unimplemented.

## Steps to Reproduce

1. Start the emulator with the IAM and Cost Optimization Hub services mounted on the shared engine.
2. Call `cost-optimization-hub` `UpdateEnrollmentStatus` with `{"status": "Active"}` — it answers 200 with `status: "Active"`.
3. Call IAM `ListRoles` (or `GetRole` for the Cost Optimization Hub service-linked role name) — no role for `cost-optimization-hub.amazonaws.com` exists, although the operation documents that opting in creates one.
4. Inspect `src/ops/update_enrollment_status.rs:199-245`: the only state written is `store.enrollments`; the IAM store is never reached from any handler of this crate.
