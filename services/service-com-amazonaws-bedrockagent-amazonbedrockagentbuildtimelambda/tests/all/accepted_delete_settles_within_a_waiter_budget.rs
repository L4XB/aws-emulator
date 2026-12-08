// SPDX-License-Identifier: CC0-1.0

//! A delete this service ACCEPTS retires the resource as the call returns, end
//! to end over HTTP.
//!
//! The standard waiter for a delete reads the resource until the read answers
//! the modelled `ResourceNotFoundException`. Nothing is torn down out of band
//! here — the compute a knowledge base or a data source stood on is not this
//! emulator's to report on — so the transient status both modelled shapes
//! declare for a delete in flight (`DELETING` for a knowledge base and for a
//! data source) is reported by the accepting call's OWN answer, in the required
//! `status` member, and from that answer on the account holds the resource no
//! more: every read of it, and of everything it contained, answers the modelled
//! 404, and so does a repeat of the delete.
//!
//! Nothing here waits or polls: the rule is about the state the accepted delete
//! leaves behind, so each case asserts it on the very next call.
//!
//! The table's rows differ along what the rule generalises over: the resource
//! family the delete names (`DeleteKnowledgeBase`, `DeleteDataSource`), the kind
//! of knowledge base, how many data sources it contains, and whether documents
//! were ingested into them.
//!
//! Every assertion here goes through the router, so it exercises the real wire
//! path (route matching, model constraint validation, serialization) rather than
//! calling a handler directly.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::state::{
    data_source_not_found_message, knowledge_base_not_found_message, service_state,
};
use service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header scoped to the `bedrock` signing name: the
/// routing key this service claims on.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/bedrock/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// A role ARN matching the modelled `KnowledgeBaseRoleArn` pattern.
const KB_ROLE: &str =
    "arn:aws:iam::000000000000:role/service-role/AmazonBedrockExecutionRoleForKnowledgeBase";

/// An embedding model ARN matching the modelled `BedrockEmbeddingModelArn`.
const EMBEDDING_MODEL: &str =
    "arn:aws:bedrock:eu-west-1::foundation-model/amazon.titan-embed-text-v2:0";

/// The vector bucket and index the self-managed knowledge bases here bind to.
const VECTOR_BUCKET: &str = "arn:aws:s3vectors:::bucket/delete-waiter-vectors";
const VECTOR_INDEX: &str = "delete-waiter-index";

/// The error a read answers once the resource is gone, and the status this
/// service's model binds to it.
///
/// Source: this service's Smithy model
/// (`smithy_query(query="operation",operation="GetKnowledgeBase,GetDataSource")`),
/// where `ResourceNotFoundException` is bound with `httpError` 404.
const NOT_FOUND: (&str, u16) = ("ResourceNotFoundException", 404);

/// The status a knowledge base and a data source whose delete has been accepted
/// are answered in, as the modelled `KnowledgeBaseStatus` and `DataSourceStatus`
/// enums name it on the wire.
///
/// Source: this service's Smithy model
/// (`smithy_query(query="shape",shape="KnowledgeBaseStatus,DataSourceStatus")`).
const DELETING: &str = "DELETING";

/// One HTTP answer from the emulator, parsed.
#[derive(Debug)]
struct Answer {
    status: u16,
    /// The restJson1 error shape name, from `x-amzn-errortype` or the body's
    /// `__type`; `None` on a success.
    error_type: Option<String>,
    body: Value,
}

impl Answer {
    fn member(&self, path: &[&str]) -> &Value {
        let mut at = &self.body;
        for key in path {
            at = &at[*key];
        }
        at
    }

    fn string(&self, path: &[&str]) -> String {
        self.member(path)
            .as_str()
            .unwrap_or_else(|| panic!("{path:?} is not a string in {:?}", self.body))
            .to_string()
    }
}

/// The emulator under test: one router over one shared engine, exactly as the
/// production router mounts this service.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // A self-managed knowledge base binds to an S3 Vectors index, which
        // `CreateKnowledgeBase` resolves in the service that owns it — so the
        // index exists before the knowledge base names it, as against AWS.
        crate::vector_store_fixture::seed_index(
            &engine,
            VECTOR_BUCKET,
            VECTOR_INDEX,
            crate::vector_store_fixture::EMBEDDING_DIMENSION,
        );
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let bytes = body
            .map(|value| Bytes::from(serde_json::to_vec(&value).expect("serialize request body")))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "bedrock-agent.eu-west-1.amazonaws.com")
            .header("authorization", AUTHORIZATION)
            .header("content-type", "application/json")
            .body(bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type_header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        let raw = response.into_body();
        let body: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|e| {
                panic!(
                    "{method} {uri} -> {status} body is not JSON ({e}): {}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        let error_type = error_type_header.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        });
        Answer {
            status,
            error_type,
            body,
        }
    }

    /// Create a knowledge base and answer its minted `knowledgeBaseId`.
    async fn knowledge_base(&self, request: Value) -> String {
        let created = self.call("PUT", "/knowledgebases/", Some(request)).await;
        assert_eq!(
            created.status, 202,
            "case setup: expected CreateKnowledgeBase -> 202, got {created:?}"
        );
        created.string(&["knowledgeBase", "knowledgeBaseId"])
    }

    /// Attach a data source to `knowledge_base_id` and answer its minted
    /// `dataSourceId`.
    async fn data_source(&self, knowledge_base_id: &str, request: Value) -> String {
        let created = self
            .call(
                "PUT",
                &format!("/knowledgebases/{knowledge_base_id}/datasources/"),
                Some(request),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case setup: expected CreateDataSource -> 200, got {created:?}"
        );
        created.string(&["dataSource", "dataSourceId"])
    }

    async fn ingest(&self, knowledge_base_id: &str, data_source_id: &str, documents: Vec<Value>) {
        let ingested = self
            .call(
                "PUT",
                &format!(
                    "/knowledgebases/{knowledge_base_id}/datasources/{data_source_id}/documents"
                ),
                Some(json!({ "documents": documents })),
            )
            .await;
        assert_eq!(
            ingested.status, 202,
            "case setup: expected IngestKnowledgeBaseDocuments -> 202, got {ingested:?}"
        );
    }

    async fn get_knowledge_base(&self, knowledge_base_id: &str) -> Answer {
        self.call("GET", &format!("/knowledgebases/{knowledge_base_id}"), None)
            .await
    }

    async fn list_knowledge_bases(&self) -> Answer {
        self.call("POST", "/knowledgebases/", Some(json!({}))).await
    }

    async fn delete_knowledge_base(&self, knowledge_base_id: &str) -> Answer {
        self.call("DELETE", &format!("/knowledgebases/{knowledge_base_id}"), None)
            .await
    }

    async fn get_data_source(&self, knowledge_base_id: &str, data_source_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/knowledgebases/{knowledge_base_id}/datasources/{data_source_id}"),
            None,
        )
        .await
    }

    async fn delete_data_source(&self, knowledge_base_id: &str, data_source_id: &str) -> Answer {
        self.call(
            "DELETE",
            &format!("/knowledgebases/{knowledge_base_id}/datasources/{data_source_id}"),
            None,
        )
        .await
    }

    /// The `knowledgeBaseId`s this service reports for the account, in the order
    /// the listing reports them.
    async fn listed_knowledge_bases(&self, case: &str) -> Vec<String> {
        let listed = self.list_knowledge_bases().await;
        assert_eq!(
            listed.status, 200,
            "case {case}: expected ListKnowledgeBases -> 200, got {listed:?}"
        );
        listed.body["knowledgeBaseSummaries"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case}: knowledgeBaseSummaries is not a list in {listed:?}")
            })
            .iter()
            .map(|summary| {
                summary["knowledgeBaseId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case}: a summary carries no knowledgeBaseId: {summary:?}")
                    })
                    .to_string()
            })
            .collect()
    }

    /// Whether the store still holds a knowledge base under this id, read off
    /// the store itself — so a case asserts the state the accepted delete left
    /// rather than what one read reports.
    fn holds_knowledge_base(&self, knowledge_base_id: &str) -> bool {
        let state = service_state(&*self.engine).expect("the bedrock-agent store on this engine");
        let held = state.lock().knowledge_bases.contains_key(knowledge_base_id);
        held
    }

    /// The same for one data source.
    fn holds_data_source(&self, data_source_id: &str) -> bool {
        let state = service_state(&*self.engine).expect("the bedrock-agent store on this engine");
        let held = state.lock().data_sources.contains_key(data_source_id);
        held
    }

    /// How many document records the store still keys to `knowledge_base_id`.
    fn documents_of(&self, knowledge_base_id: &str) -> usize {
        let state = service_state(&*self.engine).expect("the bedrock-agent store on this engine");
        let store = state.lock();
        store
            .documents
            .keys()
            .filter(|(knowledge_base, _, _)| knowledge_base == knowledge_base_id)
            .count()
    }
}

/// A self-managed vector knowledge base over the S3 Vectors index this suite
/// seeds.
fn vector_knowledge_base(name: &str) -> Value {
    json!({
        "name": name,
        "roleArn": KB_ROLE,
        "knowledgeBaseConfiguration": {
            "type": "VECTOR",
            "vectorKnowledgeBaseConfiguration": { "embeddingModelArn": EMBEDDING_MODEL },
        },
        "storageConfiguration": {
            "type": "S3_VECTORS",
            "s3VectorsConfiguration": {
                "vectorBucketArn": VECTOR_BUCKET,
                "indexName": VECTOR_INDEX,
            },
        },
    })
}

/// A service-managed knowledge base, the other kind of knowledge base this
/// service stores.
fn managed_knowledge_base(name: &str) -> Value {
    json!({
        "name": name,
        "roleArn": KB_ROLE,
        "knowledgeBaseConfiguration": {
            "type": "MANAGED",
            "managedKnowledgeBaseConfiguration": { "embeddingModelType": "MANAGED" },
        },
    })
}

/// A data source holding documents pushed in through the API: the kind the model
/// gives no connection member of its own
/// (`smithy_query(query="shape",shape="DataSourceConfiguration")`).
fn custom_data_source(name: &str) -> Value {
    json!({ "name": name, "dataSourceConfiguration": { "type": "CUSTOM" } })
}

/// A data source of a service-managed knowledge base: the model splits the
/// connection members by the kind of knowledge base that runs them, so a managed
/// knowledge base takes the managed-connector kind and no other
/// (`smithy_query(query="shape",shape="DataSourceConfiguration")`).
fn managed_connector_data_source(name: &str) -> Value {
    json!({
        "name": name,
        "dataSourceConfiguration": {
            "type": "MANAGED_KNOWLEDGE_BASE_CONNECTOR",
            "managedKnowledgeBaseConnectorConfiguration": {
                "connectorParameters": { "type": "CUSTOM", "version": "1" },
            },
        },
    })
}

/// One inline document, identified by `id`, as `IngestKnowledgeBaseDocuments`
/// takes it.
fn inline_document(id: &str) -> Value {
    json!({
        "content": {
            "dataSourceType": "CUSTOM",
            "custom": {
                "customDocumentIdentifier": { "id": id },
                "sourceType": "IN_LINE",
                "inlineContent": {
                    "type": "TEXT",
                    "textContent": { "data": "the document's text" },
                },
            },
        },
    })
}

/// Which kind of knowledge base a row deletes.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Vector,
    Managed,
}

impl Kind {
    fn request(self, name: &str) -> Value {
        match self {
            Self::Vector => vector_knowledge_base(name),
            Self::Managed => managed_knowledge_base(name),
        }
    }

    /// A data source this kind of knowledge base takes.
    fn data_source(self, name: &str) -> Value {
        match self {
            Self::Vector => custom_data_source(name),
            Self::Managed => managed_connector_data_source(name),
        }
    }

    /// Whether documents can be pushed into that data source through the API: a
    /// managed connector crawls its own source instead.
    fn takes_pushed_documents(self) -> bool {
        matches!(self, Self::Vector)
    }
}

/// An accepted `DeleteKnowledgeBase` answers the modelled `DELETING` status and
/// retires the knowledge base, every data source inside it and every document
/// ingested into them as it returns — so the next read of any of them answers
/// the modelled `ResourceNotFoundException`, and so does a repeat of the delete.
#[tokio::test]
async fn an_accepted_knowledge_base_delete_retires_it_as_the_call_returns() {
    // (case, the kind of knowledge base, how many data sources it contains, how
    // many documents are ingested into each of them)
    let rows: [(&str, Kind, usize, usize); 5] = [
        ("a vector knowledge base with no data source", Kind::Vector, 0, 0),
        ("a vector knowledge base with one empty data source", Kind::Vector, 1, 0),
        (
            "a vector knowledge base with one data source holding one document",
            Kind::Vector,
            1,
            1,
        ),
        (
            "a vector knowledge base with two data sources holding two documents each",
            Kind::Vector,
            2,
            2,
        ),
        ("a managed knowledge base with one data source", Kind::Managed, 1, 0),
    ];

    for (case, kind, data_sources, documents) in rows {
        let emulator = Emulator::new();
        // A second knowledge base the delete does not name: what the delete
        // retires is the resource it named and what that resource contained,
        // and nothing else.
        let bystander = emulator
            .knowledge_base(kind.request("delete-waiter-bystander"))
            .await;
        let knowledge_base_id = emulator.knowledge_base(kind.request("delete-waiter-kb")).await;
        let mut data_source_ids = Vec::new();
        for index in 0..data_sources {
            let data_source_id = emulator
                .data_source(
                    &knowledge_base_id,
                    kind.data_source(&format!("delete-waiter-source-{index}")),
                )
                .await;
            if kind.takes_pushed_documents() && documents > 0 {
                emulator
                    .ingest(
                        &knowledge_base_id,
                        &data_source_id,
                        (0..documents)
                            .map(|document| inline_document(&format!("doc-{index}-{document}")))
                            .collect(),
                    )
                    .await;
            }
            data_source_ids.push(data_source_id);
        }
        let ingested = if kind.takes_pushed_documents() {
            data_sources * documents
        } else {
            0
        };
        assert_eq!(
            emulator.documents_of(&knowledge_base_id),
            ingested,
            "case {case}: the setup must leave the ingested documents in the store"
        );

        // The delete is ACCEPTED, and its own answer is where the modelled
        // transient status is reported.
        let deleted = emulator.delete_knowledge_base(&knowledge_base_id).await;
        assert_eq!(
            deleted.status, 202,
            "case {case}: expected DeleteKnowledgeBase -> 202, got {deleted:?}"
        );
        assert_eq!(
            deleted.string(&["knowledgeBaseId"]),
            knowledge_base_id,
            "case {case}: expected the delete to report the knowledge base it deleted, got \
             {deleted:?}"
        );
        assert_eq!(
            deleted.string(&["status"]),
            DELETING,
            "case {case}: expected the accepted delete to report {DELETING}, got {deleted:?}"
        );

        // From that answer on the account holds none of it.
        assert!(
            !emulator.holds_knowledge_base(&knowledge_base_id),
            "case {case}: expected the accepted delete to retire the knowledge base as it \
             returned, and the store still holds {knowledge_base_id:?}"
        );
        for data_source_id in &data_source_ids {
            assert!(
                !emulator.holds_data_source(data_source_id),
                "case {case}: expected the delete to retire the data source \
                 {data_source_id:?} inside the knowledge base, and the store still holds it"
            );
        }
        assert_eq!(
            emulator.documents_of(&knowledge_base_id),
            0,
            "case {case}: expected the retired knowledge base to take its ingested documents \
             with it"
        );

        // And every read of it answers the modelled refusal, on the FIRST read:
        // a client's delete waiter converges without waiting.
        let gone = emulator.get_knowledge_base(&knowledge_base_id).await;
        assert_eq!(
            (gone.status, gone.error_type.as_deref()),
            (NOT_FOUND.1, Some(NOT_FOUND.0)),
            "case {case}: expected GetKnowledgeBase to answer {NOT_FOUND:?} for the deleted \
             knowledge base, got {gone:?}"
        );
        assert_eq!(
            gone.string(&["message"]),
            knowledge_base_not_found_message(&knowledge_base_id),
            "case {case}: expected the refusal to name the knowledge base the request carried, \
             got {gone:?}"
        );
        for data_source_id in &data_source_ids {
            let gone = emulator
                .get_data_source(&knowledge_base_id, data_source_id)
                .await;
            assert_eq!(
                (gone.status, gone.error_type.as_deref()),
                (NOT_FOUND.1, Some(NOT_FOUND.0)),
                "case {case}: expected GetDataSource to answer {NOT_FOUND:?} for a data source \
                 of the deleted knowledge base, got {gone:?}"
            );
        }

        // A repeat of the delete has nothing left to delete and says so.
        let again = emulator.delete_knowledge_base(&knowledge_base_id).await;
        assert_eq!(
            (again.status, again.error_type.as_deref()),
            (NOT_FOUND.1, Some(NOT_FOUND.0)),
            "case {case}: expected a repeated DeleteKnowledgeBase to answer {NOT_FOUND:?}, got \
             {again:?}"
        );
        assert_eq!(
            again.string(&["message"]),
            knowledge_base_not_found_message(&knowledge_base_id),
            "case {case}: expected the repeated delete to name the knowledge base the request \
             carried, got {again:?}"
        );

        // The knowledge base the delete did not name is untouched, in the
        // listing and to a read.
        assert_eq!(
            emulator.listed_knowledge_bases(case).await,
            vec![bystander.clone()],
            "case {case}: expected the listing to report only the knowledge base the delete \
             did not name"
        );
        let kept = emulator.get_knowledge_base(&bystander).await;
        assert_eq!(
            kept.status, 200,
            "case {case}: expected the knowledge base the delete did not name to stay \
             readable, got {kept:?}"
        );
    }
}

/// A `DeleteDataSource` that names one data source settles the same way, and
/// leaves the knowledge base and the data sources it did not name alone.
#[tokio::test]
async fn an_accepted_data_source_delete_retires_it_as_the_call_returns() {
    // (case, the kind of knowledge base, how many data sources it contains — the
    // first of them is the one the delete names, how many documents are ingested
    // into that one)
    let rows: [(&str, Kind, usize, usize); 4] = [
        ("the only data source of a vector knowledge base", Kind::Vector, 1, 0),
        ("a data source holding three documents", Kind::Vector, 1, 3),
        ("one of three data sources of a vector knowledge base", Kind::Vector, 3, 1),
        ("the only data source of a managed knowledge base", Kind::Managed, 1, 0),
    ];

    for (case, kind, data_sources, documents) in rows {
        let emulator = Emulator::new();
        let knowledge_base_id = emulator.knowledge_base(kind.request("source-waiter-kb")).await;
        let mut data_source_ids = Vec::new();
        for index in 0..data_sources {
            data_source_ids.push(
                emulator
                    .data_source(
                        &knowledge_base_id,
                        kind.data_source(&format!("source-waiter-source-{index}")),
                    )
                    .await,
            );
        }
        let doomed = data_source_ids[0].clone();
        if kind.takes_pushed_documents() && documents > 0 {
            emulator
                .ingest(
                    &knowledge_base_id,
                    &doomed,
                    (0..documents)
                        .map(|document| inline_document(&format!("source-doc-{document}")))
                        .collect(),
                )
                .await;
        }

        let deleted = emulator.delete_data_source(&knowledge_base_id, &doomed).await;
        assert_eq!(
            deleted.status, 202,
            "case {case}: expected DeleteDataSource -> 202, got {deleted:?}"
        );
        assert_eq!(
            deleted.string(&["dataSourceId"]),
            doomed,
            "case {case}: expected the delete to report the data source it deleted, got \
             {deleted:?}"
        );
        assert_eq!(
            deleted.string(&["status"]),
            DELETING,
            "case {case}: expected the accepted delete to report {DELETING}, got {deleted:?}"
        );

        assert!(
            !emulator.holds_data_source(&doomed),
            "case {case}: expected the accepted delete to retire the data source as it \
             returned, and the store still holds {doomed:?}"
        );
        assert_eq!(
            emulator.documents_of(&knowledge_base_id),
            0,
            "case {case}: expected the retired data source to take the documents ingested into \
             it with it"
        );

        let gone = emulator.get_data_source(&knowledge_base_id, &doomed).await;
        assert_eq!(
            (gone.status, gone.error_type.as_deref()),
            (NOT_FOUND.1, Some(NOT_FOUND.0)),
            "case {case}: expected GetDataSource to answer {NOT_FOUND:?} for the deleted data \
             source, got {gone:?}"
        );
        assert_eq!(
            gone.string(&["message"]),
            data_source_not_found_message(&doomed),
            "case {case}: expected the refusal to name the data source the request carried, got \
             {gone:?}"
        );

        // The delete named one data source, so nothing else it shared the
        // knowledge base with was retired with it.
        let kept = emulator.get_knowledge_base(&knowledge_base_id).await;
        assert_eq!(
            kept.status, 200,
            "case {case}: expected the knowledge base to outlive a delete of one of its data \
             sources, got {kept:?}"
        );
        for data_source_id in &data_source_ids[1..] {
            let kept = emulator
                .get_data_source(&knowledge_base_id, data_source_id)
                .await;
            assert_eq!(
                kept.status, 200,
                "case {case}: expected the data source {data_source_id} the delete did not name \
                 to stay readable, got {kept:?}"
            );
            assert!(
                emulator.holds_data_source(data_source_id),
                "case {case}: expected the store to keep the data source {data_source_id:?} the \
                 delete did not name"
            );
        }
    }
}
