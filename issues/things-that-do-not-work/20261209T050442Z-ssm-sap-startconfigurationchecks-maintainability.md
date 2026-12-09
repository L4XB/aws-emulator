Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 6c8cde4d6244d47b6630bd5b468b38d9d198ef50

# The retention eviction rank is implemented twice, once per operation-record type, though the second copy's own doc says the two share one policy

_Filed: 2026-12-09T05:04:42Z_
_Operation: StartConfigurationChecks | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6c8cde4d6244d47b6630bd5b468b38d9d198ef50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps two record stores bounded by one retention policy: `RegionState::operations` (written by `RegisterApplication`/`StartApplication`/`StopApplication`/`StartApplicationRefresh`/`UpdateApplicationSettings`) and `RegionState::configuration_check_operations` (written by `StartConfigurationChecks`). Both are trimmed by the single generic helper `evict_oldest`, which takes the ranking function as a parameter precisely so the policy can live in one place — and then the policy itself is written out twice, as two separate `eviction_rank` methods whose bodies are character-for-character identical.

The second copy's own doc comment asserts the two records SHARE the policy ("see [`StoredOperation::eviction_rank`], which the two records share the policy of"), which is exactly what a second copy does not guarantee: either expression can be edited alone — swapping the tuple order, comparing against a different status constant, or ranking by `last_updated_time` instead of `start_time` — and the two stores would then evict by different rules while the doc still claims one. The rule is stated a third time in prose on `evict_oldest` ("a rank of `(still running, start time)` evicts the oldest finished record before any running one"), so the crate already treats it as one rule belonging to the helper rather than to each record type.

The fix is to state the rank once — e.g. a free function beside `evict_oldest` taking the record's status and start instant, or a tiny trait the two record types implement by delegating to it — and have both call sites pass that one reading. No response changes: `evict_oldest` is reached only from `record_operation_outcome` and `record_configuration_check`, both of which discard the result, and the rank is observable only once a Region exceeds `MAX_RETAINED_OPERATIONS` (10_000) records.

## Evidence

Copy 1 — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1786-1791`:
```rust
    /// How this record ranks for eviction when the store is full: see [`evict_oldest`].
    /// The record with the smallest rank goes first, so a finished record is dropped
    /// before any that is still running, oldest first.
    fn eviction_rank(&self) -> (bool, SystemTime) {
        (self.status == OPERATION_STATUS_INPROGRESS, self.start_time)
    }
```

Copy 2 — `services/service-com-amazonaws-ssmsap-ssmsap/src/state/configuration_checks.rs:852-856`, whose doc claims the policy is shared rather than copied:
```rust
    /// How this record ranks for eviction when the store is full; see
    /// [`StoredOperation::eviction_rank`], which the two records share the policy of.
    pub(super) fn eviction_rank(&self) -> (bool, SystemTime) {
        (self.status == OPERATION_STATUS_INPROGRESS, self.start_time)
    }
```

The single helper both copies feed, which already parameterises the rank and re-states the rule in prose — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:3009-3024`:
```rust
/// Keep `records` within [`MAX_RETAINED_OPERATIONS`], dropping the oldest record that
/// has already reached a terminal status first so a caller polling a fresh record can
/// still resolve it.
///
/// `rank` orders the candidates for eviction: the record with the smallest rank goes
/// first, so a rank of `(still running, start time)` evicts the oldest finished record
/// before any running one.
fn evict_oldest<T, F, K>(records: &mut BTreeMap<String, T>, rank: F)
```

The two call sites — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2830`:
```rust
        evict_oldest(&mut self.operations, StoredOperation::eviction_rank);
```
and `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2916-2919`:
```rust
        evict_oldest(
            &mut self.configuration_check_operations,
            StoredConfigurationCheckOperation::eviction_rank,
        );
```

Test coverage: both record types are exercised end-to-end by `tests/all/operation_record_reachability.rs`, `tests/all/list_operations.rs`, `tests/all/configuration_checks.rs` and `tests/all/list_configuration_check_operations.rs` (records filed, polled, listed and paged). `grep -n 'eviction_rank\|evict_oldest\|MAX_RETAINED_OPERATIONS' services/service-com-amazonaws-ssmsap-ssmsap/tests` matches nothing, and `MAX_RETAINED_OPERATIONS` is 10_000 (`src/state.rs:444`), so no test reaches the ceiling and none of them changes when the rank is stated once.

## Steps to Reproduce

1. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs at lines 1786-1791 and read `StoredOperation::eviction_rank`.
2. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state/configuration_checks.rs at lines 852-856 and read `StoredConfigurationCheckOperation::eviction_rank`: the body is identical, while its doc comment states the two records 'share the policy'.
3. Read src/state.rs:3009-3033 (`evict_oldest`): the helper already takes the ranking function as a parameter and states the rule once in prose, so neither record type needs to spell it.
4. Read the two call sites, src/state.rs:2830 and src/state.rs:2916-2919: each passes its own copy of the same expression.
5. Edit either copy alone (for example swap the tuple to `(self.start_time, self.status == OPERATION_STATUS_INPROGRESS)`) and observe that nothing in the crate or its tests detects the divergence, although the doc at configuration_checks.rs:852-853 still claims one shared policy.
