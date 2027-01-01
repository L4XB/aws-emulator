Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 6b18b3bf055907a8337bdbe8d6182cc66c198ba7

# A timestamp sent as text that is no instant escapes every gate stage and is answered with a ValidationException carrying no reason

_Filed: 2027-01-01T16:35:17Z_
_Operation: ListFinancialRecords | Class: error-response_

> _Note: this issue was identified against the code base at commit `6b18b3bf055907a8337bdbe8d6182cc66c198ba7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListFinancialRecords` is the only operation of this service whose input carries `Timestamp` members (`issuedAfter`, `issuedBefore`), and the model puts no `@timestampFormat` on them, so under awsJson1_0 they are read as epoch-seconds. The workspace's class check treats a JSON STRING as readable into a `Timestamp` (that is its documented answer, with a test row to that effect), so a request such as `{"types":["INVOICE"],"issuedAfter":"2026-01-01T00:00:00Z"}` passes this service's front gate untouched, and the codec then fails on it with `invalid timestamp: ...`.

No layer of the gate owns that failure:

* stage 2 (`unreadable_values`) deliberately records nothing — its own `value_class` only recognises a codec refusal about a JSON CLASS, and its doc names "text that is no instant" among the failures it hands on;
* stage 3 (`validation`) finds nothing — the shared collector is documented as empty for a failure that is not a constraint refusal;
* stage 4 (`union_arity`) is not even wired for this operation (`Gated::gating::<Records<Eng>>`, no `arity`).

The request therefore reaches the framework's pre-dispatch renderer, which answers HTTP 400 with `{"__type":"ValidationException","message":"<codec prose>"}` — a body with no `reason` and no `fieldList`. That is exactly the envelope this service's front gate exists to prevent, and the crate says so in its own words: "the `ValidationException` it would get is itself invalid, because the modelled shape requires a `reason` a codec failure has none of". The model declares `ValidationException$reason` `@required`, and documents a reason for precisely this input class (`CANNOT_PARSE` — "The request body couldn't be parsed, or a value isn't of the expected type").

This is NOT the gap the fixed issue `20261226T013937Z-payments-batchgetfinancialrecord-error-response` closed (a value whose CLASS cannot be read, nested inside `keys`) — a string IS a readable class for a timestamp, so the nested `Probe` added by that fix records nothing here. Nor is it the open `ListPaymentInstruments` `CANNOT_PARSE` issue, whose fix (reword the `SERIALIZATION_EXCEPTION` envelope that stage 2 states) would not touch this path, because stage 2 never fires for it.

## Evidence

MODEL — `smithy_query(query="shape", shape="ValidationException")`:

> `"reason": {"target": "ValidationExceptionReason", "required": true, ... "doc": "...<code>CANNOT_PARSE</code> – The request body couldn't be parsed, or a value isn't of the expected type..."}`

MODEL — `smithy_query(query="shape", shape="ListFinancialRecordsRequest")`, the two timestamp members carry no `@timestampFormat`:

> `"issuedAfter": {"target": "Timestamp", "doc": "<p>The earliest date and time to return records for, inclusive..."}`

THE CRATE'S OWN STATEMENT THAT ANOTHER LAYER OWNS THIS CASE — `services/service-com-amazonaws-payments-awspayments/src/service/unreadable_values.rs:65-68`:

```
//! A read that fails for a reason that is NOT the class of a value — an absent `@required`
//! member, a union set other than once, text that is no instant, a value outside a declared
//! value set — records nothing here and is left to the layers that own it
//! ([`super::validation`], [`super::union_arity`]).
```

and `src/service/unreadable_values.rs:240-248` (`value_class`):

```
/// The CLASS of JSON value a codec refusal is about, or `None` when the refusal is not about a
/// value's class at all.
...
/// codec failure — an absent member, a union set other than once, text that is no instant, a
/// truncated body — says nothing about a JSON class and is left to the layers that own it.
```

with the recorder gated on that answer — `src/service/unreadable_values.rs:227-230`:

```rust
fn note(found: &RefCell<Option<String>>, target: ShapeType, error: SerdeError) -> SerdeError {
    let Some(class) = value_class(&error) else {
        return error;
    };
```

NEITHER NAMED LAYER OWNS IT. `validation` collects only constraint violations — `services/common/src/validation.rs:265-271`:

> "Every violation that refuses `req` before `O`'s handler runs — a `@required` member absent, or a value outside a declared constraint ... **Empty when the request satisfies the model, and empty for a failure that is NOT a refusal (a body the codec cannot read at all, a member of the wrong type), which the framework's own walk answers in its own envelope.**"

and `union_arity` is not wired for this operation — `src/service.rs:118` `Gated::gating::<Records<Eng>>(Arc::clone(engine)),` with `src/service/gate.rs:103` `arity: None,` (only `carrying_a_union`, used for `BatchGetFinancialRecord` at `src/service.rs:120`, sets it).

THE PREMISE THE CRATE ITSELF STATES ABOUT THAT OUTCOME — `src/service/unreadable_values.rs:28-33`:

```
//! mapper — that tells an unreadable payload (not retryable; fix the serializer) from a
//! rejected value (fix the input) keys off exactly that code, and the `ValidationException` it
//! would get is itself invalid, because the modelled shape requires a `reason` a codec failure
//! has none of.
```

WHY THE STRING GETS PAST STAGE 2 — `services/common/src/json_wire_values.rs:266-272` accepts a string for a timestamp:

```rust
        Value::String(_) => matches!(
            target,
            ShapeType::String
                | ShapeType::Blob
                | ShapeType::Timestamp
```

pinned by its own row, `services/common/src/json_wire_values.rs:597`:

```rust
            ("text into a timestamp", json!("2026-01-01T00:00:00Z"), ShapeType::Timestamp, true),
```

WHERE THE READ THEN FAILS — `vendor/smithy-schema-server/src/json.rs:1009-1020`:

```rust
    fn read_timestamp(&mut self, schema: &Schema) -> Result<DateTime, SerdeError> {
        let format = timestamp_format(schema.timestamp_format().map(|t| t.format()));
        ...
            Token::ValueString { value, .. } => {
                let s = unescape(value)?;
                DateTime::from_str(&s, format)
                    .map_err(|e| SerdeError::custom(format!("invalid timestamp: {e}")))
```

with the default format at `vendor/smithy-schema-server/src/json.rs:44-49`: `Some(TimestampFormat::EpochSeconds) | None => Format::EpochSeconds,` — so an ISO-8601 string is refused by the codec, and the refusal text carries no "expected ..., got ..." tail for `value_class` to read.

WHAT THE CALLER GETS — `vendor/smithy-server-runtime/src/pre_dispatch.rs:447` and `:464`:

```rust
        ProtocolError::Serde(e) => (400, "ValidationException", serde_message(&e)),
...
    let body = format!(r#"{{"__type":"{type_name}","message":"{message}"}}"#);
```

— a `ValidationException` with neither `reason` nor `fieldList`.

TEST COVERAGE — the suite covers only the CLASS case for these members, `tests/all/unreadable_request_values.rs:110-115`:

```rust
        Unreadable {
            case: "an issued-after bound sent as a list",
            operation: "ListFinancialRecords",
            body: json!({ "types": ["INVOICE"], "issuedAfter": [1_764_288_000] }),
            message: "ARRAY_VALUE can not be converted to a Timestamp",
        },
```

No case in `tests/all/` sends a STRING for `issuedAfter`/`issuedBefore` (grep for `issuedAfter` matches only that row, `:392`, `:401` and the filter cases in `tests/all/financial_records.rs`, all of which send numbers), so nothing pins today's answer for this input.

## Steps to Reproduce

1. POST an awsJson1_0 request with `X-Amz-Target: AWSPayments.ListFinancialRecords` and body `{"types":["INVOICE"],"issuedAfter":"2026-01-01T00:00:00Z"}` (a JSON string bound to the modelled `Timestamp` member).
2. Observe stage 2 of the gate passes it: `unreadable_values::sentence` asks `service_common::json_wire_values::reads_as(ShapeType::Timestamp, Value::String(..))`, which answers `true` (json_wire_values.rs:266-272, test row :597), and `nested_sentence` records nothing because `value_class` (unreadable_values.rs:240-273) finds no JSON class in the codec's `invalid timestamp: ...` text.
3. Observe stage 3 passes it: `service_common::validation::refusing_violations` is documented (validation.rs:265-271) as empty for a failure that is not a constraint refusal, so `validation::refusal_of` returns `None`.
4. Observe stage 4 does not run: `ListFinancialRecords` is gated with `Gated::gating` (src/service.rs:118), which sets `arity: None` (src/service/gate.rs:103).
5. Observe the answer: HTTP 400 with `{"__type":"ValidationException","message":"invalid timestamp: ..."}` from vendor/smithy-server-runtime/src/pre_dispatch.rs:447,464 — no `reason`, although `smithy_query(query="shape", shape="ValidationException")` declares `reason` `@required` and documents `CANNOT_PARSE` for "a value isn't of the expected type".
6. Compare with the crate's own statement at src/service/unreadable_values.rs:28-33 that such a `ValidationException` "is itself invalid, because the modelled shape requires a `reason` a codec failure has none of", and with unreadable_values.rs:65-68, which says "text that is no instant" is "left to the layers that own it" — neither of the two layers it names states anything for it.
