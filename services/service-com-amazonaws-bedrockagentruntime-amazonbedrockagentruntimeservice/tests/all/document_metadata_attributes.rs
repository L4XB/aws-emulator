// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the metadata ATTRIBUTES a document is ingested with, over
//! `RetrieveAndGenerate` and `Retrieve`.
//!
//! THE RULE UNDER TEST: the metadata attributes a document is ingested with are recorded
//! with that document's chunk, so a retrieval reports them as the result's `metadata` and
//! evaluates its `filter` against them — a chunk is reported exactly when its own attributes
//! satisfy the filter, and a chunk carrying no attribute of the name a condition tests
//! satisfies no comparison over it. For a document of an S3 data source those attributes are
//! the ones the metadata file beside it declares, the object named
//! `<source file name>.metadata.json` holding `{"metadataAttributes": {...}}`.
//!
//! The rows below span the rule rather than one filter: every comparison
//! `RetrievalFilter` declares (`smithy_query(query="shape",shape="RetrievalFilter")`), over
//! every kind of value a document attribute carries
//! (`smithy_query(query="shape",shape="MetadataAttributeValue")` -> BOOLEAN, NUMBER, STRING,
//! STRING_LIST), and the two compositions — so a numeric attribute is compared as a number
//! rather than as text, a list is compared as a list, and a key nothing declares admits
//! nothing.

use serde_json::{json, Value};

use crate::knowledge_base_retrieval::{collapsed, Emulator};
use crate::sessions::{call, REGION};
use service_com_amazonaws_bedrockagentruntime_amazonbedrockagentruntimeservice::state as agent_runtime_state;

/// The generation model every row names: a text model the Bedrock Runtime plane of this
/// emulator publishes.
const MODEL: &str = "anthropic.claude-3-5-sonnet-20240620-v1:0";

/// The bucket the data source is crawled from.
const BUCKET: &str = "crew-handbooks";

/// The suffix of a metadata file: "a metadata file must be named
/// `<source file name>.metadata.json`".
const METADATA_SUFFIX: &str = ".metadata.json";

/// How many results every query below may report: above the number of documents the data
/// source holds, so which chunks are reported is decided by the FILTER and never by the page
/// bound.
const RESULTS: i32 = 10;

/// One ingested document: the object it lives at, the text it holds and the attributes the
/// metadata file beside it declares.
struct Document {
    key: &'static str,
    text: &'static str,
    /// The `metadataAttributes` object of the document's metadata file, or `None` for a
    /// document no metadata file sits beside.
    attributes: Option<Value>,
}

/// The documents the suite ingests. Every one shares the query's terms, so the filter is the
/// only thing that decides which of them a query reports; one of them carries NO metadata
/// file at all, which is what a condition over an attribute it does not declare is read
/// against.
fn documents() -> Vec<Document> {
    vec![
        Document {
            key: "crew/alpha.txt",
            text: "Alpha crew keeps the hydraulic pump in bay 2.",
            attributes: Some(json!({
                "team": "red",
                "rank": 1,
                "tags": ["pump", "bay"],
                "active": true,
            })),
        },
        Document {
            key: "crew/bravo.txt",
            text: "Bravo crew keeps the hydraulic pump coolant in drum 7.",
            attributes: Some(json!({
                "team": "blue",
                "rank": 2,
                "tags": ["drum"],
                "active": false,
            })),
        },
        Document {
            key: "crew/charlie.txt",
            text: "Charlie crew keeps the hydraulic pump filters in the store.",
            attributes: Some(json!({ "team": "green", "rank": 30 })),
        },
        Document {
            key: "crew/delta.txt",
            text: "Delta crew keeps the hydraulic pump records.",
            attributes: None,
        },
    ]
}

/// The `s3://` URI of one of the suite's documents.
fn uri(key: &str) -> String {
    format!("s3://{BUCKET}/{key}")
}

/// One emulator whose knowledge base has ingested [`documents`], answering it beside the
/// knowledge base's id.
async fn ingested(index: &str) -> (Emulator, String) {
    let emulator = Emulator::new(index);
    for document in documents() {
        emulator.put_object(BUCKET, document.key, document.text);
        if let Some(attributes) = document.attributes {
            emulator.put_object(
                BUCKET,
                &format!("{}{METADATA_SUFFIX}", document.key),
                &json!({ "metadataAttributes": attributes }).to_string(),
            );
        }
    }
    let knowledge_base_id = emulator.knowledge_base("crew", index).await;
    let data_source = emulator
        .data_source(&knowledge_base_id, "handbooks", BUCKET, Some(vec!["crew/"]))
        .await;
    emulator.ingest(&knowledge_base_id, &data_source).await;
    (emulator, knowledge_base_id)
}

/// The request body of one filtered `RetrieveAndGenerate` over `knowledge_base_id`.
fn generate_body(knowledge_base_id: &str, filter: Option<&Value>) -> Value {
    let mut search = json!({ "numberOfResults": RESULTS });
    if let Some(filter) = filter {
        search["filter"] = filter.clone();
    }
    json!({
        "input": { "text": "hydraulic pump crew" },
        "retrieveAndGenerateConfiguration": {
            "type": "KNOWLEDGE_BASE",
            "knowledgeBaseConfiguration": {
                "knowledgeBaseId": knowledge_base_id,
                "modelArn": format!("arn:aws:bedrock:{REGION}::foundation-model/{MODEL}"),
                "retrievalConfiguration": { "vectorSearchConfiguration": search },
            },
        },
    })
}

/// The source URIs one generated response cites, sorted, so a row compares sets rather than
/// the relevance order the ranking chose.
fn cited(case: &str, answer: &Value) -> Vec<String> {
    let mut uris: Vec<String> = answer["citations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected citations, got {answer:?}"))
        .iter()
        .flat_map(|citation| {
            citation["retrievedReferences"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .map(|reference| {
            reference["location"]["s3Location"]["uri"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a cited S3 location, got {reference:?}")
                })
                .to_string()
        })
        .collect();
    uris.sort();
    uris
}

/// Every comparison a `filter` may make, over every kind of attribute value, decides which
/// documents a generated response cites.
#[tokio::test]
async fn a_filter_admits_exactly_the_documents_whose_ingested_attributes_satisfy_it() {
    let (emulator, knowledge_base_id) = ingested("crew-filters").await;

    // The whole corpus, which every filtered row is a subset of: with no filter at all the
    // query reports every document the ingestion took in, so what narrows a row below is the
    // filter and not the corpus or the page bound.
    let (status, answer) = call(
        &emulator.router,
        "POST",
        "/retrieveAndGenerate",
        generate_body(&knowledge_base_id, None),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"no filter\": expected 200, got {status} {answer:?}"
    );
    let every: Vec<String> = documents().iter().map(|held| uri(held.key)).collect();
    let mut sorted = every.clone();
    sorted.sort();
    assert_eq!(
        cited("no filter", &answer),
        sorted,
        "case \"no filter\": expected every ingested document to be cited"
    );

    // One row per comparison the model declares, each naming the documents whose own
    // attributes satisfy it.
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "equals on a string attribute",
            json!({ "equals": { "key": "team", "value": "red" } }),
            vec!["crew/alpha.txt"],
        ),
        (
            "notEquals on a string attribute, which a document declaring none also satisfies",
            json!({ "notEquals": { "key": "team", "value": "red" } }),
            vec!["crew/bravo.txt", "crew/charlie.txt", "crew/delta.txt"],
        ),
        (
            "stringContains on a string attribute",
            json!({ "stringContains": { "key": "team", "value": "lu" } }),
            vec!["crew/bravo.txt"],
        ),
        (
            "in over a list of candidate values",
            json!({ "in": { "key": "team", "value": ["red", "green"] } }),
            vec!["crew/alpha.txt", "crew/charlie.txt"],
        ),
        (
            "notIn over a list of candidate values",
            json!({ "notIn": { "key": "team", "value": ["red"] } }),
            vec!["crew/bravo.txt", "crew/charlie.txt"],
        ),
        (
            // 30 is greater than 2 as a NUMBER and smaller than it as text, so this row is
            // the one that says which comparison a numeric attribute takes.
            "greaterThan on a numeric attribute",
            json!({ "greaterThan": { "key": "rank", "value": 2 } }),
            vec!["crew/charlie.txt"],
        ),
        (
            "greaterThanOrEquals on a numeric attribute",
            json!({ "greaterThanOrEquals": { "key": "rank", "value": 2 } }),
            vec!["crew/bravo.txt", "crew/charlie.txt"],
        ),
        (
            "lessThan on a numeric attribute",
            json!({ "lessThan": { "key": "rank", "value": 2 } }),
            vec!["crew/alpha.txt"],
        ),
        (
            "lessThanOrEquals on a numeric attribute",
            json!({ "lessThanOrEquals": { "key": "rank", "value": 2 } }),
            vec!["crew/alpha.txt", "crew/bravo.txt"],
        ),
        (
            "listContains over a string-list attribute",
            json!({ "listContains": { "key": "tags", "value": "bay" } }),
            vec!["crew/alpha.txt"],
        ),
        (
            "equals on a boolean attribute",
            json!({ "equals": { "key": "active", "value": true } }),
            vec!["crew/alpha.txt"],
        ),
        (
            "equals on a boolean attribute, the other way",
            json!({ "equals": { "key": "active", "value": false } }),
            vec!["crew/bravo.txt"],
        ),
        (
            "orAll of two conditions, which admits either",
            json!({
                "orAll": [
                    { "equals": { "key": "team", "value": "red" } },
                    { "equals": { "key": "team", "value": "blue" } },
                ],
            }),
            vec!["crew/alpha.txt", "crew/bravo.txt"],
        ),
        (
            "andAll of two conditions, which admits only both",
            json!({
                "andAll": [
                    { "equals": { "key": "team", "value": "red" } },
                    { "equals": { "key": "active", "value": true } },
                ],
            }),
            vec!["crew/alpha.txt"],
        ),
        (
            "andAll whose two conditions no one document satisfies",
            json!({
                "andAll": [
                    { "equals": { "key": "team", "value": "red" } },
                    { "equals": { "key": "team", "value": "blue" } },
                ],
            }),
            Vec::new(),
        ),
        (
            "equals on a key no document declares",
            json!({ "equals": { "key": "shift", "value": "night" } }),
            Vec::new(),
        ),
    ];

    for (case, filter, expected) in rows {
        let (status, answer) = call(
            &emulator.router,
            "POST",
            "/retrieveAndGenerate",
            generate_body(&knowledge_base_id, Some(&filter)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {answer:?}"
        );
        let mut wanted: Vec<String> = expected.iter().map(|key| uri(key)).collect();
        wanted.sort();
        let cited = cited(case, &answer);
        assert_eq!(
            cited, wanted,
            "case {case:?}: expected the response to cite {wanted:?}, got {cited:?}"
        );
    }
}

/// Every attribute a document was ingested with is reported with the result that cites it,
/// as the value kind the metadata file declared it in.
#[tokio::test]
async fn a_retrieved_reference_reports_the_attributes_its_document_was_ingested_with() {
    let (emulator, knowledge_base_id) = ingested("crew-metadata").await;

    for document in documents() {
        let case = document.key;
        let (status, answer) = call(
            &emulator.router,
            "POST",
            &format!("/knowledgebases/{knowledge_base_id}/retrieve"),
            json!({
                "retrievalQuery": { "text": "hydraulic pump crew" },
                "retrievalConfiguration": {
                    "vectorSearchConfiguration": { "numberOfResults": RESULTS },
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Retrieve -> 200, got {status} {answer:?}"
        );
        let results = answer["retrievalResults"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected retrievalResults in {answer:?}"));
        let wanted = uri(document.key);
        let found = results
            .iter()
            .find(|result| result["location"]["s3Location"]["uri"].as_str() == Some(&wanted))
            .unwrap_or_else(|| panic!("case {case:?}: expected {wanted} in {results:?}"));
        assert_eq!(
            found["content"]["text"].as_str(),
            Some(collapsed(document.text).as_str()),
            "case {case:?}: expected the ingested text, got {found:?}"
        );
        let metadata = &found["metadata"];
        let Some(attributes) = document.attributes.as_ref() else {
            // A document no metadata file sits beside was ingested with no attribute of its
            // own, so the result reports none beside the fields the service records itself.
            for name in ["team", "rank", "tags", "active"] {
                assert!(
                    metadata.get(name).is_none(),
                    "case {case:?}: expected no {name:?} attribute, got {metadata:?}"
                );
            }
            continue;
        };
        for (name, value) in attributes.as_object().expect("a JSON object") {
            assert_eq!(
                metadata.get(name),
                Some(value),
                "case {case:?}: expected metadata[{name:?}] to be {value:?}, got {metadata:?}"
            );
        }
    }
}

/// The attributes a document is PUSHED in with are recorded with its chunk on the same terms:
/// those an ingestion request defines inline, and those the metadata file it names declares.
#[tokio::test]
async fn a_pushed_document_carries_the_attributes_its_ingestion_request_declared() {
    use crate::pushed_document_retrieval::{
        custom_data_source, custom_identifier, custom_object_document, ingest,
        inline_text_document, wait_until_indexed,
    };

    let emulator = Emulator::new("crew-pushed");
    // The object one pushed document's content names, and the metadata file another names
    // its attributes in — the same file form a crawled document's sidecar is.
    emulator.put_object(
        BUCKET,
        "pushed/bravo.txt",
        "Bravo crew keeps the hydraulic pump coolant in drum 7.",
    );
    emulator.put_object(
        BUCKET,
        "pushed/bravo.txt.metadata.json",
        &json!({ "metadataAttributes": { "team": "blue", "rank": 2 } }).to_string(),
    );
    let knowledge_base_id = emulator.knowledge_base("crew-pushed", "crew-pushed").await;
    let data_source = custom_data_source(&emulator, &knowledge_base_id, "pushed").await;

    // The attributes an ingestion defines INLINE, one of each kind the API models
    // (`smithy_query(query="shape",shape="MetadataAttributeValue")`).
    let mut alpha = inline_text_document("alpha", "Alpha crew keeps the hydraulic pump in bay 2.");
    alpha["metadata"] = json!({
        "type": "IN_LINE_ATTRIBUTE",
        "inlineAttributes": [
            { "key": "team", "value": { "type": "STRING", "stringValue": "red" } },
            { "key": "rank", "value": { "type": "NUMBER", "numberValue": 1 } },
            {
                "key": "tags",
                "value": { "type": "STRING_LIST", "stringListValue": ["pump", "bay"] },
            },
            { "key": "active", "value": { "type": "BOOLEAN", "booleanValue": true } },
        ],
    });
    // The attributes a metadata FILE declares, named by a document whose content is the
    // object it names — a document whose content is inline must define its metadata inline
    // too, which is why this row names an object for both.
    let mut bravo = custom_object_document("bravo", &uri("pushed/bravo.txt"));
    bravo["metadata"] = json!({
        "type": "S3_LOCATION",
        "s3Location": { "uri": uri("pushed/bravo.txt.metadata.json") },
    });

    ingest(
        &emulator,
        &knowledge_base_id,
        &data_source,
        vec![alpha, bravo],
    )
    .await;
    let identifiers = vec![custom_identifier("alpha"), custom_identifier("bravo")];
    wait_until_indexed(&emulator, &knowledge_base_id, &data_source, &identifiers).await;

    // (case, the filter, the document ids a retrieval reports)
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "equals on an attribute defined inline",
            json!({ "equals": { "key": "team", "value": "red" } }),
            vec!["alpha"],
        ),
        (
            "equals on an attribute the named metadata file declares",
            json!({ "equals": { "key": "team", "value": "blue" } }),
            vec!["bravo"],
        ),
        (
            "listContains over a string-list attribute defined inline",
            json!({ "listContains": { "key": "tags", "value": "pump" } }),
            vec!["alpha"],
        ),
        (
            "equals on a boolean attribute defined inline",
            json!({ "equals": { "key": "active", "value": true } }),
            vec!["alpha"],
        ),
        (
            "lessThanOrEquals over both documents' numeric attribute",
            json!({ "lessThanOrEquals": { "key": "rank", "value": 2 } }),
            vec!["alpha", "bravo"],
        ),
    ];

    for (case, filter, expected) in rows {
        let (status, answer) = call(
            &emulator.router,
            "POST",
            &format!("/knowledgebases/{knowledge_base_id}/retrieve"),
            json!({
                "retrievalQuery": { "text": "hydraulic pump crew" },
                "retrievalConfiguration": {
                    "vectorSearchConfiguration": {
                        "numberOfResults": RESULTS,
                        "filter": filter,
                    },
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Retrieve -> 200, got {status} {answer:?}"
        );
        let mut reported: Vec<String> = answer["retrievalResults"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected retrievalResults in {answer:?}"))
            .iter()
            .map(|result| {
                result["location"]["customDocumentLocation"]["id"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a custom document location, got {result:?}")
                    })
                    .to_string()
            })
            .collect();
        reported.sort();
        let mut wanted: Vec<String> = expected.iter().map(|id| (*id).to_string()).collect();
        wanted.sort();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected {wanted:?}, got {reported:?}"
        );
    }
}

/// A `startsWith` condition is served only where the knowledge base keeps its vectors in the
/// one store that makes that comparison; against any other store the retrieval is refused
/// rather than narrowed by a comparison the store does not make.
///
/// The rows are the stores the modelled `KnowledgeBaseStorageType` admits that this emulator
/// can bind a knowledge base to, plus the service-managed kind that names no store of its own
/// (`smithy_query(query="shape",shape="KnowledgeBaseStorageType")`).
#[tokio::test]
async fn a_starts_with_filter_is_served_only_where_the_store_makes_that_comparison() {
    use crate::pushed_document_retrieval::{
        custom_data_source, custom_identifier, ingest, inline_text_document,
        knowledge_base_backed_by, wait_until_indexed,
    };

    /// The whole sentence a retrieval carrying a `startsWith` earns from a store that does
    /// not make the comparison.
    const UNSUPPORTED: &str =
        agent_runtime_state::knowledge_base_retrieval::STARTS_WITH_UNSUPPORTED_MESSAGE;

    // (case, the storage configuration, whether the comparison is served). `None` names the
    // S3 Vectors index the harness seeds, which the harness's own helper binds to.
    let rows: Vec<(&str, Option<Value>, bool)> = vec![
        (
            "an OpenSearch Serverless collection, the one store that makes the comparison",
            Some(json!({
                "type": "OPENSEARCH_SERVERLESS",
                "opensearchServerlessConfiguration": {
                    "collectionArn": "arn:aws:aoss:us-west-2:000000000000:collection/kb-filters",
                    "vectorIndexName": "bedrock-knowledge-base-index",
                    "fieldMapping": {
                        "vectorField": "bedrock-knowledge-base-default-vector",
                        "textField": "AMAZON_BEDROCK_TEXT_CHUNK",
                        "metadataField": "AMAZON_BEDROCK_METADATA",
                    },
                },
            })),
            true,
        ),
        ("an S3 Vectors index", None, false),
        (
            "a Pinecone index",
            Some(json!({
                "type": "PINECONE",
                "pineconeConfiguration": {
                    "connectionString": "https://example-index.svc.pinecone.io",
                    "credentialsSecretArn":
                        "arn:aws:secretsmanager:us-west-2:000000000000:secret:pinecone-api-key",
                    "fieldMapping": { "textField": "text", "metadataField": "metadata" },
                },
            })),
            false,
        ),
    ];

    for (case, storage, served) in rows {
        let emulator = Emulator::new("starts-with-index");
        let knowledge_base_id = match storage {
            Some(storage) => knowledge_base_backed_by(&emulator, "filters", storage).await,
            None => emulator.knowledge_base("filters", "starts-with-index").await,
        };
        let data_source = custom_data_source(&emulator, &knowledge_base_id, "pushed").await;
        let mut alpha =
            inline_text_document("alpha", "Alpha crew keeps the hydraulic pump in bay 2.");
        alpha["metadata"] = json!({
            "type": "IN_LINE_ATTRIBUTE",
            "inlineAttributes": [
                { "key": "team", "value": { "type": "STRING", "stringValue": "red" } },
            ],
        });
        ingest(&emulator, &knowledge_base_id, &data_source, vec![alpha]).await;
        let identifiers = vec![custom_identifier("alpha")];
        wait_until_indexed(&emulator, &knowledge_base_id, &data_source, &identifiers).await;

        let (status, answer) = call(
            &emulator.router,
            "POST",
            &format!("/knowledgebases/{knowledge_base_id}/retrieve"),
            json!({
                "retrievalQuery": { "text": "hydraulic pump crew" },
                "retrievalConfiguration": {
                    "vectorSearchConfiguration": {
                        "numberOfResults": RESULTS,
                        "filter": { "startsWith": { "key": "team", "value": "re" } },
                    },
                },
            }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the comparison to be served, got {status} {answer:?}"
            );
            assert_eq!(
                answer["retrievalResults"][0]["location"]["customDocumentLocation"]["id"].as_str(),
                Some("alpha"),
                "case {case:?}: expected the matching document, got {answer:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the comparison to be refused, got {status} {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(UNSUPPORTED),
            "case {case:?}: expected the store's own refusal, got {answer:?}"
        );
    }
}

/// An `andAll` / `orAll` holding fewer filters than the model admits is refused with the
/// constraint clause naming the member it travelled in — the bound sits on a member of a
/// union, which the boundary walk carries no trait into, so the request would otherwise be
/// answered from a composition of one.
#[tokio::test]
async fn a_composition_holding_fewer_filters_than_the_model_admits_is_refused() {
    let (emulator, knowledge_base_id) = ingested("crew-compositions").await;

    // The member path the clause names, relative to the retrieval configuration the filter
    // travelled in.
    let vector_search = "retrieveAndGenerateConfiguration.knowledgeBaseConfiguration\
         .retrievalConfiguration.vectorSearchConfiguration";
    let one = json!({ "equals": { "key": "team", "value": "red" } });

    // (case, the filter, the member the clause names)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "an orAll holding one filter",
            json!({ "orAll": [one.clone()] }),
            format!("{vector_search}.filter.orAll"),
        ),
        (
            "an andAll holding one filter",
            json!({ "andAll": [one.clone()] }),
            format!("{vector_search}.filter.andAll"),
        ),
        (
            "an orAll holding no filter at all",
            json!({ "orAll": [] }),
            format!("{vector_search}.filter.orAll"),
        ),
        (
            "an orAll of two, one of which holds one filter",
            json!({ "orAll": [one.clone(), { "andAll": [one] }] }),
            format!("{vector_search}.filter.orAll.2.member.andAll"),
        ),
    ];

    for (case, filter, member) in rows {
        let (status, answer) = call(
            &emulator.router,
            "POST",
            "/retrieveAndGenerate",
            generate_body(&knowledge_base_id, Some(&filter)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {answer:?}"
        );
        // The value is withheld: the model marks a `RetrievalFilter` `@sensitive`, so the
        // clause names the member and the requirement and states no value.
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             Member must have length greater than or equal to 2"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {answer:?}"
        );
    }
}
