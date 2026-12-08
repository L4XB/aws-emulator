Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 2b970d2e45b59abf87e53de21257e72cd5409a1d

# The per-kind "how many records does the whole store hold" count is written out four times instead of once over the store's one collection shape

_Filed: 2026-12-08T16:06:32Z_
_Operation: CreateTheme | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2b970d2e45b59abf87e53de21257e72cd5409a1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` holds every record kind in the same shape — `HashMap<EnvironmentKey, Vec<T>>` — and the file states, repeatedly and explicitly, that a rule which is the same for every kind lives in ONE place, with the per-kind methods differing only in which collection they search. That is how the miss classification (`classify_id_miss`), the name lookup (`record_named`), the removal-and-token-release (`remove_record`) and the id mint (`mint_unused_id`) are written.

The quota count is the one per-kind rule of this store that was NOT factored that way. `total_components`, `total_forms`, `total_themes` and `total_codegen_jobs` are four byte-identical copies of the same computation, `self.<collection>.values().map(Vec::len).sum()`, differing only in the field name — exactly the "differ only in which collection" shape the file says belongs in one helper. Each copy is the input to a quota refusal in a different handler (`CreateTheme` reads `total_themes`, `CreateComponent` reads `total_components`, `CreateForm` reads `total_forms`, `StartCodegenJob` reads `total_codegen_jobs`), so a later edit to how the store is counted — say, to stop counting a record a kind marks as released — can be applied to some of the four and silently left out of the rest, and each kind's bound would then mean something different.

The fix is the one the file already applies four times over: a single free function over `&HashMap<EnvironmentKey, Vec<T>>` that the four methods call, leaving all four signatures, every refusal and every response byte-identical.

## Evidence

The four copies, all in `services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs`:

state.rs:1030-1032
```rust
    pub fn total_components(&self) -> usize {
        self.components.values().map(Vec::len).sum()
    }
```
state.rs:1151-1153
```rust
    pub fn total_forms(&self) -> usize {
        self.forms.values().map(Vec::len).sum()
    }
```
state.rs:1252-1254
```rust
    pub fn total_codegen_jobs(&self) -> usize {
        self.codegen_jobs.values().map(Vec::len).sum()
    }
```
state.rs:1370-1372
```rust
    pub fn total_themes(&self) -> usize {
        self.themes.values().map(Vec::len).sum()
    }
```

The convention the same file states for every other per-kind rule of this store — state.rs:1530-1536 (`mint_unused_id`):
```rust
    /// The one place the minting rule lives: every resource of this service that
    /// is addressed by (appId, environmentName, id) mints its id the same way, so
    /// the per-kind methods above ([`Self::mint_component_id`] and its
    /// counterparts) differ only in which collection they search and where the
    /// record carries its id — the same shape [`classify_id_miss`],
    /// [`record_named`] and [`remove_record`] factor the sibling rules into.
```
and state.rs:1680-1691 (`remove_record`): "The one place the removal rule lives: every resource of this service that is addressed by (appId, environmentName, id) is removed the same way ... So the per-kind methods above ... differ only in which collection the record is taken out of".

The four call sites, one per bounded kind:
* `src/ops/create_theme.rs:197` — `if store.total_themes() >= crate::state::THEME_QUOTA {`
* `src/ops/create_component.rs:238` — `if store.total_components() >= crate::state::COMPONENT_QUOTA {`
* `src/ops/create_form.rs:208` — `if store.total_forms() >= crate::state::FORM_QUOTA {`
* `src/ops/start_codegen_job.rs:198` — `if store.total_codegen_jobs() >= crate::state::CODEGEN_JOB_QUOTA {`

Existing test coverage, which a shared helper must leave passing unchanged: `tests/all/emulator_store_bound_refusals.rs` drives the bound of every one of these stores end to end (its site table at lines 136-184 carries rows for `COMPONENT_QUOTA`, `FORM_QUOTA`, `THEME_QUOTA` and `CODEGEN_JOB_QUOTA`, and its cases `an_emulator_store_bound_is_refused_with_a_status_the_operation_declares` (line 635) and `a_create_refused_for_the_bound_stores_nothing` (line 721) assert the refusal and that nothing was stored), plus `tests/all/component_lifecycle.rs`, `tests/all/form_lifecycle.rs`, `tests/all/theme_lifecycle.rs` and `tests/all/codegen_job_lifecycle.rs` for the admitted path.

## Steps to Reproduce

1. Open services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs at line 1030 and read `total_components`: the body is `self.components.values().map(Vec::len).sum()`.
2. Read lines 1151-1153, 1252-1254 and 1370-1372: `total_forms`, `total_codegen_jobs` and `total_themes` carry the identical body over `self.forms`, `self.codegen_jobs` and `self.themes`.
3. Read the same file's own convention at lines 1530-1536 and 1680-1691: a rule that is the same for every kind addressed by (appId, environmentName, id) is factored into one place (`classify_id_miss`, `record_named`, `remove_record`, `mint_unused_id`), with the per-kind methods differing only in which collection they reach.
4. Confirm the four copies each feed a different handler's quota refusal: src/ops/create_component.rs:238, src/ops/create_form.rs:208, src/ops/create_theme.rs:197 and src/ops/start_codegen_job.rs:198.
5. Conclude that the record-count rule is the one per-kind rule of this store with four copies that can drift, while every other one has exactly one.
