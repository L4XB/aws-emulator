Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: cf846f709941a9661303dd8bdcd567478a778b51

# An S3-sourced flow never produces a flow execution: nothing observes the S3 prefix the model documents as the ingestion trigger, and the crate's own S3-run projection is unreachable

_Filed: 2026-12-10T18:34:12Z_
_Operation: CreateDataIntegrationFlow | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `cf846f709941a9661303dd8bdcd567478a778b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A data-integration flow in this crate gets runs from exactly one place: `start_due_flow_runs`, which the crate documents as "the only producer of one" and which is reached only from the two flow WRITES (`CreateDataIntegrationFlow` and `UpdateDataIntegrationFlow`). That producer asks `flow_source_run_info` which sources are owed a run, and that helper returns `None` for every source whose `sourceType` is not `DATASET` — so a source of type `S3` can never produce a run, at the write or ever after.

The model documents the trigger for an S3 source explicitly: putting files under `s3://<bucketName>/<prefix>/` is what triggers data ingestion. The crate quotes that very sentence and concludes "an S3 source has no run until then" — but nothing in this crate (or any hook into the S3 emulator) ever observes such a put, so "then" never arrives. A client that creates a flow with `sourceType: S3`, puts an object under the configured bucket/prefix, and then polls `ListDataIntegrationFlowExecutions` or `GetDataIntegrationFlowExecution` gets an empty page forever, while a DATASET-sourced flow gets its run at the write.

The crate already carries the whole REPORTING half of an S3 run and it is dead code: `DataIntegrationFlowExecutionSourceInfo::s3_source` can only ever be `None` (the one arm of `flow_source_run_info` that returns a value hard-codes `s3_source: None`, and no other site constructs a run), so `DataIntegrationFlowExecutionRecord::s3_source_locations()` — which formats `s3://<bucket>/<key>` for "the S3 object this run read" — is unreachable and every run this emulator can produce reports `arguments.s3SourceLocations: []`. One branch of a two-branch helper is wired and the other is not.

## Evidence

The model's own trigger sentence, `smithy_query(query="shape", shape="DataIntegrationFlowS3SourceConfiguration")`, member `prefix`:
```
"doc": "<p>The prefix of the S3 source objects. To trigger data ingestion, S3 files need to be put under <code>s3://<i>bucketName</i>/<i>prefix</i>/</code>.</p>"
```

The crate quoting that sentence and admitting the gap, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:2064-2069:
```
    /// An S3 source is different in KIND, not merely unresolved: a run over it reports the
    /// OBJECT it read (`DataIntegrationFlowS3Source` requires a `key`, "The S3 object key of
    /// the S3 source", where the flow's own configuration carries only a bucket and a
    /// prefix), and such an object exists only once one has been put under that prefix —
    /// which is what the `prefix` member documents as the trigger for ingestion — so an S3
    /// source has no run until then.
```
and the code under it, state.rs:2075-2082 — every non-DATASET source is dropped, and the one arm that does return a run hard-codes `s3_source: None`:
```
        if source.source_type != FLOW_ENDPOINT_TYPE_DATASET {
            return None;
        }
...
        Some(DataIntegrationFlowExecutionSourceInfo {
            source_type: FLOW_ENDPOINT_TYPE_DATASET.to_string(),
            s3_source: None,
```

That this helper is the whole supply of runs, state.rs:2114-2120:
```
    /// A flow a caller creates is triggered by a change at its source
    /// ([`FLOW_TRIGGER_TYPE_SOURCE_CHANGE`]) and the model binds no operation that starts a
    /// run, so this is the only producer of one: a flow that comes to READ a data-lake
    /// dataset — at the create that defined it over that dataset, or at the update that
    /// pointed it there — reads the data that dataset already holds, which is the first
    /// source change the flow sees, so one run begins over each such source
    /// ([`Self::flow_source_run_info`] decides which sources those are).
```
and its only two callers: src/ops/create_data_integration_flow.rs:290 `store.start_due_flow_runs(&output.instance_id, &output.name, now);` and src/ops/update_data_integration_flow.rs:260 `store.start_due_flow_runs(&instance_id, &name, now);`. A repo-wide grep for `s3_source|S3|bucket` under `src/` finds no other producer and no S3 hook at all — only the constants, the type definitions and this projection.

The unreachable projection, state.rs:1365-1378:
```
    /// The S3 objects this run read, each as an `s3://<bucket>/<key>` URI — the locations
    /// the reported `arguments` carries
...
    fn s3_source_locations(&self) -> Vec<String> {
        self.source_info
            .as_ref()
            .and_then(|info| info.s3_source.as_ref())
            .map(|source| vec![format!("s3://{}/{}", source.bucket_name, source.key)])
            .unwrap_or_default()
    }
```

Test coverage: tests/all/flow_executions.rs:1541-1546 pins only the WRITE moment, and its stated reason is exactly the one this issue reports as never resolving — "A source this service holds no data at — an S3 prefix, whose run would have to report an object key no object has yet produced ... has no run" — with the row `("an S3 source alone", vec![s3_flow_source("landing")], vec![])` at :1585 asserting no run at the write. tests/all/flow_executions.rs:390-444 asserts the S3-sourced wire shape only from a record the test INSERTS into the store directly (`s3_source: Some(DataIntegrationFlowS3Source { .. })`, :412-413), which is the state no request path can reach. No test puts an S3 object and then reads the flow's runs.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. PUT /api/data-integration/instance/{instanceId}/data-integration-flows/orders-s3 with sources = [{"sourceType":"S3","sourceName":"landing","s3Source":{"bucketName":"supply-landing","prefix":"orders/"}}], a SQL transformation and an S3 target — 200.
3. GET /api-data/data-integration/instance/{instanceId}/data-integration-flows/orders-s3/executions — 200 with `flowExecutions: []` (expected at this point: no object has been put yet).
4. Create the bucket `supply-landing` in the S3 emulator and PUT an object at key `orders/2026-01-01.csv`, which the model's `prefix` member names as the trigger for data ingestion.
5. GET /api-data/data-integration/instance/{instanceId}/data-integration-flows/orders-s3/executions again, and keep polling — the page stays `flowExecutions: []` forever: no run is ever begun, so `arguments.s3SourceLocations` never reports the object and `GetDataIntegrationFlowExecution` has no run to read.
6. For contrast, create a dataset and a second flow whose source is that dataset: its run exists on the very first listing, which is the branch of `flow_source_run_info` that is wired.
