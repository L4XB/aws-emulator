Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: efb1430543c6beccd2195e0c9c2302f1547ae3f7

# The ARN resource-id computation is written out five times, once per resource family the service mints

_Filed: 2026-12-20T12:28:22Z_
_Operation: CreateBlueprint | Class: maintainability_

> _Note: this issue was identified against the code base at commit `efb1430543c6beccd2195e0c9c2302f1547ae3f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every ARN minter of this crate computes the resource id with the same expression — the creating instant's nanoseconds-within-the-second in 8 hex digits, a hyphen, then the store's sequence number in full 64-bit hex. The expression is copied verbatim into all five minters (blueprint, project, library, blueprint-optimization invocation, ingestion job), and each one's doc comment states that they deliberately share ONE id format and ONE uniqueness argument. Because the computation itself is duplicated rather than called, the copies can drift: changing the width or the ordering in one minter silently leaves the others on the old format, while the docs keep claiming they agree — and the uniqueness argument each doc rests on ("never rolled back and never truncated") would then hold for only some families.

The fix is to lift the one expression into a single helper in `crate::state` that all five minters call. Every minted ARN is byte-for-byte identical afterwards, so no response and no existing test changes.

## Evidence

The same line, five times — `grep '\{:08x\}-\{:016x\}'`:
```
src/state/library_ingestion.rs:155:     let id = format!("{:08x}-{:016x}", created_at.subsec_nanos(), sequence);
src/state.rs:1165:     let id = format!("{:08x}-{:016x}", created_at.subsec_nanos(), sequence);
src/state.rs:1188:     let id = format!("{:08x}-{:016x}", created_at.subsec_nanos(), sequence);
src/state.rs:1213:     let id = format!("{:08x}-{:016x}", created_at.subsec_nanos(), sequence);
src/state.rs:1240:     let id = format!("{:08x}-{:016x}", created_at.subsec_nanos(), sequence);
```

The docs that assert the copies must agree — `src/state.rs:1177-1180` (mint_project_arn):
```
/// so the resource id is 12..36 characters of `[a-zA-Z0-9-]` — the same id space
/// [`mint_blueprint_arn`] mints into, under this service's other resource type, so
/// the two share one id format and one uniqueness argument (the store's sequence
/// number, never rolled back and never truncated)
```
`src/state.rs:1200-1204` (mint_data_automation_library_arn):
```
/// `[a-zA-Z0-9-]` — the same id space [`mint_blueprint_arn`] mints into, under this
/// service's library resource type, so the three share one id format and one
/// uniqueness argument (the store's sequence number, never rolled back and never
/// truncated).
```
`src/state/library_ingestion.rs:143-146` (mint_ingestion_job_arn):
```
/// [`super::mint_data_automation_library_arn`] builds and rests its uniqueness on (the
/// creating instant's nanoseconds-within-the-second, then the store's never-rolled-back
/// sequence number in full 64-bit width)
```

Tests that cover the minted values and must stay unchanged: `tests/all/minted_arn_region_label.rs`, `tests/all/state_roundtrip.rs`, `tests/all/blueprint_lifecycle.rs`, `tests/all/data_automation_library_lifecycle.rs`, and the unit test `a_minted_entity_id_satisfies_the_modelled_constraints` in `src/state/library_entities.rs:557-624`, which builds its fixture from `mint_ingestion_job_arn`.

## Steps to Reproduce

1. grep -n '{:08x}-{:016x}' services/service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/src — five identical copies across two files.
2. Read the doc comments at src/state.rs:1177-1180, src/state.rs:1200-1204 and src/state/library_ingestion.rs:143-146: each asserts the minters share one id format and one uniqueness argument, which only the duplicated expression enforces.
3. Change the sequence width in one copy only: the service still compiles and every other family keeps the old id format, with nothing in the crate detecting the divergence.
