Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 8cd8a08ca5350a26a9ba2671420fe9f098c25692

# The environment-deletion cascade discards a connector's own due DELETED instant, so its modifiedAt depends on whether anybody read in between

_Filed: 2026-12-20T23:26:50Z_
_Operation: DeleteEnvironment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8cd8a08ca5350a26a9ba2671420fe9f098c25692`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredEnvironment::materialise_due_transition` settles the ENVIRONMENT first and calls `finish_dependent_deletions(pending.due_at_ms)` from inside that branch, and only AFTERWARDS walks each connector's own `materialise_due_transition(now)`. So when a connector's own teardown (started by `DeleteEnvironmentConnector`) came due EARLIER than the environment's deletion, and no call landed in the window between the two due instants, the environment's materialisation finds the connector still `DELETING`, force-settles it to `DELETED` and RAW-ASSIGNS `connector.modified_at_ms = settled_at_ms` — throwing away the `pending.due_at_ms` the connector's own transition was owed at.

The result is that one identical sequence of writes yields two different `Connector$modifiedAt` values depending purely on the read schedule:

* a read that lands between the connector's due instant and the environment's reports the connector's own due instant (`StoredConnector::materialise_due_transition` wrote `pending.due_at_ms`);
* a read that lands only after the environment's due instant reports the ENVIRONMENT's due instant instead, because `finish_dependent_deletions` ran first and cleared `connector.pending`.

That is exactly what the function's own doc comment promises cannot happen, and it is also the one connector stamp write in the crate that skips the guard its sibling half applies — `start_dependent_deletions` writes the same record's stamp through `applied_change_at_ms`, with a comment stating why, while its "terminal half" assigns raw.

## Evidence

The doc comment above the function states the rule the code under it breaks — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:2176-2179:

```
    /// The terminal half of [`Self::start_dependent_deletions`], and what makes that
    /// rule hold for a record that reached the environment while its deletion was
    /// already in flight. The stamp written is the instant the deletion was owed at and
    /// never the instant of the read, so two reads report one `modifiedAt`.
```

and the body it guards, state.rs:2180-2191:

```
    pub fn finish_dependent_deletions(&mut self, settled_at_ms: i64) {
        for connector in self.connectors.values_mut() {
            ...
            if connector.is_finished() {
                continue;
            }
            connector.state = CONNECTOR_DELETED.to_string();
            connector.modified_at_ms = settled_at_ms;
            connector.pending = None;
        }
```

The ordering that makes a still-`DELETING` connector reach that loop while its OWN due instant has already passed — state.rs:2051-2079:

```
    pub fn materialise_due_transition(&mut self, now: Instant) {
        if let Some(pending) = self.pending.clone().filter(|pending| now >= pending.due_at) {
            ...
            if self.is_finished() {
                ...
                self.finish_dependent_deletions(pending.due_at_ms);
            }
        }
        ...
        // A connector and a host each run on their own clock for the same reason.
        for connector in self.connectors.values_mut() {
            connector.materialise_due_transition(now);
        }
```

The per-connector materialisation that the environment's half pre-empts, and the invariant it is documented to keep — state.rs:928-940:

```
    /// The change was owed at that instant whether or not anybody called, so a
    /// reporting operation may materialise it. The stamp it writes is the stored due
    /// instant and never the reading instant, so two reads report the same `modifiedAt`.
    pub fn materialise_due_transition(&mut self, now: Instant) {
        let Some(pending) = self.pending.clone().filter(|pending| now >= pending.due_at) else {
            return;
        };
        self.state = pending.state.to_string();
        self.modified_at_ms = pending.due_at_ms;
        self.pending = None;
    }
```

The sibling half of the same cascade, which does route the same record's stamp through the crate's guard — state.rs:2147-2159:

```
            connector.state = CONNECTOR_DELETING.to_string();
            // The connector's own stamp, written through the guard every change a handler
            // APPLIES to a record of its own goes through ([`applied_change_at_ms`]): ...
            connector.modified_at_ms = applied_change_at_ms(connector.modified_at_ms, now_ms);
            connector.pending = Some(PendingConnectorState {
                due_at: deletion.due_at,
                due_at_ms: deletion.due_at_ms,
                state: CONNECTOR_DELETED,
            });
```

The accepting handler that stores the environment transition this cascade finishes — src/ops/delete_environment.rs:289-302 (`PendingTransition::starting_now(STATE_DELETED, STATE_DELETED)` then `environment.start_dependent_deletions(&deletion, accepted_at_ms)`).

Test coverage: `tests/all/environment_deletion_cascade_stamp.rs` pins only the START half — `an_accepted_environment_deletion_states_the_change_on_every_connector_it_moves` and `the_cascade_dates_a_connector_past_whatever_stamp_it_carries` both exercise `start_dependent_deletions` (the test drives `connector.modified_at_ms = *carried_ms` then a `PendingTransition` to `STATE_DELETED` and asserts `moved.modified_at_ms > *carried_ms` with `pending == Some(CONNECTOR_DELETED)`, i.e. the DELETING move). No test pins the stamp `finish_dependent_deletions` writes, so nothing states a reason for the raw assignment.

## Steps to Reproduce

1. CreateEnvironment with a non-SELF_DEPLOYED vcfVersion and its four hosts; let it settle to CREATED.
2. DeleteEnvironmentHost for all four hosts and let them settle to DELETED, so the environment is enabled for deletion.
3. CreateEnvironmentConnector (any type) and let it settle to ACTIVE.
4. At T_c call DeleteEnvironmentConnector: the connector goes DELETING with its own transition to DELETED due at T_c + TRANSITION_DELAY.
5. At T_c + 100ms call DeleteEnvironment: the environment goes DELETING with its transition due at T_c + 100ms + TRANSITION_DELAY; `start_dependent_deletions` skips the already-DELETING connector, leaving its own pending in place.
6. Run A — issue a ListEnvironmentConnectors (or GetEnvironment) at T_c + 550ms, i.e. after the connector's own due instant but before the environment's, then another after T_c + 700ms. The connector reports modifiedAt == T_c + 500ms (its own due instant).
7. Run B — repeat steps 1-5 but issue NO call until T_c + 700ms, then read the connector. The environment's materialisation runs `finish_dependent_deletions` first and the same connector now reports modifiedAt == T_c + 600ms (the environment's due instant), with its own owed instant discarded.
8. Compare the two runs: the same sequence of writes produces two different Connector$modifiedAt values, contradicting state.rs:2178-2179 ("The stamp written is the instant the deletion was owed at and never the instant of the read, so two reads report one `modifiedAt`").
