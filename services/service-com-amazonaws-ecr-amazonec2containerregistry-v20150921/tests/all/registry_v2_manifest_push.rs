// SPDX-License-Identifier: CC0-1.0

//! The MANIFEST half of a `docker push` on the Docker Registry v2 data plane, end to end over
//! the wire.
//!
//! Every case goes through the router, so it exercises routing, the registry plane's own
//! authentication, the handler, the persisted state and serialization — the same path a
//! container client takes.
//!
//! The RULE asserted over the tables below: **a `PUT /v2/<name>/manifests/<reference>` stores
//! the submitted document as an image of that repository, addressed by the digest the
//! registry computes over the submitted bytes, and answers `201 Created` stating that digest
//! — and what it stored is one image of one repository: the document a `GET` of the same
//! address serves and the image the control plane's own readers report.** A reference written
//! the way content is addressed is a claim about the body, so a body that is not that digest
//! stores nothing; a manifest naming a blob the repository does not hold stores nothing; and
//! a tag this repository does not allow a push to move is not moved. A push to a name this
//! registry holds no repository of creates that repository from the `CREATE_ON_PUSH`
//! repository creation template covering the name, with that template's settings.
//!
//! The rows differ along what the rule generalises over: which schema the manifest is written
//! in, whether the reference is a tag or the document's own digest, how many namespace levels
//! the repository name carries, how many blobs the document references, whether the
//! repository existed before the push, and which leg of the push a refused request attacks.

use std::collections::BTreeMap;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::registry_v2_pull::given_credential;
use crate::wire::{at, call, emulator, given_layer, layer_digest, ok, registry_host_in, REGION};

/// The Docker image manifest schema a `docker push` sends, as `imageManifestMediaType` names
/// it (smithy_query operation=PutImage, member=imageManifestMediaType).
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The OCI image manifest schema, the other document a registry client pushes.
const OCI_MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";

/// The media type a Docker image configuration blob carries.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The media type a Docker filesystem layer carries.
const DOCKER_LAYER_MEDIA_TYPE: &str = "application/vnd.docker.image.rootfs.diff.tar.gzip";

/// The header a registry states the content digest of what it holds in.
const CONTENT_DIGEST_HEADER: &str = "docker-content-digest";

/// What the registry answered one request: the status, its headers, and the bytes it served.
struct Answered {
    status: u16,
    headers: BTreeMap<String, String>,
    bytes: Vec<u8>,
}

impl Answered {
    /// The value of one header, or the empty string when the answer carries none.
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }

    /// The error code the registry's error document states, or the empty string when the
    /// answer is not one.
    fn code(&self) -> String {
        serde_json::from_slice::<Value>(&self.bytes)
            .ok()
            .and_then(|document| {
                document["errors"][0]["code"]
                    .as_str()
                    .map(ToString::to_string)
            })
            .unwrap_or_default()
    }

    /// The body as text, for a failing assertion to name.
    fn body(&self) -> String {
        String::from_utf8_lossy(&self.bytes).to_string()
    }
}

/// One request to the registry endpoint exactly as a container client makes it: the method,
/// the `/v2` path, the registry host, the `docker login` credential and the document it is
/// sending under the media type it declares for it.
async fn registry_call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    credential: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
) -> Answered {
    let mut request = ::http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", registry_host_in(REGION));
    if let Some(credential) = credential {
        request = request.header("authorization", credential);
    }
    if let Some(content_type) = content_type {
        request = request.header("content-type", content_type);
    }
    let request = request
        .body(Bytes::copy_from_slice(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                String::from_utf8_lossy(value.as_bytes()).to_string(),
            )
        })
        .collect();
    let bytes = response.into_body().to_vec();
    Answered {
        status,
        headers,
        bytes,
    }
}

/// An image manifest in `schema` referencing `blobs` — each entry a `(digest, size)` pair —
/// with the first of them as its configuration.
fn manifest_document(schema: &str, blobs: &[(String, usize)]) -> String {
    let mut document = json!({ "schemaVersion": 2, "mediaType": schema });
    if let Some((digest, size)) = blobs.first() {
        document["config"] = json!({
            "mediaType": DOCKER_CONFIG_MEDIA_TYPE,
            "digest": digest,
            "size": size,
        });
    }
    document["layers"] = json!(blobs
        .iter()
        .skip(1)
        .map(|(digest, size)| json!({
            "mediaType": DOCKER_LAYER_MEDIA_TYPE,
            "digest": digest,
            "size": size,
        }))
        .collect::<Vec<Value>>());
    document.to_string()
}

/// Put `count` blobs into `repository` through the documented layer upload sequence, and
/// answer what a manifest references them by.
async fn given_blobs(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    count: usize,
) -> Vec<(String, usize)> {
    let mut blobs = Vec::new();
    for index in 0..count {
        let content = format!("{repository}-blob-{index}").into_bytes();
        let digest = given_layer(router, case, repository, &content).await;
        blobs.push((digest, content.len()));
    }
    blobs
}

/// One row of the manifest push table.
struct Row {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The repository the push addresses, created before the push.
    repository: &'static str,
    /// The schema the manifest is written in.
    schema: &'static str,
    /// How many blobs the manifest references, the first of them its configuration.
    blobs: usize,
    /// The tag the push addresses the manifest by; `None` addresses it by its own digest.
    tag: Option<&'static str>,
}

/// A manifest pushed through the registry endpoint is an image of its repository: the push is
/// answered the digest the registry computed, and a pull and the control plane's own readers
/// then report that very document.
#[tokio::test]
async fn a_manifest_put_stores_the_image_every_reader_of_the_repository_reports() {
    let router = emulator();
    let credential = given_credential(&router).await;

    let rows = [
        Row {
            case: "a docker manifest under a tag",
            repository: "mp-docker",
            schema: DOCKER_V2_MANIFEST,
            blobs: 2,
            tag: Some("v1"),
        },
        Row {
            case: "an oci manifest under a tag, in a nested namespace",
            repository: "team/platform/mp-oci",
            schema: OCI_MANIFEST,
            blobs: 3,
            tag: Some("1.2.3"),
        },
        Row {
            case: "a manifest addressed by its own digest",
            repository: "mp-by-digest",
            schema: DOCKER_V2_MANIFEST,
            blobs: 2,
            tag: None,
        },
        Row {
            case: "a manifest referencing no blob at all",
            repository: "mp-no-blobs",
            schema: OCI_MANIFEST,
            blobs: 0,
            tag: Some("empty"),
        },
    ];

    for row in &rows {
        let case = row.case;
        ok(
            &router,
            case,
            "CreateRepository",
            &json!({"repositoryName": row.repository}),
        )
        .await;
        let blobs = given_blobs(&router, case, row.repository, row.blobs).await;
        let manifest = manifest_document(row.schema, &blobs);
        // The digest computed here, over the bytes the push sends, is what the registry must
        // address the stored manifest by.
        let digest = layer_digest(manifest.as_bytes());
        let reference = row.tag.map_or_else(|| digest.clone(), ToString::to_string);

        let pushed = registry_call(
            &router,
            "PUT",
            &format!("/v2/{}/manifests/{reference}", row.repository),
            Some(&credential),
            Some(row.schema),
            manifest.as_bytes(),
        )
        .await;
        assert_eq!(
            pushed.status,
            201,
            "case {case:?}: the manifest push must create the image, got {} with {:?}",
            pushed.status,
            pushed.body()
        );
        assert_eq!(
            pushed.header(CONTENT_DIGEST_HEADER),
            digest,
            "case {case:?}: the push must state the digest of the document it was sent, got {:?}",
            pushed.header(CONTENT_DIGEST_HEADER)
        );
        assert_eq!(
            pushed.header("location"),
            format!("/v2/{}/manifests/{digest}", row.repository),
            "case {case:?}: the push must name the stored manifest's own address, got {:?}",
            pushed.header("location")
        );

        // The pull plane serves exactly the document that was pushed, at the reference it was
        // pushed under.
        let pulled = registry_call(
            &router,
            "GET",
            &format!("/v2/{}/manifests/{reference}", row.repository),
            Some(&credential),
            None,
            &[],
        )
        .await;
        assert_eq!(
            (pulled.status, pulled.body()),
            (200, manifest.clone()),
            "case {case:?}: a pull must serve the pushed document, got {} with {:?}",
            pulled.status,
            pulled.body()
        );
        assert_eq!(
            pulled.header("content-type"),
            row.schema,
            "case {case:?}: the pull must serve it under the schema it was pushed as, got {:?}",
            pulled.header("content-type")
        );

        // And the control plane reports the very same image.
        let read = call(
            &router,
            "BatchGetImage",
            &json!({
                "repositoryName": row.repository,
                "imageIds": [{"imageDigest": digest}],
            }),
        )
        .await;
        assert_eq!(
            at(&read.body, "/images/0/imageManifest"),
            json!(manifest),
            "case {case:?}: BatchGetImage must report the pushed manifest, got {}",
            read.body
        );
        let described = ok(
            &router,
            case,
            "DescribeImages",
            &json!({
                "repositoryName": row.repository,
                "imageIds": [{"imageDigest": digest}],
            }),
        )
        .await;
        assert_eq!(
            at(&described, "/imageDetails/0/imageTags"),
            row.tag.map_or(Value::Null, |tag| json!([tag])),
            "case {case:?}: the stored image must carry the tag the push addressed it by, got \
             {described}"
        );
    }
}

/// One request a manifest push must refuse: what it sends and the answer the registry API
/// states for that condition.
struct Refused {
    case: &'static str,
    path: String,
    body: String,
    authorized: bool,
    status: u16,
    code: &'static str,
}

/// A push the registry will not take stores nothing, in that API's own envelope.
#[tokio::test]
async fn a_refused_manifest_push_stores_nothing() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "mp-refusals";
    ok(
        &router,
        "refusals",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let blobs = given_blobs(&router, "refusals", repository, 2).await;
    let manifest = manifest_document(DOCKER_V2_MANIFEST, &blobs);
    let digest = layer_digest(manifest.as_bytes());
    let elsewhere = manifest_document(
        DOCKER_V2_MANIFEST,
        &[(
            "sha256:0000000000000000000000000000000000000000000000000000000000000000".to_string(),
            12,
        )],
    );

    let rows = [
        Refused {
            case: "a manifest naming a blob the repository does not hold",
            path: format!("/v2/{repository}/manifests/stray"),
            body: elsewhere.clone(),
            authorized: true,
            status: 404,
            code: "MANIFEST_BLOB_UNKNOWN",
        },
        Refused {
            case: "a by-digest reference that is not the digest of the body",
            path: format!(
                "/v2/{repository}/manifests/\
                 sha256:1111111111111111111111111111111111111111111111111111111111111111"
            ),
            body: manifest.clone(),
            authorized: true,
            status: 400,
            code: "DIGEST_INVALID",
        },
        Refused {
            case: "an empty body, which is no manifest at all",
            path: format!("/v2/{repository}/manifests/empty"),
            body: String::new(),
            authorized: true,
            status: 400,
            code: "MANIFEST_INVALID",
        },
        Refused {
            case: "a push to a repository no template covers",
            path: "/v2/mp-no-such-repository/manifests/v1".to_string(),
            body: manifest.clone(),
            authorized: true,
            status: 404,
            code: "NAME_UNKNOWN",
        },
        Refused {
            case: "a push presenting no credential this registry minted",
            path: format!("/v2/{repository}/manifests/v1"),
            body: manifest.clone(),
            authorized: false,
            status: 401,
            code: "UNAUTHORIZED",
        },
    ];

    for row in &rows {
        let case = row.case;
        let refused = registry_call(
            &router,
            "PUT",
            &row.path,
            row.authorized.then_some(credential.as_str()),
            Some(DOCKER_V2_MANIFEST),
            row.body.as_bytes(),
        )
        .await;
        assert_eq!(
            refused.status, row.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            row.status,
            refused.status,
            refused.body()
        );
        assert_eq!(
            refused.code(),
            row.code,
            "case {case:?}: expected the code {}, got {:?}",
            row.code,
            refused.body()
        );
    }

    // None of the refusals above put an image in the repository, and the push the registry
    // does take still lands afterwards.
    let listed = ok(
        &router,
        "refusals",
        "ListImages",
        &json!({"repositoryName": repository}),
    )
    .await;
    assert_eq!(
        at(&listed, "/imageIds"),
        json!([]),
        "the refused pushes must have stored no image, got {listed}"
    );
    let pushed = registry_call(
        &router,
        "PUT",
        &format!("/v2/{repository}/manifests/v1"),
        Some(&credential),
        Some(DOCKER_V2_MANIFEST),
        manifest.as_bytes(),
    )
    .await;
    assert_eq!(
        (pushed.status, pushed.header(CONTENT_DIGEST_HEADER)),
        (201, digest.as_str()),
        "the well-formed push must still land, got {} with {:?}",
        pushed.status,
        pushed.body()
    );
}

/// A tag an `IMMUTABLE` repository holds for an image the ACCOUNT pushed is not moved by a
/// later push, and the refusal leaves the tag where it was.
#[tokio::test]
async fn a_manifest_push_does_not_move_a_tag_the_repository_protects() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "mp-immutable";
    ok(
        &router,
        "immutable",
        "CreateRepository",
        &json!({"repositoryName": repository, "imageTagMutability": "IMMUTABLE"}),
    )
    .await;
    let blobs = given_blobs(&router, "immutable", repository, 3).await;
    let first = manifest_document(DOCKER_V2_MANIFEST, &blobs[..2]);
    let rival = manifest_document(DOCKER_V2_MANIFEST, &blobs);
    let first_digest = layer_digest(first.as_bytes());

    for (case, document, status) in [
        ("the account's own push of the tag", &first, 201u16),
        ("a push aimed at the tag it published", &rival, 400),
        // The SAME content under that tag is the content the tag already addresses, so it is
        // not a move at all.
        ("the same content pushed again", &first, 201),
    ] {
        let pushed = registry_call(
            &router,
            "PUT",
            &format!("/v2/{repository}/manifests/release"),
            Some(&credential),
            Some(DOCKER_V2_MANIFEST),
            document.as_bytes(),
        )
        .await;
        assert_eq!(
            pushed.status, status,
            "case {case:?}: expected HTTP {status}, got {} with {:?}",
            pushed.status,
            pushed.body()
        );
    }

    let read = call(
        &router,
        "BatchGetImage",
        &json!({"repositoryName": repository, "imageIds": [{"imageTag": "release"}]}),
    )
    .await;
    assert_eq!(
        at(&read.body, "/images/0/imageId/imageDigest"),
        json!(first_digest),
        "the protected tag must still address the image it was published for, got {}",
        read.body
    );
}

/// A push to a name this registry holds no repository of creates that repository from the
/// `CREATE_ON_PUSH` repository creation template covering the name — on the manifest that
/// completes the push as much as on the blob upload that opens one — and the created
/// repository carries that template's settings.
#[tokio::test]
async fn a_manifest_push_under_a_create_on_push_template_creates_its_repository() {
    let router = emulator();
    let credential = given_credential(&router).await;
    ok(
        &router,
        "template",
        "CreateRepositoryCreationTemplate",
        &json!({
            "prefix": "mp-templated",
            "appliedFor": ["CREATE_ON_PUSH"],
            "imageTagMutability": "IMMUTABLE_WITH_EXCLUSION",
            "imageTagMutabilityExclusionFilters": [
                {"filterType": "WILDCARD", "filter": "snap-*"}
            ],
            "resourceTags": [{"Key": "owner", "Value": "platform"}],
        }),
    )
    .await;

    // A manifest referencing no blob: the push begins AND ends with this request, so the
    // repository is created by the manifest itself.
    let manifest = manifest_document(OCI_MANIFEST, &[]);
    let digest = layer_digest(manifest.as_bytes());
    let repository = "mp-templated/app";
    let pushed = registry_call(
        &router,
        "PUT",
        &format!("/v2/{repository}/manifests/v1"),
        Some(&credential),
        Some(OCI_MANIFEST),
        manifest.as_bytes(),
    )
    .await;
    assert_eq!(
        (pushed.status, pushed.header(CONTENT_DIGEST_HEADER)),
        (201, digest.as_str()),
        "the push under a create-on-push prefix must be taken, got {} with {:?}",
        pushed.status,
        pushed.body()
    );

    let described = ok(
        &router,
        "templated",
        "DescribeRepositories",
        &json!({"repositoryNames": [repository]}),
    )
    .await;
    assert_eq!(
        at(&described, "/repositories/0/imageTagMutability"),
        json!("IMMUTABLE_WITH_EXCLUSION"),
        "the created repository must carry the template's tag mutability, got {described}"
    );
    assert_eq!(
        at(&described, "/repositories/0/imageTagMutabilityExclusionFilters"),
        json!([{"filterType": "WILDCARD", "filter": "snap-*"}]),
        "the created repository must carry the template's exclusion filters, got {described}"
    );
    let read = call(
        &router,
        "BatchGetImage",
        &json!({"repositoryName": repository, "imageIds": [{"imageTag": "v1"}]}),
    )
    .await;
    assert_eq!(
        at(&read.body, "/images/0/imageManifest"),
        json!(manifest),
        "the created repository must hold the image the push stored, got {}",
        read.body
    );
}
