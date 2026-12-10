Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: a40d0d14a83021f9ea55ac38122b25048f247ec1

# The three per-dataset routes skip the namespace-existence lookup their siblings apply, so a dataset addressed to a namespace the data lake does not hold answers the dataset sentence instead of the crate's single namespace not-found sentence

_Filed: 2026-12-10T14:57:03Z_
_Operation: GetDataLakeDataset | Class: error-response_

> _Note: this issue was identified against the code base at commit `a40d0d14a83021f9ea55ac38122b25048f247ec1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateDataLakeDataset` and `ListDataLakeDatasets` resolve the addressed NAMESPACE against the store before they touch the dataset, and refuse a namespace the instance's data lake does not hold with `crate::state::namespace_not_found_message` ("Namespace <name> not exist"). The create handler states that rule for the whole crate: `namespace_not_found_message` is "the crate's single sentence for this condition, so every operation addressed to a namespace the data lake does not hold answers the same body".

`GetDataLakeDataset`, `UpdateDataLakeDataset` and `DeleteDataLakeDataset` do not do that lookup at all. After the gateway's instance authorization and the name-label constraints, each goes straight to the `(instanceId, namespace, name)` dataset key and, finding nothing, answers `dataset_not_found_message(name, namespace)` — "Dataset <name> not exist in namespace <namespace>". So one data lake answers two different bodies for one condition: `GET /api/datalake/instance/{id}/namespaces/shipments/datasets` reports "Namespace shipments not exist" while `GET .../namespaces/shipments/datasets/lines` reports "Dataset lines not exist in namespace shipments" for the very same absent namespace, and a caller that mistypes the namespace on a dataset read is told the dataset is missing rather than the namespace.

The sentence those three routes answer also has a narrower recorded source than the condition they answer it for: `dataset_not_found_message`'s doc states its SOURCE is "the recorded wire response of such a read" — a dataset read inside a namespace the lake holds — not a read addressed to a namespace that does not exist.

The root cause is one skipped lookup (`store.namespace(instance_id, namespace)`), which the crate already has and two of the five dataset routes already call; the same omission produces the same divergence on all three per-dataset routes.

## Evidence

The rule the crate states for the whole family, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/create_data_lake_dataset.rs:252-269:
```
        // A namespace exists either because the instance comes with it
        // ([`crate::state::PREDEFINED_NAMESPACES`]) or because a caller created it; the
        // store holds both, so ONE lookup decides whether this instance's data lake has the
        // namespace the dataset is addressed to, and anything else names none. The refusal
        // is worded by [`crate::state::namespace_not_found_message`], the crate's single
        // sentence for this condition, so every operation addressed to a namespace the data
        // lake does not hold answers the same body.
        if store
            .namespace(&input.instance_id, &input.namespace)
            .is_none()
        {
            return Err(CreateDataLakeDatasetErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(crate::state::namespace_not_found_message(&input.namespace)),
                },
            )
            .into());
        }
```

The sibling listing applying the same lookup, src/ops/list_data_lake_datasets.rs:234-250:
```
        // A namespace exists either because the instance comes with it
        // ([`crate::state::PREDEFINED_NAMESPACES`]) or because a caller created it; the
        // store holds both, so ONE lookup decides whether this data lake has the namespace
        // addressed. A listing addressed to anything else names no namespace of this data
        // lake, so it is the not-found this operation models rather than an empty page of a
        // namespace that does not exist.
        if store
            .namespace(&input.instance_id, &input.namespace)
            .is_none()
        { ... namespace_not_found_message(&input.namespace) ... }
```

The three routes that skip it — no `store.namespace(...)` call anywhere in the handler:

src/ops/get_data_lake_dataset.rs:216-230:
```
        let key = crate::state::dataset_key(&input.instance_id, &input.namespace, &input.name);
        match store.datasets.get(&key) {
            Some(record) => Ok(GetDataLakeDatasetOutput { dataset: record.to_wire() }),
            None => Err(GetDataLakeDatasetErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(crate::state::dataset_not_found_message(
                        &input.name,
                        &input.namespace,
                    )),
                },
            )
            .into()),
        }
```
src/ops/update_data_lake_dataset.rs:222-236:
```
        // The triple names the dataset, so a triple this data lake holds no dataset under
        // names no dataset at all ...
        let key = crate::state::dataset_key(&input.instance_id, &input.namespace, &input.name);
        let Some(record) = store.datasets.get_mut(&key) else {
            return Err(UpdateDataLakeDatasetErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(crate::state::dataset_not_found_message(
                        &input.name,
                        &input.namespace,
                    )),
```
src/ops/delete_data_lake_dataset.rs:228-239:
```
        let key = crate::state::dataset_key(&input.instance_id, &input.namespace, &input.name);
        if store.datasets.remove(&key).is_none() {
            return Err(DeleteDataLakeDatasetErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(crate::state::dataset_not_found_message(
                        &input.name,
                        &input.namespace,
                    )),
```

The two sentences, and the narrower source of the one those three answer, src/state.rs:343-356:
```
/// How a namespace operation refuses a name this instance's data lake does not hold
/// (`ResourceNotFoundException`, HTTP 404).
/// ... Stated once, here, so the namespace operations cannot drift into
/// several sentences for one refusal.
pub fn namespace_not_found_message(name: &str) -> String {
    format!("Namespace {name} not exist")
}
```
and src/state.rs:584-596:
```
/// How a dataset operation refuses a dataset this instance's data lake does not hold
/// (`ResourceNotFoundException`, HTTP 404).
///
/// Its SOURCE is the recorded wire response of such a read. The FIXED text is
/// "Dataset " and " not exist in namespace " ...
pub fn dataset_not_found_message(name: &str, namespace: &str) -> String {
```

The one lookup all five routes could share, src/state.rs:1663-1672:
```
    /// The ONE resolution of a namespace a request addresses, so every operation resolves
    /// one the same way ...
    pub fn namespace(&self, instance_id: &str, name: &str) -> Option<&DataLakeNamespaceRecord> {
        self.namespaces.get(&namespace_key(instance_id, name))
    }
```

Test coverage: the absent-namespace suite exercises only the two routes that DO the lookup — tests/all/data_lake_dataset_refusal_wording.rs:814-833 builds `namespace_decided_dataset_routes` from `CreateDataLakeDataset` and `ListDataLakeDatasets` only, and :835-839 states the rule as "a call addressed to a namespace the instance's data lake does not hold is refused ... ONE sentence ... whichever operation of this service was called". The per-dataset suite at tests/all/data_lake_dataset_refusal_wording.rs:740-777 and tests/all/data_lake_dataset_refusal_wording.rs:1184-1208 exercises Get/Update/Delete only at an absent DATASET inside the EXISTING `default` namespace (`let expected = format!("Dataset {absent} not exist in namespace default");`). tests/all/data_lake_datasets.rs:1601-1651 deletes the dataset, then the namespace, and re-reads the NAMESPACE (not the dataset). So no test pins what Get/Update/Delete answer for a namespace the data lake does not hold, and the behaviour reported here is unpinned.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. GET /api/datalake/instance/{instanceId}/namespaces/shipments/datasets — 404 ResourceNotFoundException "Namespace shipments not exist" (the namespace was never created).
3. PUT /api/datalake/instance/{instanceId}/namespaces/shipments/datasets/lines with {"schema":{...}} — 404 ResourceNotFoundException "Namespace shipments not exist" (the create applies the same lookup).
4. GET /api/datalake/instance/{instanceId}/namespaces/shipments/datasets/lines — 404 ResourceNotFoundException "Dataset lines not exist in namespace shipments", i.e. a different body for the same condition the two calls above named the namespace for.
5. PATCH /api/datalake/instance/{instanceId}/namespaces/shipments/datasets/lines with {"description":"x"} and DELETE the same path — both answer "Dataset lines not exist in namespace shipments" as well, so three of the five dataset routes contradict the create handler's statement that "every operation addressed to a namespace the data lake does not hold answers the same body".
