// SPDX-License-Identifier: CC0-1.0

//! The media type an asset file's served `metadata` reports, as a function of the FORM the
//! file's content is stored in.
//!
//! THE RULE: `AssetFile$metadata` is an open `Document`, and the one member this service
//! maintains in it — `mimeType` — is the media type of the form the file's content is held
//! in: a text body is the markdown this plane's assets are authored in, an opaque byte body
//! is a binary stream. Nothing else about the file enters into it — not the name it is
//! stored under, and not the syntax its content happens to parse as — so a write that
//! changes the form moves the value with the form, and a media type the caller wrote into
//! the file's own metadata document is the file's declared type and is reported instead.
//!
//! Every row drives `CreateAssetFile`, `GetAssetFile`, `ListAssetFiles` and
//! `UpdateAssetFile` through the same router the emulator serves, so the routes, status
//! codes, protocol envelope and state are all exercised. The rows differ along what the
//! rule generalises over: the body variant the content arrived in, what the content would
//! parse as (a JSON object, a JSON array, a bare scalar, prose, nothing at all), its size,
//! and the shape of the path it is stored at (flat, nested, a suffix naming another media
//! type, a suffix naming none, no suffix at all).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devopsagent_devopsagent::state::{
    MEDIA_TYPE_MARKDOWN, MEDIA_TYPE_OCTET_STREAM,
};

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how
/// the router resolves which service claims a request. Signature verification is switched
/// off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// One emulator: a single shared engine behind the production router.
fn new_router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::new(
            engine::InMemoryEngine::new(),
        )),
    );
    router
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|value| Bytes::from(serde_json::to_vec(value).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Create an agent space and return its id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected 201 from CreateAgentSpace, got {status}: {body}"
    );
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no agentSpaceId in {body}"))
        .to_string()
}

/// Create an asset that holds a SET of files, so every row's file can be added to it, and
/// return its id.
async fn create_multi_file_asset(router: &MultiServiceRouter, space: &str, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        &format!("/asset/agent-space/{space}/assets"),
        Some(json!({
            "assetType": "skill",
            "metadata": {"name": name},
            "content": {"file": {"path": "docs/guide.md", "body": {"text": "# guide"}}},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected 201 from CreateAsset, got {status}: {created}"
    );
    created["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no assetId in {created}"))
        .to_string()
}

fn asset_file_uri(space: &str, asset: &str, path: &str) -> String {
    format!("/asset/agent-space/{space}/assets/{asset}/files/{path}")
}

/// The `metadata` document `ListAssetFiles` reports for the file stored at `path`.
async fn listed_metadata(
    router: &MultiServiceRouter,
    space: &str,
    asset: &str,
    case: &str,
    path: &str,
) -> Value {
    let (status, listed) = call(
        router,
        "GET",
        &format!("/asset/agent-space/{space}/assets/{asset}/files"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListAssetFiles, got {status}: {listed}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items in {listed}"))
        .iter()
        .find(|item| item["path"] == json!(path))
        .map(|item| item["metadata"].clone())
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {path:?} in {listed}"))
}

/// The document `described` with `mimeType` set to `media_type` where it names none: the
/// expectation the rule states, written out independently of the service's own helper.
fn completed_with(described: Option<&Value>, media_type: &str) -> Value {
    let mut members: Map<String, Value> = match described {
        Some(Value::Object(members)) => members.clone(),
        _ => Map::new(),
    };
    members
        .entry("mimeType".to_string())
        .or_insert_with(|| json!(media_type));
    Value::Object(members)
}

/// One row: the file a case stores, and the media type the FORM of its content is reported
/// as.
struct FormRow {
    case: &'static str,
    /// The path the file is stored at.
    path: &'static str,
    /// The `AssetFileBody` the content travels in.
    content: Value,
    /// The `metadata` document the caller described the file with, if any.
    described: Option<Value>,
    /// The media type the form of this content is reported as.
    media_type: &'static str,
}

/// A media type a CALLER may declare for a file of their own (IANA `application/json`),
/// which this service maintains for no stored file: a response carrying it can only be
/// reporting what the caller declared.
const DECLARED_JSON: &str = "application/json";

/// The rows this suite pins.
fn rows() -> Vec<FormRow> {
    vec![
        FormRow {
            case: "prose text at a path that names markdown",
            path: "docs/notes.md",
            content: json!({"text": "# notes\n\nread me"}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "a JSON object held as text at a path that names JSON",
            path: "config/data.json",
            content: json!({"text": "{\"stage\": \"published\", \"replicas\": 2}"}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "a JSON array held as text at a path that names a stylesheet",
            path: "rows.css",
            content: json!({"text": "[1, 2, 3]"}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "a bare scalar held as text at a path whose suffix names nothing",
            path: "count.not-a-media-type",
            content: json!({"text": "42"}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "empty text at a path with no suffix at all",
            path: "deeply/nested/README",
            content: json!({"text": ""}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "opaque bytes at a path that names an image",
            path: "pixels.png",
            content: json!({"bytes": "AAECAw=="}),
            described: None,
            media_type: MEDIA_TYPE_OCTET_STREAM,
        },
        FormRow {
            case: "bytes that would parse as JSON, at a path that names JSON",
            path: "packed/manifest.json",
            content: json!({"bytes": "eyJwYWNrZWQiOiB0cnVlfQ=="}),
            described: None,
            media_type: MEDIA_TYPE_OCTET_STREAM,
        },
        FormRow {
            case: "bytes that would read as markdown, at a path that names markdown",
            path: "binary.md",
            content: json!({"bytes": "IyBub3QgdGV4dCBoZXJl"}),
            described: None,
            media_type: MEDIA_TYPE_OCTET_STREAM,
        },
        FormRow {
            case: "text whose caller declared a media type of its own",
            path: "declared/notes.md",
            content: json!({"text": "# declared"}),
            described: Some(json!({"mimeType": DECLARED_JSON, "reviewed": true})),
            media_type: DECLARED_JSON,
        },
        FormRow {
            case: "bytes whose caller described other members only",
            path: "described/payload.gif",
            content: json!({"bytes": "BAUGBw=="}),
            described: Some(json!({"owner": "team"})),
            media_type: MEDIA_TYPE_OCTET_STREAM,
        },
    ]
}

/// RULE: the `mimeType` this service maintains for a stored asset file is the media type of
/// the FORM its content is held in — a text body is markdown, an opaque byte body is a
/// binary stream — whatever the file is named and whatever its content parses as; a media
/// type the caller wrote into the file's own metadata document is reported instead, and
/// every operation that serves the document reports the same value.
#[tokio::test]
async fn a_stored_files_media_type_is_the_form_its_content_is_held_in() {
    let router = new_router();
    let space = create_space(&router, "media-type-by-stored-form").await;
    let asset = create_multi_file_asset(&router, &space, "media type by stored form").await;

    for row in rows() {
        let case = row.case;
        let uri = asset_file_uri(&space, &asset, row.path);
        let expected = completed_with(row.described.as_ref(), row.media_type);

        let mut request = json!({"content": row.content.clone()});
        if let Some(described) = &row.described {
            request["metadata"] = described.clone();
        }
        let (status, created) = call(&router, "POST", &uri, Some(request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"], expected,
            "case {case:?}: CreateAssetFile served {:?}, expected {expected:?}",
            created["file"]["metadata"]
        );

        // READ BACK: the stored file reports the document the create served.
        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"], expected,
            "case {case:?}: GetAssetFile served {:?}, expected {expected:?}",
            read["file"]["metadata"]
        );

        // The listing of the asset's files carries the same document for the same file.
        let listed = listed_metadata(&router, &space, &asset, case, row.path).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: ListAssetFiles served {listed:?}, expected {expected:?}"
        );
    }
}

/// RULE (the form is what moves it): a write that leaves the file's content in the OTHER
/// form reports the media type of the form it left, at the same path and with the same
/// described members — unless the caller declared a media type, which is theirs and stays.
#[tokio::test]
async fn a_write_that_changes_the_content_form_moves_the_maintained_media_type() {
    let router = new_router();
    let space = create_space(&router, "media-type-follows-the-form").await;
    let asset = create_multi_file_asset(&router, &space, "media type follows the form").await;

    // Each case writes the file in one form and then rewrites it in the other, at a path
    // whose suffix would name a type of its own either way.
    let cases = [
        (
            "text then bytes",
            "turned/into-bytes.json",
            json!({"text": "{\"first\": true}"}),
            MEDIA_TYPE_MARKDOWN,
            json!({"bytes": "AAECAw=="}),
            MEDIA_TYPE_OCTET_STREAM,
        ),
        (
            "bytes then text",
            "turned/into-text.png",
            json!({"bytes": "AAECAw=="}),
            MEDIA_TYPE_OCTET_STREAM,
            json!({"text": "# now text"}),
            MEDIA_TYPE_MARKDOWN,
        ),
    ];

    for (case, path, first, first_media_type, second, second_media_type) in cases {
        let uri = asset_file_uri(&space, &asset, path);
        let (status, created) = call(&router, "POST", &uri, Some(json!({"content": first}))).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"],
            json!({"mimeType": first_media_type}),
            "case {case:?}: CreateAssetFile served {:?}, expected mimeType {first_media_type:?}",
            created["file"]["metadata"]
        );

        let (status, updated) = call(
            &router,
            "PATCH",
            &uri,
            Some(json!({"content": second.clone()})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateAssetFile, got {status}: {updated}"
        );
        assert_eq!(
            updated["file"]["metadata"],
            json!({"mimeType": second_media_type}),
            "case {case:?}: UpdateAssetFile served {:?}, expected mimeType {second_media_type:?}",
            updated["file"]["metadata"]
        );

        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"],
            json!({"mimeType": second_media_type}),
            "case {case:?}: GetAssetFile served {:?}, expected mimeType {second_media_type:?}",
            read["file"]["metadata"]
        );
    }
}
