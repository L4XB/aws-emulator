// SPDX-License-Identifier: CC0-1.0

//! One CONNECTION on the data-plane socket: the handshake a Cassandra driver opens with, the
//! credential it authenticates with, and the frames it exchanges afterwards.
//!
//! The conversation is the one the native protocol fixes. A driver opens with `OPTIONS` and is
//! answered the `SUPPORTED` options this node serves; its `STARTUP` is answered with
//! `AUTHENTICATE`, naming the authenticator Amazon Keyspaces demands, because the service
//! authenticates every connection; the `AUTH_RESPONSE` carries SASL PLAIN credentials, which
//! are the IAM SERVICE-SPECIFIC CREDENTIAL the account issued for `cassandra.amazonaws.com` —
//! verified against IAM's own store, since this service neither holds nor mints one; and only
//! then are `QUERY`, `PREPARE`, `EXECUTE` and `BATCH` served.
//!
//! The connection's own state is small and lives here: whether it has authenticated, the
//! keyspace a `USE` put it on, and the statements it has prepared. Everything a statement
//! reads or writes is this service's shared store (`super::execute`).

use ::std::collections::BTreeMap;
use ::std::future::Future;
use ::std::pin::Pin;
use ::std::time::{SystemTime, UNIX_EPOCH};

use ::cql3_parser::cassandra_ast::CassandraAST;
use ::cql3_parser::cassandra_statement::CassandraStatement;
use ::emulator_server::{ListenerConn, NativeHandler, TlsUpgrader};
use ::tokio::io::AsyncWriteExt as _;

use super::execute::Executor;
use super::protocol::{
    error_body, error_code, opcode, prepared_body, query_flag, read_frame, response,
    rows_body, set_keyspace_body, void_body, Frame, Reader, Writer, CQL_VERSION,
    PROTOCOL_VERSIONS, REQUEST_VERSION,
};
use super::{Answer, Bindings, Refusal};

/// The authenticator Amazon Keyspaces names in its `AUTHENTICATE` frame, which is what tells a
/// driver to authenticate with a user name and a password.
const AUTHENTICATOR: &str = "org.apache.cassandra.auth.PasswordAuthenticator";

/// The service an Amazon Keyspaces credential is issued for
/// (`CreateServiceSpecificCredential`'s `ServiceName`), which is the credential this plane
/// authenticates a connection with.
const CREDENTIAL_SERVICE: &str = "cassandra.amazonaws.com";

/// The most statements one connection keeps prepared.
///
/// CHOSEN, not published: a prepared statement is kept for as long as the connection lives, so
/// the number one connection may accumulate is bounded; past it the oldest id is forgotten and
/// a client that executes it is answered the protocol's `Unprepared`, which is exactly what it
/// handles by preparing the statement again.
const MAX_PREPARED_STATEMENTS: usize = 256;

/// The most statements one `BATCH` may carry.
///
/// PUBLISHED: Amazon Keyspaces serves "a maximum of 30 statements" in a logged or unlogged
/// batch (Amazon Keyspaces quotas, batch statements), so a batch carrying more is refused
/// rather than run — which is also what keeps the statements ONE frame can ask this plane to
/// execute bounded.
const MAX_BATCH_STATEMENTS: u16 = 30;

/// The longest statement this plane reads.
///
/// CHOSEN, not published: a statement is caller-supplied text handed to the CQL grammar, so
/// what reaches the parser is bounded here rather than at the frame cap
/// ([`super::protocol`]'s, which is three orders of magnitude larger). It is far above any
/// statement a client writes — Amazon Keyspaces bounds a row at 1 MB — and a longer one is
/// refused rather than parsed.
const MAX_STATEMENT_BYTES: usize = 1024 * 1024;

/// The state of one connection.
#[derive(Debug, Default)]
struct Session {
    /// Whether the connection has completed authentication; nothing else is served until it
    /// has.
    authenticated: bool,
    /// The keyspace a `USE` put the connection on, which a statement that names none
    /// addresses.
    keyspace: Option<String>,
    /// The statements this connection has prepared, by the id it executes them with.
    prepared: BTreeMap<Vec<u8>, String>,
}

/// The data plane's protocol handler: one call per connection the core accepts.
pub struct CqlEndpoint {
    /// What a statement is run against.
    pub executor: Executor,
    /// The core's own TLS server, for a connection that opens with a TLS record, or `None`
    /// where this emulator has no certificate prepared.
    pub upgrader: Option<TlsUpgrader>,
    /// IAM's own store, which holds the verifier of every service-specific credential the
    /// account issued; `None` on an engine that vends none, where no credential was ever
    /// issued and so none authenticates.
    pub identities: Option<
        ::engine::ServiceState<
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::ComAmazonawsIamAwsidentitymanagementv20100508State,
        >,
    >,
}

impl ::std::fmt::Debug for CqlEndpoint {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("CqlEndpoint")
            .field("executor", &self.executor)
            .finish_non_exhaustive()
    }
}

impl NativeHandler for CqlEndpoint {
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let executor = self.executor.clone();
        let upgrader = self.upgrader.clone();
        let identities = self.identities.clone();
        Box::pin(async move {
            // Byte 0 says which half of the endpoint the client dialled: a TLS record is
            // handed to the core's own TLS server and everything after it is read decrypted,
            // and a protocol frame is read as it stands.
            let Some(conn) = ::service_common::in_band_tls::negotiated(conn, upgrader).await
            else {
                return;
            };
            let endpoint = CqlEndpoint {
                executor,
                upgrader: None,
                identities,
            };
            if let Err(error) = endpoint.converse(conn).await {
                ::tracing::debug!(%error, "a Cassandra connection ended");
            }
        })
    }
}

impl CqlEndpoint {
    /// Read frames until the client goes away, answering each one.
    async fn converse(&self, mut conn: ListenerConn) -> ::std::io::Result<()> {
        let mut session = Session::default();
        while let Some(frame) = read_frame(&mut conn).await? {
            let reply = self.answer(&mut session, &frame).await;
            conn.write_all(&reply).await?;
            conn.flush().await?;
        }
        Ok(())
    }

    /// The one frame that answers `frame`.
    async fn answer(&self, session: &mut Session, frame: &Frame) -> Vec<u8> {
        let stream = frame.stream;
        if frame.version & 0x7F != REQUEST_VERSION {
            return refused(
                stream,
                &Refusal {
                    code: error_code::PROTOCOL_ERROR,
                    message: format!(
                        "Invalid or unsupported protocol version ({}); supported versions are \
                         ({})",
                        frame.version & 0x7F,
                        PROTOCOL_VERSIONS.join(", ")
                    ),
                },
            );
        }
        if frame.flags & 0x01 != 0 {
            return refused(
                stream,
                &Refusal {
                    code: error_code::PROTOCOL_ERROR,
                    message: "Compression is not supported".to_string(),
                },
            );
        }
        match frame.opcode {
            opcode::OPTIONS => response(stream, opcode::SUPPORTED, &supported_body()),
            // Amazon Keyspaces authenticates every connection, so a STARTUP is never answered
            // READY: it is answered with the authenticator the client must present a
            // credential to.
            opcode::STARTUP => {
                let mut writer = Writer::new();
                writer.string(AUTHENTICATOR);
                response(stream, opcode::AUTHENTICATE, &writer.finish())
            }
            opcode::AUTH_RESPONSE => self.authenticate(session, stream, &frame.body),
            _ if !session.authenticated => refused(
                stream,
                &Refusal {
                    code: error_code::UNAUTHORIZED,
                    message: "You have not logged in".to_string(),
                },
            ),
            // Which events the client wants; this plane sends none, so registering for them
            // changes nothing and is answered READY.
            opcode::REGISTER => response(stream, opcode::READY, &void_registration()),
            opcode::QUERY => self.query(session, stream, &frame.body),
            opcode::PREPARE => self.prepare(session, stream, &frame.body),
            opcode::EXECUTE => self.execute(session, stream, &frame.body),
            opcode::BATCH => self.batch(session, stream, &frame.body).await,
            other => refused(
                stream,
                &Refusal {
                    code: error_code::PROTOCOL_ERROR,
                    message: format!("Unexpected opcode {other:#04x}"),
                },
            ),
        }
    }

    /// Verify the SASL PLAIN credential the client presented, which is the service-specific
    /// credential IAM issued for `cassandra.amazonaws.com`.
    fn authenticate(&self, session: &mut Session, stream: i16, body: &[u8]) -> Vec<u8> {
        let mut reader = Reader::new(body);
        let token = reader.bytes().flatten().unwrap_or_default();
        let Some((user, password)) = plain_credential(&token) else {
            return refused(
                stream,
                &Refusal {
                    code: error_code::BAD_CREDENTIALS,
                    message: "Username and/or password are incorrect".to_string(),
                },
            );
        };
        if !self.issued(&user, &password) {
            return refused(
                stream,
                &Refusal {
                    code: error_code::BAD_CREDENTIALS,
                    message: format!("Provided username {user} and/or password are incorrect"),
                },
            );
        }
        session.authenticated = true;
        // The success carries no further challenge, which is what a null token says.
        let mut writer = Writer::new();
        writer.bytes(None);
        response(stream, opcode::AUTH_SUCCESS, &writer.finish())
    }

    /// Whether the account ISSUED this user name and password as one service-specific
    /// credential for Amazon Keyspaces.
    ///
    /// Asked of IAM's own store, which holds the verifier of every such credential and the
    /// user that holds it: this service keeps no copy of a credential and cannot mint one, so
    /// a connection presenting one IAM never issued — or one made inactive or expired —
    /// authenticates nothing.
    fn issued(&self, user: &str, password: &str) -> bool {
        let Some(identities) = self.identities.as_ref() else {
            return false;
        };
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
            .unwrap_or_default();
        identities
            .lock()
            .service_specific_credential_for_user_name(
                CREDENTIAL_SERVICE,
                user,
                password,
                now_secs,
            )
            .is_some()
    }

    /// Serve a `QUERY`: the statement it carries, run with the values bound to it.
    fn query(&self, session: &mut Session, stream: i16, body: &[u8]) -> Vec<u8> {
        let mut reader = Reader::new(body);
        let Some(statement) = reader.long_string() else {
            return protocol_error(stream, "a QUERY carrying no statement");
        };
        let values = read_parameters(&mut reader);
        self.run(session, stream, &statement, values)
    }

    /// Serve a `PREPARE`: the id the client will execute the statement by, and the variables
    /// it has to bind to it.
    fn prepare(&self, session: &mut Session, stream: i16, body: &[u8]) -> Vec<u8> {
        let mut reader = Reader::new(body);
        let Some(statement) = reader.long_string() else {
            return protocol_error(stream, "a PREPARE carrying no statement");
        };
        if let Some(refusal) = too_long(&statement) {
            return refused(stream, &refusal);
        }
        let parsed = CassandraAST::new(&statement);
        let Some(first) = parsed.statements.first() else {
            return refused(stream, &Refusal::syntax("line 1:0 no statement to prepare"));
        };
        if first.has_error {
            return refused(
                stream,
                &Refusal::syntax(format!(
                    "line 1:0 no viable alternative at input '{statement}'"
                )),
            );
        }
        let variables = match self
            .executor
            .prepared_variables(&first.statement, session.keyspace.as_deref())
        {
            Ok(variables) => variables,
            Err(refusal) => return refused(stream, &refusal),
        };
        // The id is derived from the statement, so preparing the same statement twice names
        // the same prepared statement — which is what a client that prepares on every
        // connection expects.
        let id = super::derived_uuid(&statement).to_vec();
        if session.prepared.len() >= MAX_PREPARED_STATEMENTS {
            if let Some(oldest) = session.prepared.keys().next().cloned() {
                session.prepared.remove(&oldest);
            }
        }
        session.prepared.insert(id.clone(), statement);
        response(stream, opcode::RESULT, &prepared_body(&id, &variables))
    }

    /// Serve an `EXECUTE`: the statement the id names, run with the values bound to it.
    fn execute(&self, session: &mut Session, stream: i16, body: &[u8]) -> Vec<u8> {
        let mut reader = Reader::new(body);
        let Some(id) = reader.short_bytes() else {
            return protocol_error(stream, "an EXECUTE carrying no prepared statement id");
        };
        let Some(statement) = session.prepared.get(&id).cloned() else {
            return response(
                stream,
                opcode::ERROR,
                &error_body(
                    error_code::UNPREPARED,
                    "Prepared query with ID not found (either the query was not prepared on \
                     this host (maybe the host has been restarted?) or you have prepared too \
                     many queries and it has been evicted from the internal cache)",
                    Some(&id),
                ),
            );
        };
        let values = read_parameters(&mut reader);
        self.run(session, stream, &statement, values)
    }

    /// Serve a `BATCH`: every statement it carries, in the order it carries them, up to the
    /// number a batch may carry ([`MAX_BATCH_STATEMENTS`]).
    ///
    /// The task YIELDS between statements, so a batch cannot hold a runtime worker for the
    /// whole of its work: the core's idle timer and its listener cancel are siblings of this
    /// future and get to run.
    async fn batch(&self, session: &mut Session, stream: i16, body: &[u8]) -> Vec<u8> {
        let mut reader = Reader::new(body);
        if reader.byte().is_none() {
            return protocol_error(stream, "a BATCH carrying no type");
        }
        let Some(count) = reader.short() else {
            return protocol_error(stream, "a BATCH carrying no statement count");
        };
        if count > MAX_BATCH_STATEMENTS {
            return refused(
                stream,
                &Refusal::invalid(format!(
                    "Batch too large: a batch may carry at most {MAX_BATCH_STATEMENTS} \
                     statements, got {count}"
                )),
            );
        }
        for _ in 0..count {
            let Some(kind) = reader.byte() else {
                return protocol_error(stream, "a BATCH statement carrying no kind");
            };
            let statement = match kind {
                0 => reader.long_string(),
                _ => reader
                    .short_bytes()
                    .and_then(|id| session.prepared.get(&id).cloned()),
            };
            let Some(statement) = statement else {
                return protocol_error(stream, "a BATCH statement this connection cannot read");
            };
            let Some(values) = read_values(&mut reader) else {
                return protocol_error(stream, "a BATCH statement carrying no values");
            };
            let answered = self.run(session, stream, &statement, values);
            // A statement of the batch that was refused refuses the batch: nothing after it
            // is applied, exactly as a refused statement applies nothing itself.
            if answered.get(4) == Some(&opcode::ERROR) {
                return answered;
            }
            ::tokio::task::yield_now().await;
        }
        response(stream, opcode::RESULT, &void_body())
    }

    /// Parse and run one statement, and answer with what it produced.
    fn run(
        &self,
        session: &mut Session,
        stream: i16,
        statement: &str,
        values: Vec<Option<Vec<u8>>>,
    ) -> Vec<u8> {
        if let Some(refusal) = too_long(statement) {
            return refused(stream, &refusal);
        }
        let parsed = CassandraAST::new(statement);
        let Some(first) = parsed.statements.first() else {
            return refused(stream, &Refusal::syntax("line 1:0 no statement"));
        };
        if first.has_error || matches!(first.statement, CassandraStatement::Unknown(_)) {
            return refused(
                stream,
                &Refusal::syntax(format!(
                    "line 1:0 no viable alternative at input '{statement}'"
                )),
            );
        }
        let bindings = Bindings::new(values);
        let answer = self
            .executor
            .run(&first.statement, session.keyspace.as_deref(), &bindings);
        match answer {
            Answer::Void => response(stream, opcode::RESULT, &void_body()),
            Answer::Rows(result) => response(stream, opcode::RESULT, &rows_body(&result)),
            Answer::SetKeyspace(keyspace) => {
                session.keyspace = Some(keyspace.clone());
                response(stream, opcode::RESULT, &set_keyspace_body(&keyspace))
            }
            Answer::Refused(refusal) => refused(stream, &refusal),
        }
    }
}

/// The refusal of a statement longer than this plane reads ([`MAX_STATEMENT_BYTES`]), and
/// `None` for one it reads.
///
/// Answered BEFORE the statement reaches the grammar, so what the parser is handed is bounded
/// by this and not by the frame cap.
fn too_long(statement: &str) -> Option<Refusal> {
    (statement.len() > MAX_STATEMENT_BYTES).then(|| {
        Refusal::invalid(format!(
            "the statement is longer than the {MAX_STATEMENT_BYTES} bytes this data plane reads"
        ))
    })
}

/// The options a `SUPPORTED` frame reports: the CQL version this node serves, the protocol
/// versions it speaks, and that it compresses nothing — a client reads the last one and sends
/// its frames uncompressed.
fn supported_body() -> Vec<u8> {
    let mut writer = Writer::new();
    writer.string_multimap(&[
        ("CQL_VERSION", vec![CQL_VERSION.to_string()]),
        ("COMPRESSION", Vec::new()),
        (
            "PROTOCOL_VERSIONS",
            PROTOCOL_VERSIONS
                .iter()
                .map(|version| (*version).to_string())
                .collect(),
        ),
    ]);
    writer.finish()
}

/// A `READY` frame's body, which carries nothing — the answer to a `REGISTER`.
fn void_registration() -> Vec<u8> {
    Vec::new()
}

/// One `ERROR` frame carrying a refusal.
fn refused(stream: i16, refusal: &Refusal) -> Vec<u8> {
    response(
        stream,
        opcode::ERROR,
        &error_body(refusal.code, &refusal.message, None),
    )
}

/// One `ERROR` frame for a frame this plane could not read at all.
fn protocol_error(stream: i16, what: &str) -> Vec<u8> {
    refused(
        stream,
        &Refusal {
            code: error_code::PROTOCOL_ERROR,
            message: format!("Cannot read {what}"),
        },
    )
}

/// The user name and password a SASL PLAIN token carries: the authorization identity, the
/// authentication identity and the password, each separated by a zero byte.
fn plain_credential(token: &[u8]) -> Option<(String, String)> {
    let mut parts = token.split(|byte| *byte == 0);
    // The authorization identity, which PLAIN allows to be empty and this plane does not read.
    parts.next()?;
    let user = String::from_utf8_lossy(parts.next()?).to_string();
    let password = String::from_utf8_lossy(parts.next()?).to_string();
    (!user.is_empty()).then_some((user, password))
}

/// The query parameters of a QUERY or EXECUTE body: the values the client bound, and the rest
/// of the parameters read past so a malformed tail cannot be mistaken for a value.
fn read_parameters(reader: &mut Reader<'_>) -> Vec<Option<Vec<u8>>> {
    // The consistency level the statement asked for.
    let _consistency = reader.short();
    let flags = reader.byte().unwrap_or_default();
    let mut values = Vec::new();
    if flags & query_flag::VALUES != 0 {
        let count = reader.short().unwrap_or_default();
        for _ in 0..count {
            if flags & query_flag::WITH_NAMES_FOR_VALUES != 0 {
                let _name = reader.string();
            }
            values.push(reader.bytes().unwrap_or_default());
        }
    }
    if flags & query_flag::PAGE_SIZE != 0 {
        // Every row a statement selects is served in one result, so the page size a client
        // asked for bounds nothing and no paging state is answered.
        let _page_size = reader.int();
    }
    if flags & query_flag::WITH_PAGING_STATE != 0 {
        let _state = reader.bytes();
    }
    if flags & query_flag::WITH_SERIAL_CONSISTENCY != 0 {
        let _serial = reader.short();
    }
    if flags & query_flag::WITH_DEFAULT_TIMESTAMP != 0 {
        let _timestamp = reader.long();
    }
    values
}

/// The values one statement of a BATCH carries.
fn read_values(reader: &mut Reader<'_>) -> Option<Vec<Option<Vec<u8>>>> {
    let count = reader.short()?;
    // Grown as the values are READ rather than reserved from the count the frame claimed.
    let mut values = Vec::new();
    for _ in 0..count {
        values.push(reader.bytes()?);
    }
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a SASL PLAIN token carries the user name and the password between its zero
    /// bytes, and a token that carries no user name authenticates nothing.
    #[test]
    fn a_plain_token_carries_the_user_name_and_the_password() {
        /// One token and the pair it carries, if any.
        type Row<'a> = (&'a str, &'a [u8], Option<(&'a str, &'a str)>);
        let rows: &[Row<'_>] = &[
            (
                "the form a driver sends",
                b"\0user\0secret",
                Some(("user", "secret")),
            ),
            (
                "an authorization identity as well",
                b"authz\0user\0secret",
                Some(("user", "secret")),
            ),
            ("an empty password", b"\0user\0", Some(("user", ""))),
            ("no user name", b"\0\0secret", None),
            ("no separators at all", b"user", None),
            ("an empty token", b"", None),
        ];
        for (case, token, expected) in rows {
            let read = plain_credential(token);
            let read = read
                .as_ref()
                .map(|(user, password)| (user.as_str(), password.as_str()));
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
