// SPDX-License-Identifier: CC0-1.0

//! The agreement surface, end to end over the wire: the agreements this service
//! publishes, and the acceptance an account records for one.
//!
//! Every assertion goes through `MultiServiceRouter::dispatch`, so it exercises the same
//! restJson1 path a real SDK client takes: routing, deserialization, boundary constraint
//! validation, the handler, and error rendering.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * `ListAgreements` reports every published agreement, each one without the document
//!   URL, and keeps exactly those its filters select — for every supported filter name,
//!   for one value and for several, and for the two filters together; a filter name the
//!   operation does not support is `ValidationException` (400);
//! * every published agreement is reported identically whichever operation reports it,
//!   `GetAgreement` adding the presigned `agreementUrl` the others leave absent; a
//!   request naming no version gets the latest version of that name, and a name or a
//!   version this service does not publish is `ValidationException` (400) naming the
//!   member at fault;
//! * that presigned URL leads back to this emulator and serves the agreement's own
//!   document;
//! * `CreateAgreementAcceptance` persists the acceptance and reports it read back off the
//!   stored record, recording the latest version of the agreement whose terms are in
//!   force; `GetAgreementAcceptance` reports the same record member for member, by the
//!   bare id or by the ARN, and carries the accepted agreement only when asked;
//! * an account holds at most one acceptance per agreement, in any status: a second
//!   create is `ConflictException` (409), and a create after a delete mints a new id;
//! * an agreement with no version in force cannot be accepted, and neither can a name
//!   this service does not publish: `ValidationException` (400);
//! * `UpdateAgreementAcceptance` withdraws, accepts again, and moves the acceptance onto
//!   another version whose terms are in force, reporting `updatedAt` from the first call
//!   that changes anything; a request for the status only AWS sets, one naming a version
//!   that is not in force, and one carrying nothing to update are each
//!   `ValidationException` (400);
//! * a revoked acceptance can be read but neither updated (`ConflictException`, 409) nor
//!   deleted (`ValidationException`, 400);
//! * the acceptance is a taggable resource of this service: the tags a create wrote are
//!   what the tagging surface reports for its ARN;
//! * every acceptance is returned exactly once across pages of `ListAgreementAcceptances`
//!   whatever the page size, filtered the same way, and a token this service never issued
//!   is `ValidationException` (400).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_endusermessaging_endusermessaging::state::{
    service_state, AgreementAcceptanceRecord, CatalogAgreement, ACCEPTED_STATUS,
    ACTIVE_AGREEMENT_STATUS, AGREEMENTS, REVOKED_STATUS, WITHDRAWN_STATUS,
};
use service_com_amazonaws_endusermessaging_endusermessaging::EmulatedService;

/// This service's sigv4 signing name, from the model (`OPERATIONS.md`, "Wire protocol").
const SIGNING_NAME: &str = "end-user-messaging";

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The account id every generated emulator presents, as `engine` defines it.
const ACCOUNT_ID: &str = engine::EMULATOR_ACCOUNT_ID;

/// Every member of the modelled `AgreementAcceptance` resource
/// (`smithy_query(query="shape",shape="AgreementAcceptance")`).
const ACCEPTANCE_MEMBERS: &[&str] = &[
    "acceptanceId",
    "acceptanceArn",
    "accountId",
    "homeRegion",
    "acceptanceStatus",
    "agreementName",
    "acceptedAgreementVersion",
    "createdAt",
];

/// One response, reduced to what the assertions read.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The wire error code (`x-amzn-errortype`, else the body's `__type`), with any
    /// `namespace#` prefix stripped. `None` on success.
    error: Option<String>,
    body: Value,
}

impl Reply {
    /// The `agreementAcceptance` the output carries.
    fn acceptance(&self) -> &Value {
        let acceptance = &self.body["agreementAcceptance"];
        assert!(
            acceptance.is_object(),
            "agreementAcceptance is not an object in {}",
            self.body
        );
        acceptance
    }

    /// One member of the acceptance, as a string.
    fn acceptance_string(&self, name: &str) -> String {
        self.acceptance()[name]
            .as_str()
            .unwrap_or_else(|| panic!("member {name} is not a string in {}", self.body))
            .to_string()
    }

    /// The `agreement` the output carries.
    fn agreement(&self) -> &Value {
        let agreement = &self.body["agreement"];
        assert!(
            agreement.is_object(),
            "agreement is not an object in {}",
            self.body
        );
        agreement
    }

    /// A top-level body member, as a string — the shape of an error body.
    fn top(&self, name: &str) -> String {
        self.body[name]
            .as_str()
            .unwrap_or_else(|| panic!("member {name} is not a string in {}", self.body))
            .to_string()
    }

    /// The `path` of every `fieldList` entry the refusal carries.
    fn refused_paths(&self) -> Vec<String> {
        self.body["fieldList"]
            .as_array()
            .map(|fields| {
                fields
                    .iter()
                    .map(|field| field["path"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// One fetch of a published URL: the status, the media type, and the bytes served.
#[derive(Debug)]
struct Fetched {
    status: u16,
    content_type: Option<String>,
    body: String,
}

/// One emulator over one shared engine: every call, and every seeded record, sees the
/// same store.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, path_and_query: &str, body: Option<Value>) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/{SIGNING_NAME}/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let payload = body
            .map(|value| Bytes::from(serde_json::to_vec(&value).expect("a serializable body")))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://{SIGNING_NAME}.{REGION}.amazonaws.com{path_and_query}"
            ))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(payload)
            .expect("a well-formed test request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header_error = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        let error = if status < 400 {
            None
        } else {
            header_error
                .or_else(|| body["__type"].as_str().map(str::to_string))
                .map(|code| {
                    code.rsplit('#')
                        .next()
                        .unwrap_or(code.as_str())
                        .split('/')
                        .next()
                        .unwrap_or(code.as_str())
                        .to_string()
                })
        };
        Reply {
            status,
            error,
            body,
        }
    }

    /// Follow a URL the service published, exactly as published and with no credential of
    /// its own: a presigned URL carries its own authentication in the query.
    async fn fetch(&self, url: &str) -> Fetched {
        let request = http::Request::builder()
            .method("GET")
            .uri(url)
            .body(Bytes::new())
            .expect("a published URL is a well-formed request target");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        Fetched {
            status,
            content_type,
            body: String::from_utf8_lossy(&response.into_body()).to_string(),
        }
    }

    async fn list_agreements(&self, body: Value) -> Reply {
        self.call("POST", "/v1/agreements/list", Some(body)).await
    }

    async fn get_agreement(&self, name: &str, version: Option<&str>) -> Reply {
        let query = version
            .map(|version| format!("?agreementVersion={version}"))
            .unwrap_or_default();
        self.call("GET", &format!("/v1/agreements/{name}{query}"), None)
            .await
    }

    async fn accept(&self, body: Value) -> Reply {
        self.call("POST", "/v1/agreement-acceptances", Some(body))
            .await
    }

    async fn accept_named(&self, agreement_name: &str) -> Reply {
        self.accept(json!({ "agreementName": agreement_name })).await
    }

    async fn get_acceptance(&self, id_or_arn: &str, include_agreement: Option<bool>) -> Reply {
        let query = include_agreement
            .map(|include| format!("?includeAgreement={include}"))
            .unwrap_or_default();
        self.call(
            "GET",
            &format!("/v1/agreement-acceptances/{id_or_arn}{query}"),
            None,
        )
        .await
    }

    async fn update_acceptance(&self, id_or_arn: &str, body: Value) -> Reply {
        self.call(
            "PUT",
            &format!("/v1/agreement-acceptances/{id_or_arn}"),
            Some(body),
        )
        .await
    }

    async fn delete_acceptance(&self, id_or_arn: &str) -> Reply {
        self.call(
            "DELETE",
            &format!("/v1/agreement-acceptances/{id_or_arn}"),
            None,
        )
        .await
    }

    async fn list_acceptances(&self, body: Value) -> Reply {
        self.call("POST", "/v1/agreement-acceptances/list", Some(body))
            .await
    }

    /// `ListTagsForResource` for one resource of this service, by its ARN.
    ///
    /// `resourceArn` is a NON-GREEDY `@httpLabel` on that route, so a client sends the
    /// `/` an ARN carries percent-encoded rather than as a segment separator — which is
    /// what `path_label` does for every suite of this target.
    async fn list_tags(&self, resource_arn: &str) -> Reply {
        self.call(
            "GET",
            &format!(
                "/v1/tags/{}",
                crate::brand_profile_default_attributes::path_label(resource_arn)
            ),
            None,
        )
        .await
    }

    /// Write a record into the store the way the service's own handlers do, for a status
    /// no request may ask for: `REVOKED` is AWS's alone to set, so no call can produce one
    /// and the rules that refuse a request against such a record are reached by seeding
    /// it.
    fn seed_revoked_acceptance(&self, agreement: &CatalogAgreement) -> String {
        let state = service_state(&*self.engine).expect("the service's own store");
        let mut store = state.lock();
        let id = store.mint_agreement_acceptance_id();
        let record = AgreementAcceptanceRecord {
            arn: service_com_amazonaws_endusermessaging_endusermessaging::state::
                agreement_acceptance_arn(REGION, &id),
            id: id.clone(),
            account_id: ACCOUNT_ID.to_string(),
            home_region: REGION.to_string(),
            status: REVOKED_STATUS.to_string(),
            agreement_name: agreement.name.to_string(),
            accepted_agreement_version: agreement.version.to_string(),
            created_at: SystemTime::now(),
            updated_at: None,
            tags: Vec::new(),
        };
        store.agreement_acceptances.insert(id.clone(), record);
        id
    }
}

/// The (name, version) pair of every agreement in a list reply's `agreements`.
fn listed_pairs(reply: &Reply) -> Vec<(String, String)> {
    reply.body["agreements"]
        .as_array()
        .unwrap_or_else(|| panic!("agreements is not a list in {}", reply.body))
        .iter()
        .map(|agreement| {
            (
                agreement["agreementName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                agreement["agreementVersion"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The `acceptanceId` of every acceptance in a list reply's `agreementAcceptances`.
fn listed_acceptance_ids(reply: &Reply) -> Vec<String> {
    reply.body["agreementAcceptances"]
        .as_array()
        .unwrap_or_else(|| panic!("agreementAcceptances is not a list in {}", reply.body))
        .iter()
        .map(|acceptance| {
            acceptance["acceptanceId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Every published agreement, as the pair that addresses it.
fn published_pairs() -> Vec<(String, String)> {
    AGREEMENTS
        .iter()
        .map(|entry| (entry.name.to_string(), entry.version.to_string()))
        .collect()
}

/// An agreement name this service publishes nothing under, so no call can serve it.
const UNPUBLISHED_NAME: &str = "NoSuchAgreement";

/// `ListAgreements` reports the whole published catalog, without the document URL, and
/// keeps exactly what its filters select.
#[tokio::test]
async fn the_published_agreements_are_listed_and_filtered() {
    let em = Emulator::new();

    let all = em.list_agreements(json!({})).await;
    assert_eq!(
        (all.status, all.error.clone()),
        (200, None),
        "case \"no filter\": got {all:?}"
    );
    assert_eq!(
        listed_pairs(&all),
        published_pairs(),
        "case \"no filter\": every published agreement is reported once, got {:?}",
        all.body
    );
    for agreement in all.body["agreements"].as_array().expect("a list") {
        assert!(
            agreement["agreementUrl"].is_null(),
            "case \"no filter\": a listed agreement carries no document URL, got {agreement}"
        );
        assert!(
            agreement["agreementStatus"].is_string() && agreement["agreementVersion"].is_string(),
            "case \"no filter\": a listed agreement states its status and version, got {agreement}"
        );
    }
    assert!(
        all.body["nextToken"].is_null(),
        "case \"no filter\": one page holds the catalog, so no token is offered, got {:?}",
        all.body
    );

    // The rows differ along which filter is applied, how many values it carries, and
    // whether a second filter narrows it further. The expected pairs are computed from
    // the catalog the service publishes, so a filter is judged by the rule rather than by
    // a copy of the catalog.
    let active_names: BTreeSet<&str> = AGREEMENTS
        .iter()
        .filter(|entry| entry.status == ACTIVE_AGREEMENT_STATUS)
        .map(|entry| entry.name)
        .collect();
    let first_name = AGREEMENTS[0].name;
    /// One filter row: what the case is, the request body, and the pairs it must keep.
    type FilterRow = (&'static str, Value, Vec<(String, String)>);
    let rows: Vec<FilterRow> = vec![
        (
            "one name",
            json!({ "filters": [{ "name": "agreementName", "values": [first_name] }] }),
            AGREEMENTS
                .iter()
                .filter(|entry| entry.name == first_name)
                .map(|entry| (entry.name.to_string(), entry.version.to_string()))
                .collect(),
        ),
        (
            "one status",
            json!({ "filters": [{ "name": "agreementStatus", "values": [ACTIVE_AGREEMENT_STATUS] }] }),
            AGREEMENTS
                .iter()
                .filter(|entry| entry.status == ACTIVE_AGREEMENT_STATUS)
                .map(|entry| (entry.name.to_string(), entry.version.to_string()))
                .collect(),
        ),
        (
            "several values of one filter",
            json!({ "filters": [{
                "name": "agreementName",
                "values": active_names.iter().collect::<Vec<&&str>>(),
            }] }),
            AGREEMENTS
                .iter()
                .filter(|entry| active_names.contains(entry.name))
                .map(|entry| (entry.name.to_string(), entry.version.to_string()))
                .collect(),
        ),
        (
            "two filters together",
            json!({ "filters": [
                { "name": "agreementName", "values": [first_name] },
                { "name": "agreementStatus", "values": [ACTIVE_AGREEMENT_STATUS] },
            ] }),
            AGREEMENTS
                .iter()
                .filter(|entry| {
                    entry.name == first_name && entry.status == ACTIVE_AGREEMENT_STATUS
                })
                .map(|entry| (entry.name.to_string(), entry.version.to_string()))
                .collect(),
        ),
        (
            "a name nothing is published under",
            json!({ "filters": [{ "name": "agreementName", "values": [UNPUBLISHED_NAME] }] }),
            Vec::new(),
        ),
    ];
    for (case, body, expected) in rows {
        let reply = em.list_agreements(body).await;
        assert_eq!(
            (reply.status, reply.error.clone()),
            (200, None),
            "case {case:?}: a supported filter is served, got {reply:?}"
        );
        let actual = listed_pairs(&reply);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // A filter name this operation does not support can select nothing in any state, so
    // it is refused rather than served as a filter that keeps no agreement.
    let refused = em
        .list_agreements(json!({ "filters": [
            { "name": "agreementName", "values": ["whatever"] },
            { "name": "acceptanceStatus", "values": [ACCEPTED_STATUS] },
        ] }))
        .await;
    assert_eq!(
        (refused.status, refused.error.clone()),
        (400, Some("ValidationException".to_string())),
        "case \"an unsupported filter name\": got {refused:?}"
    );
    assert_eq!(
        refused.refused_paths(),
        vec!["/filters/1/name".to_string()],
        "case \"an unsupported filter name\": the element at fault is named, got {:?}",
        refused.body
    );

    // A token this service never issued names no page of this operation.
    let refused = em
        .list_agreements(json!({ "nextToken": "not-a-token-this-service-issued" }))
        .await;
    assert_eq!(
        (refused.status, refused.error.clone()),
        (400, Some("ValidationException".to_string())),
        "case \"an unissued token\": got {refused:?}"
    );
}

/// Every published agreement is returned exactly once across pages, in one order,
/// whatever the page size.
#[tokio::test]
async fn the_published_agreements_page_exactly_once() {
    let em = Emulator::new();
    for page_size in 1..=AGREEMENTS.len() + 1 {
        let mut collected: Vec<(String, String)> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..AGREEMENTS.len() + 2 {
            let mut body = json!({ "maxResults": page_size });
            if let Some(token) = token.clone() {
                body["nextToken"] = Value::String(token);
            }
            let page = em.list_agreements(body).await;
            assert_eq!(
                (page.status, page.error.clone()),
                (200, None),
                "case {page_size}: a page is served, got {page:?}"
            );
            let pairs = listed_pairs(&page);
            assert!(
                pairs.len() <= page_size,
                "case {page_size}: a page holds at most the size asked for, got {pairs:?}"
            );
            collected.extend(pairs);
            token = page.body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {page_size}: paging ends, yet a token is still offered"
        );
        assert_eq!(
            collected,
            published_pairs(),
            "case {page_size}: every agreement is returned exactly once, got {collected:?}"
        );
    }
}

/// `GetAgreement` reports one published agreement, defaults to its latest version, and
/// hands out a presigned URL this emulator serves the document at.
#[tokio::test]
async fn one_agreement_is_read_back_with_its_document() {
    let em = Emulator::new();
    let listed = em.list_agreements(json!({})).await;
    let listed_members: Vec<Value> = listed.body["agreements"]
        .as_array()
        .expect("a list")
        .clone();

    for (index, entry) in AGREEMENTS.iter().enumerate() {
        let case = format!("{}/{}", entry.name, entry.version);
        let read = em.get_agreement(entry.name, Some(entry.version)).await;
        assert_eq!(
            (read.status, read.error.clone()),
            (200, None),
            "case {case:?}: a published agreement is served, got {read:?}"
        );
        let agreement = read.agreement().clone();
        assert_eq!(
            (
                agreement["agreementName"].as_str(),
                agreement["agreementVersion"].as_str(),
                agreement["agreementStatus"].as_str(),
            ),
            (
                Some(entry.name),
                Some(entry.version),
                Some(entry.status),
            ),
            "case {case:?}: the agreement the catalog publishes is reported, got {agreement}"
        );
        // The listing and this read project the same entry, so they agree member for
        // member on everything but the document URL only this call requests.
        let mut without_url = agreement.clone();
        without_url
            .as_object_mut()
            .expect("an object")
            .remove("agreementUrl");
        assert_eq!(
            without_url, listed_members[index],
            "case {case:?}: the listing and the read report one agreement, got {agreement}"
        );

        let url = agreement["agreementUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no agreementUrl in {agreement}"))
            .to_string();
        assert!(
            url.contains("X-Amz-Signature=") && url.contains("X-Amz-Credential="),
            "case {case:?}: the document URL is presigned, got {url}"
        );
        let fetched = em.fetch(&url).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: the published URL leads back to this emulator, got {fetched:?}"
        );
        assert!(
            fetched.body.contains(entry.name)
                && fetched.body.contains(entry.version)
                && fetched.body.contains(entry.status),
            "case {case:?}: the document states the agreement's own facts, got {fetched:?}"
        );
        assert_eq!(
            fetched.content_type.as_deref(),
            Some("text/plain; charset=utf-8"),
            "case {case:?}: the document is served as text, got {fetched:?}"
        );
    }

    // A request naming no version gets the latest version published under that name,
    // which is not always the one in force.
    for name in AGREEMENTS
        .iter()
        .map(|entry| entry.name)
        .collect::<BTreeSet<&str>>()
    {
        let latest = AGREEMENTS
            .iter()
            .rfind(|entry| entry.name == name)
            .expect("a published name has a latest version");
        let read = em.get_agreement(name, None).await;
        assert_eq!(
            read.agreement()["agreementVersion"].as_str(),
            Some(latest.version),
            "case {name:?}: an unversioned read reports the latest version, got {:?}",
            read.body
        );
    }

    // The two halves of the refusal this operation documents, each naming the member at
    // fault: a name nothing is published under, and a version that name does not have.
    let known = AGREEMENTS[0];
    for (case, name, version, path) in [
        (
            "an unpublished name",
            UNPUBLISHED_NAME,
            None,
            "agreementName",
        ),
        (
            "an unpublished name with a version",
            UNPUBLISHED_NAME,
            Some("1.0"),
            "agreementName",
        ),
        (
            "a version the agreement does not have",
            known.name,
            Some("99.0"),
            "agreementVersion",
        ),
    ] {
        let refused = em.get_agreement(name, version).await;
        assert_eq!(
            (refused.status, refused.error.clone()),
            (400, Some("ValidationException".to_string())),
            "case {case:?}: got {refused:?}"
        );
        assert_eq!(
            refused.refused_paths(),
            vec![path.to_string()],
            "case {case:?}: the member at fault is named, got {:?}",
            refused.body
        );
        assert!(
            !refused.top("message").is_empty(),
            "case {case:?}: the refusal states a message, got {:?}",
            refused.body
        );
    }
}

/// An acceptance is persisted, read back member for member by either form of its
/// identifier, and tagged like any other resource of this service.
#[tokio::test]
async fn an_acceptance_round_trips_off_the_store() {
    let em = Emulator::new();
    // Every agreement with a version in force can be accepted, which is the set this
    // service publishes an `ACTIVE` version for.
    let acceptable: Vec<&CatalogAgreement> = AGREEMENTS
        .iter()
        .filter(|entry| entry.status == ACTIVE_AGREEMENT_STATUS)
        .collect();
    assert!(
        !acceptable.is_empty(),
        "case \"the catalog\": some agreement is in force, got none"
    );

    for (index, entry) in acceptable.iter().enumerate() {
        let case = entry.name.to_string();
        // The rows differ along whether the create carries tags at all.
        let tags = if index % 2 == 0 {
            json!([{ "key": "team", "value": "messaging" }, { "key": "env", "value": "test" }])
        } else {
            json!([])
        };
        let created = em
            .accept(json!({ "agreementName": entry.name, "tags": tags.clone() }))
            .await;
        assert_eq!(
            (created.status, created.error.clone()),
            (200, None),
            "case {case:?}: the acceptance is created, got {created:?}"
        );
        for member in ACCEPTANCE_MEMBERS {
            assert!(
                !created.acceptance()[*member].is_null(),
                "case {case:?}: member {member} is reported, got {:?}",
                created.body
            );
        }
        let id = created.acceptance_string("acceptanceId");
        let arn = created.acceptance_string("acceptanceArn");
        assert!(
            id.starts_with("aa-") && id.len() > 3,
            "case {case:?}: the identifier is minted by this service, got {id}"
        );
        assert_eq!(
            arn,
            format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:agreement-acceptance/{id}"),
            "case {case:?}: the ARN names this resource in the request's own scope"
        );
        assert_eq!(
            (
                created.acceptance_string("accountId"),
                created.acceptance_string("homeRegion"),
                created.acceptance_string("acceptanceStatus"),
                created.acceptance_string("agreementName"),
                created.acceptance_string("acceptedAgreementVersion"),
            ),
            (
                ACCOUNT_ID.to_string(),
                REGION.to_string(),
                ACCEPTED_STATUS.to_string(),
                entry.name.to_string(),
                entry.version.to_string(),
            ),
            "case {case:?}: the created acceptance records the terms in force, got {:?}",
            created.body
        );
        assert!(
            created.acceptance()["updatedAt"].is_null(),
            "case {case:?}: nothing has changed it yet, got {:?}",
            created.body
        );
        // "The acceptance includes the agreement, so you can see the terms that you
        // accepted" — at the version it recorded, and without a document URL, which this
        // call does not request.
        assert_eq!(
            (
                created.acceptance()["agreement"]["agreementName"].as_str(),
                created.acceptance()["agreement"]["agreementVersion"].as_str(),
                created.acceptance()["agreement"]["agreementStatus"].as_str(),
            ),
            (Some(entry.name), Some(entry.version), Some(entry.status)),
            "case {case:?}: the create reports the terms that were accepted, got {:?}",
            created.body
        );
        assert!(
            created.acceptance()["agreement"]["agreementUrl"].is_null(),
            "case {case:?}: the create does not request the document, got {:?}",
            created.body
        );

        // Read back by the bare id and by the ARN: one record, one rendering.
        let by_id = em.get_acceptance(&id, None).await;
        let by_arn = em.get_acceptance(&arn, None).await;
        assert_eq!(
            (by_id.status, by_arn.status),
            (200, 200),
            "case {case:?}: either form of the identifier reaches the record"
        );
        assert_eq!(
            by_id.acceptance()["acceptanceId"],
            created.acceptance()["acceptanceId"],
            "case {case:?}: the read reports the record the create made"
        );
        for member in ACCEPTANCE_MEMBERS {
            assert_eq!(
                by_id.acceptance()[*member],
                created.acceptance()[*member],
                "case {case:?}: member {member} is reported the same by the read"
            );
        }
        assert_eq!(
            by_arn.acceptance(),
            by_id.acceptance(),
            "case {case:?}: the ARN reaches the same record as the bare id"
        );
        assert_eq!(
            by_id.acceptance()["tags"],
            created.acceptance()["tags"],
            "case {case:?}: the read reports the tags the create wrote"
        );
        assert!(
            by_id.acceptance()["agreement"].is_null(),
            "case {case:?}: a read that does not ask for the agreement carries none, got {:?}",
            by_id.body
        );

        // The accepted agreement is reported only when the request asks for it, and it is
        // the version the acceptance records — with the presigned URL for its document,
        // which `includeAgreement` is documented as asking for.
        let with_agreement = em.get_acceptance(&id, Some(true)).await;
        assert_eq!(
            (
                with_agreement.acceptance()["agreement"]["agreementName"].as_str(),
                with_agreement.acceptance()["agreement"]["agreementVersion"].as_str(),
            ),
            (Some(entry.name), Some(entry.version)),
            "case {case:?}: the accepted agreement is reported, got {:?}",
            with_agreement.body
        );
        let url = with_agreement.acceptance()["agreement"]["agreementUrl"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: no agreementUrl in {:?}",
                    with_agreement.body
                )
            })
            .to_string();
        assert!(
            url.contains("X-Amz-Signature=") && url.contains("X-Amz-Credential="),
            "case {case:?}: the document URL is presigned, got {url}"
        );
        let fetched = em.fetch(&url).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: the published URL leads back to this emulator, got {fetched:?}"
        );
        assert!(
            fetched.body.contains(entry.name) && fetched.body.contains(entry.version),
            "case {case:?}: it serves the document of the accepted version, got {fetched:?}"
        );
        let without_agreement = em.get_acceptance(&id, Some(false)).await;
        assert!(
            without_agreement.acceptance()["agreement"].is_null(),
            "case {case:?}: an unasked-for agreement is absent, got {:?}",
            without_agreement.body
        );

        // The acceptance carries tags like any other resource of this service, and the
        // tagging surface reports exactly what the create wrote.
        let expected_tags = tags.as_array().expect("a list").clone();
        let listed = em.list_tags(&arn).await;
        assert_eq!(
            (listed.status, listed.error.clone()),
            (200, None),
            "case {case:?}: the acceptance ARN is a taggable resource, got {listed:?}"
        );
        assert_eq!(
            listed.body["tags"].as_array().cloned().unwrap_or_default(),
            expected_tags,
            "case {case:?}: the tags the create wrote are reported, got {:?}",
            listed.body
        );
        if expected_tags.is_empty() {
            assert!(
                created.acceptance()["tags"].is_null(),
                "case {case:?}: an untagged acceptance reports no tags, got {:?}",
                created.body
            );
        } else {
            assert_eq!(
                created.acceptance()["tags"].as_array().cloned().unwrap_or_default(),
                expected_tags,
                "case {case:?}: the acceptance reports the tags it carries, got {:?}",
                created.body
            );
        }
    }

    // An account holds at most one acceptance per agreement, in any status.
    let first = acceptable[0];
    let again = em.accept_named(first.name).await;
    assert_eq!(
        (again.status, again.error.clone()),
        (409, Some("ConflictException".to_string())),
        "case \"a second acceptance of one agreement\": got {again:?}"
    );
    let held = em.list_acceptances(json!({})).await;
    let before: Vec<String> = listed_acceptance_ids(&held);
    assert_eq!(
        before.len(),
        acceptable.len(),
        "case \"a refused create\": nothing was created, got {:?}",
        held.body
    );

    // The record goes with the delete, and the agreement is free to accept again — under
    // a new identifier.
    let id = before[0].clone();
    let deleted = em.delete_acceptance(&id).await;
    assert_eq!(
        (deleted.status, deleted.error.clone()),
        (200, None),
        "case \"a delete\": got {deleted:?}"
    );
    let gone = em.get_acceptance(&id, None).await;
    assert_eq!(
        (gone.status, gone.error.clone()),
        (404, Some("ResourceNotFoundException".to_string())),
        "case \"a deleted acceptance\": got {gone:?}"
    );
    let agreement_name = held.body["agreementAcceptances"][0]["agreementName"]
        .as_str()
        .expect("the deleted acceptance named its agreement")
        .to_string();
    let recreated = em.accept_named(&agreement_name).await;
    assert_eq!(
        (recreated.status, recreated.error.clone()),
        (200, None),
        "case \"a create after a delete\": got {recreated:?}"
    );
    assert_ne!(
        recreated.acceptance_string("acceptanceId"),
        id,
        "case \"a create after a delete\": a later create mints a new identifier"
    );
}

/// What cannot be accepted, and what cannot address an acceptance at all.
#[tokio::test]
async fn an_acceptance_is_refused_for_terms_that_are_not_in_force() {
    let em = Emulator::new();
    // The rows differ along why the request can accept nothing: a name this service
    // publishes nothing under, and a published name whose LATEST version's terms are not
    // in force — the version an acceptance would have to record.
    let not_in_force = AGREEMENTS.iter().find(|entry| {
        AGREEMENTS
            .iter()
            .rfind(|other| other.name == entry.name)
            .is_some_and(|latest| latest.status != ACTIVE_AGREEMENT_STATUS)
    });
    let mut rows: Vec<(&str, String)> = vec![("an unpublished name", UNPUBLISHED_NAME.to_string())];
    if let Some(entry) = not_in_force {
        rows.push((
            "a published name whose latest version is not in force",
            entry.name.to_string(),
        ));
    }
    for (case, name) in rows {
        let refused = em.accept_named(&name).await;
        assert_eq!(
            (refused.status, refused.error.clone()),
            (400, Some("ValidationException".to_string())),
            "case {case:?}: got {refused:?}"
        );
        assert_eq!(
            refused.refused_paths(),
            vec!["agreementName".to_string()],
            "case {case:?}: the member at fault is named, got {:?}",
            refused.body
        );
    }

    // An identifier is CLASSIFIED before it is looked up: a value that is not an
    // identifier of this resource at all is a bad request, while a well-formed one this
    // store holds no record for is a missing resource.
    for (case, id, status, code) in [
        (
            "a value that is no identifier of this resource",
            "not-an-acceptance".to_string(),
            400,
            "ValidationException",
        ),
        (
            "a well-formed identifier naming nothing",
            "aa-0123456789abcdef0".to_string(),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an ARN of another resource of this service",
            format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:brand-profile/bp-abc12345678901234"),
            400,
            "ValidationException",
        ),
    ] {
        for (operation, reply) in [
            ("GetAgreementAcceptance", em.get_acceptance(&id, None).await),
            (
                "UpdateAgreementAcceptance",
                em.update_acceptance(&id, json!({ "acceptanceStatus": WITHDRAWN_STATUS }))
                    .await,
            ),
            ("DeleteAgreementAcceptance", em.delete_acceptance(&id).await),
        ] {
            assert_eq!(
                (reply.status, reply.error.clone()),
                (status, Some(code.to_string())),
                "case {case:?} on {operation}: got {reply:?}"
            );
        }
    }
}

/// An update withdraws, accepts again, and moves the acceptance onto another version in
/// force — and reports `updatedAt` from the first call that changes anything.
#[tokio::test]
async fn an_update_moves_the_status_and_the_accepted_version() {
    let em = Emulator::new();
    // The agreement this suite moves an acceptance across versions on: one this service
    // publishes more than one version of, so another version exists to move to.
    let versioned = AGREEMENTS
        .iter()
        .find(|entry| {
            entry.status == ACTIVE_AGREEMENT_STATUS
                && AGREEMENTS
                    .iter()
                    .filter(|other| other.name == entry.name)
                    .count()
                    > 1
        })
        .expect("this service publishes an agreement with more than one version");
    let created = em.accept_named(versioned.name).await;
    let id = created.acceptance_string("acceptanceId");
    let created_at = created.acceptance()["createdAt"]
        .as_f64()
        .expect("createdAt is a timestamp");

    // A request carrying neither updatable member asks for no change at all.
    let nothing = em.update_acceptance(&id, json!({})).await;
    assert_eq!(
        (nothing.status, nothing.error.clone()),
        (400, Some("ValidationException".to_string())),
        "case \"an update carrying nothing\": got {nothing:?}"
    );

    // `REVOKED` is AWS's own status to set, so no request may ask for it.
    let revoking = em
        .update_acceptance(&id, json!({ "acceptanceStatus": REVOKED_STATUS }))
        .await;
    assert_eq!(
        (revoking.status, revoking.error.clone()),
        (400, Some("ValidationException".to_string())),
        "case \"a request for the status only AWS sets\": got {revoking:?}"
    );
    assert_eq!(
        revoking.refused_paths(),
        vec!["acceptanceStatus".to_string()],
        "case \"a request for the status only AWS sets\": the member at fault is named, got {:?}",
        revoking.body
    );
    assert!(
        em.get_acceptance(&id, None)
            .await
            .acceptance_string("acceptanceStatus")
            == ACCEPTED_STATUS,
        "case \"a refused update\": the acceptance is left as it was"
    );

    // The rows differ along what the update carries and what it changes. The version an
    // acceptance may record is the agreement's latest version, so that is the version
    // every accepted-again request below names.
    let latest = AGREEMENTS
        .iter()
        .rfind(|entry| entry.name == versioned.name)
        .expect("a published name has a latest version");
    let withdrawn = em
        .update_acceptance(&id, json!({ "acceptanceStatus": WITHDRAWN_STATUS }))
        .await;
    assert_eq!(
        (
            withdrawn.status,
            withdrawn.acceptance_string("acceptanceStatus")
        ),
        (200, WITHDRAWN_STATUS.to_string()),
        "case \"a withdrawal\": got {withdrawn:?}"
    );
    let updated_at = withdrawn.acceptance()["updatedAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("case \"a withdrawal\": no updatedAt in {:?}", withdrawn.body));
    assert!(
        updated_at >= created_at,
        "case \"a withdrawal\": the acceptance changed at or after it was created, got \
         {updated_at} and {created_at}"
    );

    // The two members constrain each other, and both rules are the model's: a withdrawal
    // names no version, and accepting again after one must name the version it accepts.
    for (case, body) in [
        (
            "a withdrawal naming a version",
            json!({
                "acceptanceStatus": WITHDRAWN_STATUS,
                "acceptedAgreementVersion": latest.version,
            }),
        ),
        (
            "accepting again without naming the version",
            json!({ "acceptanceStatus": ACCEPTED_STATUS }),
        ),
    ] {
        let refused = em.update_acceptance(&id, body).await;
        assert_eq!(
            (refused.status, refused.error.clone()),
            (400, Some("ValidationException".to_string())),
            "case {case:?}: got {refused:?}"
        );
        assert_eq!(
            refused.refused_paths(),
            vec!["acceptedAgreementVersion".to_string()],
            "case {case:?}: the member at fault is named, got {:?}",
            refused.body
        );
    }
    assert_eq!(
        em.get_acceptance(&id, None)
            .await
            .acceptance_string("acceptanceStatus"),
        WITHDRAWN_STATUS.to_string(),
        "case \"two refused updates\": the acceptance is left as it was"
    );

    // Accepting again after a withdrawal, naming the version it accepts.
    let reaccepted = em
        .update_acceptance(
            &id,
            json!({
                "acceptanceStatus": ACCEPTED_STATUS,
                "acceptedAgreementVersion": latest.version,
            }),
        )
        .await;
    assert_eq!(
        (
            reaccepted.status,
            reaccepted.acceptance_string("acceptanceStatus"),
            reaccepted.acceptance_string("acceptedAgreementVersion"),
        ),
        (
            200,
            ACCEPTED_STATUS.to_string(),
            latest.version.to_string()
        ),
        "case \"accepting again\": got {reaccepted:?}"
    );

    // An update that asks for the values the record already holds changes nothing, so the
    // instant the acceptance last CHANGED at stands.
    let unchanged = em
        .update_acceptance(
            &id,
            json!({
                "acceptanceStatus": ACCEPTED_STATUS,
                "acceptedAgreementVersion": latest.version,
            }),
        )
        .await;
    assert_eq!(
        unchanged.acceptance()["updatedAt"].as_f64(),
        reaccepted.acceptance()["updatedAt"].as_f64(),
        "case \"an update that changes nothing\": `updatedAt` reports the last change, got {:?}",
        unchanged.body
    );

    // A version the request accepts has to be the agreement's LATEST version. The rows
    // differ along why the named version is not it: a version the agreement does not
    // publish at all, and a published one an later version superseded.
    let superseded = AGREEMENTS
        .iter()
        .find(|entry| entry.name == versioned.name && entry.version != latest.version);
    let mut rows: Vec<(&str, String)> = vec![(
        "a version the agreement does not have",
        "99.0".to_string(),
    )];
    if let Some(entry) = superseded {
        rows.push((
            "a published version a later one superseded",
            entry.version.to_string(),
        ));
    }
    for (case, version) in rows {
        let refused = em
            .update_acceptance(&id, json!({ "acceptedAgreementVersion": version }))
            .await;
        assert_eq!(
            (refused.status, refused.error.clone()),
            (400, Some("ValidationException".to_string())),
            "case {case:?}: got {refused:?}"
        );
        assert_eq!(
            refused.refused_paths(),
            vec!["acceptedAgreementVersion".to_string()],
            "case {case:?}: the member at fault is named, got {:?}",
            refused.body
        );
        assert!(
            refused.top("message").contains(latest.version),
            "case {case:?}: the refusal states the latest version, got {:?}",
            refused.body
        );
    }
}

/// A revoked acceptance can be read, but neither updated nor deleted.
#[tokio::test]
async fn a_revoked_acceptance_is_read_only() {
    let em = Emulator::new();
    let agreement = AGREEMENTS
        .iter()
        .find(|entry| entry.status == ACTIVE_AGREEMENT_STATUS)
        .expect("this service publishes an agreement in force");
    let id = em.seed_revoked_acceptance(agreement);

    let read = em.get_acceptance(&id, None).await;
    assert_eq!(
        (read.status, read.acceptance_string("acceptanceStatus")),
        (200, REVOKED_STATUS.to_string()),
        "case \"a revoked acceptance\": it stays readable, got {read:?}"
    );

    // The state of the resource forbids the update, which is what the operation's
    // `ConflictException` reports.
    for (case, body) in [
        ("withdrawing it", json!({ "acceptanceStatus": WITHDRAWN_STATUS })),
        ("accepting it again", json!({ "acceptanceStatus": ACCEPTED_STATUS })),
        (
            "moving it to another version",
            json!({ "acceptedAgreementVersion": agreement.version }),
        ),
    ] {
        let refused = em.update_acceptance(&id, body).await;
        assert_eq!(
            (refused.status, refused.error.clone()),
            (409, Some("ConflictException".to_string())),
            "case {case:?}: got {refused:?}"
        );
    }

    // The delete models no conflict to report that state with, so it is refused as a bad
    // request — and the acceptance stays exactly where it was.
    let refused = em.delete_acceptance(&id).await;
    assert_eq!(
        (refused.status, refused.error.clone()),
        (400, Some("ValidationException".to_string())),
        "case \"deleting a revoked acceptance\": got {refused:?}"
    );
    let still_there = em.get_acceptance(&id, None).await;
    assert_eq!(
        (
            still_there.status,
            still_there.acceptance_string("acceptanceStatus")
        ),
        (200, REVOKED_STATUS.to_string()),
        "case \"a refused delete\": the acceptance is left as it was, got {still_there:?}"
    );
}

/// Every acceptance is returned exactly once across pages, filtered by the names this
/// operation supports.
#[tokio::test]
async fn the_acceptances_page_and_filter() {
    let em = Emulator::new();
    let acceptable: Vec<&CatalogAgreement> = AGREEMENTS
        .iter()
        .filter(|entry| entry.status == ACTIVE_AGREEMENT_STATUS)
        .collect();
    let mut held: Vec<(String, String)> = Vec::new();
    for entry in &acceptable {
        let created = em.accept_named(entry.name).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the acceptance is created, got {created:?}",
            entry.name
        );
        held.push((
            created.acceptance_string("acceptanceId"),
            entry.name.to_string(),
        ));
    }
    // Withdrawing one of them gives the status filter two classes to tell apart.
    let withdrawn = held[0].clone();
    assert_eq!(
        em.update_acceptance(&withdrawn.0, json!({ "acceptanceStatus": WITHDRAWN_STATUS }))
            .await
            .status,
        200,
        "case \"a withdrawal\": the status moves"
    );

    let all_ids: BTreeSet<String> = held.iter().map(|(id, _)| id.clone()).collect();
    for page_size in 1..=held.len() + 1 {
        let mut collected: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..held.len() + 2 {
            let mut body = json!({ "maxResults": page_size });
            if let Some(token) = token.clone() {
                body["nextToken"] = Value::String(token);
            }
            let page = em.list_acceptances(body).await;
            assert_eq!(
                (page.status, page.error.clone()),
                (200, None),
                "case {page_size}: a page is served, got {page:?}"
            );
            let ids = listed_acceptance_ids(&page);
            assert!(
                ids.len() <= page_size,
                "case {page_size}: a page holds at most the size asked for, got {ids:?}"
            );
            collected.extend(ids);
            token = page.body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {page_size}: paging ends, yet a token is still offered"
        );
        assert_eq!(
            collected.iter().cloned().collect::<BTreeSet<String>>(),
            all_ids,
            "case {page_size}: every acceptance is returned exactly once, got {collected:?}"
        );
        assert_eq!(
            collected.len(),
            all_ids.len(),
            "case {page_size}: no acceptance is returned twice, got {collected:?}"
        );
    }
    // No listed acceptance carries the agreement itself: "the response doesn't include
    // the agreements".
    let listed = em.list_acceptances(json!({})).await;
    for acceptance in listed.body["agreementAcceptances"].as_array().expect("a list") {
        assert!(
            acceptance["agreement"].is_null(),
            "case \"a listed acceptance\": it carries no agreement, got {acceptance}"
        );
    }

    // The rows differ along which supported filter is applied and how many values it
    // carries.
    let rows: Vec<(&str, Value, BTreeSet<String>)> = vec![
        (
            "one agreement name",
            json!({ "filters": [{ "name": "agreementName", "values": [held[0].1.clone()] }] }),
            held.iter()
                .filter(|(_, name)| name == &held[0].1)
                .map(|(id, _)| id.clone())
                .collect(),
        ),
        (
            "the withdrawn status",
            json!({ "filters": [{ "name": "acceptanceStatus", "values": [WITHDRAWN_STATUS] }] }),
            [withdrawn.0.clone()].into_iter().collect(),
        ),
        (
            "both statuses at once",
            json!({ "filters": [{
                "name": "acceptanceStatus",
                "values": [WITHDRAWN_STATUS, ACCEPTED_STATUS],
            }] }),
            all_ids.clone(),
        ),
        (
            "a name no acceptance is held for",
            json!({ "filters": [{ "name": "agreementName", "values": [UNPUBLISHED_NAME] }] }),
            BTreeSet::new(),
        ),
    ];
    for (case, body, expected) in rows {
        let reply = em.list_acceptances(body).await;
        assert_eq!(
            (reply.status, reply.error.clone()),
            (200, None),
            "case {case:?}: a supported filter is served, got {reply:?}"
        );
        let actual: BTreeSet<String> = listed_acceptance_ids(&reply).into_iter().collect();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // A filter name this operation does not support, and a token it never issued.
    let refused = em
        .list_acceptances(json!({ "filters": [{
            "name": "agreementStatus",
            "values": [ACTIVE_AGREEMENT_STATUS],
        }] }))
        .await;
    assert_eq!(
        (refused.status, refused.error.clone()),
        (400, Some("ValidationException".to_string())),
        "case \"an unsupported filter name\": got {refused:?}"
    );
    assert_eq!(
        refused.refused_paths(),
        vec!["/filters/0/name".to_string()],
        "case \"an unsupported filter name\": the element at fault is named, got {:?}",
        refused.body
    );
    let refused = em
        .list_acceptances(json!({ "nextToken": "not-a-token-this-service-issued" }))
        .await;
    assert_eq!(
        (refused.status, refused.error.clone()),
        (400, Some("ValidationException".to_string())),
        "case \"an unissued token\": got {refused:?}"
    );
}
