// SPDX-License-Identifier: CC0-1.0

//! WHICH Amazon Connect instance this service may be used with, driven end to end over the
//! wire (restJson1) through the same `MultiServiceRouter` the production router serves with.
//!
//! THE RULE UNDER TEST: every operation of this service addresses one Connect instance, and
//! Amazon Connect owns the instance registry — so a request naming an identifier the account
//! holds no instance under is refused with the modelled `AccessDeniedException` (HTTP 403)
//! carrying the fixed sentence, before the operation reads or writes anything, whichever
//! operation it is and whichever form the identifier takes. An instance the account DOES hold
//! is served.
//!
//! The order a request is decided in is under test too, because the refusal has to come in
//! the right place: a modelled constraint this service judges ahead of the instance is
//! refused with the modelled `ValidationException` (400, carrying `Message`, `Reason` and
//! `FieldList`) whether or not the instance resolves, while the instance identifier's own
//! clause and a numeric bound are answered by the authorization refusal.
//!
//! The rows span what the rule generalises over: the operation (all six), the form of the
//! identifier (the id, the instance's ARN, and an identifier of no instance form at all),
//! whether the account holds the instance (never, held, and held then deleted), and what else
//! the request carries (a member absent, a value outside its set, a value outside its range).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;
use service_com_amazonaws_connectscheduling_amazonconnectscheduling::state;
use smithy_server_runtime::MultiServiceRouter;

/// The region every row signs for, and the one the registered instances live in.
const REGION: &str = "us-east-1";

/// An instance id of the form `InstanceIdOrArn` requires.
const INSTANCE: &str = "33333333-4444-5555-6666-777777777777";

/// A second instance of the same form, which no row gives the account.
const UNHELD_INSTANCE: &str = "88888888-9999-aaaa-bbbb-cccccccccccc";

/// An identifier of no instance form at all: outside `InstanceIdOrArn`'s `@pattern`, which is
/// the member's own clause and so is answered by the authorization refusal.
const MALFORMED_INSTANCE: &str = "not-an-instance-id";

const USER: &str = "user-7";
const ACTIVITY: &str = "vacation";

/// A `TimeOffId` of the modelled form (`^[a-z0-9-]+$`, len 1..64) that no create minted.
const SOME_TIME_OFF_ID: &str = "to-0000000000000001";

/// What this service answers a caller that may not use the instance its request names, and the
/// status and shape name the model gives that error.
const NOT_AUTHORIZED: &str = "Caller is not authorized to access the requested instance.";
const DENIED: (u16, &str) = (403, "AccessDeniedException");

/// The modelled refusal of a request's own values.
const INVALID: (u16, &str) = (400, "ValidationException");

/// The ARN form of an instance identifier, which `InstanceIdOrArn` also admits.
fn instance_arn(instance: &str) -> String {
    format!(
        "arn:aws:connect:{REGION}:{}:instance/{instance}",
        ::engine::emulator_account_id()
    )
}

/// Percent-encode an `@httpLabel` value the way an SDK does: a non-greedy label is ONE path
/// segment, so the `:` and `/` of an ARN travel encoded.
fn label(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            ':' => "%3A".to_string(),
            '/' => "%2F".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// The emulator under test: one shared engine, mounted in the router the production boot path
/// assembles.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_connectscheduling_amazonconnectscheduling::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// Give the account the Connect instance `instance`, in Amazon Connect's own instance
    /// registry inside this emulator's engine — the registry every operation of this service
    /// resolves its `InstanceId` against. Written through the registration seam that crate
    /// exposes, which writes the record `CreateInstance` writes.
    fn given_connect_instance(&self, instance: &str) {
        assert!(
            connect_state::register_instance(&*self.engine, REGION, instance),
            "instance {instance:?}: Amazon Connect's registry took no record"
        );
    }

    /// Take the account's instance back out of that registry, as Connect's `DeleteInstance`
    /// does.
    fn instance_deleted(&self, instance: &str) {
        assert!(
            connect_state::deregister_instance(&*self.engine, instance),
            "instance {instance:?}: Amazon Connect's registry held no record to remove"
        );
    }

    /// Call `path` with `method` and an optional JSON body, and answer the status, the
    /// `x-amzn-errortype` header and the parsed body.
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Option<String>, Value) {
        let payload = body.map(Value::to_string).unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://connect.{REGION}.amazonaws.com{path}"))
            .header("host", format!("connect.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/connect/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(bytes::Bytes::from(payload))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let errortype = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: response body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        (status, errortype, parsed)
    }

    /// One operation of this service, addressed at `instance` and carrying `body` merged over
    /// that operation's own request.
    async fn operation(
        &self,
        operation: &str,
        instance: &str,
        extra: &Value,
    ) -> (u16, Option<String>, Value) {
        let instance = label(instance);
        let user = label(USER);
        let (method, path, mut body) = match operation {
            "CreateTimeOff" => (
                "POST",
                format!("/scheduling/instances/{instance}/users/{user}/timeoffs"),
                create_body(),
            ),
            "GetTimeOff" => (
                "GET",
                format!(
                    "/scheduling/instances/{instance}/users/{user}/timeoffs/{}",
                    label(SOME_TIME_OFF_ID)
                ),
                Value::Null,
            ),
            "ApproveTimeOff" | "RejectTimeOff" | "CancelTimeOff" => (
                "POST",
                format!(
                    "/scheduling/instances/{instance}/users/{user}/timeoffs/{}/{}",
                    label(SOME_TIME_OFF_ID),
                    operation.trim_end_matches("TimeOff").to_lowercase()
                ),
                json!({}),
            ),
            "PutTimeOffBalance" => (
                "PUT",
                format!(
                    "/scheduling/instances/{instance}/users/{user}/timeoff-balances/{}",
                    label(ACTIVITY)
                ),
                json!({ "Balance": { "Value": 480, "Unit": "MINUTES" } }),
            ),
            other => panic!("{other} is not an operation of this service"),
        };
        if let (Some(fields), Some(overrides)) = (body.as_object_mut(), extra.as_object()) {
            for (member, value) in overrides {
                match value {
                    Value::Null => fields.remove(member),
                    carried => fields.insert(member.clone(), carried.clone()),
                };
            }
        }
        let payload = (!body.is_null()).then_some(body);
        self.call(method, &path, payload.as_ref()).await
    }

    /// How many time off requests and balances this service holds for `instance`.
    fn stored(&self, instance: &str) -> (usize, usize) {
        let store = state::service_state(&*self.engine).expect("the store");
        let store = store.lock();
        match store.instance(instance) {
            Some(held) => (held.time_offs.len(), held.balances.len()),
            None => (0, 0),
        }
    }
}

/// A well-formed `CreateTimeOff` request, which every row varies from.
fn create_body() -> Value {
    json!({
        "ShiftActivityId": ACTIVITY,
        "StartAt": 1_900_000_000,
        "EndAt": 1_900_028_800,
        "ApprovalType": "AWAIT_APPROVAL",
    })
}

/// Every operation this service publishes (`smithy_query(query="digest")`).
const OPERATIONS: [&str; 6] = [
    "CreateTimeOff",
    "GetTimeOff",
    "ApproveTimeOff",
    "RejectTimeOff",
    "CancelTimeOff",
    "PutTimeOffBalance",
];

/// RULE: a request naming an instance the account holds no record of is refused 403
/// `AccessDeniedException` with the fixed sentence — whichever operation it is, whichever form
/// the identifier takes, and whether the account never held it or held it and deleted it — and
/// the refusal writes nothing.
#[tokio::test]
async fn an_instance_the_account_does_not_hold_is_refused_for_every_operation() {
    let emulator = Emulator::new();
    // The one instance the account holds, so the refusals below are about the instance each
    // row names and not about this service refusing everything.
    emulator.given_connect_instance(INSTANCE);
    emulator.given_connect_instance(UNHELD_INSTANCE);
    emulator.instance_deleted(UNHELD_INSTANCE);

    // (case, the identifier the request names)
    let unauthorized: [(&str, String); 4] = [
        ("an id the account never held", MALFORMED_INSTANCE.to_string()),
        (
            "an id of the modelled form the account never held",
            "11111111-1111-1111-1111-111111111111".to_string(),
        ),
        (
            "the ARN of an instance the account never held",
            instance_arn("22222222-2222-2222-2222-222222222222"),
        ),
        (
            "an instance the account held and deleted",
            UNHELD_INSTANCE.to_string(),
        ),
    ];

    for operation in OPERATIONS {
        for (case, instance) in &unauthorized {
            let (status, errortype, body) =
                emulator.operation(operation, instance, &json!({})).await;
            assert_eq!(
                (status, errortype.as_deref()),
                (DENIED.0, Some(DENIED.1)),
                "case {operation} with {case:?}: expected {DENIED:?}, got {status} \
                 {errortype:?} with {body}"
            );
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(NOT_AUTHORIZED),
                "case {operation} with {case:?}: expected the fixed sentence, got {body}"
            );
            assert_eq!(
                emulator.stored(instance),
                (0, 0),
                "case {operation} with {case:?}: a refused call must store nothing"
            );
        }
    }
}

/// RULE: the same calls, against an instance the account DOES hold, reach the operation — so
/// the gate decides WHICH instance may be used rather than refusing the service.
#[tokio::test]
async fn an_instance_the_account_holds_is_served() {
    let emulator = Emulator::new();
    emulator.given_connect_instance(INSTANCE);

    // (case, the form the request addresses the instance by)
    let addressed: [(&str, String); 2] = [
        ("by its id", INSTANCE.to_string()),
        ("by its ARN", instance_arn(INSTANCE)),
    ];
    for (case, instance) in &addressed {
        let (status, errortype, body) = emulator
            .operation("CreateTimeOff", instance, &json!({}))
            .await;
        assert_eq!(
            (status, errortype.as_deref()),
            (200, None),
            "case a create {case}: expected the create to be served, got {status} {errortype:?} \
             with {body}"
        );
        let time_off_id = body
            .get("TimeOffId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case a create {case}: no TimeOffId in {body}"))
            .to_string();

        // And the stored record reads back through the implemented reader, so the served call
        // really wrote what it answered.
        let (status, errortype, read) = emulator
            .call(
                "GET",
                &format!(
                    "/scheduling/instances/{}/users/{}/timeoffs/{}",
                    label(instance),
                    label(USER),
                    label(&time_off_id)
                ),
                None,
            )
            .await;
        assert_eq!(
            (status, errortype.as_deref()),
            (200, None),
            "case a read {case}: expected the stored request to read back, got {status} \
             {errortype:?} with {read}"
        );
        assert_eq!(
            read.get("Status").and_then(Value::as_str),
            Some("AWAITING_APPROVAL"),
            "case a read {case}: expected the status the create stored, got {read}"
        );

        // A balance write is served for the same instance, and is held for it.
        let (status, errortype, body) = emulator
            .operation("PutTimeOffBalance", instance, &json!({}))
            .await;
        assert_eq!(
            (status, errortype.as_deref()),
            (200, None),
            "case a balance write {case}: expected it to be served, got {status} {errortype:?} \
             with {body}"
        );
    }
    let (requests, balances) = emulator.stored(INSTANCE);
    assert_eq!(
        (requests, balances),
        (2, 1),
        "the served calls must be the records the instance holds, got {requests} requests and \
         {balances} balances"
    );
}

/// RULE: a modelled constraint this service judges ahead of the instance is refused with the
/// modelled `ValidationException` — carrying `Message`, `Reason` and the `FieldList` naming the
/// field — whether or not the instance resolves; the instance identifier's own clause and a
/// numeric bound are answered by the authorization refusal instead.
#[tokio::test]
async fn the_requests_own_values_are_judged_before_the_instance_except_two_classes() {
    let emulator = Emulator::new();
    emulator.given_connect_instance(INSTANCE);

    /// One row: a case name, the operation, what the request carries beyond its own, the
    /// answer for an instance the account does NOT hold, and the field a refusal names.
    type Row = (
        &'static str,
        &'static str,
        Value,
        (u16, &'static str),
        Option<&'static str>,
    );
    let rows: [Row; 5] = [
        (
            "a required member absent",
            "CreateTimeOff",
            json!({ "ApprovalType": null }),
            INVALID,
            Some("ApprovalType"),
        ),
        (
            "a value outside its enumerated set",
            "PutTimeOffBalance",
            json!({ "Balance": { "Value": 60, "Unit": "FORTNIGHTS" } }),
            INVALID,
            Some("Balance.Unit"),
        ),
        (
            "a value outside its declared length",
            "CreateTimeOff",
            json!({ "Description": "" }),
            INVALID,
            Some("Description"),
        ),
        (
            "a value outside its declared range",
            "PutTimeOffBalance",
            json!({ "Balance": { "Value": 99_999_999i64, "Unit": "MINUTES" } }),
            DENIED,
            None,
        ),
        (
            "nothing but the instance",
            "CreateTimeOff",
            json!({}),
            DENIED,
            None,
        ),
    ];

    for (case, operation, extra, expected, field) in &rows {
        // Against an instance the account does not hold: the class decides which refusal.
        let (status, errortype, body) = emulator
            .operation(operation, "11111111-1111-1111-1111-111111111111", extra)
            .await;
        assert_eq!(
            (status, errortype.as_deref()),
            (expected.0, Some(expected.1)),
            "case {case:?} on an unheld instance: expected {expected:?}, got {status} \
             {errortype:?} with {body}"
        );
        match field {
            Some(named) => {
                assert_eq!(
                    (
                        body.get("Reason").and_then(Value::as_str),
                        body.pointer("/FieldList/0/Name").and_then(Value::as_str),
                    ),
                    (Some("FIELD_VALIDATION_FAILED"), Some(*named)),
                    "case {case:?}: expected the reason and the field it names, got {body}"
                );
                assert_eq!(
                    body.get("Message").and_then(Value::as_str),
                    body.pointer("/FieldList/0/Message").and_then(Value::as_str),
                    "case {case:?}: expected the message to state the field's own rule, got \
                     {body}"
                );
            }
            None => assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(NOT_AUTHORIZED),
                "case {case:?}: expected the authorization refusal, got {body}"
            ),
        }

        // And against an instance the account DOES hold, every one of them is the request's own
        // refusal: the two classes above are answered once the instance has resolved.
        let (status, errortype, body) = emulator.operation(operation, INSTANCE, extra).await;
        assert_eq!(
            (status, errortype.as_deref()),
            match case {
                &"nothing but the instance" => (200, None),
                _ => (INVALID.0, Some(INVALID.1)),
            },
            "case {case:?} on a held instance: got {status} {errortype:?} with {body}"
        );
    }
}

/// RULE: the sentences a refusal of a modelled constraint states are built from the member's
/// own constraint as the MODEL declares it — the bound, the expression without its anchors, or
/// the value set in the order this service publishes for that enum.
#[tokio::test]
async fn a_constraint_refusal_states_the_members_own_rule() {
    let emulator = Emulator::new();
    emulator.given_connect_instance(INSTANCE);

    // (case, the operation, what the request carries, the sentence the refusal states)
    let rows: [(&str, &str, Value, &str); 4] = [
        (
            "a required member absent",
            "CreateTimeOff",
            json!({ "ApprovalType": null }),
            "ApprovalType is required.",
        ),
        (
            "a value outside its enumerated set",
            "CreateTimeOff",
            json!({ "ApprovalType": "WHENEVER" }),
            "ApprovalType must satisfy enum value set: [AUTOMATIC, AWAIT_APPROVAL].",
        ),
        (
            "a nested value outside its enumerated set",
            "PutTimeOffBalance",
            json!({ "Balance": { "Value": 60, "Unit": "FORTNIGHTS" } }),
            "Balance.Unit must satisfy enum value set: [HOURS, DAYS, MINUTES].",
        ),
        (
            "a value under its declared length",
            "CreateTimeOff",
            json!({ "Description": "" }),
            "Description must have length greater than or equal to 1.",
        ),
    ];

    for (case, operation, extra, sentence) in &rows {
        let (status, errortype, body) = emulator.operation(operation, INSTANCE, extra).await;
        assert_eq!(
            (status, errortype.as_deref()),
            (INVALID.0, Some(INVALID.1)),
            "case {case:?}: expected {INVALID:?}, got {status} {errortype:?} with {body}"
        );
        assert_eq!(
            (
                body.get("Message").and_then(Value::as_str),
                body.pointer("/FieldList/0/Message").and_then(Value::as_str),
            ),
            (Some(*sentence), Some(*sentence)),
            "case {case:?}: expected the refusal to state {sentence:?}, got {body}"
        );
    }

    // A label's own expression, which travels in the URI rather than in the body.
    let (status, errortype, body) = emulator
        .call(
            "GET",
            &format!(
                "/scheduling/instances/{}/users/{}/timeoffs/{}",
                label(INSTANCE),
                label(USER),
                label("Upper_Case_Id")
            ),
            None,
        )
        .await;
    assert_eq!(
        (status, errortype.as_deref()),
        (INVALID.0, Some(INVALID.1)),
        "case \"a label outside its expression\": expected {INVALID:?}, got {status} \
         {errortype:?} with {body}"
    );
    assert_eq!(
        body.get("Message").and_then(Value::as_str),
        Some("TimeOffId must satisfy regular expression pattern: [a-z0-9-]+."),
        "case \"a label outside its expression\": expected the member's own expression, got {body}"
    );
}
