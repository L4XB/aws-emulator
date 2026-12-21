Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Commit: b0b3db471c65e401e6b959bde30c14437c95c0c2

# The ModelledValidation seam answers a refusable input without ever calling authorize, so a denied caller is told which members of its request are invalid instead of being refused 403

_Filed: 2026-12-20T20:51:16Z_
_Operation: ListRecommendedActions | Class: error-response_

> _Note: this issue was identified against the code base at commit `b0b3db471c65e401e6b959bde30c14437c95c0c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListRecommendedActions` is not served through the generated walk: `EmulatedService::override_operation` routes every request naming this operation to `ModelledValidation`, which deserializes the body, runs the constraint walk, and — when it finds ANY refusal — serializes a 400 `ValidationException` and returns, never dispatching to the operation. `crate::state::authorization::authorize` is only reached inside `handle`, i.e. only on the branch where the input was already found acceptable.

So the crate has two answer paths for this one operation and only one of them consults the IAM gate. A caller whose identity-based policies carry an explicit `Deny` of `bcm-recommended-actions:ListRecommendedActions` (or that no statement allows at all) and that sends, say, `{"maxResults": 0}` is answered `400 ValidationException` with a `fieldList` entry naming the offending member and the requirement it failed — a detailed read of its own request — while the identical caller sending `{}` is answered `403 AccessDeniedException`. Whether the modelled 403 is reached at all therefore depends on the validity of the body, which is the opposite of the order the handler states for itself.

This is the kind-B shape the instructions name: one path calls a helper this crate already has (`authorize`), and the other path, which answers the same request on the same operation, does not. The fix is to take the authorization decision on the `ModelledValidation` path too (it already owns the engine type parameter and the operation's identity) so both branches of the crate answer a refused principal the same way.

## Evidence

THE RULE THE HANDLER STATES FOR ITSELF — services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs:1081-1088:
```
        // IAM decides a signed call ahead of the service, so the caller's permissions
        // are evaluated before anything else happens: a request no readable statement
        // allows — or one an explicit `Deny` covers — is answered the modelled
        // `AccessDeniedException` (403) and reports nothing of the inventory, and
        // nothing of the store is read on the way to that answer.
        crate::state::authorization::authorize(&*self.engine, ctx, Self::NAME)
            .map_err(ListRecommendedActionsErrorModeled::AccessDeniedException)?;
```
and the gate's own instruction — src/state/authorization.rs:107-110: "`Ok(())` for a request IAM permits ...; the modelled refusal otherwise ... Call it FIRST in a handler, before the store is read, so a refused request reports nothing of what the store holds."

THE PATH THAT BREAKS IT — src/service.rs:309-326, inside `impl ErasedOperation for ModelledValidation`:
```
            if let Some(refusal) = Self::refusal(protocol, req) {
                let modeled = match refusal {
                    InputRefusal::Refused(violations) => {
                        crate::ops::list_recommended_actions::field_validation_failed(&violations)
                    }
                    InputRefusal::Unreadable(members) => {
                        crate::ops::list_recommended_actions::cannot_parse_input(&members)
                    }
                };
                return protocol
                    .serialize_error(...)
```
That `return` is the whole answer: `authorize` appears nowhere in src/service.rs (the only two call sites of `crate::state::authorization` in the crate are list_recommended_actions.rs:1087 and the module's own tests), and the operation is reached only on the fall-through at src/service.rs:333-336 (`routing_table().get(Self::operation_name())`).

THIS SEAM CLAIMS EVERY REQUEST OF THE OPERATION — src/service.rs:398-400:
```
        let routing_key = self.definition().protocol().routing_key(req).ok()?;
        (routing_key == ModelledValidation::<Eng>::operation_name())
            .then_some(&self.modelled_validation as &dyn ErasedOperation)
```

TEST COVERAGE: the authorization suite in tests/all/list_recommended_actions.rs:3504-3604 (`the_documents_in_force_on_the_principal_decide_the_request`, `an_explicit_deny_carves_the_action_out_of_a_broad_grant`) only ever drives `emulator.list_as(access_key_id, &json!({}))` — a VALID body, so it never crosses the `ModelledValidation` refusal branch; and the refusal suites (tests/all/constraint_refusal_wording.rs, tests/all/validation_message_wording.rs, tests/all/unreadable_input.rs) run with `router.set_request_authentication(false)` and no stored policies, so none of them pins the status for a denied principal sending a refusable body. No test states a reason for the current precedence.

## Steps to Reproduce

1. Mount the service on a shared `InMemoryEngine` together with the IAM and STS service crates, as tests/all/list_recommended_actions.rs:3528-3532 (`Signed::new()` + `given_role` + `given_session`) does.
2. Attach to the role an identity-based document with an explicit `Deny` of `bcm-recommended-actions:ListRecommendedActions`, i.e. the `carved` document at tests/all/list_recommended_actions.rs:3571-3576.
3. POST `/` with `X-Amz-Target: AWSBillingAndCostManagementRecommendedActions.ListRecommendedActions`, signing with the session key, body `{}` — observe `403 AccessDeniedException` (this is what the existing test asserts at :3578-3583).
4. Repeat the identical signed request with body `{"maxResults": 0}` (or any body the constraint walk refuses, e.g. `{"filter":{"actions":[{"key":"NOPE","matchOption":"EQUALS","values":["x"]}]}}`) — observe `400 ValidationException` with `reason: fieldValidationFailed` and a `fieldList` entry naming the member, although the principal is explicitly denied the action.
5. Read src/service.rs:309-326: the refusal is serialized and returned before the routing table is consulted at :333, so `crate::state::authorization::authorize` (list_recommended_actions.rs:1087) never runs for that request.
