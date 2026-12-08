Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Commit: 3380d8ce27dcc13133db8100e45726018285743b

# An endpoint ARN naming another function, Region or account resolves to the addressed function's same-named endpoint, so the wrong endpoint is deleted/updated/read

_Filed: 2026-12-08T23:12:12Z_
_Operation: DeleteWebFunctionEndpoint | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3380d8ce27dcc13133db8100e45726018285743b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`endpointName` accepts either the bare endpoint name or the endpoint ARN. The crate resolves the ARN form by keeping ONLY the text after `/endpoint/` and discarding every other field of the ARN — the account, the Region and the FUNCTION the ARN names. The function is then taken from the request's own `{functionName}` label. Because endpoint names are unique only WITHIN a function (the store keys them per function: `WebFunction::endpoints` is a `BTreeMap` keyed by `endpointName`), an endpoint ARN belonging to function `beta` silently resolves to function `alpha`'s endpoint of the same name when the request addresses `alpha`.

For `DeleteWebFunctionEndpoint` that destroys a resource the caller did not name (and closes its published listener via `remove_endpoint` -> `prune_endpoint_planes`); for `UpdateWebFunctionEndpoint` it mutates it; for `GetWebFunctionEndpoint` it reports it. The same looseness admits an ARN naming another Region or another account.

This contradicts the rule this crate states and enforces for the OTHER half of the very same addressing pair: `addressed_function_key` checks the ARN's Region and account and answers "absent" when they are not this Region's and this account's. One resolver treats an ARN's fields as identity, its sibling throws them away.

## Evidence

The loose resolver — `services/service-com-amazonaws-lambdaweb-lambdaweb/src/state/endpoints.rs:678-692`:
```
/// The `endpointName` a request names, resolved to the key the store holds.
///
/// The member's documentation says the caller "can specify either of the
/// following: The endpoint name, for example my-endpoint. The endpoint ARN."
/// ... so a value in the ARN form resolves to the name in its
/// `/endpoint/<name>` segment. Anything else is already a name.
pub fn resolve_endpoint_name(value: &str) -> &str {
    if !super::is_arn_form(value) {
        return value;
    }
    value
        .split_once("/endpoint/")
        .map_or(value, |(_, name)| name)
}
```

The sibling resolver, which states the opposite rule — `services/service-com-amazonaws-lambdaweb-lambdaweb/src/state/function_addressing.rs:60-64` and `:74-80`:
```
/// An ARN states the Region, the account and the service of the resource it names, so
/// those fields are part of the identity it addresses: an ARN naming another Region,
/// another account or another service names nothing this Region's endpoint holds, and
/// the caller reports the function as absent.
...
    if !arn.region.is_empty() && arn.region != signed_for {
        return None;
    }
    if !arn.account.is_empty() && arn.account != ::engine::EMULATOR_ACCOUNT_ID {
        return None;
    }
    let name = ::service_common::arn::resource_id_of_type(identifier, FUNCTION_RESOURCE_TYPE)?;
```

The destructive call site — `services/service-com-amazonaws-lambdaweb-lambdaweb/src/ops/delete_web_function_endpoint.rs:250` then `:286-288`:
```
        let endpoint_name = crate::state::resolve_endpoint_name(&input.endpoint_name).to_string();
...
        let removed = state
            .remove_endpoint(&key, &endpoint_name, now)
            .ok_or_else(unavailable)?;
```
The same helper decides the record for `services/service-com-amazonaws-lambdaweb-lambdaweb/src/ops/update_web_function_endpoint.rs:400` and `services/service-com-amazonaws-lambdaweb-lambdaweb/src/ops/get_web_function_endpoint.rs:244`.

Test coverage: `tests/all/web_function_endpoint.rs:438-503` (`an_endpoint_can_be_named_by_name_or_by_arn_and_an_unknown_one_is_404`) pins only that the endpoint's OWN ARN and bare name resolve to one record, and that an absent endpoint/function is 404; no test addresses an endpoint by another function's (or another Region's/account's) endpoint ARN, so nothing pins the behaviour reported here. The revision sibling `resolve_revision_id` (src/state/revisions.rs:28-35) has the same shape but is covered by `tests/all/web_function_lifecycle.rs:1578-1583` ("another function's revision ARN" -> 404) only because revision ids are minted from one global counter; endpoint NAMES are the caller's and collide across functions.

## Steps to Reproduce

1. Create web function `alpha` with a `revisionConfig` and an `endpointConfig` whose `endpointName` is `api` (PUT /2025-03-07/web-functions, region us-east-1).
2. Create web function `beta` the same way, also with an endpoint named `api`.
3. Read beta's endpoint ARN from the create response: `arn:aws:lambda:us-east-1:000000000000:web-function/beta/endpoint/api`.
4. Send DELETE /2025-03-07/web-functions/alpha/endpoints/<percent-encoded beta endpoint ARN>.
5. Observe 204. GET /2025-03-07/web-functions/alpha/endpoints/api now answers 404 — alpha's endpoint was deleted — while GET /2025-03-07/web-functions/beta/endpoints/api still answers 200, i.e. the endpoint the request named is untouched and one it did not name is gone.
6. Repeat step 4 with the same ARN rewritten to region eu-west-1 or account 999999999999: it still resolves to alpha's `api` endpoint, although addressing the FUNCTION with such an ARN (GET /2025-03-07/web-functions/<that ARN>) answers 404 per `addressed_function_key`.
