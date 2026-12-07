// SPDX-License-Identifier: CC0-1.0

//! The Amazon Keyspaces DATA plane over the whole mounted service set: the Cassandra
//! native-protocol endpoint this emulator publishes, dialled with the credential IAM minted
//! for it, serving the rows of the tables the Keyspaces control plane created.
//!
//! The RULE under test: **a service whose data plane is a native-protocol endpoint answers
//! that protocol on an address a client of this machine can reach, and serves the rows of the
//! very tables its control plane holds.** Amazon Keyspaces models no operation that writes or
//! reads a row — a client stores and queries rows over the Apache Cassandra native binary
//! protocol — so the row-level behaviour of the service is observable only through that
//! endpoint:
//!
//! * a read restricted to one partition returns THAT partition's rows and no other's, in the
//!   clustering order the table DECLARED, and an `ORDER BY` either keeps that order or
//!   reverses it;
//! * a statement naming a table its keyspace does not have is refused with an invalid-query
//!   error whose message is `unconfigured table <keyspace>.<table>`, before anything is
//!   applied — so the refused write stores nothing and the table, once created, is empty;
//! * the connection is authenticated with the service-specific credential IAM issued for
//!   `cassandra.amazonaws.com`, and nothing else.
//!
//! Three crates have to agree for the rule to hold — IAM mints the credential and keeps the
//! verifier of its secret, the Keyspaces control plane creates the keyspace and the table, and
//! the Keyspaces data plane serves the protocol over the socket the core opened — so the suite
//! lives here rather than in any one of them.
//!
//! The rows of each case differ along what the rule generalises over: the direction a
//! clustering column declared (`ASC` and `DESC`), the direction an `ORDER BY` asks for, the
//! shape of the range (each comparison, open and closed, and a limit), which partition is
//! restricted, which statement kind names the absent table, and which half of the presented
//! credential is wrong.
//!
//! Every statement travels over a REAL socket — the address the core bound for this Region's
//! plane — framed as the native protocol frames it, so what is asserted is what a driver would
//! read off the wire.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::authorization;
use crate::query_wire::{element, form_encode};

/// The Region every resource of this suite lives in.
const REGION: &str = "us-west-2";

/// Amazon Keyspaces' `X-Amz-Target` prefix and its signing name.
const KEYSPACES_TARGET_PREFIX: &str = "KeyspacesService";
const KEYSPACES_SIGNING_NAME: &str = "cassandra";

/// IAM's signing name and awsQuery API version.
const IAM_SIGNING_NAME: &str = "iam";
const IAM_API_VERSION: &str = "2010-05-08";

/// The service principal an Amazon Keyspaces credential is issued for.
const CREDENTIAL_SERVICE: &str = "cassandra.amazonaws.com";

/// The native protocol version this suite speaks, and the direction bit a response carries.
const PROTOCOL_VERSION: u8 = 4;
const RESPONSE_VERSION: u8 = 0x84;

/// The opcodes this suite sends and reads.
const OP_ERROR: u8 = 0x00;
const OP_STARTUP: u8 = 0x01;
const OP_AUTHENTICATE: u8 = 0x03;
const OP_OPTIONS: u8 = 0x05;
const OP_SUPPORTED: u8 = 0x06;
const OP_QUERY: u8 = 0x07;
const OP_RESULT: u8 = 0x08;
const OP_AUTH_RESPONSE: u8 = 0x0F;
const OP_AUTH_SUCCESS: u8 = 0x10;

/// The error codes the cases assert on: an invalid query, and credentials the account never
/// issued.
const CODE_INVALID: i32 = 0x2200;
const CODE_BAD_CREDENTIALS: i32 = 0x0100;
const CODE_UNAUTHORIZED: i32 = 0x2100;

/// How long a case waits for a table to reach `ACTIVE`, and how often it looks: the status is
/// owed by the emulator's clock, so the case polls for the CONDITION rather than sleeping a
/// fixed span, with a deadline far above the span the service takes.
const SETTLE_POLLS: usize = 200;
const SETTLE_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The whole emulator over one engine, with the engine kept so a case can read the address the
/// core bound for this Region's data plane.
fn emulator() -> (MultiServiceRouter, Arc<aws_emulator_router::InMemoryEngine>) {
    let engine: Arc<aws_emulator_router::InMemoryEngine> =
        Arc::new(aws_emulator_router::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    // Signature verification is the front door's concern, not this suite's.
    router.set_request_authentication(false);
    (router, engine)
}

/// One Amazon Keyspaces control-plane call, with whatever status it answered.
async fn keyspaces_answered(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "host",
            format!("{KEYSPACES_SIGNING_NAME}.{REGION}.amazonaws.com"),
        )
        .header("authorization", authorization(KEYSPACES_SIGNING_NAME, REGION))
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("{KEYSPACES_TARGET_PREFIX}.{operation}"),
        )
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Amazon Keyspaces control-plane call that must answer 200.
async fn keyspaces(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, parsed) = keyspaces_answered(router, operation, body).await;
    assert_eq!(
        status, 200,
        "Keyspaces {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One IAM call (`awsQuery`) that must answer 200, as its XML text.
async fn iam(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{IAM_SIGNING_NAME}.amazonaws.com"))
        .header("authorization", authorization(IAM_SIGNING_NAME, REGION))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "IAM {action} must answer 200, got {status} with {text}"
    );
    text
}

/// The (user name, password) pair IAM mints for Amazon Keyspaces, through IAM's own API, for a
/// fresh user the account grants the data-plane actions — the documented setup for a Cassandra
/// client.
async fn mint_credential(router: &MultiServiceRouter, user_name: &str) -> (String, String) {
    iam(router, "CreateUser", &[("UserName", user_name)]).await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["cassandra:Select", "cassandra:Modify"],
            "Resource": "*",
        }],
    })
    .to_string();
    iam(
        router,
        "PutUserPolicy",
        &[
            ("UserName", user_name),
            ("PolicyName", "keyspaces-access"),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    let created = iam(
        router,
        "CreateServiceSpecificCredential",
        &[("UserName", user_name), ("ServiceName", CREDENTIAL_SERVICE)],
    )
    .await;
    (
        element(&created, "ServiceUserName"),
        element(&created, "ServicePassword"),
    )
}

/// Create a keyspace and wait for it to answer, as a client of the control plane does.
async fn create_keyspace(router: &MultiServiceRouter, keyspace: &str) {
    keyspaces(router, "CreateKeyspace", &json!({"keyspaceName": keyspace})).await;
}

/// One column of a table a case creates.
struct Column<'a> {
    name: &'a str,
    declared: &'a str,
}

/// Create a table and poll `GetTable` until the status the clock owes it has arrived, which is
/// when "you can start using a table".
async fn create_table(
    router: &MultiServiceRouter,
    case: &str,
    keyspace: &str,
    table: &str,
    columns: &[Column<'_>],
    partition_keys: &[&str],
    clustering: &[(&str, &str)],
) {
    let all_columns: Vec<Value> = columns
        .iter()
        .map(|column| json!({"name": column.name, "type": column.declared}))
        .collect();
    let partition: Vec<Value> = partition_keys
        .iter()
        .map(|name| json!({"name": name}))
        .collect();
    let mut schema = json!({
        "allColumns": all_columns,
        "partitionKeys": partition,
    });
    if !clustering.is_empty() {
        let keys: Vec<Value> = clustering
            .iter()
            .map(|(name, order)| json!({"name": name, "orderBy": order}))
            .collect();
        schema["clusteringKeys"] = Value::Array(keys);
    }
    keyspaces(
        router,
        "CreateTable",
        &json!({
            "keyspaceName": keyspace,
            "tableName": table,
            "schemaDefinition": schema,
        }),
    )
    .await;
    for _ in 0..SETTLE_POLLS {
        let reported = keyspaces(
            router,
            "GetTable",
            &json!({"keyspaceName": keyspace, "tableName": table}),
        )
        .await;
        if reported.get("status").and_then(Value::as_str) == Some("ACTIVE") {
            return;
        }
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the table {keyspace}.{table} must reach ACTIVE");
}

/// The `host:port` this Region's data plane answers at, as the control plane's own store holds
/// it — the address the core bound, which is what a client of this machine dials.
fn plane_authority(engine: &aws_emulator_router::InMemoryEngine, case: &str) -> String {
    let state = service_com_amazonaws_keyspaces_keyspacesservice::state::service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: the engine must vend the Keyspaces store"));
    let held = state.lock();
    service_com_amazonaws_keyspaces_keyspacesservice::state::cql_plane_authority(&held, REGION)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a create must have opened this Region's data plane")
        })
}

/// One frame read off the wire.
struct Frame {
    opcode: u8,
    body: Vec<u8>,
}

/// A result set as it travelled: the column names in the order they were served, and each
/// row's values.
#[derive(Debug, Default)]
struct Rows {
    columns: Vec<String>,
    rows: Vec<Vec<Option<Vec<u8>>>>,
}

impl Rows {
    /// The text of one cell.
    fn text(&self, row: usize, column: usize) -> String {
        self.rows[row][column]
            .as_ref()
            .map(|bytes| String::from_utf8_lossy(bytes).to_string())
            .unwrap_or_default()
    }

    /// The integer of one cell, as a four-byte `int` carries it.
    fn int(&self, row: usize, column: usize) -> i32 {
        let bytes = self.rows[row][column].as_ref().expect("a value");
        i32::from_be_bytes(bytes.as_slice().try_into().expect("four bytes"))
    }

    /// The `(seq, reading)` pairs of a result whose columns are a clustering integer and a
    /// text, which is what the ordering cases compare.
    fn pairs(&self, seq: usize, reading: usize) -> Vec<(i32, String)> {
        (0..self.rows.len())
            .map(|row| (self.int(row, seq), self.text(row, reading)))
            .collect()
    }
}

/// What a statement answered: rows, or the error frame's code and message.
type Answered = Result<Rows, (i32, String)>;

/// One connection on the data plane, framed as the native protocol frames it.
struct Session {
    stream: TcpStream,
    next_stream_id: i16,
}

impl Session {
    /// Open a connection and complete the handshake: `OPTIONS`, `STARTUP`, and the SASL PLAIN
    /// credential the endpoint demands.
    async fn open(authority: &str, case: &str, user: &str, password: &str) -> Self {
        let mut session = Self::dial(authority, case).await;
        let supported = session.exchange(case, OP_OPTIONS, Vec::new()).await;
        assert_eq!(
            supported.opcode, OP_SUPPORTED,
            "case {case:?}: an OPTIONS must be answered SUPPORTED, got opcode {:#04x}",
            supported.opcode
        );
        let options = String::from_utf8_lossy(&supported.body).to_string();
        assert!(
            options.contains("3.4.4"),
            "case {case:?}: the SUPPORTED options must name the CQL version, got {options:?}"
        );
        let authenticate = session
            .exchange(case, OP_STARTUP, startup_body())
            .await;
        assert_eq!(
            authenticate.opcode, OP_AUTHENTICATE,
            "case {case:?}: a STARTUP must be answered AUTHENTICATE, got opcode {:#04x}",
            authenticate.opcode
        );
        let named = String::from_utf8_lossy(&authenticate.body).to_string();
        assert!(
            named.contains("PasswordAuthenticator"),
            "case {case:?}: the AUTHENTICATE must name the authenticator, got {named:?}"
        );
        let answered = session
            .exchange(case, OP_AUTH_RESPONSE, auth_response_body(user, password))
            .await;
        assert_eq!(
            answered.opcode,
            OP_AUTH_SUCCESS,
            "case {case:?}: the credential the account issued must authenticate, got opcode \
             {:#04x} with {:?}",
            answered.opcode,
            read_error(&answered.body)
        );
        session
    }

    /// Open the connection alone, with no handshake, for a case that drives the handshake
    /// itself.
    async fn dial(authority: &str, case: &str) -> Self {
        let port: u16 = authority
            .rsplit_once(':')
            .and_then(|(_host, port)| port.parse().ok())
            .unwrap_or_else(|| panic!("case {case:?}: the published address names a port"));
        let stream = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: {authority} must accept a connection, got {error}")
            });
        Self {
            stream,
            next_stream_id: 1,
        }
    }

    /// Send one frame and read the one that answers it.
    async fn exchange(&mut self, case: &str, opcode: u8, body: Vec<u8>) -> Frame {
        let stream_id = self.next_stream_id;
        self.next_stream_id = self.next_stream_id.wrapping_add(1).max(1);
        let mut frame = vec![PROTOCOL_VERSION, 0];
        frame.extend_from_slice(&stream_id.to_be_bytes());
        frame.push(opcode);
        frame.extend_from_slice(
            &i32::try_from(body.len())
                .expect("the test frame is small")
                .to_be_bytes(),
        );
        frame.extend_from_slice(&body);
        self.stream
            .write_all(&frame)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the frame must be sent, got {error}"));
        self.stream
            .flush()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the frame must flush, got {error}"));
        let mut header = [0_u8; 9];
        self.stream
            .read_exact(&mut header)
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the endpoint must answer a frame, got {error}")
            });
        assert_eq!(
            header[0], RESPONSE_VERSION,
            "case {case:?}: the answer must carry the response version, got {:#04x}",
            header[0]
        );
        assert_eq!(
            i16::from_be_bytes([header[2], header[3]]),
            stream_id,
            "case {case:?}: the answer must carry the stream of its request"
        );
        let length = usize::try_from(i32::from_be_bytes([
            header[5], header[6], header[7], header[8],
        ]))
        .expect("a non-negative body length");
        let mut body = vec![0_u8; length];
        self.stream
            .read_exact(&mut body)
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the answer's body must arrive, got {error}")
            });
        Frame {
            opcode: header[4],
            body,
        }
    }

    /// Run one statement and read what it answered.
    async fn run(&mut self, case: &str, statement: &str) -> Answered {
        let answered = self
            .exchange(case, OP_QUERY, query_body(statement))
            .await;
        match answered.opcode {
            OP_RESULT => Ok(read_result(&answered.body)),
            OP_ERROR => Err(read_error(&answered.body)),
            other => panic!(
                "case {case:?}: {statement:?} must be answered RESULT or ERROR, got opcode \
                 {other:#04x}"
            ),
        }
    }

    /// Run one statement that must be served.
    async fn served(&mut self, case: &str, statement: &str) -> Rows {
        match self.run(case, statement).await {
            Ok(rows) => rows,
            Err((code, message)) => panic!(
                "case {case:?}: {statement:?} must be served, got code {code:#06x} {message:?}"
            ),
        }
    }

    /// Run one statement that must be refused, and report the refusal.
    async fn refused(&mut self, case: &str, statement: &str) -> (i32, String) {
        match self.run(case, statement).await {
            Err(refusal) => refusal,
            Ok(rows) => panic!("case {case:?}: {statement:?} must be refused, got {rows:?}"),
        }
    }
}

/// A `STARTUP` body: the one option a driver always sends.
fn startup_body() -> Vec<u8> {
    let mut body = vec![0, 1];
    write_string(&mut body, "CQL_VERSION");
    write_string(&mut body, "3.4.4");
    body
}

/// An `AUTH_RESPONSE` body carrying a SASL PLAIN credential.
fn auth_response_body(user: &str, password: &str) -> Vec<u8> {
    let mut token: Vec<u8> = vec![0];
    token.extend_from_slice(user.as_bytes());
    token.push(0);
    token.extend_from_slice(password.as_bytes());
    let mut body = Vec::new();
    body.extend_from_slice(
        &i32::try_from(token.len())
            .expect("the token is small")
            .to_be_bytes(),
    );
    body.extend_from_slice(&token);
    body
}

/// A `QUERY` body: the statement, the consistency level, and no further parameter.
fn query_body(statement: &str) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(
        &i32::try_from(statement.len())
            .expect("the statement is small")
            .to_be_bytes(),
    );
    body.extend_from_slice(statement.as_bytes());
    // LOCAL_QUORUM, the level Amazon Keyspaces serves a write at, and no query flags.
    body.extend_from_slice(&6_u16.to_be_bytes());
    body.push(0);
    body
}

/// Write one `[string]`.
fn write_string(body: &mut Vec<u8>, value: &str) {
    body.extend_from_slice(
        &u16::try_from(value.len())
            .expect("the string is short")
            .to_be_bytes(),
    );
    body.extend_from_slice(value.as_bytes());
}

/// A reader over a frame body.
struct Wire<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Wire<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn take(&mut self, count: usize) -> &'a [u8] {
        let slice = &self.bytes[self.at..self.at + count];
        self.at += count;
        slice
    }

    fn short(&mut self) -> u16 {
        let slice = self.take(2);
        u16::from_be_bytes([slice[0], slice[1]])
    }

    fn int(&mut self) -> i32 {
        let slice = self.take(4);
        i32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]])
    }

    fn string(&mut self) -> String {
        let length = usize::from(self.short());
        String::from_utf8_lossy(self.take(length)).to_string()
    }

    fn bytes(&mut self) -> Option<Vec<u8>> {
        let length = self.int();
        if length < 0 {
            return None;
        }
        Some(self.take(usize::try_from(length).expect("a length")).to_vec())
    }

    /// Read past one `[option]` naming a column's type, whatever type it names.
    fn skip_type(&mut self) {
        let id = self.short();
        match id {
            0x0000 => {
                let _class = self.string();
            }
            0x0020 | 0x0022 => self.skip_type(),
            0x0021 => {
                self.skip_type();
                self.skip_type();
            }
            _ => {}
        }
    }
}

/// The rows a `RESULT` frame carries, for a result of kind `Rows`; an empty result for every
/// other kind, which is what a write answers.
fn read_result(body: &[u8]) -> Rows {
    let mut reader = Wire::new(body);
    let kind = reader.int();
    if kind != 2 {
        return Rows::default();
    }
    let flags = reader.int();
    let column_count = usize::try_from(reader.int()).expect("a column count");
    if flags & 0x0001 != 0 {
        let _keyspace = reader.string();
        let _table = reader.string();
    }
    let mut columns = Vec::with_capacity(column_count);
    for _ in 0..column_count {
        if flags & 0x0001 == 0 {
            let _keyspace = reader.string();
            let _table = reader.string();
        }
        columns.push(reader.string());
        reader.skip_type();
    }
    let row_count = usize::try_from(reader.int()).expect("a row count");
    let mut rows = Vec::with_capacity(row_count);
    for _ in 0..row_count {
        let mut row = Vec::with_capacity(column_count);
        for _ in 0..column_count {
            row.push(reader.bytes());
        }
        rows.push(row);
    }
    Rows { columns, rows }
}

/// The code and the message an `ERROR` frame carries.
fn read_error(body: &[u8]) -> (i32, String) {
    let mut reader = Wire::new(body);
    let code = reader.int();
    (code, reader.string())
}

/// The rows every ordering case writes, in a deliberately shuffled order so what a read serves
/// is the table's own order and not the order of the writes.
const WRITTEN: &[(&str, i32, &str)] = &[
    ("hot", 4, "d"),
    ("hot", 1, "a"),
    ("hot", 6, "f"),
    ("hot", 3, "c"),
    ("hot", 5, "e"),
    ("hot", 2, "b"),
    ("cold", 3, "x"),
    ("cold", 9, "y"),
];

/// One ordering case: the statement, and the `(seq, reading)` pairs it must serve, in order.
struct Ordering<'a> {
    case: &'a str,
    statement: String,
    expected: Vec<(i32, &'a str)>,
}

/// RULE: a read restricted to one partition serves that partition's rows and no other's, in
/// the clustering order the table declared, and an `ORDER BY` keeps that order or reverses it.
#[tokio::test]
async fn a_clustering_slice_serves_one_partitions_rows_in_its_declared_order() {
    let (router, engine) = emulator();
    let (user, password) = mint_credential(&router, "keyspaces-reader").await;
    let keyspace = "readings_ks";
    create_keyspace(&router, keyspace).await;
    let columns = [
        Column { name: "sensor", declared: "text" },
        Column { name: "seq", declared: "int" },
        Column { name: "reading", declared: "text" },
    ];
    // Two tables, differing only in the direction their clustering column DECLARED, which is
    // what the order served has to follow.
    create_table(
        &router,
        "ascending",
        keyspace,
        "readings",
        &columns,
        &["sensor"],
        &[("seq", "ASC")],
    )
    .await;
    create_table(
        &router,
        "descending",
        keyspace,
        "readings_desc",
        &columns,
        &["sensor"],
        &[("seq", "DESC")],
    )
    .await;
    let authority = plane_authority(&engine, "ascending");
    let mut session = Session::open(&authority, "ascending", &user, &password).await;
    for table in ["readings", "readings_desc"] {
        for (sensor, seq, reading) in WRITTEN {
            session
                .served(
                    "the writes",
                    &format!(
                        "INSERT INTO {keyspace}.{table} (sensor, seq, reading) VALUES \
                         ('{sensor}', {seq}, '{reading}')"
                    ),
                )
                .await;
        }
    }

    let slice = |table: &str, tail: &str| {
        format!(
            "SELECT seq, reading FROM {keyspace}.{table} WHERE sensor = 'hot' AND seq > 2 AND \
             seq <= 5{tail}"
        )
    };
    let cases = vec![
        Ordering {
            case: "a closed range of one partition, in the ascending order it declared",
            statement: slice("readings", ""),
            expected: vec![(3, "c"), (4, "d"), (5, "e")],
        },
        Ordering {
            case: "the same range with ORDER BY DESC, which reverses the declared order",
            statement: slice("readings", " ORDER BY seq DESC"),
            expected: vec![(5, "e"), (4, "d"), (3, "c")],
        },
        Ordering {
            case: "the same range with ORDER BY ASC, which is the declared order",
            statement: slice("readings", " ORDER BY seq ASC"),
            expected: vec![(3, "c"), (4, "d"), (5, "e")],
        },
        Ordering {
            case: "a half-open range",
            statement: format!(
                "SELECT seq, reading FROM {keyspace}.readings WHERE sensor = 'hot' AND seq >= 2 \
                 AND seq < 4"
            ),
            expected: vec![(2, "b"), (3, "c")],
        },
        Ordering {
            case: "an equality on the clustering key",
            statement: format!(
                "SELECT seq, reading FROM {keyspace}.readings WHERE sensor = 'hot' AND seq = 6"
            ),
            expected: vec![(6, "f")],
        },
        Ordering {
            case: "a limit over the ordered rows",
            statement: format!("{} LIMIT 2", slice("readings", "")),
            expected: vec![(3, "c"), (4, "d")],
        },
        Ordering {
            case: "the whole of one partition",
            statement: format!(
                "SELECT seq, reading FROM {keyspace}.readings WHERE sensor = 'hot'"
            ),
            expected: vec![
                (1, "a"),
                (2, "b"),
                (3, "c"),
                (4, "d"),
                (5, "e"),
                (6, "f"),
            ],
        },
        Ordering {
            case: "another partition, which serves only its own rows",
            statement: format!(
                "SELECT seq, reading FROM {keyspace}.readings WHERE sensor = 'cold'"
            ),
            expected: vec![(3, "x"), (9, "y")],
        },
        Ordering {
            case: "a range of a partition whose clustering column declared DESC",
            statement: slice("readings_desc", ""),
            expected: vec![(5, "e"), (4, "d"), (3, "c")],
        },
        Ordering {
            case: "that table with ORDER BY ASC, which reverses ITS declared order",
            statement: slice("readings_desc", " ORDER BY seq ASC"),
            expected: vec![(3, "c"), (4, "d"), (5, "e")],
        },
        Ordering {
            case: "that table with ORDER BY DESC, which is ITS declared order",
            statement: slice("readings_desc", " ORDER BY seq DESC"),
            expected: vec![(5, "e"), (4, "d"), (3, "c")],
        },
    ];
    for Ordering {
        case,
        statement,
        expected,
    } in cases
    {
        let rows = session.served(case, &statement).await;
        let served = rows.pairs(0, 1);
        let expected: Vec<(i32, String)> = expected
            .into_iter()
            .map(|(seq, reading)| (seq, reading.to_string()))
            .collect();
        assert_eq!(
            served, expected,
            "case {case:?}: expected {expected:?}, got {served:?} from {statement:?}"
        );
    }

    // A full scan serves exactly the rows that were written — every partition, each in its own
    // declared order — and nothing else.
    let scanned = session
        .served(
            "a full scan",
            &format!("SELECT sensor, seq, reading FROM {keyspace}.readings"),
        )
        .await;
    let mut served: Vec<(String, i32, String)> = (0..scanned.rows.len())
        .map(|row| {
            (
                scanned.text(row, 0),
                scanned.int(row, 1),
                scanned.text(row, 2),
            )
        })
        .collect();
    let mut expected: Vec<(String, i32, String)> = WRITTEN
        .iter()
        .map(|(sensor, seq, reading)| ((*sensor).to_string(), *seq, (*reading).to_string()))
        .collect();
    served.sort();
    expected.sort();
    assert_eq!(
        served, expected,
        "case \"a full scan\": expected exactly the rows written, got {served:?}"
    );

    // A restriction the KEY cannot answer is served only when the statement asks for the
    // scan it needs: the rows span a restriction on a regular column and one that fixes no
    // partition, each refused without `ALLOW FILTERING` and served with it.
    //
    // One case: the statement, and the pairs it must serve — `None` for one that is refused.
    type Filtering<'a> = (&'a str, String, Option<Vec<(i32, &'a str)>>);
    let filtering: &[Filtering<'_>] = &[
        (
            "a restriction on a regular column",
            format!("SELECT seq, reading FROM {keyspace}.readings WHERE reading = 'c'"),
            None,
        ),
        (
            "the same restriction, asking for the scan",
            format!(
                "SELECT seq, reading FROM {keyspace}.readings WHERE reading = 'c' ALLOW \
                 FILTERING"
            ),
            Some(vec![(3, "c")]),
        ),
        (
            "a restriction that fixes no partition",
            format!("SELECT seq, reading FROM {keyspace}.readings WHERE seq = 9"),
            None,
        ),
        (
            "the same restriction, asking for the scan",
            format!(
                "SELECT seq, reading FROM {keyspace}.readings WHERE seq = 9 ALLOW FILTERING"
            ),
            Some(vec![(9, "y")]),
        ),
    ];
    for (case, statement, expected) in filtering {
        match expected {
            None => {
                let (code, message) = session.refused(case, statement).await;
                assert_eq!(
                    code, CODE_INVALID,
                    "case {case:?}: expected the invalid-query code, got {code:#06x} with \
                     {message:?}"
                );
                assert!(
                    message.contains("ALLOW FILTERING"),
                    "case {case:?}: expected the refusal to name what the statement must ask \
                     for, got {message:?}"
                );
            }
            Some(expected) => {
                let rows = session.served(case, statement).await;
                let served = rows.pairs(0, 1);
                let expected: Vec<(i32, String)> = expected
                    .iter()
                    .map(|(seq, reading)| (*seq, (*reading).to_string()))
                    .collect();
                assert_eq!(
                    served, expected,
                    "case {case:?}: expected {expected:?}, got {served:?}"
                );
            }
        }
    }

    // `SELECT *` serves every column of the table, the key columns first, which is how a
    // client that named no column reads a row back.
    let starred = session
        .served(
            "every column",
            &format!("SELECT * FROM {keyspace}.readings WHERE sensor = 'cold' AND seq = 9"),
        )
        .await;
    assert_eq!(
        starred.columns,
        vec![
            "sensor".to_string(),
            "seq".to_string(),
            "reading".to_string()
        ],
        "case \"every column\": expected the key columns before the rest, got {:?}",
        starred.columns
    );
    assert_eq!(
        (starred.text(0, 0), starred.int(0, 1), starred.text(0, 2)),
        ("cold".to_string(), 9, "y".to_string()),
        "case \"every column\": expected the row that was written, got {starred:?}"
    );
}

/// One statement naming a table the keyspace does not have.
struct Absent<'a> {
    case: &'a str,
    statement: String,
    table: &'a str,
}

/// RULE: a statement naming a table its keyspace does not have is refused with an
/// invalid-query error whose message is `unconfigured table <keyspace>.<table>`, before
/// anything is applied — so the refused write stores nothing, every other table keeps
/// answering, and the table, once created, is empty.
#[tokio::test]
async fn a_statement_naming_an_absent_table_is_refused_and_writes_nothing() {
    let (router, engine) = emulator();
    let (user, password) = mint_credential(&router, "keyspaces-writer").await;
    let keyspace = "absent_ks";
    create_keyspace(&router, keyspace).await;
    let columns = [
        Column { name: "id", declared: "text" },
        Column { name: "note", declared: "text" },
    ];
    create_table(
        &router,
        "the table that is there",
        keyspace,
        "present_tbl",
        &columns,
        &["id"],
        &[],
    )
    .await;
    let authority = plane_authority(&engine, "the absent table");
    let mut session = Session::open(&authority, "the absent table", &user, &password).await;
    session
        .served(
            "the row of the table that is there",
            &format!("INSERT INTO {keyspace}.present_tbl (id, note) VALUES ('k1', 'kept')"),
        )
        .await;

    // The rows differ along the statement kind that names the absent table, and along which
    // absent name it is.
    let cases = vec![
        Absent {
            case: "a read of an absent table",
            statement: format!("SELECT id, note FROM {keyspace}.later_tbl"),
            table: "later_tbl",
        },
        Absent {
            case: "a write to an absent table",
            statement: format!(
                "INSERT INTO {keyspace}.later_tbl (id, note) VALUES ('k2', 'lost')"
            ),
            table: "later_tbl",
        },
        Absent {
            case: "an update of an absent table",
            statement: format!(
                "UPDATE {keyspace}.later_tbl SET note = 'lost' WHERE id = 'k2'"
            ),
            table: "later_tbl",
        },
        Absent {
            case: "a delete from an absent table",
            statement: format!("DELETE FROM {keyspace}.later_tbl WHERE id = 'k2'"),
            table: "later_tbl",
        },
        Absent {
            case: "another absent name",
            statement: format!("SELECT * FROM {keyspace}.never_tbl WHERE id = 'k1'"),
            table: "never_tbl",
        },
        Absent {
            case: "a read restricted on the absent table",
            statement: format!("SELECT id FROM {keyspace}.later_tbl WHERE id = 'k2'"),
            table: "later_tbl",
        },
    ];
    for Absent {
        case,
        statement,
        table,
    } in cases
    {
        let (code, message) = session.refused(case, &statement).await;
        assert_eq!(
            code, CODE_INVALID,
            "case {case:?}: expected the invalid-query code {CODE_INVALID:#06x}, got \
             {code:#06x} with {message:?}"
        );
        assert_eq!(
            message,
            format!("unconfigured table {keyspace}.{table}"),
            "case {case:?}: expected the unconfigured-table sentence, got {message:?}"
        );
    }

    // The table that IS there keeps answering, which is what says the refusals were about the
    // table they named and nothing else.
    let kept = session
        .served(
            "the sibling table keeps answering",
            &format!("SELECT id, note FROM {keyspace}.present_tbl"),
        )
        .await;
    assert_eq!(
        kept.pairs_text(),
        vec![("k1".to_string(), "kept".to_string())],
        "case \"the sibling table keeps answering\": expected the row that was written, got \
         {kept:?}"
    );

    // Once the table is created, the identical read is SERVED — and serves nothing, because
    // the write that was refused stored nothing.
    create_table(
        &router,
        "the table created afterwards",
        keyspace,
        "later_tbl",
        &columns,
        &["id"],
        &[],
    )
    .await;
    let served = session
        .served(
            "the identical read, once the table is there",
            &format!("SELECT id, note FROM {keyspace}.later_tbl"),
        )
        .await;
    assert!(
        served.rows.is_empty(),
        "case \"the identical read, once the table is there\": the refused write must have \
         stored nothing, got {served:?}"
    );
}

impl Rows {
    /// The `(text, text)` pairs of a two-column textual result.
    fn pairs_text(&self) -> Vec<(String, String)> {
        (0..self.rows.len())
            .map(|row| (self.text(row, 0), self.text(row, 1)))
            .collect()
    }
}

/// One credential presentation.
struct Presented<'a> {
    case: &'a str,
    user: String,
    password: String,
    authenticated: bool,
}

/// RULE: the endpoint serves a connection only once it has authenticated the service-specific
/// credential the ACCOUNT issued for Amazon Keyspaces, and nothing else.
#[tokio::test]
async fn the_endpoint_authenticates_only_the_credential_the_account_issued() {
    let (router, engine) = emulator();
    let (user, password) = mint_credential(&router, "keyspaces-principal").await;
    let (other_user, other_password) = mint_credential(&router, "keyspaces-other").await;
    create_keyspace(&router, "auth_ks").await;
    let authority = plane_authority(&engine, "the credential");

    // The rows differ along which half of the pair is wrong and how.
    let cases = vec![
        Presented {
            case: "the pair the account issued",
            user: user.clone(),
            password: password.clone(),
            authenticated: true,
        },
        Presented {
            case: "another credential's password",
            user: user.clone(),
            password: other_password.clone(),
            authenticated: false,
        },
        Presented {
            case: "another credential's user name",
            user: other_user.clone(),
            password: password.clone(),
            authenticated: false,
        },
        Presented {
            case: "that credential's own pair",
            user: other_user.clone(),
            password: other_password.clone(),
            authenticated: true,
        },
        Presented {
            case: "a password nothing issued",
            user: user.clone(),
            password: format!("{password}x"),
            authenticated: false,
        },
        Presented {
            case: "an empty password",
            user: user.clone(),
            password: String::new(),
            authenticated: false,
        },
        Presented {
            case: "a user name the account holds no credential for",
            user: "nobody-at-all".to_string(),
            password: password.clone(),
            authenticated: false,
        },
    ];
    for Presented {
        case,
        user,
        password,
        authenticated,
    } in cases
    {
        let mut session = Session::dial(&authority, case).await;
        let supported = session.exchange(case, OP_OPTIONS, Vec::new()).await;
        assert_eq!(
            supported.opcode, OP_SUPPORTED,
            "case {case:?}: an OPTIONS must be answered SUPPORTED"
        );
        let challenged = session.exchange(case, OP_STARTUP, startup_body()).await;
        assert_eq!(
            challenged.opcode, OP_AUTHENTICATE,
            "case {case:?}: a STARTUP must be answered AUTHENTICATE"
        );
        let answered = session
            .exchange(case, OP_AUTH_RESPONSE, auth_response_body(&user, &password))
            .await;
        match authenticated {
            true => assert_eq!(
                answered.opcode, OP_AUTH_SUCCESS,
                "case {case:?}: expected the credential to authenticate, got {:?}",
                read_error(&answered.body)
            ),
            false => {
                assert_eq!(
                    answered.opcode, OP_ERROR,
                    "case {case:?}: expected the credential to be refused"
                );
                let (code, message) = read_error(&answered.body);
                assert_eq!(
                    code, CODE_BAD_CREDENTIALS,
                    "case {case:?}: expected the bad-credentials code \
                     {CODE_BAD_CREDENTIALS:#06x}, got {code:#06x} with {message:?}"
                );
            }
        }
    }

    // A statement on a connection that has not authenticated is refused, whatever it asks for.
    let mut unauthenticated = Session::dial(&authority, "before authenticating").await;
    let answered = unauthenticated
        .exchange(
            "before authenticating",
            OP_QUERY,
            query_body("SELECT * FROM system.local"),
        )
        .await;
    assert_eq!(
        answered.opcode, OP_ERROR,
        "case \"before authenticating\": a statement must be refused until the connection has \
         authenticated"
    );
    let (code, message) = read_error(&answered.body);
    assert_eq!(
        code, CODE_UNAUTHORIZED,
        "case \"before authenticating\": expected the unauthorized code \
         {CODE_UNAUTHORIZED:#06x}, got {code:#06x} with {message:?}"
    );
}

/// RULE: the node's own catalog reports what this emulator is serving — the Region as its data
/// centre, and one `system_schema` row per keyspace, table and column the control plane holds.
#[tokio::test]
async fn the_catalog_reports_the_keyspaces_and_columns_the_control_plane_holds() {
    let (router, engine) = emulator();
    let (user, password) = mint_credential(&router, "keyspaces-catalog").await;
    let keyspace = "catalog_ks";
    create_keyspace(&router, keyspace).await;
    create_table(
        &router,
        "the catalogued table",
        keyspace,
        "orders",
        &[
            Column { name: "shop", declared: "text" },
            Column { name: "placed_at", declared: "timestamp" },
            Column { name: "total", declared: "int" },
        ],
        &["shop"],
        &[("placed_at", "DESC")],
    )
    .await;
    let authority = plane_authority(&engine, "the catalog");
    let mut session = Session::open(&authority, "the catalog", &user, &password).await;

    let local = session
        .served("the node's own row", "SELECT * FROM system.local WHERE key = 'local'")
        .await;
    assert_eq!(
        local.rows.len(),
        1,
        "case \"the node's own row\": expected exactly one row, got {local:?}"
    );
    let column_at = |rows: &Rows, name: &str| {
        rows.columns
            .iter()
            .position(|column| column == name)
            .unwrap_or_else(|| panic!("the catalog must report the column {name:?}, got {:?}", rows.columns))
    };
    assert_eq!(
        local.text(0, column_at(&local, "data_center")),
        REGION,
        "case \"the node's own row\": the data centre a driver reads must be this Region"
    );
    assert_eq!(
        local.text(0, column_at(&local, "cql_version")),
        "3.4.4",
        "case \"the node's own row\": expected the CQL version the endpoint serves"
    );

    // The peers view answers, and reports no second node: this plane is the whole cluster.
    let peers = session
        .served("the peers of a single-node cluster", "SELECT * FROM system.peers")
        .await;
    assert!(
        peers.rows.is_empty(),
        "case \"the peers of a single-node cluster\": expected no peer, got {peers:?}"
    );

    // The keyspace the control plane created is a row of the schema view.
    let keyspaces_view = session
        .served(
            "the keyspace in the schema view",
            &format!("SELECT keyspace_name FROM system_schema.keyspaces WHERE keyspace_name = '{keyspace}'"),
        )
        .await;
    assert_eq!(
        keyspaces_view.rows.len(),
        1,
        "case \"the keyspace in the schema view\": expected exactly its own row, got \
         {keyspaces_view:?}"
    );

    // Every column of the created table is a row of the column view, with the kind, position
    // and clustering direction the schema declared.
    let columns_view = session
        .served(
            "the columns in the schema view",
            &format!(
                "SELECT column_name, kind, position, clustering_order, type FROM \
                 system_schema.columns WHERE keyspace_name = '{keyspace}' AND table_name = \
                 'orders'"
            ),
        )
        .await;
    let mut reported: Vec<(String, String, i32, String, String)> = (0..columns_view.rows.len())
        .map(|row| {
            (
                columns_view.text(row, 0),
                columns_view.text(row, 1),
                columns_view.int(row, 2),
                columns_view.text(row, 3),
                columns_view.text(row, 4),
            )
        })
        .collect();
    reported.sort();
    let mut expected = vec![
        (
            "shop".to_string(),
            "partition_key".to_string(),
            0,
            "none".to_string(),
            "text".to_string(),
        ),
        (
            "placed_at".to_string(),
            "clustering".to_string(),
            0,
            "desc".to_string(),
            "timestamp".to_string(),
        ),
        (
            "total".to_string(),
            "regular".to_string(),
            -1,
            "none".to_string(),
            "int".to_string(),
        ),
    ];
    expected.sort();
    assert_eq!(
        reported, expected,
        "case \"the columns in the schema view\": expected the declared schema, got {reported:?}"
    );

    // A table the catalog does not have is refused exactly as any other absent table is, which
    // is what lets a driver probe for a view this node does not serve.
    let (code, message) = session
        .refused("a catalog view this node does not serve", "SELECT * FROM system.peers_v2")
        .await;
    assert_eq!(
        code, CODE_INVALID,
        "case \"a catalog view this node does not serve\": expected the invalid-query code, got \
         {code:#06x} with {message:?}"
    );
    assert_eq!(
        message, "unconfigured table system.peers_v2",
        "case \"a catalog view this node does not serve\": expected the unconfigured-table \
         sentence, got {message:?}"
    );
}

/// RULE: the address this emulator PUBLISHES for the data plane answers it — both the
/// `host:port` the core bound and the endpoint a Cassandra client composes for the Region,
/// which carries the protocol's own port.
#[tokio::test]
async fn the_published_endpoint_resolves_to_this_services_data_plane() {
    let (router, engine) = emulator();
    create_keyspace(&router, "published_ks").await;
    let authority = plane_authority(&engine, "the published endpoint");
    let state = service_com_amazonaws_keyspaces_keyspacesservice::state::service_state(&*engine)
        .expect("the engine must vend the Keyspaces store");
    let published = {
        let held = state.lock();
        service_com_amazonaws_keyspaces_keyspacesservice::state::cql_plane_published_addresses(
            &held, REGION,
        )
    };
    // The two addresses one plane is published at: the socket's own, which a client of this
    // machine dials, and the regional endpoint of the service completed with the port a
    // Cassandra client supplies itself — 9142, the TLS port Amazon Keyspaces publishes for the
    // native protocol, written here as a client writes it rather than read off the
    // implementation.
    let expected = vec![
        authority.clone(),
        format!("{KEYSPACES_SIGNING_NAME}.{REGION}.amazonaws.com:9142"),
    ];
    assert_eq!(
        published, expected,
        "case \"the published addresses\": expected {expected:?}, got {published:?}"
    );
    // The socket's own address is the one a client of this machine reaches, which is what a
    // connection to it says.
    let session = Session::dial(&authority, "the published endpoint").await;
    drop(session);
}

/// RULE: a point-in-time restore reproduces the rows of the source table, whether it names the
/// most recent restorable point or an earlier instant inside the window.
#[tokio::test]
async fn a_restore_reproduces_the_source_tables_rows() {
    let (router, engine) = emulator();
    let (user, password) = mint_credential(&router, "keyspaces-restorer").await;
    let keyspace = "restore_ks";
    create_keyspace(&router, keyspace).await;
    // Point-in-time recovery has to be on for the table to have a restorable point at all,
    // which is why this create is written out rather than taken from the helper above.
    keyspaces(
        &router,
        "CreateTable",
        &json!({
            "keyspaceName": keyspace,
            "tableName": "source_tbl",
            "schemaDefinition": {
                "allColumns": [
                    {"name": "id", "type": "text"},
                    {"name": "note", "type": "text"},
                ],
                "partitionKeys": [{"name": "id"}],
            },
            "pointInTimeRecovery": {"status": "ENABLED"},
        }),
    )
    .await;
    for _ in 0..SETTLE_POLLS {
        let reported = keyspaces(
            &router,
            "GetTable",
            &json!({"keyspaceName": keyspace, "tableName": "source_tbl"}),
        )
        .await;
        if reported.get("status").and_then(Value::as_str) == Some("ACTIVE") {
            break;
        }
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
    let authority = plane_authority(&engine, "the restore");
    let mut session = Session::open(&authority, "the restore", &user, &password).await;
    for (id, note) in [("k1", "first"), ("k2", "second")] {
        session
            .served(
                "the rows the restore reproduces",
                &format!(
                    "INSERT INTO {keyspace}.source_tbl (id, note) VALUES ('{id}', '{note}')"
                ),
            )
            .await;
    }

    // The rows differ along the restore point: the most recent one (the instant a request
    // naming no `restoreTimestamp` asks for) and an EARLIER instant inside the restorable
    // window — waited for by polling the window the table itself reports, so the case does
    // not depend on how fast the host ran the lines above.
    let mut earlier = None;
    for _ in 0..SETTLE_POLLS {
        let reported = keyspaces(
            &router,
            "GetTable",
            &json!({"keyspaceName": keyspace, "tableName": "source_tbl"}),
        )
        .await;
        let earliest = reported
            .pointer("/pointInTimeRecovery/earliestRestorableTimestamp")
            .and_then(Value::as_f64)
            .expect("a table with point-in-time recovery reports its restorable window");
        let whole_second = epoch_seconds_now();
        #[allow(clippy::cast_precision_loss)]
        if (whole_second as f64) > earliest {
            earlier = Some(whole_second);
            break;
        }
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
    let earlier = earlier.expect("the restorable window must open on a whole second");
    let rows: &[(&str, &str, Option<Value>, usize)] = &[
        ("a restore to the most recent point", "restored_now", None, 2),
        (
            "a restore to an earlier instant inside the window",
            "restored_then",
            Some(json!(earlier)),
            2,
        ),
    ];
    for (case, target, at, expected) in rows {
        let mut request = json!({
            "sourceKeyspaceName": keyspace,
            "sourceTableName": "source_tbl",
            "targetKeyspaceName": keyspace,
            "targetTableName": target,
        });
        if let Some(at) = at {
            request["restoreTimestamp"] = at.clone();
        }
        keyspaces(&router, "RestoreTable", &request).await;
        let mut settled = false;
        for _ in 0..SETTLE_POLLS {
            let reported = keyspaces(
                &router,
                "GetTable",
                &json!({"keyspaceName": keyspace, "tableName": target}),
            )
            .await;
            if reported.get("status").and_then(Value::as_str) == Some("ACTIVE") {
                settled = true;
                break;
            }
            tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
        }
        assert!(
            settled,
            "case {case:?}: the restored table {target} must reach ACTIVE"
        );
        let served = session
            .served(case, &format!("SELECT id, note FROM {keyspace}.{target}"))
            .await;
        assert_eq!(
            served.rows.len(),
            *expected,
            "case {case:?}: expected {expected} row(s) in the restored table, got {served:?}"
        );
        let mut reproduced: Vec<(String, String)> = served.pairs_text();
        reproduced.sort();
        assert_eq!(
            reproduced,
            vec![
                ("k1".to_string(), "first".to_string()),
                ("k2".to_string(), "second".to_string()),
            ],
            "case {case:?}: expected the rows the source table holds, got {reproduced:?}"
        );
    }
}

/// The seconds since the epoch right now, which is what a `restoreTimestamp` carries.
fn epoch_seconds_now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_secs(),
    )
    .expect("the clock fits")
}

/// RULE: a row written over the endpoint is a row the endpoint reads back, and a row a delete
/// removed is gone — the round trip every other case depends on.
#[tokio::test]
async fn a_written_row_reads_back_and_a_deleted_row_is_gone() {
    let (router, engine) = emulator();
    let (user, password) = mint_credential(&router, "keyspaces-round-trip").await;
    let keyspace = "round_trip_ks";
    create_keyspace(&router, keyspace).await;
    create_table(
        &router,
        "the round-trip table",
        keyspace,
        "items",
        &[
            Column { name: "bucket", declared: "text" },
            Column { name: "label", declared: "text" },
            Column { name: "count", declared: "int" },
            Column { name: "ready", declared: "boolean" },
        ],
        &["bucket"],
        &[("label", "ASC")],
    )
    .await;
    let authority = plane_authority(&engine, "the round trip");
    let mut session = Session::open(&authority, "the round trip", &user, &password).await;
    session
        .served(
            "the write",
            &format!(
                "INSERT INTO {keyspace}.items (bucket, label, count, ready) VALUES ('b', 'one', \
                 7, true)"
            ),
        )
        .await;
    let read = session
        .served(
            "the read back",
            &format!(
                "SELECT count, ready FROM {keyspace}.items WHERE bucket = 'b' AND label = 'one'"
            ),
        )
        .await;
    assert_eq!(
        read.rows.len(),
        1,
        "case \"the read back\": expected the row that was written, got {read:?}"
    );
    assert_eq!(
        read.int(0, 0),
        7,
        "case \"the read back\": expected the integer that was written"
    );
    assert_eq!(
        read.rows[0][1].as_deref(),
        Some([1_u8].as_slice()),
        "case \"the read back\": expected the boolean that was written, got {read:?}"
    );

    // A second write of the SAME row naming other columns is an UPSERT: it sets what it names
    // and leaves every other column of the row as the earlier write left it.
    session
        .served(
            "the second write of the same row",
            &format!(
                "INSERT INTO {keyspace}.items (bucket, label, ready) VALUES ('b', 'one', false)"
            ),
        )
        .await;
    let upserted = session
        .served(
            "the read after the second write",
            &format!(
                "SELECT count, ready FROM {keyspace}.items WHERE bucket = 'b' AND label = 'one'"
            ),
        )
        .await;
    assert_eq!(
        upserted.int(0, 0),
        7,
        "case \"the read after the second write\": a column the second write did not name must \
         keep its value, got {upserted:?}"
    );
    assert_eq!(
        upserted.rows[0][1].as_deref(),
        Some([0_u8].as_slice()),
        "case \"the read after the second write\": the column it did name must carry the new \
         value, got {upserted:?}"
    );

    // An update changes the row the key names and nothing else.
    session
        .served(
            "the update",
            &format!(
                "UPDATE {keyspace}.items SET count = 9 WHERE bucket = 'b' AND label = 'one'"
            ),
        )
        .await;
    let updated = session
        .served(
            "the read after the update",
            &format!(
                "SELECT count FROM {keyspace}.items WHERE bucket = 'b' AND label = 'one'"
            ),
        )
        .await;
    assert_eq!(
        updated.int(0, 0),
        9,
        "case \"the read after the update\": expected the value the update set, got {updated:?}"
    );

    // A conditional insert of a key that is taken applies nothing and says so.
    let conditional = session
        .served(
            "the conditional insert",
            &format!(
                "INSERT INTO {keyspace}.items (bucket, label, count) VALUES ('b', 'one', 1) IF \
                 NOT EXISTS"
            ),
        )
        .await;
    assert_eq!(
        conditional.rows[0][0].as_deref(),
        Some([0_u8].as_slice()),
        "case \"the conditional insert\": expected [applied] to be false, got {conditional:?}"
    );
    let unchanged = session
        .served(
            "the read after the conditional insert",
            &format!(
                "SELECT count FROM {keyspace}.items WHERE bucket = 'b' AND label = 'one'"
            ),
        )
        .await;
    assert_eq!(
        unchanged.int(0, 0),
        9,
        "case \"the read after the conditional insert\": the refused write must change nothing"
    );

    // A delete removes the row the key names.
    session
        .served(
            "the delete",
            &format!("DELETE FROM {keyspace}.items WHERE bucket = 'b' AND label = 'one'"),
        )
        .await;
    let gone = session
        .served(
            "the read after the delete",
            &format!("SELECT count FROM {keyspace}.items WHERE bucket = 'b'"),
        )
        .await;
    assert!(
        gone.rows.is_empty(),
        "case \"the read after the delete\": expected no row, got {gone:?}"
    );
}
