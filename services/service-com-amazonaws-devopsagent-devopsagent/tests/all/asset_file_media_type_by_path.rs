// SPDX-License-Identifier: CC0-1.0

//! What the PATH an asset file is stored at does to the media type its served `metadata`
//! reports: nothing.
//!
//! THE RULE (stated as the invariant it implies): the `mimeType` member this service
//! maintains for a stored asset file is the media type of the FORM its content is held in,
//! so the same content stored at any number of different paths — suffixes naming other
//! media types among them — is reported with ONE AND THE SAME media type. The name a file
//! is stored under is part of its path and types nothing; only a media type the caller
//! wrote into the file's own metadata document is reported instead of the maintained one.
//!
//! The suffixes below are written out here rather than read off the service: each names the
//! media type the IANA media-type registry names for it, which is what a file stored under
//! that name must NOT be reported as for being named that way, and they span suffixes the
//! asset plane's other suites store files under (`.md`, `.json`) beside ones they do not
//! (`.txt`, `.html`, `.csv`, `.png`), a suffix the registry names nothing for, and no
//! suffix at all.
//!
//! Every case drives `CreateAssetFile` and the `GetAssetFile` read-back through the same
//! router the emulator serves, so the routes, status codes, protocol envelope and state are
//! all exercised.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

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

/// Create an asset that holds a SET of files, so each case's file can be added to it, and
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

/// One row: a path suffix, and the media type the IANA media-type registry names for it.
struct SuffixRow {
    /// The suffix, without its dot; the empty string for a path that has none.
    suffix: &'static str,
    /// The media type the registry names for that suffix, where it names one.
    named_by_the_registry: Option<&'static str>,
}

/// The suffixes this suite spans, each with the media type the IANA media-type registry
/// names for it. The last two name none: one suffix the registry does not carry, and no
/// suffix at all.
const SUFFIX_ROWS: &[SuffixRow] = &[
    SuffixRow {
        suffix: "md",
        named_by_the_registry: Some("text/markdown"),
    },
    SuffixRow {
        suffix: "json",
        named_by_the_registry: Some("application/json"),
    },
    SuffixRow {
        suffix: "txt",
        named_by_the_registry: Some("text/plain"),
    },
    SuffixRow {
        suffix: "html",
        named_by_the_registry: Some("text/html"),
    },
    SuffixRow {
        suffix: "csv",
        named_by_the_registry: Some("text/csv"),
    },
    SuffixRow {
        suffix: "png",
        named_by_the_registry: Some("image/png"),
    },
    SuffixRow {
        suffix: "not-a-media-type",
        named_by_the_registry: None,
    },
    SuffixRow {
        suffix: "",
        named_by_the_registry: None,
    },
];

/// The path one row's file is stored at, under `prefix`.
fn row_path(prefix: &str, row: &SuffixRow) -> String {
    match row.suffix {
        "" => format!("{prefix}/no-suffix"),
        suffix => format!("{prefix}/file.{suffix}"),
    }
}

/// INVARIANT: for one and the same content, every path reports the same maintained media
/// type — so no suffix moves it, and no file is reported as the type its own name happens
/// to name.
#[tokio::test]
async fn the_path_a_file_is_stored_at_does_not_change_its_reported_media_type() {
    let router = new_router();
    let space = create_space(&router, "the-path-types-nothing").await;
    let asset = create_multi_file_asset(&router, &space, "the path types nothing").await;

    // The rows are discriminating: the registry names several DIFFERENT media types for
    // these suffixes, so anything reading a file's name would have to report them apart.
    let named: std::collections::BTreeSet<&str> = SUFFIX_ROWS
        .iter()
        .filter_map(|row| row.named_by_the_registry)
        .collect();
    assert!(
        named.len() > 1,
        "the suffix catalog names only {named:?}, so it cannot tell a name-typed file apart"
    );

    // The SAME content under both body variants: a body whose text is a JSON document, and
    // the same document as opaque bytes, so neither the content's syntax nor the suffix can
    // be read as the reason two rows agree.
    for (variant, content) in [
        ("text", json!({"text": "{\"not\": \"typed by its name\"}"})),
        ("bytes", json!({"bytes": "eyJub3QiOiAidHlwZWQifQ=="})),
    ] {
        let mut served_by_case: Vec<(String, Value)> = Vec::new();
        for row in SUFFIX_ROWS {
            let path = row_path(variant, row);
            let case = format!("{path} as {variant}");
            let uri = asset_file_uri(&space, &asset, &path);
            let (status, created) = call(
                &router,
                "POST",
                &uri,
                Some(json!({"content": content.clone()})),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
            );

            let (status, read) = call(&router, "GET", &uri, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
            );
            let served = read["file"]["metadata"].clone();
            assert_eq!(
                served, created["file"]["metadata"],
                "case {case:?}: GetAssetFile served {served:?} where the create served {:?}",
                created["file"]["metadata"]
            );
            served_by_case.push((case, served));
        }

        let (first_case, first) = served_by_case
            .first()
            .cloned()
            .expect("at least one suffix row");
        assert!(
            first["mimeType"].is_string(),
            "case {first_case:?}: the served document names no media type: {first:?}"
        );
        for (case, served) in &served_by_case[1..] {
            assert_eq!(
                served, &first,
                "case {case:?}: reports {served:?} where case {first_case:?} reports {first:?} \
                 for the same content"
            );
        }
    }
}

/// RULE (what a path cannot override either): a media type the caller declared in the
/// file's own metadata document is reported for every one of these paths, so the maintained
/// value only ever COMPLETES a document.
#[tokio::test]
async fn a_declared_media_type_is_reported_whatever_the_path_names() {
    let router = new_router();
    let space = create_space(&router, "declared-beats-the-path").await;
    let asset = create_multi_file_asset(&router, &space, "declared beats the path").await;

    // A type the registry names for none of the suffixes below and the service maintains
    // for no stored file, so a row reporting it can only have come from the caller's own
    // document.
    let declared = "application/vnd.sim2real.probe";
    for row in SUFFIX_ROWS {
        let path = row_path("declared", row);
        let case = format!("{path} declared as {declared}");
        let uri = asset_file_uri(&space, &asset, &path);
        let (status, created) = call(
            &router,
            "POST",
            &uri,
            Some(json!({
                "content": {"text": "# content"},
                "metadata": {"mimeType": declared, "reviewed": true},
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"],
            json!({"mimeType": declared, "reviewed": true}),
            "case {case:?}: expected the declared document back, got {:?}",
            created["file"]["metadata"]
        );
    }
}
