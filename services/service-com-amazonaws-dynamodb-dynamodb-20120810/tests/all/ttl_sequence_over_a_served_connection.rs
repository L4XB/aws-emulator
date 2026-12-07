// SPDX-License-Identifier: CC0-1.0

//! A whole Time to Live sequence driven over REAL connections to the served endpoint, one
//! connection per call — the way a stock client walks it.
//!
//! RULE pinned here: **every request the served endpoint accepts is answered with a complete
//! HTTP reply — a status line and a JSON document — whatever the call's outcome, so a client
//! that dials a connection of its own per call always reads a status back; and the reporting
//! read (`DescribeTimeToLive`, which "gives a description of the Time to Live (TTL) status on
//! the specified table") answers the setting the accepted change stored, before the change,
//! between the refusals a further change earns, and after them.**
//!
//! The sibling suites `time_to_live` and `describe_time_to_live_addressing` own what the
//! setting IS and how the table is ADDRESSED, and drive it through the in-process dispatch.
//! What this suite adds is the layer below that: the bytes of each call go out over a fresh
//! TCP connection to an endpoint that is actually SERVING, and each reply is read back off
//! that connection, so a call that was answered with nothing at all — a connection closed
//! before a status line — fails here rather than being invisible to an in-process dispatch
//! that cannot have a transport at all.
//!
//! The rows span what the rule generalises over:
//!
//! * the ATTRIBUTE the sequence expires items by: each published bound of the modelled
//!   1..255 length of `TimeToLiveAttributeName`
//!   (`smithy_query(query="shape", shape="TimeToLiveAttributeName")`) and a conventional
//!   name between them;
//! * the OUTCOME CLASS of the call inside each row's sequence: a served write, a served read,
//!   the three refusals a further change earns (the state in force, the modification
//!   interval, another attribute), a repeated read, and a read of a table that is not there.
//!
//! Nothing here waits for a span: what the clock owes a table's creation and the accepted
//! change is waited out by looking again until the reader reports it settled, under a
//! generous deadline that only bounds a hang.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::state::{
    time_to_live_attribute_mismatch, TIME_TO_LIVE_ALREADY_ENABLED_MESSAGE,
    TIME_TO_LIVE_MODIFIED_TOO_OFTEN_MESSAGE,
};

use crate::emulator::{authorization_header, emulator, error_code, message, REGION};

/// The media type the `awsJson1_0` protocol this service speaks publishes, which is what
/// every call below announces its body under.
const PROTOCOL_MEDIA_TYPE: &str = "application/x-amz-json-1.0";

/// The one key attribute every table here is created with; no row varies it.
const PARTITION_KEY: &str = "Part";

/// How long one exchange may take to be answered before a call gives up. Generous: it bounds
/// a hang, and nothing here waits for the clock.
const REPLY_DEADLINE: Duration = Duration::from_secs(60);

/// How long a look-again loop may run before it calls the wait a hang. Generous slack over
/// the emulator's own transition span: a loaded machine is not a defect, and what the bound
/// is for is that the wait ENDS.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a look-again loop waits before it looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// What a step's reply must state.
#[derive(Debug)]
enum Expect {
    /// A served reply: the member its document must carry, and what that member must be.
    Served(&'static str, Value),
    /// A refusal: the class its `__type` states, and the whole sentence it states.
    Refused(&'static str, String),
}

/// One call of a row's sequence: what it is called, the operation it names, the body it
/// carries, and what its reply must state.
#[derive(Debug)]
struct Step {
    case: String,
    operation: &'static str,
    body: Value,
    expect: Expect,
}

/// One reply as it arrived off the connection: the status it stated and the body it carried.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: String,
}

impl Reply {
    /// The JSON document the reply's body carries, or `Null` when it carries none.
    fn document(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

/// One request/response exchange over a FRESH connection to the endpoint served on `port`.
///
/// The request is written as the bytes of an HTTP/1.1 message and the reply is read back as
/// bytes, so what a step asserts on is what a client reads: the status line and the body.
/// `Connection: close` lets the whole reply be read to the end of the stream.
fn exchange(case: &str, port: u16, operation: &str, body: &Value) -> Reply {
    let payload = body.to_string();
    let request = format!(
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: {PROTOCOL_MEDIA_TYPE}\r\n\
         X-Amz-Target: DynamoDB_20120810.{operation}\r\nAuthorization: {}\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        authorization_header(REGION, "dynamodb"),
        payload.len()
    );

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|error| {
        panic!("case {case:?}: nothing accepts a connection for {operation}: {error}")
    });
    stream
        .set_read_timeout(Some(REPLY_DEADLINE))
        .unwrap_or_else(|error| panic!("case {case:?}: the read deadline is refused: {error}"));
    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|error| panic!("case {case:?}: {operation} is not sent: {error}"));
    stream
        .flush()
        .unwrap_or_else(|error| panic!("case {case:?}: {operation} is not flushed: {error}"));
    let mut answered = Vec::new();
    stream.read_to_end(&mut answered).unwrap_or_else(|error| {
        panic!("case {case:?}: the reply to {operation} is not read: {error}")
    });
    let text = String::from_utf8_lossy(&answered).to_string();

    let (head, body) = text.split_once("\r\n\r\n").unwrap_or_else(|| {
        panic!("case {case:?}: the reply to {operation} must carry a header block, got {text:?}")
    });
    let status_line = head.split("\r\n").next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: {status_line:?} states no status for {operation}")
        });
    Reply {
        status,
        body: body.to_string(),
    }
}

/// Look again at `operation` until the document it answers satisfies `settled`, and answer
/// that document — the waiter loop a client runs for what the CLOCK owes a table or an
/// accepted change.
///
/// Every look must be served: the resource was addressed by a call the service accepted. The
/// wait is bounded by [`SETTLE_DEADLINE`], so a condition that never holds fails naming the
/// last document rather than hanging.
fn served_when(
    case: &str,
    port: u16,
    operation: &str,
    body: &Value,
    settled: impl Fn(&Value) -> bool,
) -> Value {
    let started = Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < SETTLE_DEADLINE {
        let reply = exchange(case, port, operation, body);
        assert_eq!(
            reply.status, 200,
            "case {case:?}: every look at {operation} is served, got {reply:?}"
        );
        last = reply.document();
        if settled(&last) {
            return last;
        }
        std::thread::sleep(LOOK_AGAIN);
    }
    panic!(
        "case {case:?}: {operation} never reported the condition within {SETTLE_DEADLINE:?}, \
         last {last}"
    )
}

/// Drive one step and assert what its reply states.
fn drive_step(port: u16, step: &Step) {
    let case = &step.case;
    let reply = exchange(case, port, step.operation, &step.body);
    let document = reply.document();
    match &step.expect {
        Expect::Served(member, expected) => {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected {} to answer HTTP 200, got {reply:?}",
                step.operation
            );
            assert_eq!(
                &document[*member], expected,
                "case {case:?}: expected {member} to be {expected}, got {document}"
            );
        }
        Expect::Refused(class, stated) => {
            assert_eq!(
                (reply.status, error_code(&document), message(&document)),
                (400, (*class).to_string(), stated.clone()),
                "case {case:?}: expected 400 {class} stating {stated:?}, got {reply:?}"
            );
        }
    }
}

/// The emulator the rows drive — this service over the shared harness's router — served on a
/// loopback port of its own, whose number is answered.
async fn served_port() -> u16 {
    let (endpoint, _served) = emulator_server::serve_on_ephemeral_port(emulator()).await;
    endpoint
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("{endpoint} names no port"))
}

#[tokio::test(flavor = "multi_thread")]
async fn every_call_of_a_ttl_sequence_is_answered_over_its_own_connection() {
    let port = served_port().await;
    tokio::task::spawn_blocking(move || drive(port))
        .await
        .expect("the exchanges run to completion");
}

/// Every row, driven over the wire of the endpoint served on `port`.
fn drive(port: u16) {
    // Rows differ in the attribute the sequence expires items by: each published bound of the
    // modelled 1..255 length of `TimeToLiveAttributeName` and a conventional name between
    // them.
    let longest = "e".repeat(255);
    let rows: [(&str, &str, &str); 3] = [
        ("the shortest attribute", "ttl-wire-shortest", "t"),
        ("a conventional attribute", "ttl-wire-conventional", "expires_at"),
        ("the longest attribute", "ttl-wire-longest", longest.as_str()),
    ];

    for (row, table, attribute) in rows {
        sequence(port, row, table, attribute);
    }
}

/// One row's whole sequence on its own table.
fn sequence(port: u16, row: &str, table: &str, attribute: &str) {
    // The table the sequence runs on, created over the wire and waited out: TTL is a setting
    // of a table that is usable.
    let creating = format!("{row}: the create");
    let created = exchange(
        &creating,
        port,
        "CreateTable",
        &json!({
            "TableName": table,
            "KeySchema": [{"AttributeName": PARTITION_KEY, "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": PARTITION_KEY, "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    );
    assert_eq!(
        (
            created.status,
            created.document()["TableDescription"]["TableName"].clone()
        ),
        (200, json!(table)),
        "case {creating:?}: the create is served for the table it names, got {created:?}"
    );
    served_when(
        &format!("{row}: the wait for the table"),
        port,
        "DescribeTable",
        &json!({"TableName": table}),
        |described| described["Table"]["TableStatus"] == json!("ACTIVE"),
    );

    // Before the change: the reader answers the setting every table is created with, and the
    // change that turns TTL on is served the specification it stored.
    let before = [
        Step {
            case: format!("{row}: the read before any change"),
            operation: "DescribeTimeToLive",
            body: json!({"TableName": table}),
            expect: Expect::Served(
                "TimeToLiveDescription",
                json!({"TimeToLiveStatus": "DISABLED"}),
            ),
        },
        Step {
            case: format!("{row}: the change that turns TTL on"),
            operation: "UpdateTimeToLive",
            body: json!({
                "TableName": table,
                "TimeToLiveSpecification": {"Enabled": true, "AttributeName": attribute},
            }),
            expect: Expect::Served(
                "TimeToLiveSpecification",
                json!({"Enabled": true, "AttributeName": attribute}),
            ),
        },
    ];
    for step in &before {
        drive_step(port, step);
    }

    // The clock owes that change its move out of the transient status: look again until the
    // reader reports it settled, which is what a client does.
    served_when(
        &format!("{row}: the wait for the change"),
        port,
        "DescribeTimeToLive",
        &json!({"TableName": table}),
        |described| described["TimeToLiveDescription"]["TimeToLiveStatus"] == json!("ENABLED"),
    );

    // The attribute a further change names to be told it is not this table's. Derived from
    // the row's own attribute and kept inside the modelled 1..255 length, so the longest row
    // names an attribute of a length the model admits too.
    let other = format!("not-{}", &attribute[..attribute.len().min(200)]);
    let settled = json!({"TimeToLiveStatus": "ENABLED", "AttributeName": attribute});
    let absent = format!("{table}-absent");
    let after = [
        Step {
            case: format!("{row}: the same change once it has settled"),
            operation: "UpdateTimeToLive",
            body: json!({
                "TableName": table,
                "TimeToLiveSpecification": {"Enabled": true, "AttributeName": attribute},
            }),
            expect: Expect::Refused(
                "ValidationException",
                TIME_TO_LIVE_ALREADY_ENABLED_MESSAGE.to_string(),
            ),
        },
        Step {
            case: format!("{row}: the opposite toggle inside the modification interval"),
            operation: "UpdateTimeToLive",
            body: json!({
                "TableName": table,
                "TimeToLiveSpecification": {"Enabled": false, "AttributeName": attribute},
            }),
            expect: Expect::Refused(
                "ValidationException",
                TIME_TO_LIVE_MODIFIED_TOO_OFTEN_MESSAGE.to_string(),
            ),
        },
        Step {
            case: format!("{row}: a change naming another attribute"),
            operation: "UpdateTimeToLive",
            body: json!({
                "TableName": table,
                "TimeToLiveSpecification": {"Enabled": true, "AttributeName": other},
            }),
            expect: Expect::Refused(
                "ValidationException",
                time_to_live_attribute_mismatch(attribute),
            ),
        },
        Step {
            case: format!("{row}: the read after those refusals"),
            operation: "DescribeTimeToLive",
            body: json!({"TableName": table}),
            expect: Expect::Served("TimeToLiveDescription", settled.clone()),
        },
        Step {
            case: format!("{row}: the same read again"),
            operation: "DescribeTimeToLive",
            body: json!({"TableName": table}),
            expect: Expect::Served("TimeToLiveDescription", settled),
        },
        Step {
            case: format!("{row}: a read of a table that is not there"),
            operation: "DescribeTimeToLive",
            body: json!({"TableName": absent.clone()}),
            expect: Expect::Refused(
                "ResourceNotFoundException",
                format!("Requested resource not found: Table: {absent} not found"),
            ),
        },
    ];
    for step in &after {
        drive_step(port, step);
    }
}
