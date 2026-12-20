// SPDX-License-Identifier: CC0-1.0

//! Which VALUES of an event a match term is compared against, and what a CIDR
//! block that fixes no bit of an address holds for — end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.TestEventPattern`)
//! through the real `MultiServiceRouter`.
//!
//! Two rules, both about what the matcher compares:
//!
//! 1. A term is compared against the LEAVES a field carries. A scalar is a leaf
//!    and so is every leaf inside a list, while a sub-document and a list holding
//!    no value carry none, and an absent field carries none either — so no term
//!    holds for them. A NEGATIVE term is what makes the distinction observable:
//!    `anything-but` excludes what its comparison matches, so it holds for every
//!    leaf that comparison does not match (a number, `null`, a boolean are not
//!    text a suffix comparison matches) and for nothing that is no leaf at all,
//!    since there is nothing there for a comparison to be about. This is the same
//!    reading `exists` takes of a field ("exists only works on leaf nodes. It
//!    does not work on intermediate nodes").
//! 2. A CIDR block's mask says which leading bits of an address the block fixes,
//!    so the comparison is of those bits and of nothing else: a block that fixes
//!    NONE of them holds for every address it is given, whatever family that
//!    address belongs to, while a block that fixes at least one bit is a block of
//!    one family's address space and an address of the other carries no such bit
//!    to compare. A mask as wide as the family, or wider, names one address
//!    rather than a block and is refused for the notation.
//!
//! The model says nothing about either (`TestEventPattern` takes `EventPattern
//! @required @length(0,4096)` and `Event @required` and answers a single `Result`
//! boolean — `smithy_query(query="operation", operation="TestEventPattern")`), so
//! the rules are the pattern language's own and are asserted through the one
//! operation that answers a verdict.
//!
//! The rows span the classes rather than one case: the leaf rows differ along the
//! JSON type the field carries (string, number, boolean, null, object, empty
//! list, list of leaves, list of objects, absent) and along the match type the
//! negation wraps (`suffix`, `prefix`, `wildcard`, `equals-ignore-case`); the
//! CIDR rows differ along the family the block is written in, the family the
//! address belongs to, and the mask width — zero, one bit, one short of the
//! family's width, and every published bound and one past it.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The emulator: one router carrying only this service over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call to this service.
async fn events(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let credential = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!("AWS4-HMAC-SHA256 Credential={credential}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// An event envelope carrying `detail`, with every field
/// `TestEventPattern$Event` makes mandatory.
fn envelope(detail: Value) -> String {
    json!({
        "version": "0",
        "id": "3de4a4c0-5f6b-4a0e-9a33-7c2f1d905e21",
        "account": engine::emulator_account_id(),
        "source": "com.demo.orders",
        "time": "2026-03-04T10:00:00Z",
        "region": REGION,
        "resources": [],
        "detail-type": "Order Placed",
        "detail": detail,
    })
    .to_string()
}

/// The verdict `TestEventPattern` answers for `pattern` against `event`.
async fn verdict(router: &MultiServiceRouter, case: &str, pattern: &Value, event: &str) -> bool {
    let (status, body) = events(
        router,
        "TestEventPattern",
        &json!({ "EventPattern": pattern.to_string(), "Event": event }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a verdict (HTTP 200), got {status} {body}"
    );
    body.get("Result")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| panic!("case {case:?}: expected a Result boolean, got {body}"))
}

#[tokio::test]
async fn a_negated_comparison_holds_for_leaves_and_for_nothing_that_is_no_leaf() {
    let router = emulator();
    // `anything-but` over a nested string comparison, which no value of a type
    // that comparison cannot be made about matches.
    let pattern = json!({ "detail": { "size": [{ "anything-but": { "suffix": ".tmp" } }] } });

    // (case, the value `detail.size` carries, whether the negation holds)
    let rows: [(&str, Value, bool); 11] = [
        // Leaves the comparison is made about: the suffix decides.
        ("a string the suffix matches", json!(".tmp"), false),
        ("a string the suffix does not match", json!("x.txt"), true),
        // Leaves the comparison cannot be made about: it matches none of them,
        // so the negation holds.
        ("a number", json!(7), true),
        ("a float", json!(1.5), true),
        ("null", json!(null), true),
        ("a boolean", json!(true), true),
        // Values that carry no leaf at all: nothing is there to compare.
        ("an object", json!({ "name": "x.txt" }), false),
        ("an empty object", json!({}), false),
        ("an empty list", json!([]), false),
        ("a list carrying objects only", json!([{ "name": "x.txt" }]), false),
        // A list offers the leaves its own members carry, so one escaping leaf
        // beside a sub-document is enough.
        ("a list carrying an object and a leaf", json!([{ "a": 1 }, "x.txt"]), true),
    ];

    for (case, size, held) in rows {
        let event = envelope(json!({ "size": size }));
        let answered = verdict(&router, case, &pattern, &event).await;
        assert_eq!(
            answered, held,
            "case {case:?}: expected Result {held} for detail.size, got {answered}"
        );
    }

    // An ABSENT field carries no leaf either, whichever path is missing.
    for (case, detail) in [
        ("the field itself absent", json!({ "other": "x.txt" })),
        ("the field's parent absent", json!({})),
    ] {
        let event = envelope(detail);
        let answered = verdict(&router, case, &pattern, &event).await;
        assert!(
            !answered,
            "case {case:?}: expected Result false for an absent field, got {answered}"
        );
    }
}

#[tokio::test]
async fn the_leaf_rule_holds_for_every_comparison_a_negation_wraps() {
    let router = emulator();
    // The same reading, whichever string comparison the negation wraps: an
    // object carries no leaf, so no negation holds for it, while a number is a
    // leaf none of those comparisons matches and every negation holds for it.
    let comparisons: [(&str, Value); 4] = [
        ("suffix", json!({ "suffix": ".tmp" })),
        ("prefix", json!({ "prefix": "tmp" })),
        ("wildcard", json!({ "wildcard": "*.tmp" })),
        ("equals-ignore-case", json!({ "equals-ignore-case": "X.TMP" })),
    ];

    for (case, comparison) in comparisons {
        let pattern = json!({ "detail": { "size": [{ "anything-but": comparison }] } });
        let object = envelope(json!({ "size": { "name": "x.txt" } }));
        let number = envelope(json!({ "size": 7 }));
        let on_object = verdict(&router, case, &pattern, &object).await;
        assert!(
            !on_object,
            "case {case:?}: expected Result false where the field carries no leaf, got {on_object}"
        );
        let on_number = verdict(&router, case, &pattern, &number).await;
        assert!(
            on_number,
            "case {case:?}: expected Result true for a leaf the comparison cannot match, got \
             {on_number}"
        );
    }
}

#[tokio::test]
async fn a_block_that_fixes_no_bit_holds_for_every_address_it_is_given() {
    let router = emulator();

    // (case, the block, the address, whether the address is inside it)
    let rows: [(&str, &str, &str, bool); 12] = [
        // A mask of zero bits fixes nothing, so it holds whatever family the
        // address belongs to.
        ("an IPv4 catch-all against an IPv4 address", "0.0.0.0/0", "192.0.2.10", true),
        ("an IPv4 catch-all against an IPv6 address", "0.0.0.0/0", "2001:db8::9", true),
        ("an IPv6 catch-all against an IPv6 address", "::/0", "2001:db8::9", true),
        ("an IPv6 catch-all against an IPv4 address", "::/0", "192.0.2.10", true),
        (
            // Written from an address INSIDE the block, which names the same
            // block: the bits past the mask are masked off.
            "a zero-bit mask written from a host address",
            "198.51.100.7/0",
            "2001:db8::9",
            true,
        ),
        // One bit IS fixed, so the comparison is about that bit: an address of
        // the other family carries none to compare.
        ("a one-bit IPv4 block against an address in it", "0.0.0.0/1", "127.0.0.1", true),
        ("a one-bit IPv4 block against an address outside it", "0.0.0.0/1", "192.0.2.10", false),
        ("a one-bit IPv4 block against an IPv6 address", "0.0.0.0/1", "2001:db8::9", false),
        ("a one-bit IPv6 block against an address in it", "8000::/1", "8001::1", true),
        ("a one-bit IPv6 block against an IPv4 address", "8000::/1", "192.0.2.10", false),
        // The narrowest block each family admits, one bit short of its width.
        ("the narrowest IPv4 block, holding its pair", "10.0.1.6/31", "10.0.1.7", true),
        ("the narrowest IPv6 block, holding its pair", "2001:db8::2/127", "2001:db8::3", true),
    ];

    for (case, block, address, inside) in rows {
        let pattern = json!({ "detail": { "peer": [{ "cidr": block }] } });
        let event = envelope(json!({ "peer": address }));
        let answered = verdict(&router, case, &pattern, &event).await;
        assert_eq!(
            answered, inside,
            "case {case:?}: expected {block} to answer {inside} for {address}, got {answered}"
        );
    }
}

#[tokio::test]
async fn a_mask_as_wide_as_the_family_names_no_block() {
    let router = emulator();
    let event = envelope(json!({ "peer": "192.0.2.10" }));

    // (case, the block, the reason the notation states for it) — each family's
    // published width, and one past it.
    let rows: [(&str, &str, &str); 4] = [
        ("an IPv4 mask as wide as the family", "10.0.1.7/32", "IPv4 mask bits must be < 32"),
        ("an IPv4 mask past the family's width", "10.0.0.0/33", "IPv4 mask bits must be < 32"),
        (
            "an IPv6 mask as wide as the family",
            "2001:db8::1/128",
            "IPv6 mask bits must be < 128",
        ),
        (
            "an IPv6 mask past the family's width",
            "2001:db8::/129",
            "IPv6 mask bits must be < 128",
        ),
    ];

    for (case, block, reason) in rows {
        let pattern = json!({ "detail": { "peer": [{ "cidr": block }] } });
        let (status, body) = events(
            &router,
            "TestEventPattern",
            &json!({ "EventPattern": pattern.to_string(), "Event": event }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {block} to be refused, got {status} {body}"
        );
        let message = body
            .get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            message,
            format!("Event pattern is not valid. Reason: {reason}"),
            "case {case:?}: expected the notation's own reason, got {message:?}"
        );
    }
}
