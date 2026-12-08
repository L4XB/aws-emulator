Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 5e9d2e67368b2921958e9d8ef24e8fa49095712a

# A call refused by the up-front aws-chunked decode leaves no audit record, although the operation it named is resolvable from the request the renderer is handed

_Filed: 2026-12-08T22:06:59Z_
_Operation: DeleteConnectionRecordingPreferences | Class: error-response_

> _Note: this issue was identified against the code base at commit `5e9d2e67368b2921958e9d8ef24e8fa49095712a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule about its structured access record: every call of a modelled operation leaves exactly ONE record, and WHICH LAYER answered the call cannot decide whether the call is attributable. The crate wires that at two layers — `AuditedCall` for a call the operation was served for, and `AuditedRefusal` for a call the layer ahead of the operation answered (the pre-dispatch authentication / cross-site refusal, which `AuditedRefusal::refusal_response` records).

`AuditedRefusal::framework_error_response` — the renderer for a transport-level failure the router detects up front, i.e. a body that declares `aws-chunked` framing and cannot be decoded — deliberately records NOTHING, on the stated ground that such a call "is answered before the request's operation is named at all, so it is attributable to none either".

That ground is false for this service's requests. The crate's own helper `operation_named(definition, req)` derives the operation from the REQUEST alone, through the service's own routing key, and the sibling `refusal_response` in the same `impl` calls it on the same `&aws_smithy_runtime_api::http::Request` to attribute the call it answers. For restJson1 that routing key is resolved from the request's method and path (`route_lookup`), so for `POST /DeleteConnectionRecordingPreferences` the helper returns `"DeleteConnectionRecordingPreferences"` — the call IS attributable, and one path of this `impl` calls the helper while the other path, which needs it, does not.

Result: a malformed-`aws-chunked` attempt at either state-changing operation is answered 400 and leaves no trace at all — exactly the outcome the crate says it wired `AuditedRefusal` to prevent ("a refusal nothing recorded is a call nobody can attribute, and for the two state-changing operations the attempt would leave no trace at all"). The response itself is correct; only the record is missing. The sibling `routing_error_response` is a different case and is NOT part of this finding: a request that names no modelled operation makes `operation_named` answer `None`, so its comment holds.

## Evidence

Side 1 — the rule the crate states, `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/service.rs:73-74` and `:87`:
```
//! Every call of a modelled operation leaves exactly one structured access record, so a
//! reader of the emulator's log can attribute it ([`crate::state::audit`]). An operation
...
//! So which LAYER answered a call cannot decide whether that call is attributable.
```
and the reason `AuditedRefusal` exists, `src/service.rs:320-323`:
```
/// Such a call is therefore answered with none of the branches that record an outcome
/// reached and without [`AuditedCall`] serving it, so this is the one layer that can leave
/// its record ([`crate::state::audit_answered_before_dispatch`]); a refusal nothing
/// recorded is a call nobody can attribute, and for the two state-changing operations the
/// attempt would leave no trace at all.
```

Side 2 — the path that records, `src/service.rs:372-386`:
```
    fn refusal_response(
        &self,
        error: aws_smithy_schema_server::ProtocolError,
        chosen: Option<Refused>,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> aws_smithy_runtime_api::http::Response {
        let answered = self.inner.refusal_response(error, chosen, req);
        if let Some(operation) = operation_named(&self.inner, req) {
            crate::state::audit_answered_before_dispatch(
```
and the path that does not, `src/service.rs:362-370`:
```
    fn framework_error_response(
        &self,
        error: aws_smithy_schema_server::ProtocolError,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> aws_smithy_runtime_api::http::Response {
        // A transport-level failure the orchestrator detects up front is answered before
        // the request's operation is named at all, so it is attributable to none either.
        self.inner.framework_error_response(error, req)
    }
```

Why the stated ground is false — the helper reads the name off the REQUEST, `src/service.rs:305-310`:
```
fn operation_named<'r>(
    definition: &dyn ErasedServiceDefinition,
    req: &'r aws_smithy_runtime_api::http::Request,
) -> Option<&'r str> {
    definition.wire_protocol(req).protocol().routing_key(req).ok()
}
```
and for this service's protocol that key is the operation, resolved from method+path — `vendor/smithy-schema-server/src/rest_json.rs:154-163`:
```
    fn routing_key<'a>(&self, request: &'a Request) -> Result<&'a str, ProtocolError> {
        let uri = request.uri();
        let path = request_path(uri);
...
        route_lookup(&self.routes, method, path, query, &|name| {
```
The renderer is handed that very request, after the service was chosen and before the operation lookup — `vendor/smithy-server-runtime/src/multi_service_router.rs:219-229`:
```
        if let Err(e) = aws_smithy_schema_server::aws_chunked::decode_request(&mut rt_req) {
...
            let rt_resp = svc
                .override_framework_error(&err)
                .unwrap_or_else(|| svc.definition().framework_error_response(err, &rt_req));
```
and the trigger is a header-gated decode, reachable by any client — `vendor/smithy-schema-server/src/aws_chunked.rs:198-219`:
```
pub fn decode_request(request: &mut Request) -> Result<bool, ChunkedDecodeError> {
    let Some(content_encoding) = request.headers().get("content-encoding") else {
        return Ok(false);
    };
    if !declares_aws_chunked(content_encoding) {
        return Ok(false);
    }
...
    let payload = decode(framed, declared_len)?;
```

Test coverage: the audit suites pin the rule for every OTHER layer — a handler branch and a pre-handler constraint refusal (`tests/all/connection_recording_preferences.rs:1986-2011`: "One call, one record: none would leave the refusal unattributable", asserting `operation=<operation>` on exactly one record) and the front door (`tests/all/connection_recording_preferences.rs:2074-2092`: "Every call this service answers leaves exactly ONE structured access record whatever LAYER answered it"). No row of either suite sends an `aws-chunked` body, so nothing pins the silent path.

## Steps to Reproduce

1. Build a router over one engine carrying `EmulatedService` for ssm-guiconnect (as `tests/all/connection_recording_preferences.rs::router` does) and install the audit capture subscriber the suite uses (`audit_capture()` / `audit_records_of`).
2. Send `POST /DeleteConnectionRecordingPreferences` signed with `Credential=AKIDEXAMPLE/20260101/us-east-1/ssm-guiconnect/aws4_request`, carrying `content-encoding: aws-chunked` and a body that declares the framing but cannot be decoded (e.g. the bytes `zz\r\n`).
3. Observe the 400 the framework renders for the malformed framing (status, code and message unchanged by this issue).
4. Read the captured `emulator::audit` events for that access key id: there is NO record — no `operation=DeleteConnectionRecordingPreferences` line at all, so the attempt at a state-changing operation left no trace.
5. Contrast, same router and same key: send the same operation with a well-formed body but a `ClientToken` of 65 characters (outside its modelled `@length(1, 64)`). That call is also answered 400, by `refusal_response`, and DOES leave exactly one record carrying `operation=DeleteConnectionRecordingPreferences` and `outcome=validation-refused` — proving the layer that answered, not the request, decided whether the call was attributable.
