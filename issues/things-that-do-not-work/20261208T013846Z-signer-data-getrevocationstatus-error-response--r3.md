Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: b3810269df2b524a4550a8e3dc32b51794ecf258

# The handler's stated refusal order has an unnoted second exception: the modelled platformId @pattern preempts the signatureTimestamp rule here but not at the control plane, so a doubly-miswritten request is refused differently at the two endpoints of /revocations

_Filed: 2026-12-08T01:38:46Z_
_Operation: GetRevocationStatus | Class: error-response_

> _Note: this issue was identified against the code base at commit `b3810269df2b524a4550a8e3dc32b51794ecf258`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetRevocationStatus`'s handler states, twice, that the values of a `GET /revocations` request are judged in the order the model declares the members — `signatureTimestamp` first — with exactly ONE exception (an empty `certificateHashes`), and that this is the same order the Signer control plane's endpoint takes them in, "so a request that miswrites two values is refused for the same one at either endpoint".

There is a SECOND exception, which the handler's own later comment admits: `platformId` is `@pattern("^[a-zA-Z0-9_-]+$")` in THIS service's model, so the framework's boundary walk refuses an out-of-pattern value with a 400 BEFORE `handle` runs — i.e. before the handler's `signatureTimestamp` rule at line 259. The control plane's model puts no pattern on `platformId` (hence its own `platform_id_pattern_refusal`, deliberately worded like the framework's clause), and its handler takes that check AFTER the timestamp rule.

So for one request that miswrites both members — a `signatureTimestamp` the present time has not reached together with a `platformId` outside the published character class — the two endpoints of the one route refuse it for different members with different sentences: the data plane states the framework's `platformId` pattern clause, the control plane states `Invalid signatureTimestamp: … must be earlier than present time`. That is precisely the outcome the handler's comment says cannot happen, and it is the same parity doctrine the crate has already been corrected under (fixed issue `20261201T134331Z-signer-data-getrevocationstatus-parameter-ignored.md`: "GetRevocationStatus never reads platformId, so the two endpoints of /revocations judge one request differently"). Either the pattern check has to be taken at the same point in the order at both endpoints, or the handler's claim of "the same order … refused for the same one at either endpoint" is false as written.

## Evidence

The claim — `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:20-23`:
```
//! revoked. Each of them is judged here exactly as the control plane's endpoint judges
//! it, and in the same order, so one request is answered one way at either endpoint of
//! the route.
```
and the same claim over the code — `.../src/ops/get_revocation_status.rs:249-256`:
```
        // Every value this read is held to is judged before any record is read, in
        // the order the model declares the members — `signatureTimestamp`, `platformId`,
        // the two ARNs, then `certificateHashes` — with one exception, noted where it
        // is taken below: a `certificateHashes` that carries nothing is the SAME request
        // as one that omits the parameter, so it earns the required-member refusal,
        // ... That
        // is the order the control plane's endpoint takes them in too, so a request that
        // miswrites two values is refused for the same one at either endpoint.
```
The handler's own admission of the unnoted second exception, 90 lines below the claim — `.../src/ops/get_revocation_status.rs:347-350`:
```
        // Every modelled constraint (the `platformId` pattern, the 20..2048 ARN
        // lengths, the required query parameters) has already been refused with a 400
        // before this handler runs, so reaching here means the input satisfies them,
```
The handler's `signatureTimestamp` rule, which therefore runs AFTER that pattern refusal — `.../src/ops/get_revocation_status.rs:259-264`:
```
        if let Some(message) = signer_input_rules::future_signature_timestamp_refusal(
            &input.signature_timestamp,
            ::std::time::SystemTime::now(),
        ) {
            return Err(validation(message));
        }
```
The other endpoint's order, timestamp FIRST and the pattern second — `services/service-com-amazonaws-signer-wallabyservice/src/ops/get_revocation_status.rs:232-247`:
```
        if let Some(message) = crate::state::future_signature_timestamp_refusal(
            &input.signature_timestamp,
            ::std::time::SystemTime::now(),
        ) {
            return Err(validation(message));
        }
...
        if let Some(message) =
            crate::state::platform_id_pattern_refusal(PLATFORM_ID_QUERY, &input.platform_id)
        {
            return Err(validation(message));
        }
```
Why that check exists there at all — the control plane's model carries no such constraint, so the rule is one "this service has to check itself" — `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:2187-2192`:
```
/// The sentence is the one the boundary validator writes for every constraint it
/// refuses — the clause [`::aws_smithy_schema_server::Violation::message`]
/// renders from the member path and the violated requirement, inside
/// [`::aws_smithy_schema_server::envelope`] — so a constraint this service has
/// to check itself is worded exactly like one the model carries.
```
The two models confirm the asymmetry: `smithy_query(query="operation", operation="GetRevocationStatus")` on this service gives `"platformId": {… "pattern": "^[a-zA-Z0-9_-]+$"}`, while the same query on `services/service-com-amazonaws-signer-wallabyservice/smithy-model/com-amazonaws-signer-wallabyservice.json` gives `"platformId": {"target": "PlatformId", "httpQuery": "platformId", "required": true}` — no pattern.

Test coverage, which leaves exactly this combination unpinned: the order test carries a platform id INSIDE the pattern, so the framework never preempts it — `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs:2334-2366`:
```
    let unpublished = "Notation_OCI_2";
...
            "a future timestamp beside the unpublished platform",
            future,
...
            "signatureTimestamp",
```
and every row that DOES violate the pattern sends a past timestamp (`base_instant()`), so the two rules never compete — `tests/all/revocation_status.rs:1094-1103, 1162-1169`:
```
        ("platformId with a space", "platformId", "bad%20id".to_string(), 400, modelled.clone()),
...
        let request: Vec<(&str, String)> = params(
            base_instant(),
```
The same framework clause is pinned for an out-of-pattern `platformId` with a valid timestamp, which is what proves the refusal comes from the boundary walk before the handler — `tests/all/signature_timestamp_forms.rs:388-392`:
```
            "platformId outside the modelled pattern",
            "platformId",
            "1 validation error detected: Value 'short' at 'platformId' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$",
```

## Steps to Reproduce

1. Mount both views of the API on one engine, as `tests/all/revocation_status.rs` `Emulator::new()` does (`SignerControlPlane::new(Arc::clone(&engine))` plus `EmulatedService::new(engine)`).
2. Build a request that miswrites TWO members: `signatureTimestamp` an hour in the future (as the `future` instant in `tests/all/revocation_status.rs:1797-1801` is built) and `platformId=bad%20id` (out of `^[a-zA-Z0-9_-]+$`), with a well-formed `profileVersionArn`, `jobArn` and one 128-hex-character `certificateHashes` entry.
3. Send it to the data-plane endpoint (`GET /revocations`, credential scope `data-signer`): the modelled `@pattern` is refused by the boundary walk before `handle` runs (`src/ops/get_revocation_status.rs:347-350`), so the answer is the framework's `platformId` pattern clause — the handler's `future_signature_timestamp_refusal` at line 259 is never reached.
4. Send the identical query to the control-plane endpoint (credential scope `signer`), as the tests' `get_at_control_plane` does: its handler judges the timestamp first (`services/service-com-amazonaws-signer-wallabyservice/src/ops/get_revocation_status.rs:232-237`) and answers `Invalid signatureTimestamp: … must be earlier than present time`, because its model puts no pattern on `platformId` and its own pattern check sits at lines 243-247.
5. Compare the two answers against this handler's own claim at `src/ops/get_revocation_status.rs:20-23` and `249-256` — "judged here exactly as the control plane's endpoint judges it, and in the same order" / "refused for the same one at either endpoint" — and against the only exception that comment notes (an empty `certificateHashes`): one request, two different refusals, from an exception the comment does not state.
