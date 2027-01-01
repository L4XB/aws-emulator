Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 869def26c39c377ee591efda06c087805ee2ae45

# A value that isn't of the expected type is refused as SerializationException, so the modelled ValidationException reason CANNOT_PARSE is never emitted

_Filed: 2027-01-01T13:43:33Z_
_Operation: ListPaymentInstruments | Class: error-response_

> _Note: this issue was identified against the code base at commit `869def26c39c377ee591efda06c087805ee2ae45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every operation of this service declares `ValidationException` (HTTP 400), and the model declares five values for its `@required` `reason` member. One of them exists for exactly one trigger: `CANNOT_PARSE` — "The request body couldn't be parsed, **or a value isn't of the expected type**".

This crate routes that trigger away from the modelled shape altogether. The front gate's stage 2 (`src/service/unreadable_values.rs`, reached from `src/service/gate.rs`) intercepts precisely the class of request the model documents for `CANNOT_PARSE` — a JSON value whose class the modelled type of its member cannot be read from — and answers it under `com.amazon.coral.service#SerializationException`, a shape id no operation of this model declares, with the prose in a capitalized `Message` member this model does not declare either. `CANNOT_PARSE` is consequently unreachable: the string appears in this crate only in the generated value list `VALIDATION_EXCEPTION_REASON_VALUES` (src/ops/types/shared_types.rs:194) and is never constructed anywhere in `src/`.

The crate states its own premise for that choice in so many words — such a value "never became a value, so no operation ran to answer with an error of its own" and "broke no rule this model declares" — and that premise is what the model contradicts: this model DOES declare a refusal for a value that isn't of the expected type, as a `ValidationException` whose `reason` is `CANNOT_PARSE`, so the case is not outside the modelled error surface at all. A client branching on the error code gets a shape the model never mentions for an input the model gives a reason code for, and the `reason` member a client is told to read ("Check `reason` and `fieldList` for the cause") is absent.

The defect is the envelope, not the gate: the fix is for this stage to state the modelled `ValidationException` with `reason: CANNOT_PARSE` for the values it already detects (the top-level walk and the nested `Probe` read both stay as they are). It does not reverse the rule the earlier fixed issue `20261226T013937Z-payments-batchgetfinancialrecord-error-response` introduced — that issue required the service to stop letting the framework's `reason`-less `ValidationException` out and to cover values nested inside a collection; stating `reason: CANNOT_PARSE` honours both, where today the same input is answered with a shape the model does not declare.

## Evidence

The model's documented trigger — `smithy_query(query="shape", shape="ValidationException")`, the `reason` member (`@required`):
```
"reason": {"target": "ValidationExceptionReason", "required": true, ... "doc": "<p>The reason that validation failed. The following values are valid:</p> <ul> <li> <p> <code>CANNOT_PARSE</code> – The request body couldn't be parsed, or a value isn't of the expected type.</p> </li> ..."}
```
and `smithy_query(query="shape", shape="ValidationExceptionReason")`: `"values": ["CANNOT_PARSE", "FIELD_VALIDATION_FAILED", "INVALID_PAGINATION_TOKEN", "UNSUPPORTED_ACTION", "OTHER"]`. `ValidationException` is declared by every operation of this service, `ListPaymentInstruments` included — services/service-com-amazonaws-payments-awspayments/OPERATIONS.md:67: "**Errors:** `AccessDeniedException (HTTP 403)`, `InternalServerException (HTTP 500)`, `ThrottlingException (HTTP 429)`, `ValidationException (HTTP 400)`".

The code that answers that trigger with a non-modelled shape — src/service/unreadable_values.rs:81-98:
```
/// The error code a request carrying a value that cannot be deserialized is refused with:
/// the fully qualified shape the front end that fronts this API names its own
/// deserialization failure by.
///
/// The PROTOCOL's error rather than one of this service's modelled shapes — the value never
/// became a value, so no operation ran to answer with an error of its own.
pub(super) const SERIALIZATION_EXCEPTION: &str = "com.amazon.coral.service#SerializationException";
...
/// Spelled with a capital `M`, which is NOT how this model spells the prose member of its own
/// error shapes (`ValidationException$message`)
pub(super) const MESSAGE_MEMBER: &str = "Message";
```
and the premise the model contradicts — src/service/unreadable_values.rs:11-19:
```
//! * a value whose JSON class the modelled type of its member cannot be read from — a string
//!   where the model declares an integer, a number where it declares a string, a string where
//!   it declares a list — never becomes a value at all. No member was read, so no modelled
//!   constraint was reached and no operation ran: the refusal belongs to the awsJson wire
//!   protocol rather than to any operation of this model. It is answered at HTTP 400 under
//!   [`SERIALIZATION_EXCEPTION`] — the protocol's own error code, which is why it is a shape
//!   id no operation of this model declares
```

Where the gate states it for every operation — src/service/gate.rs:156-167:
```
        if let Some(message) =
            unreadable_values::refusing_sentence(self.read, self.input, protocol, req)
        {
            return Some(stated(
                protocol,
                &unreadable_values::Unreadable::stating(&message),
                &unreadable_values::SERIALIZATION_SCHEMA,
                unreadable_values::SERIALIZATION_EXCEPTION,
                unreadable_values::SERIALIZATION_STATUS,
                unreadable_values::MESSAGE_MEMBER,
                &message,
            ));
        }
```

That the modelled reason is never produced: `grep -n 'CANNOT_PARSE' services/service-com-amazonaws-payments-awspayments` matches only src/ops/types/shared_types.rs:194 — `pub const VALIDATION_EXCEPTION_REASON_VALUES: &[&str] = &["CANNOT_PARSE", "FIELD_VALIDATION_FAILED", "INVALID_PAGINATION_TOKEN", "OTHER", "UNSUPPORTED_ACTION"];` — and the model JSON. The two reasons this crate does construct are `REASON_FIELD_VALIDATION_FAILED` (src/state/refusals.rs:44) and `InvalidPaginationToken::REASON` (src/state/pagination.rs:69).

Test coverage: tests/all/unreadable_request_values.rs pins today's envelope for every operation, stating the reason the model contradicts — lines 6-13:
```
//! RULE: a JSON value whose class the modelled type of its member cannot be read from never
//! becomes a value, so it breaks no rule this model declares. The awsJson1_0 front end refuses
//! it itself — HTTP 400 under the protocol's own
//! `com.amazon.coral.service#SerializationException`, stating the CLASS of value that arrived
//! and the modelled type it could not become, under the capitalized `Message` the front end
//! carries its own prose in
```
with the code asserted at lines 211 and 362 against `const SERIALIZATION_EXCEPTION: &str = "com.amazon.coral.service#SerializationException";` (line 26). The first row of that table is the repro below — lines 50-55: `operation: "ListPaymentInstruments", body: json!({ "maxResults": "25" }), message: "STRING_VALUE can not be converted to an Integer"`.

## Steps to Reproduce

1. POST an awsJson1_0 request with `X-Amz-Target: AWSPayments.ListPaymentInstruments` and body `{"maxResults":"25"}` (a JSON string bound to the modelled `MaxResults` integer).
2. Observe the answer: HTTP 400 with `__type` `com.amazon.coral.service#SerializationException` and the prose under a capitalized `Message`, as src/service/unreadable_values.rs:87/98 and src/service/gate.rs:156-167 state it, and as tests/all/unreadable_request_values.rs:50-55,211 pin it.
3. Compare with the model: `smithy_query(query="shape", shape="ValidationException")` documents `reason` value `CANNOT_PARSE` as "The request body couldn't be parsed, or a value isn't of the expected type", and `ListPaymentInstruments` declares `ValidationException` at HTTP 400 (OPERATIONS.md:67) — so this input class has a modelled refusal with a modelled reason.
4. Grep the crate for that reason: `grep -rn 'CANNOT_PARSE' services/service-com-amazonaws-payments-awspayments/src` returns only the generated value list src/ops/types/shared_types.rs:194; no code path ever constructs a `ValidationException` carrying it, so one of the five reasons the model declares is unreachable while the input it is declared for is answered under a shape id no operation of this model declares.
