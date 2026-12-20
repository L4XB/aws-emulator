// SPDX-License-Identifier: CC0-1.0

//! The sentences three CodeArtifact refusals state, over the wire — each one the only place
//! its answer carries the value a client has to act on.
//!
//! Every case drives real `restJson1` requests through the `MultiServiceRouter` the
//! production emulator serves with, so what is asserted here is the status, the error code
//! and the `message` a client reads.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one example:
//!
//! 1. A read PINNED to a package-version revision other than the one the version is at is
//!    refused `ConflictException` (409), and the refusal reports BOTH revision tokens in
//!    their own labelled slots — the one the request sent and the one the version is
//!    actually at — because re-pinning to the current revision is the whole remedy.
//! 2. A repository write naming more direct upstreams than one repository may have is
//!    refused `ServiceQuotaExceededException` (402) naming the repository, the number of
//!    upstreams the request carried and the limit itself; `CreateRepository` and
//!    `UpdateRepository` state the one sentence, and the limit itself is accepted.
//! 3. Publishing an asset NAME an unfinished version already holds, with other bytes, is
//!    refused `ConflictException` (409) naming the asset in quotes and the format and whole
//!    `<namespace>/<package>/<version>` coordinate of the version that holds it.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codeartifact_codeartifactcontrolplaneservice::state::MAX_UPSTREAMS_PER_REPOSITORY;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{auth_for, call, create_domain, emulator, Answer, REGION};
use crate::package_version_publish::{binary_content, publish, Publish};

/// The domain every case below lives in, and the repository the publishes land in.
const DOMAIN: &str = "refusal-sentences";
const REPOSITORY: &str = "sentence-repo";

/// The namespace every generic coordinate here carries.
const NAMESPACE: &str = "sim";

/// RULE 1: the sentence a read pinned to a revision the version is not at is refused with —
/// the fixed text as CodeArtifact words it, with the revision the request sent and the one
/// the version is at in their own labelled slots.
fn not_latest_revision(requested: &str, current: &str) -> String {
    format!(
        "Requested versionRevision is not the latest versionRevision in package. \
         versionRevision = '{requested}', packageVersionRevision = '{current}'."
    )
}

/// RULE 2: the sentence a repository write naming too many direct upstreams is refused with —
/// fixed text apart from the repository, the count the request carried and the limit.
fn direct_upstream_quota(repository: &str, requested: usize) -> String {
    format!(
        "Failed to create/update repository '{repository}' with a list of {requested} upstreams. \
         Cannot exceed limit of {MAX_UPSTREAMS_PER_REPOSITORY} direct upstreams per repository."
    )
}

/// A router holding [`DOMAIN`]/[`REPOSITORY`].
async fn emulator_with_repository() -> MultiServiceRouter {
    let router = emulator();
    let created = create_domain(&router, DOMAIN, None).await;
    assert_eq!(created.status, 200, "CreateDomain failed: {created:?}");
    let created = create_repository(&router, DOMAIN, REPOSITORY, None, &[]).await;
    assert_eq!(created.status, 200, "CreateRepository failed: {created:?}");
    router
}

/// The publish of one version into [`DOMAIN`]/[`REPOSITORY`].
fn publication(package: &str, version: &str, asset: &str, content: Vec<u8>) -> Publish {
    Publish {
        domain: DOMAIN.to_string(),
        repository: REPOSITORY.to_string(),
        ..Publish::new(package, version, asset, content).namespace(NAMESPACE)
    }
}

/// `PublishPackageVersion`, asserted to succeed, answering the revision it stored.
async fn given_published(router: &MultiServiceRouter, request: &Publish, case: &str) -> String {
    let answer = publish(router, request).await;
    assert_eq!(
        (answer.status, answer.code()),
        (200, String::new()),
        "case {case:?}: the publish must succeed, got {answer:?}"
    );
    answer.body["versionRevision"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no versionRevision in {answer:?}"))
        .to_string()
}

/// `GetPackageVersionAsset`, optionally pinned to `revision`.
///
/// The asset is a streaming `httpPayload` blob, so the shared JSON `call` cannot express the
/// answer: the response is kept as its status, its `x-amzn-errortype` and its raw body,
/// parsed as the modelled error shape when it is one.
async fn download(router: &MultiServiceRouter, request: &Publish, revision: Option<&str>) -> Answer {
    let mut uri = format!(
        "/v1/package/version/asset?domain={}&repository={}&format={}&package={}&version={}\
         &asset={}",
        request.domain,
        request.repository,
        request.format,
        request.package,
        request.version,
        request.asset_name
    );
    if let Some(namespace) = &request.namespace {
        uri.push_str(&format!("&namespace={namespace}"));
    }
    if let Some(revision) = revision {
        // A revision is base64, so it can carry `+`, `/` and `=` — characters a query value
        // has to carry encoded.
        uri.push_str(&format!(
            "&revision={}",
            percent_encoding::utf8_percent_encode(revision, percent_encoding::NON_ALPHANUMERIC)
        ));
    }
    let built = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("codeartifact.{REGION}.amazonaws.com"))
        .header("authorization", auth_for(REGION))
        .body(bytes::Bytes::new())
        .expect("build request");
    crate::harness::send(router, built).await
}

// ---------------------------------------------------------------------------
// RULE 1: a pinned read reports the two revisions.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_read_pinned_to_another_revision_reports_both_tokens() {
    let router = emulator_with_repository().await;

    // Two versions, each at its own revision, so a row can pin "a real token for other
    // content" as well as tokens nothing minted.
    let first = publication("pinned-kit", "2.4.0", "first.txt", b"the first asset".to_vec());
    let first_revision = given_published(&router, &first, "2.4.0").await;
    let second = publication("pinned-kit", "3.1.0", "first.txt", binary_content(96, 7));
    let second_revision = given_published(&router, &second, "3.1.0").await;

    // The version's OWN current revision is the one precondition it meets.
    for (case, request, revision) in [
        ("2.4.0", &first, &first_revision),
        ("3.1.0", &second, &second_revision),
    ] {
        let answer = download(&router, request, Some(revision)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the current revision must download, got {answer:?}"
        );
    }

    // Rows differ along where the wrong token comes from: the other version's revision (a
    // real token, for other content), a token nothing minted, one carrying the base64 sigils
    // a revision is spelled with, and the current revision with a character dropped.
    let wrong: Vec<(&str, String)> = vec![
        ("the other version's revision", second_revision.clone()),
        ("an opaque token", "r1".to_string()),
        ("a base64-shaped token", "AA+B/C==".to_string()),
        (
            "the current revision with one character dropped",
            first_revision[..first_revision.len() - 1].to_string(),
        ),
    ];
    for (case, sent) in &wrong {
        let answer = download(&router, &first, Some(sent)).await;
        assert_eq!(
            (answer.status, answer.code(), answer.message()),
            (
                409,
                "ConflictException".to_string(),
                not_latest_revision(sent, &first_revision)
            ),
            "case {case:?}: expected the pinned-revision refusal, got {answer:?}"
        );
        // The two tokens are reported in their own slots, the request's first and the
        // version's second, so a client can parse the current one back out and re-pin.
        let message = answer.message();
        assert!(
            message.contains(&format!("versionRevision = '{sent}'"))
                && message.contains(&format!("packageVersionRevision = '{first_revision}'")),
            "case {case:?}: expected both labelled slots, got {message:?}"
        );
    }

    // The same refusal holds for a version in another status: a status move relabels the
    // version and leaves its content — and therefore its revision — alone.
    let moved = call(
        &router,
        "POST",
        &format!(
            "/v1/package/versions/update_status?domain={DOMAIN}&repository={REPOSITORY}\
             &format=generic&namespace={NAMESPACE}&package=pinned-kit"
        ),
        Some(serde_json::json!({ "versions": ["2.4.0"], "targetStatus": "Unlisted" })),
    )
    .await;
    assert_eq!(
        moved.status, 200,
        "the status move must succeed, got {moved:?}"
    );
    let answer = download(&router, &first, Some(&second_revision)).await;
    assert_eq!(
        (answer.status, answer.code(), answer.message()),
        (
            409,
            "ConflictException".to_string(),
            not_latest_revision(&second_revision, &first_revision)
        ),
        "an Unlisted version states the same refusal, got {answer:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE 2: the direct-upstream quota sentence.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn too_many_direct_upstreams_names_the_repository_the_count_and_the_limit() {
    let router = emulator_with_repository().await;

    // Enough repositories to be named as upstreams past the limit, each held by the domain
    // so nothing but the COUNT can refuse the write.
    let names: Vec<String> = (0..MAX_UPSTREAMS_PER_REPOSITORY + 3)
        .map(|index| format!("upstream-{index}"))
        .collect();
    for name in &names {
        let created = create_repository(&router, DOMAIN, name, None, &[]).await;
        assert_eq!(
            created.status, 200,
            "CreateRepository {name:?} must succeed, got {created:?}"
        );
    }
    let upstream_refs: Vec<&str> = names.iter().map(String::as_str).collect();

    // Rows differ along how many upstreams the request names — the limit itself, which is
    // accepted, and counts past it, which are not — and along which write names them.
    for count in [
        MAX_UPSTREAMS_PER_REPOSITORY,
        MAX_UPSTREAMS_PER_REPOSITORY + 1,
        MAX_UPSTREAMS_PER_REPOSITORY + 3,
    ] {
        let named = &upstream_refs[..count];
        let accepted = count <= MAX_UPSTREAMS_PER_REPOSITORY;

        for operation in ["CreateRepository", "UpdateRepository"] {
            let case = format!("{operation} with {count} upstreams");
            let repository = format!("quota-{operation}-{count}").to_lowercase();
            let answer = match operation {
                "CreateRepository" => create_repository(&router, DOMAIN, &repository, None, named).await,
                _ => {
                    let created = create_repository(&router, DOMAIN, &repository, None, &[]).await;
                    assert_eq!(
                        created.status, 200,
                        "case {case:?}: the repository to update must exist, got {created:?}"
                    );
                    call(
                        &router,
                        "PUT",
                        &format!("/v1/repository?domain={DOMAIN}&repository={repository}"),
                        Some(serde_json::json!({
                            "upstreams": named
                                .iter()
                                .map(|name| serde_json::json!({ "repositoryName": name }))
                                .collect::<Vec<Value>>()
                        })),
                    )
                    .await
                }
            };

            if accepted {
                assert_eq!(
                    (answer.status, answer.code()),
                    (200, String::new()),
                    "case {case:?}: the limit itself must be accepted, got {answer:?}"
                );
                continue;
            }
            assert_eq!(
                (answer.status, answer.code(), answer.message()),
                (
                    402,
                    "ServiceQuotaExceededException".to_string(),
                    direct_upstream_quota(&repository, count)
                ),
                "case {case:?}: expected the direct-upstream quota refusal, got {answer:?}"
            );
            assert!(
                answer.message().contains(&MAX_UPSTREAMS_PER_REPOSITORY.to_string()),
                "case {case:?}: the sentence must name the limit, got {:?}",
                answer.message()
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 3: an asset name an unfinished version already holds.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn republishing_an_asset_name_with_other_bytes_names_the_asset_and_the_coordinate() {
    let router = emulator_with_repository().await;

    // Rows differ along the asset name, the package and version the coordinate is built
    // from, and the namespace — every variable part of the sentence.
    let rows: [(&str, &str, &str, &str, &str); 3] = [
        ("a binary payload", "sim", "bundle-one", "1.2.3", "payload.bin"),
        ("a dotted asset name", "team-core", "bundle.two", "0.0.1-rc.1", "my.notes.txt"),
        ("a date-shaped version", "sim", "bundle-three", "20240101", "data_v2.bin"),
    ];

    for (case, namespace, package, version, asset) in rows {
        let open = Publish {
            domain: DOMAIN.to_string(),
            repository: REPOSITORY.to_string(),
            ..Publish::new(package, version, asset, binary_content(48, 3)).namespace(namespace)
        }
        .unfinished(true);
        let first = publish(&router, &open).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first publish must open the version, got {first:?}"
        );

        // The same name carrying OTHER bytes would rewrite an asset the version already
        // holds, so it is the modelled conflict — naming the asset and the coordinate of the
        // version that holds it.
        let other_bytes = Publish {
            content: binary_content(64, 9),
            ..open.clone()
        };
        let refused = publish(&router, &other_bytes).await;
        assert_eq!(
            (refused.status, refused.code(), refused.message()),
            (
                409,
                "ConflictException".to_string(),
                format!(
                    "Asset '{asset}' already exists for generic package \
                     '{namespace}/{package}/{version}'"
                )
            ),
            "case {case:?}: expected the duplicate-asset refusal, got {refused:?}"
        );

        // The SAME bytes under that name changed nothing, so repeating the publish is
        // accepted — the conflict is about rewriting content, not about the name.
        let again = publish(&router, &open).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: the identical publish must be accepted, got {again:?}"
        );
    }
}
