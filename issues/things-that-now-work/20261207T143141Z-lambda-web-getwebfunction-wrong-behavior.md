Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: e33fcb33317bf2e3e86b92a682cef876fb765a6e

# Single-resource handlers resolve a web function by name only, ignoring the Region its record belongs to, while ListWebFunctions/GetWebAccountSettings enforce it

_Filed: 2026-12-07T14:31:41Z_
_Operation: GetWebFunction | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e33fcb33317bf2e3e86b92a682cef876fb765a6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states that a stored web function belongs to exactly ONE Region — the Region its own stored ARN names — and provides the helper that enforces it (`WebFunction::home_region` / `ComAmazonawsLambdawebLambdawebState::functions_in_region`). `ListWebFunctions` and `GetWebAccountSettings` use that helper, so the Regions' listings and counts partition the store between them. Every single-resource handler skips the helper and looks the record up by bare name in the global `functions` map, so one and the same record is reported, mutated and DELETED by calls signed for any other Region.

Observable consequences with one store:
- `GetWebFunction` signed for `eu-west-1` returns a function created in `us-east-1`, reporting a `functionArn` whose Region field is `us-east-1`, while `ListWebFunctions` signed for `eu-west-1` reports an empty list and `GetWebAccountSettings` reports `functionCount: 0` for the same Region. Three readers of the same record disagree about whether it exists in `eu-west-1`.
- `DeleteWebFunction` signed for `eu-west-1` removes (with its revisions, endpoints, tags and listeners) a function that `eu-west-1`'s own listing says it does not hold — state loss across the partition the crate claims.
- The same name-only resolution is used by `GetWebFunctionRevision`, `GetWebFunctionEndpoint`, `ListWebFunctionRevisions`, `ListWebFunctionEndpoints`, `CreateWebFunctionRevision`, `CreateWebFunctionEndpoint`, `UpdateWebFunctionEndpoint`, `DeleteWebFunction*`, `ListTags`, `TagResource`, `UntagResource` and the three resource-policy operations (which additionally ignore both the Region AND the 12-digit account segment of the `resourceArn` they are addressed by, even though `revision_key::key_region` refuses a KMS ARN naming another account at `src/state/revision_key.rs:323`).

This is one root cause — the store is keyed by `functionName` alone and the readers never consult `home_region` — reported here against the canonical reader.

## Evidence

The rule and the helper, in this crate:

`services/service-com-amazonaws-lambdaweb-lambdaweb/src/state.rs:386-396` (`WebFunction::home_region`):
> "A web function is a REGIONAL resource — the create mints its ARN in the Region the call was signed for ([`function_arn`]) — so the stored ARN is where the Region it belongs to is recoverable from, **for every reader that has to tell one Region's functions from another's**."

`services/service-com-amazonaws-lambdaweb-lambdaweb/src/state.rs:562-581` (`functions_in_region`):
> "A record is read against [`DEFAULT_REGION`] rather than against the Region the asking call was signed for, so each stored function belongs to exactly ONE Region — the one its ARN names ... — **and the Regions' views partition the store between them**."
```rust
578        self.functions
579            .values()
580            .filter(move |function| function.home_region(DEFAULT_REGION) == region)
```

The sibling that APPLIES it — `src/ops/list_web_functions.rs:157-162,191-198`:
```rust
157        // A web function is a REGIONAL resource — it belongs to the Region its own
158        // stored ARN names — so this listing reports the account's functions in the
159        // Region the call was signed for ...
162        let region = crate::state::request_region(ctx.parts());
...
191        let matching: Vec<&crate::state::WebFunction> = state
192            .functions_in_region(&region)
```

The handler that SKIPS it — `src/ops/get_web_function.rs:185-195` (no `request_region`, no `home_region`; `ctx` is discarded at line 160 with `let _ = ctx;`):
```rust
185        let name = crate::state::resolve_function_name(&input.function_name);
186        let Some(function) = state.functions.get(name) else {
187            return Err(GetWebFunctionErrorModeled::ResourceNotFoundException(
```

And the destructive sibling — `src/ops/delete_web_function.rs:207-208`:
```rust
207        let name = crate::state::resolve_function_name(&input.function_name);
208        let Some(removed) = state.functions.remove(name) else {
```

Test coverage: `tests/all/list_web_functions_region_scope.rs:5-10` pins the partition for the set-reporting operations ("the Regions' answers partition the stored set between them. `GetWebAccountSettings` reports the same set's size for the same Region, so the listing and the count can never disagree") and `tests/all/list_web_functions_region_scope.rs:208-239` (`the_regions_listings_partition_the_stored_set`). No test exercises `GetWebFunction`, `DeleteWebFunction` or the tag/policy operations from a Region other than the one the function was created in, so nothing pins the current cross-Region behaviour.

## Steps to Reproduce

1. PUT /2025-03-07/web-functions signed for us-east-1 with {"functionName":"demo-fn"} — 202, functionArn arn:aws:lambda:us-east-1:<account>:web-function/demo-fn.
2. POST /2025-03-07/web-functions signed for eu-west-1 with {"maxResults":50} — 200 with functions: [] (the Region holds none), and GET /2025-03-07/web-account-settings signed for eu-west-1 reports accountUsage.functionCount 0.
3. GET /2025-03-07/web-functions/demo-fn signed for eu-west-1 — observed 200 with functionArn naming us-east-1, i.e. a reader reports a function the same Region's listing and count both say is absent.
4. DELETE /2025-03-07/web-functions/demo-fn signed for eu-west-1 — observed 204, and GET /2025-03-07/web-functions/demo-fn signed for us-east-1 is now 404: a call signed for a Region that never held the function destroyed it.
5. GET /2025-03-07/tags/arn:aws:lambda:eu-west-1:000000000000:web-function/demo-fn (an ARN naming a Region, and any 12-digit account, the record does not belong to) — observed 200 with the us-east-1 function's tags.
