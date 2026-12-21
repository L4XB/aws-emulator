Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 15f2cee9cbbd4026e585053c1d18e5fd87c2b8fd

# The ExecutionConfiguration rule is answered after the ClientToken replay, so a replayed token answers 200 for a body the handler otherwise refuses 400

_Filed: 2026-12-20T07:10:00Z_
_Operation: CreateDataIntegrationAssociation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `15f2cee9cbbd4026e585053c1d18e5fd87c2b8fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one precedence rule for its write paths: a refusal grounded in the REQUEST'S OWN members is answered before anything grounded in stored state. The two sibling creates put their request-level check ahead of the ClientToken replay — `CreateApplication` runs `auth_config_problem` before it even takes the store lock, and `CreateDataIntegration` runs `data_integration_source_problem` before `refusal_from_state`, which is where `idempotent_replay` lives. `CreateDataIntegrationAssociation` orders them the other way round: the token replay at `src/ops/create_data_integration_association.rs:203-224` returns `Ok(created_response(minted))` before the `execution_configuration_problem` check at `:237-259` is ever reached.

The effect on the wire: after `POST /dataIntegrations/{id}/associations {"ClientId":"a","ClientToken":"t"}` succeeded, re-sending token `t` against the SAME integration with a grossly invalid `ExecutionConfiguration` — `{"ExecutionMode":"ON_DEMAND","OnDemandConfiguration":{"StartTime":"yesterday"}}`, a body the handler refuses with HTTP 400 `InvalidRequestException` on any other call — answers HTTP 200 with the earlier association's id, and the stored `ExecutionConfiguration` is still the old one. The caller is told a configuration this service explicitly declined was accepted. The operator log line the decline is supposed to emit (`:242-248`, `"declined a DataIntegrationAssociation this service cannot act on"`) is never written either, so nothing records that the request carried a configuration this service cannot act on.

This is the ordering gap only; the cross-parent scoping of the replay is correct here and is not what this issue is about (the already-filed CreateDataIntegration replay issue names CreateDataIntegration, CreateApplication and CreateEventIntegration as the unscoped ones and cites this handler as the exemplar, so the ordering divergence inside this handler is uncovered).

## Evidence

The crate-wide rule, stated by this crate's own test suite — `tests/all/request_judged_before_stored_state.rs:3-8`:

    //! End-to-end tests for the ORDER in which this service's write paths refuse a request:
    //! a refusal grounded in the REQUEST'S OWN members is answered before a refusal grounded
    //! in the stored state the request would collide with (a name another record holds, a
    //! resource that has already been associated, the store's ceiling), so a request that is
    //! invalid in itself is refused with the member the caller has to fix whatever else is
    //! stored.

The handler that orders them WRONG — `src/ops/create_data_integration_association.rs:203-224`, the replay returning success before any request-level check:

        if let Some(minted) = input
            .client_token
            .as_deref()
            .and_then(|token| state.data_integration_association_idempotency.get(token))
            .and_then(|id| state.data_integration_associations.get(id))
        {
            if minted.data_integration_id != integration_id {
                ... }
            return Ok(created_response(minted));
        }

and only AFTER it, `src/ops/create_data_integration_association.rs:234-241`, whose own comment claims the request is judged first:

        // The same rule the update applies, and it judges the REQUEST, so it runs before
        // the refusal grounded in the integration's OTHER stored associations below: a
        // request that is invalid in itself is invalid whatever else is stored.
        if let Some(problem) = input
            .execution_configuration
            .as_ref()
            .and_then(crate::state::execution_configuration_problem)

The sibling that orders them RIGHT — `src/ops/create_application.rs:228-247`: the request-level check runs before `state.lock()` and therefore before the replay:

        if let Some(problem) = input
            .auth_config
            .as_ref()
            .and_then(crate::state::auth_config_problem)
        { ... }

        let mut state = state.lock();

        // A retry carrying the `ClientToken` of an application this service already
        // created answers with the id and ARN it minted then ...
        if let Some(token) = input.client_token.as_deref() {

and `src/ops/create_data_integration.rs:331-351`, where the source rule precedes `refusal_from_state` (which is where the replay lives, `:444`):

        if let Some(problem) = input.source_uri.as_deref().and_then(|source_uri| {
            crate::state::data_integration_source_problem(&input.name, source_uri)
        }) { ... }

        if let Some(answer) = {
            let state = state.lock();
            refusal_from_state(&state, &input)
        } {
            return answer;
        }

    // src/ops/create_data_integration.rs:444
        idempotent_replay(state, input.client_token.as_deref())
            .or_else(|| duplicate_name(state, &input.name).map(Err))

Test coverage: the invalid-configuration refusal IS pinned, but only without a token — `tests/all/request_judged_before_stored_state.rs:327-349` sends `json!({ "ClientId": "second", "ExecutionConfiguration": configuration })` and asserts `(refused.status, refused.error_type.as_str()), (400, "InvalidRequestException")`. Every replay row, by contrast, re-sends an IDENTICAL body carrying no `ExecutionConfiguration` at all — `tests/all/data_integration_associations.rs:802-812` (`let body = json!({ "ClientId": "idempotent", "ClientToken": token }); let first = associate(...).await; ... let replay = associate(&emulator, &integration_id, body).await;`) — so no test pins a replay whose body is invalid in itself, and nothing states a reason for answering it 200.

## Steps to Reproduce

1. POST /dataIntegrations with {"Name":"assoc-order","KmsKey":"<a resolvable key>","SourceURI":"s3://feed-bucket"} — HTTP 200; note the minted Id.
2. POST /dataIntegrations/{Id}/associations with {"ClientId":"a","ClientToken":"t"} — HTTP 200; note the DataIntegrationAssociationId.
3. POST /dataIntegrations/{Id}/associations with {"ClientId":"a","ClientToken":"t","ExecutionConfiguration":{"ExecutionMode":"ON_DEMAND","OnDemandConfiguration":{"StartTime":"yesterday"}}} — observe HTTP 200 reporting the association minted in step 2. Expected, per the precedence rule tests/all/request_judged_before_stored_state.rs:3-8 states and the two sibling creates apply: HTTP 400 InvalidRequestException naming the declined configuration, because a request that is invalid in itself is invalid whatever else is stored.
4. Send the same body WITHOUT ClientToken against a fresh integration — HTTP 400 InvalidRequestException, proving the handler does compute the refusal and that only the replay ordering suppresses it.
5. GET /dataIntegrations/{Id}/associations — the association still carries the configuration from step 2, although step 3 answered 200; and no 'declined a DataIntegrationAssociation this service cannot act on' record was logged for it.
