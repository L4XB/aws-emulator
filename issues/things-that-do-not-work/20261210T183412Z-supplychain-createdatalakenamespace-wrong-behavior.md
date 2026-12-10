Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: cf846f709941a9661303dd8bdcd567478a778b51

# A namespace/dataset ARN carries the Region of its own create request, so one instance's resources report two different Regions — the opposite of the invariant the store states

_Filed: 2026-12-10T18:34:12Z_
_Operation: CreateDataLakeNamespace | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cf846f709941a9661303dd8bdcd567478a778b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`seed_predefined_namespaces` states the crate's invariant for the ARNs of everything inside one instance: the Region of the instance create "is the one every ARN of that instance's resources carries". But each later create reads the Region of ITS OWN request instead — `CreateDataLakeNamespace` and `CreateDataLakeDataset` both call `crate::state::request_region(ctx)`, whose own doc states the contrary rule ("a resource's ARN names the region the call that created it was signed for") — and `InstanceRecord` persists no Region at all, so the instance's Region is not even recoverable at those sites.

The result is observable on the wire: an instance created with a request signed for `us-east-1` has its two pre-defined namespaces (`asc`, `default`) stamped `arn:aws:scn:us-east-1:...`, while a namespace or dataset created inside that same instance by a request signed for another Region is stamped with that other Region. One instance then reports its resources under two different Regions, which is exactly what the quoted invariant says cannot happen. The two statements in `state.rs` cannot both hold; one of them is wrong and the ARNs follow the per-request one.

## Evidence

The invariant, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:1689-1691 (`seed_predefined_namespaces`, called by the instance create):
```
    /// `region` is the Region the create was addressed to, which is the one every ARN of
    /// that instance's resources carries. Idempotent: a name already held is left as it
    /// stands, so no replay of a create can reset one.
```
The contrary rule the sibling creates follow, state.rs:303-308:
```
/// The region the caller addressed, read from the request's SigV4 credential scope, so a
/// resource's ARN names the region the call that created it was signed for. Falls back to
/// [`DEFAULT_REGION`] for a request with no scope to read.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
```
The sites that break the invariant — src/ops/create_data_lake_namespace.rs:165 and :247-252:
```
        let region = crate::state::request_region(ctx);
...
        let mut record = crate::state::DataLakeNamespaceRecord::new(
            input.instance_id.clone(),
            input.name.clone(),
            &region,
            now,
        );
```
(with `DataLakeNamespaceRecord::new` building the ARN from it, state.rs:488-489: `let arn = namespace_arn(region, &instance_id, &name);`) — and src/ops/create_data_lake_dataset.rs:208 and :307-312:
```
        let region = crate::state::request_region(ctx);
...
            arn: crate::state::dataset_arn(
                &region,
                &input.instance_id,
```
The instance create reads its own request's Region and hands it to the seeding, src/ops/create_instance.rs:178 (`let region = crate::state::request_region(ctx);`) and :282 (`store.seed_predefined_namespaces(&instance_id, &region, now);`), while `InstanceRecord` (state.rs:160-191) declares no Region field, so no later create can consult the instance's.

Test coverage: tests/all/data_lake_namespaces.rs and data_lake_datasets.rs exercise ARNs only with every request signed for the one Region the harness uses (`REGION`), so nothing pins the cross-Region case either way.

## Steps to Reproduce

1. POST /api/instance with the request signed for `us-east-1`; poll GET /api/instance/{instanceId} until `state` is `Active`.
2. GET /api/datalake/instance/{instanceId}/namespaces/default (still signed for `us-east-1`) — `namespace.arn` is `arn:aws:scn:us-east-1:<account>:instance/{instanceId}/namespaces/default`.
3. PUT /api/datalake/instance/{instanceId}/namespaces/orders with the request signed for `eu-west-1` — 200, and `namespace.arn` is `arn:aws:scn:eu-west-1:<account>:instance/{instanceId}/namespaces/orders`.
4. GET both namespaces again: the same instance now reports one resource under `us-east-1` and another under `eu-west-1`, although the store states the instance-create Region "is the one every ARN of that instance's resources carries".
5. The same holds for PUT .../namespaces/orders/datasets/lines signed for a third Region: the dataset ARN carries that Region.
