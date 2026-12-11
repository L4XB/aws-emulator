Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 61a516ad03234c457481ba05cf2f0bb52be26c95

# SendDataIntegrationEvent accepts UPSERT/DELETE dataset loads into a dataset with no primary keys, which the model says are not allowed

_Filed: 2026-12-08T14:30:39Z_
_Operation: SendDataIntegrationEvent | Class: validation_

> _Note: this issue was identified against the code base at commit `61a516ad03234c457481ba05cf2f0bb52be26c95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents the three values of `DataIntegrationEventDatasetOperationType` and states, for two of them, that an event is refused when the target dataset has no primary keys configured. The handler resolves the target dataset record (so it holds that dataset's schema, `primary_keys` included) but checks only that the dataset EXISTS: it then records the event and reports the load as `SUCCEEDED` with whatever `operationType` the request carried. A `scn.data.dataset` send carrying `operationType: UPSERT` (or `DELETE`) against a dataset whose schema declares no `primaryKeys` is therefore answered 200 with an `eventId`, and `GetDataIntegrationEvent`/`ListDataIntegrationEvents` report `datasetTargetDetails.operationType = UPSERT` with `datasetLoadExecution.status = SUCCEEDED` — a load the model says is not allowed is claimed to have succeeded.

This is a different gap from the already-fixed cross-instance `datasetTarget` issue (20261205T022924Z-supplychain-senddataintegrationevent-validation), which only taught the handler to resolve the identifier against the ADDRESSED instance's data lake; the resolved dataset's schema is still never consulted.

## Evidence

Smithy model — `smithy_query(query="doc", shape="DataIntegrationEventDatasetTargetDetails", member="operationType")`:
  "<b>UPSERT</b> - Modify existing records in the dataset with primary key configured, events for datasets without primary keys are not allowed."
  "<b>DELETE</b> - Remove existing records in the dataset with primary key configured, events for datasets without primary keys are not allowed."
(The enum is `DataIntegrationEventDatasetOperationType` = [APPEND, UPSERT, DELETE], the shape the request's `datasetTarget.operationType` targets.)

Handler — services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/send_data_integration_event.rs:287-311 — the only judgement made about the resolved dataset is its existence:
```
            (true, Some(target)) => {
                if store
                    .instance_dataset(&input.instance_id, &target.dataset_identifier)
                    .is_none()
                { ... ResourceNotFoundException ... }
                Some(DataIntegrationEventDatasetTargetDetails {
                    dataset_identifier: Some(target.dataset_identifier),
                    operation_type: target.operation_type,
                    dataset_load_execution: DataIntegrationEventDatasetLoadExecutionDetails {
                        status: crate::state::DATASET_LOAD_STATUS_SUCCEEDED.to_string(),
```
The primary keys are right there on the record the handler just resolved: state.rs:655 `pub schema: DataLakeDatasetSchema,` and src/ops/types/shared_types.rs:229 `pub primary_keys: Option<Vec<DataLakeDatasetPrimaryKeyField>>,`.

Test coverage (pins the current acceptance, with no reason stated about primary keys): tests/all/data_integration_event_send.rs:430-445 sends
```
            case: "several records, pre-defined namespace, UPSERT, stamped",
            ... operation_type: "UPSERT",
...
            case: "one record, the other pre-defined namespace, DELETE, stamped",
            ... operation_type: "DELETE",
```
against datasets created by `given_dataset` (same file, lines 169-174), whose schema carries no `primaryKeys`:
```
                    "schema": {
                        "name": "SimSchema",
                        "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
                    }
```
and asserts `status, 200` (line 488). The test's own RULE line (line 407) is only "once the target resolves, the send records the event and answers with its `eventId`" — it states no reason for allowing UPSERT/DELETE without primary keys.

## Steps to Reproduce

1. POST /api/instance to create an instance; poll GET /api/instance/{instanceId} until `state` is `Active`.
2. PUT /api/datalake/instance/{instanceId}/namespaces/default/datasets/lines with body {"schema":{"name":"SimSchema","fields":[{"name":"id","type":"STRING","isRequired":true}]}} — note the schema declares no `primaryKeys`. Keep the `dataset.arn` the create reports.
3. POST /api-data/data-integration/instance/{instanceId}/data-integration-events with body {"eventType":"scn.data.dataset","eventGroupId":"g1","data":"{\"id\":\"1\"}","datasetTarget":{"datasetIdentifier":"<that arn>","operationType":"UPSERT"}}.
4. Observe HTTP 200 with an `eventId`, although the model states "events for datasets without primary keys are not allowed" for UPSERT.
5. GET /api-data/data-integration/instance/{instanceId}/data-integration-events/{eventId} and observe `event.datasetTargetDetails.operationType == "UPSERT"` with `datasetLoadExecution.status == "SUCCEEDED"`.
6. Repeat step 3 with "operationType":"DELETE" and observe the same 200/SUCCEEDED.
