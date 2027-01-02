Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: e40f87bab851e92a6cad911eb654bbd688c48bf0

# A reporting call begins flow runs through the settlement chain, contradicting the crate's own "nothing a reader does begins a run" rule

_Filed: 2026-12-27T10:49:46Z_
_Operation: ListDataIntegrationFlowExecutions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e40f87bab851e92a6cad911eb654bbd688c48bf0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states, in two places and in its own integration suite, that only a WRITE begins a data-integration flow run and that a reporting call answers only what has already been recorded. The code breaks that rule for any flow whose target is a DATASET target.

Every handler — including every `@readonly` one — opens with `store.materialize_due_transitions(now)`. That pass calls `settle_due_flow_runs(now)`, which calls `write_settled_run_target(..)` for each run it settles, which for a DATASET target calls `begin_flow_runs_for_dataset_load(..)`, which INSERTS a fresh `DataIntegrationFlowExecutionRecord` for every flow of the instance reading that dataset (and, at the per-instance run cap, EVICTS that instance's oldest run to make room). So a `ListDataIntegrationFlowExecutions` / `GetDataIntegrationFlow` / `GetInstance` call can create runs a client had never seen and drop runs it had already read — the opposite of the invariant the crate asserts.

It is not merely a documentation slip, because nothing else advances the chain for such a flow: `watch_written_flow` aborts the watcher and starts no task when the flow has neither end in Amazon S3 (`src/state/flow_s3_ingestion.rs:268-274`). A dataset→dataset pipeline therefore has NO background task at all, and the only thing that can settle its runs and begin the downstream flow's runs is the next request some caller happens to make. `flow_s3_ingestion.rs`'s claim that "what a reporting call answers is what that task has already recorded" is false twice over: there is no task, and the reporting call itself does the recording.

The crate contradicts itself about this openly: `flow_target_write.rs` documents the chaining as intended ("each run begins the next"), while `flow_s3_ingestion.rs`, `state.rs` and the `flow_executions` suite all state that a read begins nothing and that repeated reads stay identical. Exactly one of the two can hold.

## Evidence

The rule, stated three times in this crate:

* `services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state/flow_s3_ingestion.rs:27-30` —
  "//! Nothing a READER of a flow or of its runs does begins a run: the following runs in a task of
   //! its own, started by the flow write that defined the source and stopped by the delete that
   //! takes the flow away, so what a reporting call answers is what that task has already
   //! recorded."
* `services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:2021-2024` —
  "/// Called at the top of each instance operation — including the reporting ones —
   /// because every transition below was owed at `now` whether or not anybody called:
   /// they are the clock's work, not the reader's. Nothing else about a record changes
   /// here, so repeated reads stay identical once the transitions are done."
* `services/service-com-amazonaws-supplychain-galaxypublicapigateway/tests/all/flow_executions.rs:2208-2212` —
  "/// RULE: a run is begun by a WRITE that points a flow at data this service already holds, so
   /// no REPORTING call begins one: a read of the flow, of its runs, or of the data it reads
   /// leaves the instance's run population exactly as the last write left it, however often a
   /// client polls while it waits — the only thing a read may materialise is the terminal status
   /// the clock already owed a run that had begun."
  with the assertion at `flow_executions.rs:2306-2311` ("a reporting call must begin no run") and `flow_executions.rs:2351-2356` ("a reporting call must leave the run population the write left"). Both rows use a flow whose settlement owes no dataset load any flow reads, so neither exercises the path below.

The code that breaks it, reached from every handler:

* `src/state.rs:2049-2060` — `pub fn materialize_due_transitions(&mut self, now: SystemTime) { ... if self.next_flow_run_settlement.is_some_and(|due| due <= now) { self.settle_due_flow_runs(now); }`
* `src/state.rs:2133-2135` — `for (instance_id, flow_name, source_info, at) in settled { self.write_settled_run_target(&instance_id, &flow_name, source_info.as_ref(), at); }`
* `src/state/flow_target_write.rs:164-171` —
  `if target.target_type == FLOW_ENDPOINT_TYPE_DATASET {`
  `    if let Some(configuration) = target.dataset_target.as_ref() {`
  `        self.begin_flow_runs_for_dataset_load(instance_id, &configuration.dataset_identifier, at);`
* `src/state/flow_dataset_load.rs:112-148` — `pub fn begin_flow_runs_for_dataset_load(...)` ends with `for flow_name in readers { if self.begin_flow_run(instance_id, &flow_name, source_info.clone(), FlowSourceChange::DataWrittenIn, now) { started += 1; } }` — i.e. an INSERT, and `src/state.rs:2941-2946` evicts the instance's oldest run when that insert lands at the cap.

The other side of the crate's own contradiction:

* `src/state/flow_target_write.rs:129-136` — "A DATASET target is LOADED here, which is a change at the data of that dataset and so begins one run of each flow of this instance reading it ... (A flow whose target is its OWN source is a pipeline that feeds itself, exactly as it would be at AWS: each run begins the next, one per [`super::FLOW_EXECUTION_SETTLE_DELAY`], and the per-instance run cap is what keeps the store it grows bounded.)"
* `src/state/flow_s3_ingestion.rs:268-274` — `let reads_objects = store.flow_s3_sources(instance_id, flow_name).is_some_and(|sources| !sources.is_empty()); if !reads_objects && !store.flow_writes_objects(instance_id, flow_name) { store.abort_flow_watcher(instance_id, flow_name); return; }` — so a flow with no S3 end is followed by no task, leaving caller requests as the only driver of the chain.

Test coverage: `tests/all/flow_executions.rs::a_reporting_call_begins_no_run_however_often_a_client_polls_it` pins the rule only for a flow whose target owes no dataset load, and `tests/all/flow_target_write.rs::a_flow_chained_onto_the_dataset_another_flow_writes_runs_when_it_does` (line 487-490) exercises chaining only for a flow that does have an S3 end, so a watcher task exists there. Neither covers the dataset→dataset chain this issue is about.

## Steps to Reproduce

1. CreateInstance, and wait for it to report `Active`.
2. CreateDataLakeNamespace `warehouse` on that instance.
3. CreateDataLakeDataset `warehouse/orders`, `warehouse/staged` and `warehouse/archive` (each with a schema).
4. CreateDataIntegrationFlow `flow-a` with one DATASET source naming the `warehouse/orders` ARN, transformation NONE, and a DATASET target naming the `warehouse/staged` ARN. Note it has no S3 end, so `watch_written_flow` starts no following task.
5. CreateDataIntegrationFlow `flow-b` with one DATASET source naming the `warehouse/staged` ARN, transformation NONE, and a DATASET target naming the `warehouse/archive` ARN. Again no S3 end, so no task.
6. Immediately call ListDataIntegrationFlowExecutions for `flow-b` and note the run population it reports.
7. Make no further call at all for longer than FLOW_EXECUTION_SETTLE_DELAY, then call ListDataIntegrationFlowExecutions for `flow-b` again.
8. Observe that this reporting call itself settled `flow-a`'s run, loaded `warehouse/staged`, and inserted a run of `flow-b` — the listing reports a run that did not exist until the listing was made, contradicting `flow_s3_ingestion.rs:27-30`, `state.rs:2021-2024` and the rule `flow_executions.rs:2208-2212` states.
9. Repeat with enough runs to reach the per-instance run cap and observe that the same reporting call also evicts the instance's oldest run (`state.rs:2941-2946`), so a run a client had already read disappears from a later page.
