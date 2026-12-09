Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: bb64513ceffddc9782ae7b26256d639725143c28

# ListDataIntegrationFlows applies its own published-minimum page-size rule before the gateway instance authorization, so an unknown instanceId with maxResults=0 answers 400 about maxResults instead of the gateway's 403

_Filed: 2026-12-09T19:03:13Z_
_Operation: ListDataIntegrationFlows | Class: error-response_

> _Note: this issue was identified against the code base at commit `bb64513ceffddc9782ae7b26256d639725143c28`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states one order for an instance-scoped call: the MODELLED constraints of the request first, then the gateway's authorization of the addressed instance, and only then rules of the service's own about values inside that instance — "which is why a caller naming no instance of its account is told that, and not told to correct a resource name in a request that could not have been served either way" (src/service/instance_authorization.rs:9-22).

`maxResults` on this listing is modelled `@range(min: 0, max: 20)`, so `maxResults=0` passes the framework's boundary walk; the refusal of it is the service's OWN published-minimum rule, which the crate deliberately keeps off the boundary (`crate::service::validation::page_size`, "a constraint the model does not express (or understates) and so never reaches the boundary walk", src/service/validation.rs:60-72 and 204-206). That handler-level rule is evaluated in `handle` BEFORE the store is even locked and before `instance_authorization::instance_refusal` is asked, so a request naming an instance this account does not hold is answered `400 ValidationException` about `maxResults` rather than the `403 AccessDeniedException` this operation models for an unknown instance (it models no `ResourceNotFoundException` at all).

The same handler contradicts itself a few lines later: the `nextToken` check — also a service-own rule — is deliberately placed AFTER the authorization step, with the reason spelled out ("so an unknown instance is answered as the authorization failure it is rather than as a bad token"), and the namespace listing's test pins exactly that behaviour for a forged token. `ListDataLakeDatasets` has the identical defect (its `maxResults` is modelled `@range(min: 0, …)` too and its `page_size` call sits before both the instance authorization and the namespace lookup), so the fix is to move the page-size judgement to where each listing already puts its token judgement. The three sibling listings whose page-size shape declares `@range(min: 1, …)` (`ListDataLakeNamespaces`, `ListDataIntegrationEvents`, `ListDataIntegrationFlowExecutions`) are unaffected in practice, because the boundary walk already refuses 0 for them.

## Evidence

The order the crate states, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/instance_authorization.rs:9-22:
```
//! 1. the request's IDENTIFIER labels and body members are held to the constraints the
//!    model declares for them, and a value outside one is `ValidationException` (HTTP 400)
//!    naming that member. ...
//! 2. the addressed INSTANCE is authorized, and an `instanceId` that names no instance of
//!    the calling account is `AccessDeniedException` (HTTP 403) ...
//! 3. only INSIDE an authorized instance is a resource NAME held to its own constraint. ...
//!    which is why a caller naming no instance of its account is told that, and not told to
//!    correct a resource name in a request that could not have been served either way.
```
That the page-size minimum is NOT a modelled constraint, src/service/validation.rs:63-72: "Every page-size shape of this service carries `@range(max: 20)`, and the ones whose `@range` states a minimum at all state ONE (`DataIntegrationEventMaxResults`, `DataLakeNamespaceMaxResults`, `DataIntegrationFlowExecutionMaxResults`), while the rest state zero (`InstanceMaxResults`, `DataLakeDatasetMaxResults`, `DataIntegrationFlowMaxResults`) ... So the published minimum page size is one for EVERY listing of this service, whatever its own shape's `@range` understates it as"; and src/service/validation.rs:204-206: "The message a HANDLER refuses one violation with, when the constraint it enforces is one the model does not express (or understates) and so never reaches the boundary walk."

The handler, src/ops/list_data_integration_flows.rs:184-193 (the service-own rule, FIRST):
```
        let page_size =
            crate::service::validation::page_size(input.max_results).map_err(|message| {
                ListDataIntegrationFlowsError::from(
                    ListDataIntegrationFlowsErrorModeled::ValidationException(
                        ValidationException { message: Some(message) },
```
and the authorization step it precedes, src/ops/list_data_integration_flows.rs:204-213:
```
        if let Some(message) =
            crate::service::instance_authorization::instance_refusal(&store, &input.instance_id)
        {
            return Err(ListDataIntegrationFlowsErrorModeled::AccessDeniedException(
```
The same file admitting the rule for its other service-own check, src/ops/list_data_integration_flows.rs:215-218:
```
        // Where this page resumes, read AFTER the authorization step so an unknown instance
        // is answered as the authorization failure it is rather than as a bad token. A token
        // carries the query it was cut from, so one this operation did not issue for THIS
        // instance is a bad request rather than a silently truncated or restarted page.
```
The identical ordering in the sibling listing, src/ops/list_data_lake_datasets.rs:188-195 (`page_size`) vs :206-215 (`instance_refusal`) and :252-256 ("Where this page resumes, read AFTER the existence checks so an unknown instance or namespace is answered as the refusal it is rather than as a bad token").

Test coverage: tests/all/data_lake_namespace_listing.rs:705-719 pins the authorization-first rule for the token case ("An unknown instance is an authorization failure even when the request also carries a token no listing issued: the gateway authorizes before it reads anything", asserting 403 `AccessDeniedException`). tests/all/instance_lifecycle.rs:630-642 pins the `maxResults=0` refusal itself (for `ListInstances`, which is not instance-scoped). No test exercises `maxResults=0` together with an unknown `instanceId`, so nothing pins the order this issue reports.

## Steps to Reproduce

1. POST /api/instance and note that no instance with id 00000000-0000-4000-8000-000000000000 exists.
2. GET /api/data-integration/instance/00000000-0000-4000-8000-000000000000/data-integration-flows?maxResults=20 — 403 AccessDeniedException with "Authorization Failed (Public). The instanceId … does not exist, or does not belong to the account …" (the gateway step).
3. GET /api/data-integration/instance/00000000-0000-4000-8000-000000000000/data-integration-flows?nextToken=not-a-token — still 403 AccessDeniedException, because the token is judged after the authorization step.
4. GET /api/data-integration/instance/00000000-0000-4000-8000-000000000000/data-integration-flows?maxResults=0 — 400 ValidationException "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", i.e. the caller is told to correct a page size in a request that could not have been served either way, where its two sibling refusals both answer 403.
5. GET /api/datalake/instance/00000000-0000-4000-8000-000000000000/namespaces/default/datasets?maxResults=0 — the same 400 for the same reason.
