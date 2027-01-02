// SPDX-License-Identifier: CC0-1.0

//! The rpcv2Cbor request/response harness the AWS Context suites drive the service
//! with.
//!
//! One copy, so two suites cannot drift apart over how a request reaches the
//! service, how a success is decoded, how a refusal's code and message are read, or
//! what ARN a resource of this account carries. A suite adds only the cases that are
//! its own.

use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    ConnectionMapping, CreateConnectionInput, CreateConnectionOutput, DataSourceLocation,
    DataSourceReference, GetAgentContextInput, GetAgentContextOutput, IngestionConfig,
    ListAgentContextsInput, ListAgentContextsOutput, ListConnectionsInput, ListConnectionsOutput,
    OntologyMapping, CREATE_CONNECTION_INPUT_SCHEMA, GET_AGENT_CONTEXT_INPUT_SCHEMA,
    LIST_AGENT_CONTEXTS_INPUT_SCHEMA, LIST_CONNECTIONS_INPUT_SCHEMA,
};

/// The HTTP status every SUCCESSFUL call of this service answers with.
///
/// The service speaks one protocol (`smithy_query(query="service_info")` reports
/// `protocols: [rpcv2Cbor]`), an RPC protocol: the operation is named in the request
/// path and both documents travel in the body, so an operation's `@http` method, URI
/// and `code:` bind a REST interface this wire never offers and say nothing about its
/// status. Every success is 200 with the output shape in the body — an output shape
/// with no members included, which encodes as an empty CBOR map.
pub const SUCCESS: u16 = 200;

/// The region every call below is signed for, which the handlers record on the
/// resources they create — so a read is expected to report it back.
pub const REGION: &str = "us-west-2";

/// The account id every emulated ARN carries (`engine::emulator_account_id`).
pub const ACCOUNT: &str = "000000000000";

/// The first path segment of this service's rpcv2Cbor surface, built from the
/// service shape's LOCAL name (`smithy_query(query="service_info")` reports
/// `Context`).
const RPC_SERVICE: &str = "Context";

/// A role ARN satisfying `RoleArn`'s modelled pattern, which `IngestionConfig`
/// requires.
pub const INGESTION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/ContextIngestion";

/// An AWS Glue Data Catalog ARN, for the `dataSource.location` of a
/// `GLUE_DATA_CATALOG` connection.
pub const GLUE_CATALOG_ARN: &str = "arn:aws:glue:us-west-2:000000000000:catalog";

/// An ontology id satisfying `OntologyMapping.ontologyId`'s pattern. A connection
/// mapping needs at least one (`ontologyMappings` is `@required` with
/// `@length(1..10)`).
pub const ONTOLOGY_ID: &str = "ont-sales";

/// One emulator: one shared engine behind the router every call below goes through,
/// which is also what applies the modelled input constraints before a handler runs.
pub struct Wire {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Wire {
    pub fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(context::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// This emulator's store, reached through the SAME accessor the handlers use: for a
    /// case whose precondition no sequence of calls can reach, such as a resource
    /// standing at a ceiling the API would take a million calls to climb to.
    pub fn store(&self) -> ::engine::ServiceState<context::ComAmazonawsContextContextState> {
        context::state::service_state(&*self.engine)
            .expect("the in-memory engine holds this service's store")
    }

    /// The same emulator with the DATA PLANE a SQL query reads mounted beside it, over the
    /// SAME shared engine: the AWS Glue Data Catalog that holds the tables an `ExecuteSql`
    /// statement names, and the Amazon S3 object store that holds the data under them.
    ///
    /// Both are this crate's own dependencies — the catalog and the data a query reads are
    /// the ones those services hold — so a suite that drives all three needs no router of
    /// its own.
    pub fn with_data_catalog() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(context::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// One AWS Glue call (`awsJson1_1` under the `AWSGlue` target prefix), which must
    /// succeed: the catalog a query resolves its tables in is built through Glue's own API.
    pub async fn glue(
        &self,
        case: &str,
        operation: &str,
        body: &::serde_json::Value,
    ) -> ::serde_json::Value {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("glue.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSGlue.{operation}"))
            .header("authorization", vendor_authorization("glue"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a well-formed awsJson1_1 request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: ::serde_json::Value = if response.body().is_empty() {
            ::serde_json::Value::Null
        } else {
            ::serde_json::from_slice(response.body()).unwrap_or(::serde_json::Value::Null)
        };
        assert_eq!(
            status, 200,
            "case {case:?}: Glue {operation} must succeed, got {status} with {parsed}"
        );
        parsed
    }

    /// One path-style Amazon S3 request, as its status and body: the data under a catalog
    /// table's location is written through Amazon S3's own API.
    pub async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("content-type", "application/xml")
            .header("authorization", vendor_authorization("s3"))
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, response.into_body().to_vec())
    }

    /// Dispatch one rpcv2Cbor request the way the emulator does, and return its
    /// status and body bytes.
    pub async fn call<I: SerializableStruct>(
        &self,
        operation: &str,
        input_schema: &Schema,
        input: &I,
    ) -> (u16, bytes::Bytes) {
        self.call_body(operation, request_body(input_schema, input))
            .await
    }

    /// Dispatch one rpcv2Cbor request whose BODY the caller wrote, for a request no
    /// input struct expresses: a member ABSENT from the map, which the generated
    /// struct holds as a non-optional field and therefore always writes.
    pub async fn call_body(&self, operation: &str, body: bytes::Bytes) -> (u16, bytes::Bytes) {
        let response = self.dispatch(operation, body).await;
        (response.status().as_u16(), response.body().clone())
    }

    /// The same dispatch, with the response's `content-type` beside its status and body:
    /// for the operation whose answer is an event-stream BODY rather than an output shape,
    /// where what a client reads is the media type the frames travel under.
    pub async fn streamed<I: SerializableStruct>(
        &self,
        operation: &str,
        input_schema: &Schema,
        input: &I,
    ) -> (u16, String, bytes::Bytes) {
        let response = self
            .dispatch(operation, request_body(input_schema, input))
            .await;
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        (
            response.status().as_u16(),
            content_type,
            response.body().clone(),
        )
    }

    /// The ONE request every call above reaches the service through, so no two of them can
    /// disagree about how a request is addressed, signed or framed.
    async fn dispatch(
        &self,
        operation: &str,
        body: bytes::Bytes,
    ) -> http::Response<bytes::Bytes> {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/service/{RPC_SERVICE}/operation/{operation}"))
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/context/\
                     aws4_request, SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(body)
            .expect("a well-formed rpcv2Cbor request");
        self.router.dispatch(request).await
    }

    /// Require that `operation` SERVES `input` with `expected_status`, and decode its
    /// output.
    pub async fn served<I: SerializableStruct, O: DeserializableStruct>(
        &self,
        case: &str,
        operation: &str,
        input_schema: &Schema,
        input: &I,
        expected_status: u16,
    ) -> O {
        self.answered(case, operation, input_schema, input, expected_status)
            .await
            .1
    }

    /// The same served call as [`Self::served`], with the BYTES it answered with beside the
    /// decoded output: for a suite that reads one answer both as what the wire carried and
    /// as the shape a client decodes.
    pub async fn answered<I: SerializableStruct, O: DeserializableStruct>(
        &self,
        case: &str,
        operation: &str,
        input_schema: &Schema,
        input: &I,
        expected_status: u16,
    ) -> (bytes::Bytes, O) {
        let (status, body) = self.call(operation, input_schema, input).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected {operation} to answer {expected_status}, got {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
        let codec = CborCodec::default();
        let mut deserializer = codec.create_deserializer(&body);
        let output = O::deserialize(&mut deserializer)
            .unwrap_or_else(|error| panic!("case {case:?}: {operation}'s output: {error}"));
        (body, output)
    }

    /// Require that `operation` REFUSES `input`, and return the status, error code
    /// and message it stated.
    pub async fn refused<I: SerializableStruct>(
        &self,
        case: &str,
        operation: &str,
        input_schema: &Schema,
        input: &I,
    ) -> (u16, String, String) {
        let (status, body) = self.refusal(case, operation, input_schema, input).await;
        let (code, message) = error_envelope(case, &body);
        (status, code, message)
    }

    /// The same refusal, with every text member of its envelope: for a suite that
    /// asserts on a member beside the message, such as `resourceId`.
    pub async fn refused_members<I: SerializableStruct>(
        &self,
        case: &str,
        operation: &str,
        input_schema: &Schema,
        input: &I,
    ) -> (u16, std::collections::BTreeMap<String, String>) {
        let (status, body) = self.refusal(case, operation, input_schema, input).await;
        (status, error_members(case, &body))
    }

    /// The status and body of a call that must be refused, which both readers above
    /// decode — so neither can disagree about what counts as a refusal.
    async fn refusal<I: SerializableStruct>(
        &self,
        case: &str,
        operation: &str,
        input_schema: &Schema,
        input: &I,
    ) -> (u16, bytes::Bytes) {
        let (status, body) = self.call(operation, input_schema, input).await;
        assert!(
            status >= 400,
            "case {case:?}: expected {operation} to refuse the request, got {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
        (status, body)
    }

    /// A connection this account holds, created over the same wire: the happy path
    /// every agent-context case starts from.
    pub async fn create_connection(&self, case: &str, name: &str) -> CreateConnectionOutput {
        self.served(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &glue_connection_input(name),
            SUCCESS,
        )
        .await
    }

    /// `GetAgentContext` on `identifier`, which must be served: the read every suite
    /// proves a write through.
    pub async fn get_agent_context(&self, case: &str, identifier: &str) -> GetAgentContextOutput {
        self.served(
            case,
            "GetAgentContext",
            GET_AGENT_CONTEXT_INPUT_SCHEMA,
            &GetAgentContextInput {
                agent_context_id: identifier.to_string(),
            },
            200,
        )
        .await
    }

    /// One `ListAgentContexts` page, which must be served.
    pub async fn list_agent_contexts(
        &self,
        case: &str,
        max_results: Option<i32>,
        next_token: Option<String>,
    ) -> ListAgentContextsOutput {
        self.served(
            case,
            "ListAgentContexts",
            LIST_AGENT_CONTEXTS_INPUT_SCHEMA,
            &ListAgentContextsInput {
                max_results,
                next_token,
            },
            200,
        )
        .await
    }

    /// One `ListConnections` page, which must be served.
    pub async fn list_connections(
        &self,
        case: &str,
        max_results: Option<i32>,
        next_token: Option<String>,
    ) -> ListConnectionsOutput {
        self.served(
            case,
            "ListConnections",
            LIST_CONNECTIONS_INPUT_SCHEMA,
            &ListConnectionsInput {
                max_results,
                next_token,
            },
            200,
        )
        .await
    }

    /// Place the instants of the stored curation policy `id`: `created_at` at `created` and
    /// `updated_at` at `updated`.
    ///
    /// Written through the SAME accessor the handlers read, so a suite can start a case from
    /// a resource standing where no sequence of calls would leave one — an instant settled in
    /// the past, or one the clock has not reached — rather than waiting for the clock.
    pub fn hold_the_policy_at(
        &self,
        case: &str,
        id: &str,
        created: ::std::time::SystemTime,
        updated: ::std::time::SystemTime,
    ) {
        let state = self.store();
        let mut store = state.lock();
        let record = store
            .curation_policies
            .get_mut(id)
            .unwrap_or_else(|| panic!("case {case:?}: the created policy is in the store"));
        record.created_at = created;
        record.updated_at = updated;
    }

    /// The same for the stored agent context `id`, both of whose instants are placed at `at`.
    pub fn hold_the_agent_context_at(&self, case: &str, id: &str, at: ::std::time::SystemTime) {
        let state = self.store();
        let mut store = state.lock();
        let record = store
            .agent_contexts
            .get_mut(id)
            .unwrap_or_else(|| panic!("case {case:?}: the created agent context is in the store"));
        record.created_at = at;
        record.updated_at = at;
    }
}

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a Cedar
/// policy document": the one every suite creates a curation policy with, so a case about
/// something else is never about the document.
pub const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// A SigV4 `Authorization` header whose credential scope names `vendor`, which is the
/// routing key the router claims a request by. Nothing is verified: this router runs with
/// request authentication off.
fn vendor_authorization(vendor: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/{vendor}/aws4_request, \
         SignedHeaders=host, Signature=emulator"
    )
}

/// The rpcv2Cbor body of one request, for a suite whose table carries the requests of
/// several operations side by side: the codec stays single-homed here.
pub fn request_body<I: SerializableStruct>(input_schema: &Schema, input: &I) -> bytes::Bytes {
    let codec = CborCodec::default();
    let mut serializer = codec.create_serializer();
    serializer
        .write_struct(input_schema, input)
        .expect("the input shape serializes");
    bytes::Bytes::from(serializer.finish())
}

/// A `CreateConnection` request for a `GLUE_DATA_CATALOG` source: the smallest
/// well-formed one, with only the two `@required` members beyond the name.
pub fn glue_connection_input(name: &str) -> CreateConnectionInput {
    CreateConnectionInput {
        name: name.to_string(),
        data_source: DataSourceReference {
            r#type: "GLUE_DATA_CATALOG".to_string(),
            location: DataSourceLocation {
                arn: GLUE_CATALOG_ARN.to_string(),
            },
        },
        ingestion_config: IngestionConfig {
            role_arn: INGESTION_ROLE_ARN.to_string(),
        },
        ..Default::default()
    }
}

/// A `CreateConnection` request for `connection_type`, carrying only the members the
/// model requires. `GLUE_DATA_CATALOG` reuses the harness's own request.
///
/// Source: `smithy_query(query="shape", shape="DataSourceReference")` lists every
/// `ConnectionType` — GLUE_DATA_CATALOG, BEDROCK_KNOWLEDGE_BASE, DATABRICKS, SNOWFLAKE.
pub fn connection_input(connection_type: &str) -> CreateConnectionInput {
    if connection_type == "GLUE_DATA_CATALOG" {
        return glue_connection_input("catalog-source");
    }
    CreateConnectionInput {
        name: format!("src-{}", connection_type.to_lowercase().replace('_', "-")),
        data_source: DataSourceReference {
            r#type: connection_type.to_string(),
            location: DataSourceLocation {
                arn: format!(
                    "arn:aws:glue:us-west-2:000000000000:connection/{}",
                    connection_type.to_lowercase()
                ),
            },
        },
        ingestion_config: IngestionConfig {
            role_arn: INGESTION_ROLE_ARN.to_string(),
        },
        ..Default::default()
    }
}

/// One well-formed `ConnectionMapping` over `connection_id`.
pub fn mapping(connection_id: &str) -> ConnectionMapping {
    ConnectionMapping {
        connection_id: connection_id.to_string(),
        ontology_mappings: vec![OntologyMapping {
            ontology_id: ONTOLOGY_ID.to_string(),
        }],
        ..Default::default()
    }
}

/// The ARN an agent context of this account carries.
pub fn expected_agent_context_arn(id: &str) -> String {
    format!("arn:aws:context:{REGION}:{ACCOUNT}:agent-context/{id}")
}

/// What a request that reaches THROUGH an agent context — a change-set call, whose own
/// resource is a change set inside one — is refused with when this account holds no such
/// agent context: one fixed sentence naming the resource kind, with no part of the request
/// or of this account spliced into it.
///
/// One copy, so the suites that drive those operations cannot disagree about it.
pub const AGENT_CONTEXT_DOES_NOT_EXIST: &str = "The specified agent context does not exist.";

/// The ARN a connection of this account carries.
pub fn expected_connection_arn(id: &str) -> String {
    format!("arn:aws:context:{REGION}:{ACCOUNT}:connection/{id}")
}

/// The epoch-seconds value of a modelled `Timestamp` the wire carried.
pub fn seconds(at: ::aws_smithy_types::DateTime) -> f64 {
    at.as_secs_f64()
}

/// The epoch seconds one `Timestamp` member of a response carries ON THE WIRE.
///
/// Read off the BYTES of the item — the tag and the binary64 float every instant of this
/// service is written as — rather than through a decoder, because what a suite asserts about
/// is the value the response WROTE: a reader that turns the number back into an instant
/// cannot tell a value quoted at one resolution from a value quoted at another.
///
/// One copy, so the suites that assert about a written instant cannot disagree over how it
/// is read off the wire.
pub fn wire_instant(case: &str, body: &[u8], member: &str) -> f64 {
    // A CBOR text item shorter than 24 bytes: the major type for text, and the length.
    let mut key = vec![0x60 | u8::try_from(member.len()).unwrap_or(0)];
    key.extend_from_slice(member.as_bytes());
    let at = body
        .windows(key.len())
        .position(|window| window == key)
        .unwrap_or_else(|| panic!("case {case:?}: the response carries no {member:?} member"));
    let value = &body[at + key.len()..];
    assert!(
        value.len() >= 10 && value[0] == 0xc1 && value[1] == 0xfb,
        "case {case:?}: expected {member:?} to be written as a tagged binary64 epoch timestamp, \
         got {:?}",
        value
            .iter()
            .take(10)
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    let mut bits = [0_u8; 8];
    bits.copy_from_slice(&value[2..10]);
    f64::from_be_bytes(bits)
}

/// The `__type` and `message` of an rpcv2Cbor error envelope, decoded as CBOR
/// rather than scanned as text, so the message asserted on is the WHOLE message.
pub fn error_envelope(case: &str, body: &[u8]) -> (String, String) {
    let members = error_members(case, body);
    let code = members
        .get("__type")
        .unwrap_or_else(|| panic!("case {case:?}: the envelope names no error type"))
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let message = members
        .get("message")
        .unwrap_or_else(|| panic!("case {case:?}: the envelope carries no message"))
        .clone();
    (code, message)
}

/// Every TEXT member of an rpcv2Cbor error envelope, keyed by member name: the error's
/// own members (`resourceId`, `resourceType`, `reason`) beside `__type` and `message`, so
/// a suite asserting on one of them decodes the envelope the same single way.
///
/// An envelope arrives written either with its member count or indefinitely,
/// terminated by a break, and a member whose value is not text is skipped whatever it
/// carries — both are valid CBOR and an encoder picks.
pub fn error_members(case: &str, body: &[u8]) -> std::collections::BTreeMap<String, String> {
    let mut decoder = aws_smithy_cbor::Decoder::new(body);
    let declared = decoder.map().unwrap_or_else(|error| {
        panic!("case {case:?}: the error envelope is not a CBOR map: {error}")
    });
    let mut members = std::collections::BTreeMap::new();
    let mut read = 0_u64;
    while !at_end(&mut decoder, declared, read, case) {
        let key = decoder
            .str()
            .unwrap_or_else(|error| panic!("case {case:?}: an envelope key is not text: {error}"))
            .into_owned();
        let datatype = decoder.datatype().unwrap_or_else(|error| {
            panic!("case {case:?}: the envelope ends at the value of {key:?}: {error}")
        });
        if matches!(
            datatype,
            ::aws_smithy_cbor::data::Type::String | ::aws_smithy_cbor::data::Type::StringIndef
        ) {
            let value = decoder
                .str()
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the value of {key:?} does not read: {error}")
                })
                .into_owned();
            members.insert(key, value);
        } else {
            decoder.skip().unwrap_or_else(|error| {
                panic!("case {case:?}: the value of {key:?} does not read: {error}")
            });
        }
        read += 1;
    }
    members
}

/// Whether a map that declared `declared` members (or none, for an indefinite one)
/// ends here, `read` members in.
fn at_end(
    decoder: &mut aws_smithy_cbor::Decoder<'_>,
    declared: Option<u64>,
    read: u64,
    case: &str,
) -> bool {
    match declared {
        Some(members) => read >= members,
        None => matches!(
            decoder.datatype().unwrap_or_else(|error| panic!(
                "case {case:?}: the envelope ends mid-member: {error}"
            )),
            ::aws_smithy_cbor::data::Type::Break
        ),
    }
}
