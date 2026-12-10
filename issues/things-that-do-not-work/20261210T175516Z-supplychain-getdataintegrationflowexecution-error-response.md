Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 976ce47fb0db869d9dbcd5a9c503221b129fa4db

# A name label kept off the boundary walk loses its clause whenever another member of the same request is also invalid, breaking the crate's stated "exactly the clauses the boundary walk would have counted" rule

_Filed: 2026-12-10T17:55:16Z_
_Operation: GetDataIntegrationFlowExecution | Class: error-response_

> _Note: this issue was identified against the code base at commit `976ce47fb0db869d9dbcd5a9c503221b129fa4db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Fifteen routes of this service keep their resource NAME labels off the framework's constraint walk (`skip_validation`) and re-judge them in the handler, so that the gateway's instance authorization can precede them. The crate promises that moving WHEN the label is judged does not change WHAT the caller is told: `resource_name_refusals` documents that "one envelope counts the clauses exactly as the boundary walk's would have for the same request", and `resource_name_refusal` that "a name refused here carries exactly the clauses the boundary would have produced for it".

That promise holds only when the ONLY invalid values in the request are the skipped labels. When a request breaks a skipped label AND a member that still carries its traits, the boundary walk refuses the request before any handler runs (`instanceId` and `executionId` "keep their traits and are still refused at the boundary"), so `handle` — and with it the only code that can ever state the skipped label's clause — is never reached. The envelope the caller gets counts fewer clauses than the boundary walk would have produced for the same request, and the lost clauses are the ones the model declares FIRST (the `@httpLabel` members precede body members in member order), so the caller is told to fix the second defect while the first is never mentioned.

On `GetDataIntegrationFlowExecution` this is reachable from the URL alone: `flowName` is skipped while `executionId` is not, so a request whose `flowName` is outside `^[A-Za-z0-9-]+$` and whose `executionId` is not a UUID is answered about `executionId` only. The same loss happens on every one of the fifteen skipping routes — e.g. `CreateDataLakeDataset`, whose `namespace` and `name` labels are both skipped, answers only about a bad body member (`description`) and never names the two bad labels.

## Evidence

The parity rule the crate states for the re-judged labels, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/instance_authorization.rs:185-192:
```
/// The `ValidationException` message the name labels of ONE request are refused with when
/// any of them is outside the shape it targets, or `None` when every one of them is admitted.
///
/// The same step 3 as [`resource_name_refusal`], for a route whose URI carries more than one
/// name label — a data-lake dataset, addressed by the namespace it lives in AND its own name.
/// Every label is judged and EVERY violation is reported, in the order the labels are listed
/// (the order the model declares the members), so one envelope counts the clauses exactly as
/// the boundary walk's would have for the same request.
```
and src/service/instance_authorization.rs:171-176:
```
/// The constraints are
/// taken in the order the framework's own leaf walk takes them — `@length` before
/// `@pattern` — and EVERY one the value fails is reported, in that order, so a name refused
/// here carries exactly the clauses the boundary would have produced for it and the envelope
/// counts them the same way ([`super::validation::envelope`], the one envelope every
/// constraint refusal of this service is carried in).
```

The arrangement that breaks it, src/service/instance_authorization.rs:37-42:
```
//! constraint refusal of this service states ([`super::validation`]), so moving WHEN the label is
//! judged does not change what a caller is told when it is — the clause still names the
//! member as the request spells it, which is why the refusal takes that path as an argument.
```
with the ordering fact just above it, src/service/instance_authorization.rs:37-38: "The boundary walk runs BEFORE any handler (`vendor/smithy-server-runtime/src/operation.rs`: deserialize -> validate -> handle), so a member it validates can never be refused after the store is read; every such label is therefore kept off that walk (`skip_validation` on the input type of each of those routes …)".

The split on this operation's input, src/ops/types/get_data_integration_flow_execution_types.rs:11-17:
```
//! The input below declares `skip_validation = ["flowName"]`, so the member's modelled
//! `@length`/`@pattern` are not captured onto its schema and the framework's constraint
//! walk does not apply them. The constraint is UNCHANGED — the handler holds the label to
//! it, with the same clause, once it has authorized the addressed instance. WHY the order
//! matters, and what holds the restated constraint to the model, is
//! [`crate::service::instance_authorization`]; `instanceId` and `executionId` keep their
//! traits and are still refused at the boundary.
```
and src/ops/types/get_data_integration_flow_execution_types.rs:24-27:
```
#[smithy_macros::smithy(
    shape = "com.amazonaws.supplychain#GetDataIntegrationFlowExecutionRequest",
    skip_validation = ["flowName"]
)]
```

The only code that can state the `flowName` clause lives inside `handle`, src/ops/get_data_integration_flow_execution.rs:196-209:
```
        if let Some(message) = crate::service::instance_authorization::resource_name_refusal(
            &crate::service::instance_authorization::DATA_INTEGRATION_FLOW_NAME,
            "flowName",
            &input.flow_name,
        ) {
            return Err(
                GetDataIntegrationFlowExecutionErrorModeled::ValidationException(
```
so when the boundary refuses the request on `executionId`, that branch is unreachable and `flowName`'s violation is never rendered by `crate::service::validation::envelope` (src/service/validation.rs:175-188, which counts the clauses it is handed).

The front-door pattern layer cannot recover it either: it only produces a refusal when `unapplied_violations` is non-empty (src/service/modelled_patterns.rs:107-110, "an operation whose input declares no such expression … is handed straight on"), and none of this operation's members carries a look-around expression — `DataIntegrationFlowName` is `^[A-Za-z0-9-]+$` and `UUID` is `^[a-f0-9]{8}-…$` (src/service/instance_authorization.rs:118-122).

Test coverage: tests/all/constraint_refusal_wording.rs:2676-2687 pins the case where only the skipped labels are bad — "Both labels outside their own shape: one envelope, a clause per label, in the order the model declares the members — exactly what the boundary walk would have counted" — and tests/all/constraint_refusal_wording.rs:744-768 pins two clauses about one member that is NOT skipped (`instanceId`). No test combines a skipped label with a non-skipped member, which is exactly the request class where the stated parity fails.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. GET /api-data/data-integration/instance/{instanceId}/data-integration-flows/bad_name/executions/4a7c1b3e-0d2f-4a6b-8c1d-9e0f1a2b3c4d — 400 "1 validation error detected: Value at 'flowName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-]+": with a well-formed executionId the handler runs and states the label's clause.
3. GET /api-data/data-integration/instance/{instanceId}/data-integration-flows/bad_name/executions/not-a-uuid — 400 "2 validation errors detected: Value at 'executionId' failed to satisfy constraint: Member must have length greater than or equal to 36; Value at 'executionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-…". The `flowName` clause the previous step proved this service states for the very same value is absent, because the boundary refused before `handle` ran.
4. Per the crate's own rule the envelope should have counted three clauses with `flowName`'s first (model member order: instanceId, flowName, executionId); it counts two and names only the later member.
5. The same loss on a body-member route: PUT /api/datalake/instance/{instanceId}/namespaces/Lake/datasets/Lines with {"description":"","schema":{"name":"S","fields":[{"name":"a","type":"STRING","isRequired":true}]}} — 400 naming only 'description', while PUT .../namespaces/Lake/datasets/Lines with a valid description answers the two label clauses tests/all/constraint_refusal_wording.rs:2676-2687 pins.
