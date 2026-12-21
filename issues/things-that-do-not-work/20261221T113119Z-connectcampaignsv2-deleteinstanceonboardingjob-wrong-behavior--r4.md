Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 36df77ee652d4023ae3fc2c09b56031a2323e4d8

# The instance-mutation audit census claims one row per (operation, outcome) pair but omits three pairs the handlers do emit, including DeleteInstanceOnboardingJob's only state-changing exit

_Filed: 2026-12-21T11:31:19Z_
_Operation: DeleteInstanceOnboardingJob | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `36df77ee652d4023ae3fc2c09b56031a2323e4d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/instance_mutation_audit.rs` is this crate's home for the rule "a call asked to change a Connect instance leaves EXACTLY ONE structured record naming the operation, the caller, the instance and how the call ended". The doc over its row table makes an unqualified COMPLETENESS claim — the table is "one row per (operation, outcome) pair this service can answer an instance-scoped call with", rows differing "along the operation called and along the outcome it ends in — accepted, and each modelled refusal that operation can answer".

The table under that claim does not hold three (operation, outcome) pairs the handlers really do emit a record for:

1. `DeleteInstanceOnboardingJob` / `accepted` — the ONLY exit of that operation which actually changes what this service holds for the instance. The table drives three refusal rows for it (`ResourceNotFoundException`, `InvalidStateException` twice) and no accepted row, even though the module header states the outcome census spans "the accepted outcome when the instance changed … whichever operation was called".
2. `DeleteConnectInstanceConfig` / `InvalidStateException` — the "This instance still has campaigns" refusal, which is the whole reason `campaignDeletionPolicy` exists. The table drives `accepted` and `ResourceNotFoundException` twice for that operation and never the 409.
3. `StartInstanceOnboardingJob` / `ConflictException` — the refusal for a re-onboarding whose configuration the instance's campaigns still hold, and for the store's own ceilings. The table drives `accepted`, `ResourceNotFoundException` and `ValidationException` and never the 409.

None of the three is asserted by any sibling audit suite either: `audit_capture` / `records_for` are reached from only four test modules (`instance_mutation_audit.rs`, `instance_mutation_audit_refusal_paths.rs` — which is scoped to "the exits … decided BEFORE the instance is looked up" — `integration_mutation_audit.rs`, scoped to the two INTEGRATION mutators, and `connect_instance_registry_gate.rs`, scoped to registry refusals). So the one suite written so that no instance-mutation outcome can go unaudited leaves three outcomes unassigned while announcing that it assigns all of them, and the three it drops include the accepted exit of one operation and the state-conflict refusal of two others.

There is no wire divergence today — each of those three exits does call the shared audit helper — which is why this is LOW. The fix is to add the three rows (and to word the claim for the pairs it deliberately drives twice); no handler, response or existing assertion changes.

## Evidence

The completeness claim — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/instance_mutation_audit.rs:133-138:

```
/// The table: one row per (operation, outcome) pair this service can answer an
/// instance-scoped call with, plus the reporting calls that must leave nothing.
///
/// The rows differ along the operation called and along the outcome it ends in —
/// accepted, and each modelled refusal that operation can answer — which is what the
/// rule generalises over.
fn rows() -> Vec<Row> {
```

restated in the module header — instance_mutation_audit.rs:10-15:

```
//! * a call that is asked to change a Connect instance leaves EXACTLY ONE structured
//!   record naming the operation, the access key id the request presented, the
//!   instance the request named and how the call ended — the accepted outcome when the
//!   instance changed, and the name of the modelled error otherwise — so an attempt is
//!   as visible when it was refused as when it succeeded, whichever operation was
//!   called;
```

The pairs the table actually carries, read off every `record: Some(...)` in `rows()` (`grep -n 'case: \|record: ' tests/all/instance_mutation_audit.rs`): StartInstanceOnboardingJob/{accepted (:150), ResourceNotFoundException (:161), ValidationException (:172)}, PutInstanceCommunicationLimits/{accepted (:183), ResourceNotFoundException (:194-197), ValidationException (:208), ValidationException (:222)}, PutConnectInstanceIntegration/{accepted (:233), ResourceNotFoundException (:244), ValidationException (:255)}, DeleteConnectInstanceIntegration/{ResourceNotFoundException (:266-269)}, DeleteConnectInstanceConfig/{accepted (:296), ResourceNotFoundException (:307), ResourceNotFoundException (:318)}, DeleteInstanceOnboardingJob/{ResourceNotFoundException (:343), InvalidStateException (:354), InvalidStateException (:365)} — plus the two boundary rows and five reads whose `record` is `None`.

The three pairs the handlers DO emit and the table does not hold:

src/ops/delete_instance_onboarding_job.rs:266-276 — the accepted exit:

```
            crate::state::DeleteOnboardingOutcome::Deleted => {
                // The call changed what this service holds for the instance, so it
                // leaves an audit record naming the caller, the instance and the
                // outcome — the same record the other onboarding mutator leaves.
                crate::state::audit_onboarding_change(
                    ctx.parts(),
                    Self::NAME,
                    &input.connect_instance_id,
                    "accepted",
                );
                Ok(DeleteInstanceOnboardingJobOutput)
            }
```

src/ops/delete_connect_instance_config.rs:330-351 — the state-conflict exit:

```
            crate::state::InstanceConfigDeletion::HeldByCampaigns => {
                ...
                crate::state::audit_onboarding_change(
                    ctx.parts(),
                    Self::NAME,
                    &input.connect_instance_id,
                    "InvalidStateException",
                );
```

src/ops/start_instance_onboarding_job.rs:345-364 — the conflict exit:

```
            Err(refused) => {
                ...
                crate::state::audit_onboarding_change(
                    ctx.parts(),
                    Self::NAME,
                    &input.connect_instance_id,
                    "ConflictException",
                );
```

and the helper whose doc is what the census exists to keep honest — src/state.rs:2248-2254:

```
/// The one place this service writes an instance audit record, so a later instance
/// mutator records the same fields. Called on EVERY path such a call returns through
/// — the accepted one and each refusal, named by the modelled error the refusal
/// answers with — so an attempt to change an instance is as visible when it was
/// refused as when it succeeded.
```

Test coverage surveyed (why this is LOW, not HIGH): `grep -rn 'records_for\|audit_capture' tests/all` returns only `instance_mutation_audit.rs`, `instance_mutation_audit_refusal_paths.rs` (header :3-4: "the exits of a state-changing Connect-instance call that are decided BEFORE the instance is looked up"), `integration_mutation_audit.rs` (header :8-9: scoped to `PutConnectInstanceIntegration` and `DeleteConnectInstanceIntegration`) and `connect_instance_registry_gate.rs`:1290-1312. None of the three pairs above is driven in any of them, so what is missing is the census rows, not the behaviour.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/instance_mutation_audit.rs:133-138: the table is declared to hold "one row per (operation, outcome) pair this service can answer an instance-scoped call with", rows differing "along the outcome it ends in — accepted, and each modelled refusal that operation can answer".
2. Run `grep -n 'case: \|record: ' tests/all/instance_mutation_audit.rs` and list the `record: Some((operation, outcome))` pairs: `DeleteInstanceOnboardingJob` appears only with `ResourceNotFoundException` and `InvalidStateException`; `DeleteConnectInstanceConfig` only with `accepted` and `ResourceNotFoundException`; `StartInstanceOnboardingJob` only with `accepted`, `ResourceNotFoundException` and `ValidationException`.
3. Read src/ops/delete_instance_onboarding_job.rs:266-276 — the `Deleted` arm audits the outcome `"accepted"`, a pair the table never drives even though it is the only exit of that operation which changes the instance.
4. Read src/ops/delete_connect_instance_config.rs:330-351 — the `HeldByCampaigns` arm audits `"InvalidStateException"`, a pair the table never drives, although the operation models `InvalidStateException` (OPERATIONS.md:79) and that refusal is why `campaignDeletionPolicy` exists.
5. Read src/ops/start_instance_onboarding_job.rs:345-364 — the store-refusal arm audits `"ConflictException"`, a pair the table never drives, although the operation models `ConflictException` (OPERATIONS.md:224).
6. Run `grep -rn 'records_for\|audit_capture' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all` — only four modules read the audit trail, and none of them drives the three pairs above, so the claim at :133-138 is false and no suite assigns those outcomes.
