Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 0eacd9234c9fdde7e1a8056a64190935ccf138e7

# An entity-type send reports a SUCCEEDED APPEND into "the dataset the service keeps for that type", but this crate never creates that dataset and never consults the store for it

_Filed: 2026-12-09T17:21:15Z_
_Operation: SendDataIntegrationEvent | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0eacd9234c9fdde7e1a8056a64190935ccf138e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

For `eventType = scn.data.dataset` the handler resolves the target dataset against the addressed instance's data lake and refuses the send 404 when the lake holds no such dataset. For every OTHER (entity) event type it takes the `_` arm and returns `crate::state::entity_event_dataset_load()` — a hardcoded value (`operationType = APPEND`, `datasetLoadExecution.status = SUCCEEDED`, no failure message) that is computed from nothing: no instance, no namespace and no dataset is looked at, and the store is never asked whether the entity dataset exists.

The doc on that helper states the rule it claims to implement: the event "is loaded into the data-lake dataset the service keeps for that type". This crate keeps no such dataset. `seed_predefined_namespaces` — the only thing an instance "comes with" — inserts NAMESPACE records only (`asc`, `default`), and `CreateDataLakeDataset` is, by its own comment, "the only operation that adds one [dataset]". So the service answers both that a `scn.data.inboundorder` send was loaded (SUCCEEDED) into the `inbound_order` dataset it keeps, and — through `GetDataLakeDataset`/`ListDataLakeDatasets` on the same instance's `asc` namespace — that no `inbound_order` dataset exists at all. The load the event read reports is unfalsifiable and unbacked by state: it is identical for a brand-new instance, for one whose `asc` namespace is empty, and whatever the payload carried.

## Evidence

The hardcoded arm, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/send_data_integration_event.rs:313-317:
```
            // Every other type is loaded into the dataset the service keeps for it, which no
            // client addresses, so the load is reported without naming one. The pair above
            // has already been settled, so neither mismatched pairing reaches this arm.
            _ => Some(crate::state::entity_event_dataset_load()),
        };
```
beside the sibling arm that DOES compute from state, send_data_integration_event.rs:288-302: `if store.instance_dataset(&input.instance_id, &target.dataset_identifier).is_none() { return Err(... ResourceNotFoundException { message: Some(crate::state::dataset_target_not_valid_message(...)) } ...) }`.

The rule the helper's own doc states, src/state.rs:821-829:
```
/// The load an accepted event of an ENTITY type drives, as the event reads report it.
///
/// Every event type beside [`DATA_INTEGRATION_EVENT_TYPE_DATASET`] is loaded into the
/// data-lake dataset the service keeps for that type — each type's own documentation says
/// which ("scn.data.supplyplan - Send data to supply_plan dataset", and one such line per
/// type) — so the event the send records reports THAT load
```
and the constant body it returns, src/state.rs:837-847 — `dataset_identifier: None, operation_type: APPEND, dataset_load_execution: { status: SUCCEEDED, message: None }` — reached with no argument at all, so nothing of the request or the store can change it.

The code that breaks that rule: src/state.rs:1692-1710 (`seed_predefined_namespaces`) inserts only `DataLakeNamespaceRecord`s for `PREDEFINED_NAMESPACES` (state.rs:550: `pub const PREDEFINED_NAMESPACES: [&str; 2] = [SERVICE_DATASET_NAMESPACE, "default"];`), and src/ops/create_data_lake_dataset.rs:287-289 states the complement: "The store holds its datasets for the life of the process and this is the only operation that adds one". No path in the crate inserts a dataset for an entity event type, so the dataset the send says it loaded into is observable nowhere: src/ops/get_data_lake_dataset.rs:217-229 answers `ResourceNotFoundException` with `dataset_not_found_message` ("Dataset inbound_order not exist in namespace asc", state.rs:594-596).

The model names the dataset for each entity type, so which dataset is meant is not in doubt — `SendDataIntegrationEventRequest$eventType` (smithy_query query="doc"): "<b>scn.data.inboundorder</b> - Send data to ... inbound_order ... dataset", "<b>scn.data.supplyplan</b> - Send data to ... supply_plan ... dataset", and one such line for each of the 15 non-dataset types.

Test coverage: tests/all/data_integration_event_send.rs:581-586 pins today's response for every entity type with that same reason — "an event type that names no target of its own is loaded into the dataset the service keeps for that type" — and asserts only APPEND + SUCCEEDED (lines 641-651). No test checks that the data lake holds the dataset that reason names, which is the half the crate never implements. (Distinct from the FIXED issue 20261204T203323Z-supplychain-senddataintegrationevent-wrong-behavior, which was about keying this branch on `eventType` instead of on `datasetTarget`'s presence; that keying is retained here.)

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. POST /api-data/data-integration/instance/{instanceId}/data-integration-events with {"eventType":"scn.data.inboundorder","eventGroupId":"g1","data":"{\"id\":1}"} — 200 with an `eventId`.
3. GET /api-data/data-integration/instance/{instanceId}/data-integration-events/{eventId} — the event reports `datasetTargetDetails.operationType = APPEND` and `datasetTargetDetails.datasetLoadExecution.status = SUCCEEDED`, i.e. a load into the `inbound_order` dataset the crate says the service keeps.
4. GET /api/datalake/instance/{instanceId}/namespaces/asc/datasets/inbound_order — 404 ResourceNotFoundException "Dataset inbound_order not exist in namespace asc".
5. GET /api/datalake/instance/{instanceId}/namespaces/asc/datasets — an empty `datasets` page: no dataset of any entity type exists, yet every entity send reports a SUCCEEDED load into one.
6. Repeat step 2 for any other entity type (e.g. scn.data.supplyplan): the reported load is byte-identical, confirming it is a constant rather than a projection of stored state.
