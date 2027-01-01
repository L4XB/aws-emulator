Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 2fed39c199a1d099e644d03ac878a5121f865c7f

# The shared test harness (router assembly, signed request, ok/text/error_code) is re-implemented byte-identically in activity_language_code.rs and wire_contract.rs

_Filed: 2026-12-27T17:11:03Z_
_Operation: GetAccountActivity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2fed39c199a1d099e644d03ac878a5121f865c7f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/free_tier.rs` is this crate's ONE statement of how a request reaches this service in a suite and how its answer is read: `harness()` assembles the router over one shared engine with request authentication off, `call()` builds the `POST /` with `x-amz-target: AWSFreeTierService.<Operation>` and the placeholder sigv4 `authorization` header and decodes an empty body to `Value::Null`, and `ok()`, `text()` and `error_code()` read the answer. Ten of the twenty suites import those helpers (`use crate::free_tier::{harness, ok, text, ...}`), and `account_plan_window.rs` states the rule outright: "The harness is the one `free_tier.rs` builds."

Two suites nevertheless carry their own copies of the same logic:

* `tests/all/activity_language_code.rs` re-implements `router()`, `call()`, `ok()` and `text()` byte for byte — same four router statements, the same verbatim comment, the same URI, the same `content-type`, the same hard-coded `authorization` value, the same empty-body-to-`Null` decode and the same assertion message. Its sibling suite on the SAME rule, `language_code_subtag_rule.rs`, imports those four from `crate::free_tier` instead.
* `tests/all/wire_contract.rs` carries a third copy of the router assembly (`Emulator::new`), a parameterised copy of the same request builder (`Emulator::dispatch`, same URI and the same verbatim `authorization` string) and a byte-identical second copy of `error_code()` (a third copy lives in `identity_authorization.rs:471`).

So one rule — the wire shape of a request to this service in a test, and the readings of its response — exists in three places that can drift: a change to the router assembly, to the target spelling, to the signed-request shape or to the `__type` reading reaches only the copies whoever edits remembers, and the copies that are not reached go on asserting against a request shape the service is no longer asked through. The fix is mechanical and changes no response and no assertion: delete the local helpers and import `harness`, `ok`, `text` and `error_code` from `crate::free_tier` (`free_tier::router()` is just `harness().0`), keeping `wire_contract.rs`'s `dispatch` as the one place that needs a free-form target and an optional `content-type`.

## Evidence

The shared statement — `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/free_tier.rs:41-52`:
```
/// A router with only this service mounted, over one shared engine — the same
/// assembly `core/router` performs, minus the other services. The engine comes
/// back too, so a test can age the stored plan the way the clock would.
pub(crate) fn harness() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // In-process tests sign with a placeholder key; signature verification is a
    // front-door setting, not part of what these tests are about.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}
```
and `free_tier.rs:54-56`:
```
fn router() -> MultiServiceRouter {
    harness().0
}
```

Copy 1 — `tests/all/activity_language_code.rs:53-63`:
```
/// This service mounted on one shared engine — the same assembly
/// `core/router` performs, minus the other services.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // In-process tests sign with a placeholder key; signature verification is a
    // front-door setting, not part of what these tests are about.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router
}
```
The request builder, `free_tier.rs:74-98` against `activity_language_code.rs:66-91` — identical bodies, e.g. both:
```
        .uri("https://freetier.us-east-1.amazonaws.com/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AWSFreeTierService.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEMULATOR/20260101/us-east-1/freetier/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=0000",
        )
```
and the readers, `free_tier.rs:101-109` / `:142-148` against `activity_language_code.rs:93-101` / `:103-109`:
```
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {operation} {body}: expected HTTP 200, got {status} with {payload}"
    );
    payload
}
```

The sibling suite on the same rule does NOT copy them — `tests/all/language_code_subtag_rule.rs:24`:
```
use crate::free_tier::{harness, ok, text, ACTIVITIES_PAGE_SIZE_CEILING};
```
and `tests/all/account_plan_window.rs:24` states the rule: "The harness is the one `free_tier.rs` builds."

Copy 2 — `tests/all/wire_contract.rs:52-60`:
```
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // In-process tests sign with a placeholder key; signature verification is
        // a front-door setting, not part of what these tests are about.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }
```
and its `error_code`, `wire_contract.rs:146-155`, byte-identical to `free_tier.rs:111-120` (a third copy sits at `identity_authorization.rs:471`):
```
/// The wire error code (`__type`) of an error body, without its namespace.
fn error_code(payload: &Value) -> String {
    payload["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}
```

Test coverage that must stay unchanged: every test in `tests/all/activity_language_code.rs` (the three `languageCode` consequences its header lists) and in `tests/all/wire_contract.rs` (the announced-media-type table and the reporting-operation not-found rule), plus the ten suites already importing `crate::free_tier` (`language_code_subtag_rule.rs`, `resource_not_found_status.rs`, `stored_position_selection.rs`, `unissued_page_token_offset.rs`, `shared_rules.rs`, `activity_plane_refusals.rs`, `date_time_wire_form.rs`, `validation_message_rules.rs`, `payment_instrument_setting.rs`, `account_plan_window.rs`).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/free_tier.rs` and read `harness()` (lines 41-52), `router()` (54-56), `call()` (73-98), `ok()` (101-109), `error_code()` (111-120) and `text()` (142-148) — the crate's shared harness, which ten suites import.
2. Open `tests/all/activity_language_code.rs` and read lines 53-109: `router()`, `call()`, `ok()` and `text()` are the same bodies again, down to the comment and the hard-coded `authorization` header; the file imports nothing from `crate::free_tier`.
3. Compare with `tests/all/language_code_subtag_rule.rs:24`, the sibling suite about the same `languageCode` rule, which imports `harness`, `ok` and `text` from `crate::free_tier` instead, and with `tests/all/account_plan_window.rs:24` ("The harness is the one `free_tier.rs` builds").
4. Open `tests/all/wire_contract.rs:52-60` and `:146-155`: a third copy of the router assembly and a second byte-identical copy of `error_code` (a third sits at `identity_authorization.rs:471`).
5. Conclude that the request/response-shape rule is stated three times, so editing the shared harness (router assembly, target spelling, signed-request shape, `__type` reading) silently leaves these copies behind.
