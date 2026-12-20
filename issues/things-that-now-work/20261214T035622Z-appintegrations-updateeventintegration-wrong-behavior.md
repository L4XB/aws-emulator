Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: af2eab6926c17f1ba3068dd92fe20a13336bcd69

# UpdateEventIntegration advances last_modified_time for an update that changes nothing, unlike its two sibling updates

_Filed: 2026-12-14T03:56:22Z_
_Operation: UpdateEventIntegration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `af2eab6926c17f1ba3068dd92fe20a13336bcd69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both other update handlers in this crate state and implement the rule that the resource's stored clock moves only when the resource actually changed: they compare the incoming member against the stored value and only touch `last_modified_time` when something differs. `UpdateEventIntegration` does no comparison — it assigns `record.description` and bumps `record.last_modified_time` on every request that carries a `Description`, including one that re-sends the exact value already stored.

The record's `last_modified_time` is written by `CreateEventIntegration` and maintained here, so the three update paths of the same crate now disagree about what "last modified" means for otherwise identical no-op requests.

## Evidence

`src/ops/update_event_integration.rs:161-164` — no comparison, unconditional bump:

    if let Some(description) = input.description {
        record.description = Some(description);
        record.last_modified_time = ::std::time::SystemTime::now();
    }

Sibling rule, stated and implemented — `src/ops/update_data_integration.rs:204-212`:

    if let Some(description) = input.description {
        changed |= record.description.as_deref() != Some(description.as_str());
        record.description = Some(description);
    }
    // The resource's own clock moves only when the resource did: a request that
    // changes nothing is accepted and leaves the record, timestamp included, as it was.
    if changed {
        record.last_modified_time = ::std::time::SystemTime::now();
    }

Same rule again — `src/ops/update_application.rs:238-241` and `:299-309`:

    if let Some(description) = input.description {
        applied += 1;
        changed |= record.description.as_deref() != Some(description.as_str());
        record.description = Some(description);
    }
    ...
    // The resource's own clock moves only when the resource did: a request that
    // re-sends what is already stored, or carries no updatable member at all, is
    // accepted and leaves the record, timestamp included, as it was.
    if changed {
        record.last_modified_time = ::std::time::SystemTime::now();

The field this handler writes is the same kind of field — `src/state.rs:403-404` (`EventIntegrationRecord`):

    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,

No test in `tests/all/event_integrations.rs` asserts the event integration's `last_modified_time` for a no-op update, so nothing pins the current behaviour.

## Steps to Reproduce

1. CreateEventIntegration with Name="clock" and Description="d".
2. PATCH /eventIntegrations/clock with {"Description": "d"} — the identical value already stored.
3. Inspect the stored EventIntegrationRecord: `last_modified_time` has advanced even though nothing about the resource changed.
4. Do the same for a DataIntegration (PATCH /dataIntegrations/{Identifier} resending the stored Description) and for an Application: both leave `last_modified_time` untouched, per the rule their handlers state.
