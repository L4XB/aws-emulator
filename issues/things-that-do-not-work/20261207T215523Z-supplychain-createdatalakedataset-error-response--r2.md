Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 927d621a43a18a53fd5b58e96c8e9cf490180e46

# CreateDataLakeDataset applies its own schema rule before the gateway instance authorization, so an unknown instanceId answers 400 about `schema` instead of 403

_Filed: 2026-12-07T21:55:23Z_
_Operation: CreateDataLakeDataset | Class: error-response_

> _Note: this issue was identified against the code base at commit `927d621a43a18a53fd5b58e96c8e9cf490180e46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one order for every instance-scoped call: the modelled member constraints (applied by the boundary walk before any handler), THEN the instance authorization, THEN anything the handler itself judges about the request. `CreateDataLakeDataset` breaks it: the handler's own non-modelled rule — `schema` must be present, a rule the model does not express (`schema` is an optional member) and which therefore never reaches the boundary walk — is evaluated at the very top of `handle`, before the state lock is even taken and before `instance_refusal` is asked. A create addressed to a well-formed `instanceId` that names no instance of this account, whose body carries no `schema`, is therefore answered 400 `ValidationException` "Schema is required to create a dataset." instead of the 403 `AccessDeniedException` the gateway owes it — and the caller is told about a member of a request that could not have been served either way, which is exactly what the ordering rule exists to prevent.

Every sibling handler puts its own non-modelled rule AFTER the authorization step: `CreateDataLakeNamespace` asks `instance_refusal` first and only then applies the reserved-prefix rule; `CreateDataIntegrationFlow` asks `instance_refusal` first and only then applies `flow_configuration_problem`. (This is a different defect from the already-fixed CreateDataLakeDataset wording issue, which was about which sentence the unknown-namespace refusal carries; here the defect is that the 403 never happens at all for a schemaless body.)

## Evidence

The order the crate states — services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/instance_authorization.rs:14-22:
```
//! 2. the addressed INSTANCE is authorized, and an `instanceId` that names no instance of
//!    the calling account is `AccessDeniedException` (HTTP 403) carrying the one sentence
//!    this service states for that refusal
//!    ([`crate::state::instance_authorization_failure_message`]);
//! 3. only INSIDE an authorized instance is a resource NAME held to its own constraint. A
//!    name addresses a resource WITHIN the instance, so it is only meaningful once the
//!    instance is — which is why a caller naming no instance of its account is told that,
//!    and not told to correct a resource name in a request that could not have been served
//!    either way.
```
The handler that breaks it — services/.../src/ops/create_data_lake_dataset.rs:197-226 (the schema rule runs first; the lock is taken at :210 and the authorization asked at :217):
```
        // A dataset's schema is what gives its records a shape and it is a required
        // member of the stored resource, so a create that carries none is a bad request.
        let Some(schema) = input.schema else {
            return Err(CreateDataLakeDatasetErrorModeled::ValidationException(
                ValidationException {
                    message: Some(SCHEMA_REQUIRED_MESSAGE.to_string()),
...
        // Same gateway rule as every instance-scoped call, asked through the module that
        // states it: an `instanceId` naming no instance of this account is refused by the
        // authorization step, before the addressed namespace and dataset are looked up at
        // all — so nothing is created under an instance that does not exist.
        if let Some(message) =
            crate::service::instance_authorization::instance_refusal(&store, &input.instance_id)
```
The rule is not a modelled one, so the boundary cannot have applied it — services/.../src/ops/create_data_lake_dataset.rs:141-148:
```
/// The sentence `ValidationException` (HTTP 400) carries for a create that named no
/// `schema`.
///
/// Its SOURCE is the `schema` member's own documentation ...
pub const SCHEMA_REQUIRED_MESSAGE: &str = "Schema is required to create a dataset.";
```
The siblings that keep the order — services/.../src/ops/create_data_lake_namespace.rs:178-216: `instance_refusal` at :178-187, then the handler's own rule at :207-216 with the comment "The modelled constraint precedes the service's own documented rules for the name, as the boundary walk preceded them." And services/.../src/ops/create_data_integration_flow.rs:184-226: `instance_refusal` at :184-193, then `flow_configuration_problem` at :215-226.

Test coverage: tests/all/data_lake_datasets.rs:710-716 states the rule ("an `instanceId` no instance of this account exists under is refused by the gateway's authorization step before the dataset is looked up (`AccessDeniedException`, 403)") and :722-729 pins the 403 row — but every row of that table sends a body carrying a schema (:767 `json!({ "schema": minimal_schema() })`), so the misordered path is unexercised. tests/all/data_lake_datasets.rs:794-845 `a_create_without_a_schema_is_refused_and_persists_nothing` always creates a real instance first (:800), so moving the schema check after the authorization leaves it passing unchanged.

## Steps to Reproduce

1. Start the emulator with no instances created (or any instance other than the one addressed below).
2. PUT /api/datalake/instance/00000000-0000-0000-0000-000000000000/namespaces/default/datasets/probe with the body {} (no `schema`), signed for this service.
3. Observe 400 ValidationException with message "Schema is required to create a dataset.".
4. Repeat the same request with a body carrying "schema" and observe 403 AccessDeniedException "Authorization Failed (Public). The instanceId … does not exist, or does not belong to the account …" — the refusal the gateway owes the first request too.
5. Compare PUT /api/datalake/instance/00000000-0000-0000-0000-000000000000/namespaces/asc (CreateDataLakeNamespace with a reserved name and the same unknown instance), which answers the 403 because its own rule is asked after the authorization step.
