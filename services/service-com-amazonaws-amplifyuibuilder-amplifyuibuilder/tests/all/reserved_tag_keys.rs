// SPDX-License-Identifier: CC0-1.0

//! The tag-key namespace a CALLER of this service may not name a key in, over HTTP.
//!
//! The RULE under test: every tag key a request of this service carries targets `TagKey`
//! (`smithy_query(query="shape", shape="Tags,TagKeyList,TagKey")` — the key shape of the
//! `Tags` map the tag write and each create carry, and the member shape of the `TagKeyList`
//! the removal names), whose `@pattern("^(?!aws:)[a-zA-Z+-=._:/]+$")` makes a key beginning
//! with the reserved prefix unrepresentable, case insensitively. A CALLER naming such a key is
//! refused with HTTP 400 — the modelled `InvalidParameterException`, which the shared tagging
//! layer names `BadRequestException` on the wire — carrying the one fixed sentence for what it
//! asked of the reserved namespace (setting a key, or removing one), and writes NOTHING:
//! neither the reserved pair, nor the pairs beside it, nor the resource a create would have
//! minted. A key that merely CONTAINS those characters, or carries them anywhere but at its
//! start, is not reserved and is stored like any other.
//!
//! The reservation is about WHO names the key: the records in that namespace exist because
//! services write them from inside, so a request that arrived on the in-process path — the
//! path CloudFormation provisions an entity on, carrying the `CallbackRecursionDepth`
//! extension no client can present — writes in it unrefused.
//!
//! The rows span what the rule generalises over: the spelling of the prefix (every case),
//! the POSITION of the reserved key within the submitted set and the number of keys beside
//! it, the OPERATION the key arrives on (the tagging write, the removal and each create that
//! carries a tag set), the ORIGIN of the request, and the resource KIND the call addresses
//! (every collection of this service whose record holds a tag set).
//!
//! Each suite in this crate carries its own request harness, so this one does too — this
//! one reads the response headers, which the tagging suites' harnesses mostly do not.

use std::sync::Arc;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Map, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::{
    RESERVED_TAG_KEY_REMOVE_MESSAGE, RESERVED_TAG_KEY_SET_MESSAGE,
};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::{CallbackRecursionDepth, MultiServiceRouter};

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The region and account elements the ARNs built here carry: the region the requests are
/// signed for, and the one account id a generated emulator presents.
const REGION: &str = "eu-west-1";
const ACCOUNT: &str = "000000000000";

/// The response header restJson1 resolves an error shape from.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The shape AWS's shared tagging layer answers a refused tag KEY as, which a refusal of a
/// tagging call names in the header (`tagging_refusal_shape.rs` owns the rule that the
/// tagging surface names its shape there at all).
const BAD_REQUEST_SHAPE: &str = "BadRequestException";

/// The collection element of each resource kind of this service whose record holds a tag
/// set — the element of its REST URIs and of its documented ARN form alike.
const COLLECTIONS: [&str; 4] = ["components", "forms", "themes", "codegen-jobs"];

/// The characters an SDK leaves as they are when it writes a value into a non-greedy
/// `@httpLabel`: the unreserved set of RFC 3986. Everything else is percent-encoded, which is
/// what makes a whole ARN one path segment.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Who is making the request: a client on a socket, or another emulated service reaching this
/// one in-process.
///
/// The difference on the wire is the [`CallbackRecursionDepth`] request EXTENSION the
/// framework's callback transport stamps on every in-process call. An extension is not a
/// header and travels on no socket, so a client cannot present one — which is why it is what
/// tells the records a provisioning service keeps about a resource of its own from a caller's
/// tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Caller,
    Service,
}

/// The spellings of the reserved prefix: every casing of it, since the service states the
/// reservation as case insensitive.
const RESERVED_PREFIXES: [&str; 4] = ["aws:", "AWS:", "Aws:", "aWs:"];

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the status, the JSON body and the error-type header.
struct Answer {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Answer {
    /// The resource id the answer carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    /// The `message` the answer carries, in either spelling a JSON error body uses.
    fn message(&self) -> &str {
        ["message", "Message"]
            .iter()
            .find_map(|member| self.body[*member].as_str())
            .unwrap_or_default()
    }

    /// The `tags` member exactly as the wire carries it.
    fn tags(&self) -> Value {
        self.body.get("tags").cloned().unwrap_or(Value::Null)
    }

    /// The bare error SHAPE this answer names in the header, or the empty string.
    fn header_shape(&self) -> &str {
        self.error_type_header
            .as_deref()
            .map(::service_common::error_type_locator::header_shape_named)
            .unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    call_from(Origin::Caller, router, method, uri, body).await
}

async fn call_from(
    origin: Origin,
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    if origin == Origin::Service {
        // Exactly the request a client makes, plus the extension the callback transport puts
        // on an in-process call — the one thing about it a client cannot reproduce.
        builder = builder.extension(CallbackRecursionDepth(1));
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type_header = response
        .headers()
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer {
        status,
        body,
        error_type_header,
    }
}

/// Percent-encode one value the way an SDK encodes a non-greedy `@httpLabel`, so a whole
/// ARN is ONE path segment.
fn encoded(value: &str) -> String {
    utf8_percent_encode(value, UNRESERVED).to_string()
}

/// The documented ARN form of one resource of this service.
fn arn(collection: &str, id: &str) -> String {
    format!(
        "arn:aws:amplifyuibuilder:{REGION}:{ACCOUNT}:app/{APP_ID}/environment/{ENVIRONMENT}/\
         {collection}/{id}"
    )
}

fn collection_uri(collection: &str) -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
}

/// The create payload of one resource kind, carrying only the members that kind's create
/// data requires, plus `tags` when the case supplies them.
fn create_payload(collection: &str, name: &str, tags: Option<&Value>) -> Value {
    let mut data = match collection {
        "components" => json!({
            "name": name,
            "componentType": "View",
            "properties": {},
            "variants": [],
            "overrides": {},
            "bindingProperties": {},
        }),
        "forms" => json!({
            "name": name,
            "formActionType": "create",
            "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
            "fields": {},
            "style": {},
            "sectionalElements": {},
            "schemaVersion": "1.0",
        }),
        "themes" => json!({"name": name, "values": []}),
        // A codegen job carries no name; `StartCodegenJobData` requires its render config.
        "codegen-jobs" => json!({"renderConfig": {"react": {}}}),
        other => panic!("no create payload is written for {other:?}"),
    };
    if let Some(tags) = tags {
        data["tags"] = tags.clone();
    }
    data
}

async fn create(
    router: &MultiServiceRouter,
    collection: &str,
    name: &str,
    tags: Option<&Value>,
) -> Answer {
    create_from(Origin::Caller, router, collection, name, tags).await
}

async fn create_from(
    origin: Origin,
    router: &MultiServiceRouter,
    collection: &str,
    name: &str,
    tags: Option<&Value>,
) -> Answer {
    call_from(
        origin,
        router,
        "POST",
        &collection_uri(collection),
        Some(create_payload(collection, name, tags)),
    )
    .await
}

/// How many records one collection of this app environment holds, as its list reports
/// them. Every list of this service reports its page under `entities`, and the cases here
/// hold far fewer records than one page.
async fn listed_records(router: &MultiServiceRouter, collection: &str) -> usize {
    let answer = call(router, "GET", &collection_uri(collection), None).await;
    assert_eq!(
        answer.status, 200,
        "the {collection} list must answer HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["entities"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "the {collection} list must carry an entities list, got {:?}",
                answer.body
            )
        })
        .len()
}

async fn list_tags(router: &MultiServiceRouter, collection: &str, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/tags/{}", encoded(&arn(collection, id))),
        None,
    )
    .await
}

async fn tag(router: &MultiServiceRouter, collection: &str, id: &str, tags: &Value) -> Answer {
    tag_from(Origin::Caller, router, collection, id, tags).await
}

async fn tag_from(
    origin: Origin,
    router: &MultiServiceRouter,
    collection: &str,
    id: &str,
    tags: &Value,
) -> Answer {
    call_from(
        origin,
        router,
        "POST",
        &format!("/tags/{}", encoded(&arn(collection, id))),
        Some(json!({ "tags": tags })),
    )
    .await
}

async fn untag(router: &MultiServiceRouter, collection: &str, id: &str, keys: &[&str]) -> Answer {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", encoded(key)))
        .collect::<Vec<String>>()
        .join("&");
    call(
        router,
        "DELETE",
        &format!("/tags/{}?{query}", encoded(&arn(collection, id))),
        None,
    )
    .await
}

/// A tag set from pairs, built so a case can compute its keys.
fn tag_set(pairs: &[(&str, &str)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert((*key).to_string(), json!(*value));
    }
    Value::Object(map)
}

/// Assert one reserved-key refusal: the modelled status, the one sentence the class states
/// for what the call asked of the reserved namespace, and — on the tagging surface, which
/// names its shape — the shape in the header.
fn assert_reserved_key_refusal(case: &str, answer: &Answer, message: &str, shaped: bool) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: a reserved tag key must be refused HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected the message {message:?}, got {:?}",
        answer.message()
    );
    if shaped {
        assert_eq!(
            answer.header_shape(),
            BAD_REQUEST_SHAPE,
            "case {case:?}: the refusal must name {BAD_REQUEST_SHAPE:?} in \
             {ERROR_TYPE_HEADER}, got {:?}",
            answer.error_type_header
        );
    }
}

/// The sets a tagging write submits that carry a reserved key, differing in the spelling of
/// the prefix, in where the reserved key sits among the keys beside it, and in how many
/// keys the set carries.
fn reserved_write_rows() -> Vec<(String, Value)> {
    let mut rows = Vec::new();
    for prefix in RESERVED_PREFIXES {
        rows.push((
            format!("the only key carries the prefix {prefix:?}"),
            tag_set(&[(&format!("{prefix}cost-centre"), "platform")]),
        ));
    }
    rows.push((
        "a reserved key beside two a caller may name".to_string(),
        tag_set(&[
            ("owner", "studio"),
            ("aws:cloudformation:stack-name", "ui"),
            ("tier", "free"),
        ]),
    ));
    rows.push((
        "the prefix is the whole key".to_string(),
        tag_set(&[("aws:", "reserved")]),
    ));
    rows
}

/// A reserved key on `TagResource` is refused with the modelled invalid-parameter class and
/// leaves the resource's tag set exactly as it was — on every resource kind that holds one.
#[tokio::test]
async fn a_reserved_tag_key_is_refused_on_a_tag_write_and_nothing_is_stored() {
    let router = emulator();

    for collection in COLLECTIONS {
        let held = json!({"env": "test"});
        let created = create(&router, collection, "Reserved", Some(&held)).await;
        assert_eq!(
            created.status, 200,
            "the {collection} create must succeed, got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();

        for (row, tags) in reserved_write_rows() {
            let case = format!("{row} on a {collection} resource");
            let answer = tag(&router, collection, &id, &tags).await;
            assert_reserved_key_refusal(&case, &answer, RESERVED_TAG_KEY_SET_MESSAGE, true);

            let listed = list_tags(&router, collection, &id).await;
            assert_eq!(
                listed.status, 200,
                "case {case:?}: the tag set must still read, got {} with {:?}",
                listed.status, listed.body
            );
            assert_eq!(
                listed.tags(),
                held,
                "case {case:?}: a refused write stores nothing, so the set must still be \
                 {held:?}, got {:?}",
                listed.tags()
            );
        }
    }
}

/// A key that is not IN the reserved namespace — one that merely starts with the letters,
/// or carries the prefix anywhere but at its start — is stored like any other key.
#[tokio::test]
async fn a_key_outside_the_reserved_namespace_is_written() {
    let router = emulator();

    // Keys the `TagKey` pattern admits: letters, and the characters its class names
    // (`+`-`=`, `.`, `_`, `:`, `/`), with nothing reserved at the start.
    let rows = [
        ("the letters without the colon", "aws"),
        ("the letters and more text", "awsregion"),
        ("the letters upper case without the colon", "AWS"),
        ("the prefix in the middle of the key", "my-aws:region"),
        ("the prefix at the end of the key", "owned-by-aws:"),
        ("a key naming no part of the prefix", "cost-centre"),
    ];

    for collection in COLLECTIONS {
        let created = create(&router, collection, "Allowed", None).await;
        assert_eq!(
            created.status, 200,
            "the {collection} create must succeed, got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();

        for (row, key) in rows {
            let case = format!("{row} on a {collection} resource");
            let answer = tag(&router, collection, &id, &tag_set(&[(key, "kept")])).await;
            assert_eq!(
                answer.status, 204,
                "case {case:?}: the key {key:?} is outside the reserved namespace, so the write \
                 must answer HTTP 204, got {} with {:?}",
                answer.status, answer.body
            );

            let listed = list_tags(&router, collection, &id).await;
            assert_eq!(
                listed.tags().get(key).cloned().unwrap_or(Value::Null),
                json!("kept"),
                "case {case:?}: the written key {key:?} must read back, got {:?}",
                listed.tags()
            );

            let removed = untag(&router, collection, &id, &[key]).await;
            assert_eq!(
                removed.status, 204,
                "case {case:?}: removing the key {key:?} must answer HTTP 204, got {} with {:?}",
                removed.status, removed.body
            );
        }
    }
}

/// A reserved key on `UntagResource` is refused the same way, and the removal takes none of
/// the keys the request named: the rule is the shape of a `TagKeyList` member as much as of
/// a `Tags` key.
#[tokio::test]
async fn a_reserved_tag_key_is_refused_on_a_removal_and_nothing_is_removed() {
    let router = emulator();

    for collection in COLLECTIONS {
        let held = json!({"env": "test", "owner": "studio"});
        let created = create(&router, collection, "Removal", Some(&held)).await;
        assert_eq!(
            created.status, 200,
            "the {collection} create must succeed, got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();

        // The rows differ in where the reserved key sits among the keys the removal names
        // and in the spelling of the prefix; one of them names a key the resource really
        // carries beside it, so a refusal that leaked through would show as a lost pair.
        let rows: [(&str, Vec<&str>); 4] = [
            ("the only key named is reserved", vec!["aws:cost"]),
            ("a reserved key before a held key", vec!["AWS:cost", "env"]),
            ("a reserved key after a held key", vec!["owner", "Aws:cost"]),
            ("the prefix is the whole key", vec!["aWs:"]),
        ];
        for (row, keys) in rows {
            let case = format!("{row} on a {collection} resource");
            let answer = untag(&router, collection, &id, &keys).await;
            assert_reserved_key_refusal(&case, &answer, RESERVED_TAG_KEY_REMOVE_MESSAGE, true);

            let listed = list_tags(&router, collection, &id).await;
            assert_eq!(
                listed.tags(),
                held,
                "case {case:?}: a refused removal takes nothing, so the set must still be \
                 {held:?}, got {:?}",
                listed.tags()
            );
        }
    }
}

/// A CALLER's create carrying a reserved key in its tag set is refused the same way and mints
/// NO resource: the rule holds wherever a caller's tag key arrives, not only on the tagging
/// surface.
#[tokio::test]
async fn a_callers_create_carrying_a_reserved_tag_key_mints_nothing() {
    let router = emulator();

    for collection in COLLECTIONS {
        let before = listed_records(&router, collection).await;

        for (row, tags) in reserved_write_rows() {
            let case = format!("{row} in a {collection} create");
            let answer = create(&router, collection, "Minted", Some(&tags)).await;
            // A create is not on the tagging surface, so it names no shape in the header —
            // `tagging_refusal_shape.rs` owns that distinction.
            assert_reserved_key_refusal(&case, &answer, RESERVED_TAG_KEY_SET_MESSAGE, false);
            assert_eq!(
                listed_records(&router, collection).await,
                before,
                "case {case:?}: a refused create mints nothing, so the {collection} collection \
                 must still hold {before} records",
            );
        }

        // The same create succeeds once its tag set names no reserved key, so the rows above
        // were refused for the key and not for the rest of the payload.
        let accepted = create(
            &router,
            collection,
            "Minted",
            Some(&tag_set(&[("owner", "studio")])),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "the {collection} create with an allowed key must succeed, got {} with {:?}",
            accepted.status, accepted.body
        );
        assert_eq!(
            listed_records(&router, collection).await,
            before + 1,
            "the {collection} collection must hold one more record once the create succeeds",
        );
    }
}

/// The namespace is reserved against a CALLER, not against the services writing in it: a
/// request that arrived on the in-process path — the path another emulated service reaches
/// this one on while provisioning a resource of its own, and the one thing about a request a
/// client cannot reproduce — writes a record in that namespace, and it reads back. A caller's
/// write of the same key is still refused and leaves that record exactly as it was.
#[tokio::test]
async fn a_services_own_record_in_the_namespace_is_written_while_a_caller_is_refused() {
    let router = emulator();

    // The three records CloudFormation keeps about a resource's place in a stack, which it
    // writes onto the entity it provisioned
    // (`core/router/tests/all/cloudformation_provisions_amplifyuibuilder_entities.rs` reads
    // them back off the entity).
    let provenance = tag_set(&[
        ("aws:cloudformation:stack-name", "ui-estate"),
        (
            "aws:cloudformation:stack-id",
            "arn:aws:cloudformation:eu-west-1:000000000000:stack/ui-estate/1",
        ),
        ("aws:cloudformation:logical-id", "Provisioned"),
    ]);

    for collection in COLLECTIONS {
        // The create on the in-process path stores the provisioning service's own records…
        let created = create_from(
            Origin::Service,
            &router,
            collection,
            "Provisioned",
            Some(&provenance),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "the in-process {collection} create carrying a service's own records must succeed, \
             got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();
        let listed = list_tags(&router, collection, &id).await;
        assert_eq!(
            listed.tags(),
            provenance,
            "case a provisioned {collection} record: every record the create carried must read \
             back, got {:?}",
            listed.tags()
        );

        // …and so does a tag write on that path, which is how such a record is added to a
        // resource that already exists.
        let added = tag_from(
            Origin::Service,
            &router,
            collection,
            &id,
            &tag_set(&[("aws:cloudformation:stack-name", "ui-estate-renamed")]),
        )
        .await;
        assert_eq!(
            added.status, 204,
            "case an in-process write onto a {collection} record: expected HTTP 204, got {} with \
             {:?}",
            added.status, added.body
        );
        let listed = list_tags(&router, collection, &id).await;
        assert_eq!(
            listed
                .tags()
                .get("aws:cloudformation:stack-name")
                .cloned()
                .unwrap_or(Value::Null),
            json!("ui-estate-renamed"),
            "case an in-process write onto a {collection} record: the record must read back, got \
             {:?}",
            listed.tags()
        );

        // A caller's write of the same key is the path the namespace is closed on, and the
        // refusal leaves what the provisioning wrote untouched.
        let held = listed.tags();
        let refused = tag(
            &router,
            collection,
            &id,
            &tag_set(&[("aws:cloudformation:stack-name", "forged")]),
        )
        .await;
        assert_reserved_key_refusal(
            &format!("a caller re-writing the provenance of a {collection} record"),
            &refused,
            RESERVED_TAG_KEY_SET_MESSAGE,
            true,
        );
        let listed = list_tags(&router, collection, &id).await;
        assert_eq!(
            listed.tags(),
            held,
            "case a provisioned {collection} record: the refused write changes nothing, got {:?}",
            listed.tags()
        );
    }
}
