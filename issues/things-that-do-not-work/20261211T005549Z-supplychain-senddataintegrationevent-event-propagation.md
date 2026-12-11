Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 1119fa87de5080a8b8c1606cc39fdf2a4a1aeb21

# A dataset load recorded SUCCEEDED by SendDataIntegrationEvent starts no flow run, although the crate states a customer flow runs "when the data at its source changes" and already owns the only producer of a run

_Filed: 2026-12-11T00:55:49Z_
_Operation: SendDataIntegrationEvent | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `1119fa87de5080a8b8c1606cc39fdf2a4a1aeb21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendDataIntegrationEvent` with `eventType = scn.data.dataset` resolves the request's `datasetTarget.datasetIdentifier` against the addressed instance's data lake and records an event whose `datasetTargetDetails.datasetLoadExecution.status` is `SUCCEEDED` — i.e. it reports to the caller that the event's records were loaded into that data-lake dataset. It then inserts the event and returns, and that is all it does with the store.

The crate states, in its own words, that a flow a caller created carries `triggerType = SOURCE_CHANGE` and "the flow runs when the data at its source changes" (src/state.rs:962-966), and it owns the one and only producer of a flow run, `start_due_flow_runs` (src/state.rs:2111-2122). That helper has exactly TWO callers in the whole crate — `CreateDataIntegrationFlow` (src/ops/create_data_integration_flow.rs:290) and `UpdateDataIntegrationFlow` (src/ops/update_data_integration_flow.rs:260) — so the only "source change" this emulator ever recognises for a DATASET source is the flow WRITE that first pointed the flow at the dataset. A later load into the very same dataset, which is the one thing in this whole API that changes the data at a DATASET source, calls nothing: `SendDataIntegrationEvent` never reaches `start_due_flow_runs`.

The consequence is a store that contradicts the report it just made. A client that (1) creates a dataset, (2) creates a flow whose DATASET source is that dataset — which gets its single run at the write, over an EMPTY dataset — and then (3) sends twenty `scn.data.dataset` events into that dataset, each answered 200 with a `SUCCEEDED` load, polls `ListDataIntegrationFlowExecutions` forever and sees exactly the one run begun at step 2 and never another. The load the send reported as succeeded is therefore never propagated to the pipeline that is defined to consume it; the flow's `triggerType` the read publishes (`SOURCE_CHANGE`) describes a trigger the send cannot pull.

The suppression is doubled by `flow_has_run_over` (src/state.rs:2149-2151), which skips any source the flow already holds a run over — so even if the send did call the helper today it would be a no-op for a source the flow write already ran once. The two halves belong together: the write-time run and the load-time run are the same rule ("a change at the source begins a run"), and only the write half is wired.

This is the DATASET-source counterpart of the already-open S3-source gap (20261210T183412Z-supplychain-createdataintegrationflow-event-propagation), which reports that an S3 object put under the configured prefix produces no run. That issue covers the `sourceType = S3` branch of `flow_source_run_info`, which returns `None` and has no observer at all; this one is about the `DATASET` branch, which IS wired for the flow writes and is not reached from the one in-service operation that changes a dataset's data.

## Evidence

The crate's statement of what makes a customer flow run, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:959-966:
```
/// How a flow a caller created is triggered: the `triggerType` of the `triggerOptions`
/// member of the flow reads.
///
/// RECORDED behaviour, not modelled: the recorded flow read reports SOURCE_CHANGE beside a
/// null schedule — the flow runs when the data at its source changes. Neither flow write
/// carries a trigger member, so this is the trigger every flow a caller creates has, and it
/// is seeded onto the record for the same reason as [`FLOW_MANAGED_BY_CUSTOMER`].
pub const FLOW_TRIGGER_TYPE_SOURCE_CHANGE: &str = "SOURCE_CHANGE";
```

The one producer of a run, and the only two moments it recognises, src/state.rs:2111-2122:
```
    /// Begin the runs flow `flow_name` of `instance_id` is owed at `now`, and report how
    /// many began.
    ///
    /// A flow a caller creates is triggered by a change at its source
    /// ([`FLOW_TRIGGER_TYPE_SOURCE_CHANGE`]) and the model binds no operation that starts a
    /// run, so this is the only producer of one: a flow that comes to READ a data-lake
    /// dataset — at the create that defined it over that dataset, or at the update that
    /// pointed it there — reads the data that dataset already holds, which is the first
    /// source change the flow sees, so one run begins over each such source
    /// ([`Self::flow_source_run_info`] decides which sources those are).
```

Its complete caller set — a repo-wide grep for `start_due_flow_runs` under `src/` returns the definition plus two call sites and nothing else:
```
src/state.rs:2130:     pub fn start_due_flow_runs(
src/ops/update_data_integration_flow.rs:260:         store.start_due_flow_runs(&instance_id, &name, now);
src/ops/create_data_integration_flow.rs:290:         store.start_due_flow_runs(&output.instance_id, &output.name, now);
```

The send that changes the data at a DATASET source and calls none of it, src/ops/send_data_integration_event.rs:276-311 (the load it reports SUCCEEDED):
```
        // The EVENT TYPE decides how the event is recorded, the target member belonging to
        // one of them: an event of the type that names its own target dataset is recorded
        // against THAT dataset, so a target the instance's data lake does not hold names
        // nothing to load into and the event is not recorded at all.
...
                Some(DataIntegrationEventDatasetTargetDetails {
                    dataset_identifier: Some(target.dataset_identifier),
                    operation_type: target.operation_type,
                    dataset_load_execution: DataIntegrationEventDatasetLoadExecutionDetails {
                        status: crate::state::DATASET_LOAD_STATUS_SUCCEEDED.to_string(),
```
and the whole of what it writes, src/ops/send_data_integration_event.rs:362-371:
```
        let key = crate::state::data_integration_event_key(&input.instance_id, &event_id);
        store.events.insert(key.clone(), record);
        if let Some(token) = input.client_token {
            store.event_idempotency.insert(
                crate::state::event_idempotency_key(&input.instance_id, &token),
                key,
            );
        }

        Ok(SendDataIntegrationEventOutput { event_id })
```
No `start_due_flow_runs`, and no other write to `store.flow_executions`.

The second suppressor, src/state.rs:2146-2151:
```
        for source_info in sources {
            // Checked inside the loop, so two sources naming one dataset are one source
            // change and get one run, exactly as a re-stated definition does.
            if self.flow_has_run_over(instance_id, flow_name, &source_info) {
                continue;
            }
```

Test coverage: tests/all/flow_executions.rs:1541-1546 pins ONLY the write moment — "RULE: a flow a caller writes is triggered by a change at its source, and the data a data-lake dataset ALREADY holds is the first such change — so the write begins exactly one run over each distinct dataset … the flow comes to read" — and nothing after it. The two `SendDataIntegrationEvent` suites (tests/all/data_integration_event_send.rs, tests/all/data_integration_event_sends.rs) contain no reference to `executions`/`flow_execution` at all (a grep for `executions|flow_execution|SOURCE_CHANGE` across tests/ matches neither file), so no test observes a flow's runs after a dataset load.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. PUT /api/datalake/instance/{instanceId}/namespaces/orders with {"description":"custom"} — 200.
3. PUT /api/datalake/instance/{instanceId}/namespaces/orders/datasets/lines with a `schema` — 200; note the returned `dataset.arn`.
4. PUT /api/data-integration/instance/{instanceId}/data-integration-flows/orders-flow with sources = [{"sourceType":"DATASET","sourceName":"lines","datasetSource":{"datasetIdentifier":"<that arn>"}}], a SQL transformation and an S3 target — 200.
5. GET /api-data/data-integration/instance/{instanceId}/data-integration-flows/orders-flow/executions — 200 with exactly ONE run (the one the write begins, over a dataset holding nothing).
6. GET /api/data-integration/instance/{instanceId}/data-integration-flows/orders-flow — the read publishes `triggerOptions.triggerType = SOURCE_CHANGE`, i.e. "the flow runs when the data at its source changes".
7. POST /api-data/data-integration/instance/{instanceId}/data-integration-events with {"eventType":"scn.data.dataset","eventGroupId":"g1","data":"[{\"id\":1},{\"id\":2}]","datasetTarget":{"datasetIdentifier":"<that arn>","operationType":"APPEND"}} — 200 with an `eventId`.
8. GET /api-data/data-integration/instance/{instanceId}/data-integration-events/{eventId} — the event reports `datasetTargetDetails.datasetLoadExecution.status = SUCCEEDED`, i.e. the service says the records were loaded into the dataset the flow reads.
9. Repeat step 7 any number of times, then GET /api-data/data-integration/instance/{instanceId}/data-integration-flows/orders-flow/executions again and keep polling — the listing still carries the SAME single run from step 5 forever: no load ever begins a run, so the SUCCEEDED load the service reported is never propagated to the flow defined to consume it.
