// SPDX-License-Identifier: CC0-1.0

//! How every paginated listing of this service refuses a `nextToken` it cannot resolve.
//!
//! A pagination token is opaque: the model bounds its length and character class
//! (`smithy_query(query="shape", shape="PaginationToken")` — @length 1..2000, @pattern
//! `^\S+$`), so a token inside those bounds reaches the handler and is refused there, by the
//! only party that can tell whether the token names a place in THIS listing's order.
//!
//! The rule asserted here: that refusal is a `400 ValidationException` whose message is ONE
//! fixed sentence with no variable part — it names no member and echoes no token back. It is
//! one sentence for every listing, so a paginating client reads the same answer whichever
//! operation it was resuming, and a token minted by one listing is not quietly resolved by
//! another.
//!
//! The rows span the class rather than one operation: they differ along the operation, its
//! method, the scope the token would have to name (an account-wide listing, a domain's, a
//! repository's, a package's, a package group's) and the FORM of the token — one this service
//! never minted, and one it really did mint for a DIFFERENT listing.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

// The HTTP harness every suite shares, and the publish helpers from the suite that owns
// them — a package-scoped listing resolves its coordinate before it reads the token, so a
// row addressing one needs a published version to exist.
use crate::harness::{call, create_domain, Answer};
use crate::package_version_publish::{
    emulator_with_repository, publish, Publish, DOMAIN, NAMESPACE, REPOSITORY,
};

/// The status and error code every row here must answer.
const INVALID: (u16, &str) = (400, "ValidationException");

/// The whole message every row must carry: fixed text, no variable part.
const UNRESOLVABLE_TOKEN: &str = "Error de-serializing the token.";

/// A value inside `PaginationToken`'s bounds that this service never minted.
const UNMINTED: &str = "not-a-token-this-service-minted";

/// Assert one refused listing, naming the case and the actual answer on every failure.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.code(), answer.message()),
        (
            INVALID.0,
            INVALID.1.to_string(),
            UNRESOLVABLE_TOKEN.to_string()
        ),
        "case {case:?}: expected {INVALID:?} with {UNRESOLVABLE_TOKEN:?}, got {answer:?}"
    );
}

/// The package version the package-scoped rows address, published into the repository
/// [`emulator_with_repository`] sets up.
const PACKAGE: &str = "left-pad";
const VERSION: &str = "1.0.0";

/// A router holding the domain, repository, package group and published version every row's
/// listing is addressed at, so a refusal is the token's and not a missing resource's.
async fn given_a_populated_domain() -> MultiServiceRouter {
    let router = emulator_with_repository().await;
    let published = publish(
        &router,
        &Publish::new(PACKAGE, VERSION, "left-pad.tgz", b"left-pad".to_vec()),
    )
    .await;
    assert_eq!(
        published.status, 200,
        "setup: the version must be published, got {published:?}"
    );
    let group = call(
        &router,
        "POST",
        &format!("/v1/package-group?domain={DOMAIN}"),
        Some(json!({ "packageGroup": "/npm/*" })),
    )
    .await;
    assert_eq!(
        group.status, 200,
        "setup: the package group must be created, got {group:?}"
    );
    router
}

#[tokio::test]
async fn an_unresolvable_pagination_token_is_refused_in_one_fixed_sentence() {
    let router = given_a_populated_domain().await;
    let domain = DOMAIN;

    let group = "package-group=%2Fnpm%2F*";
    let coordinate = format!(
        "domain={domain}&repository={REPOSITORY}&format=generic&namespace={NAMESPACE}\
         &package={PACKAGE}"
    );
    // `ListDomains` binds neither member to the URI (`smithy_query(query="operation")`), so
    // its token travels in the body; every other listing carries it as `next-token`.
    let by_body = call(
        &router,
        "POST",
        "/v1/domains",
        Some(json!({ "nextToken": UNMINTED })),
    )
    .await;
    assert_refused("ListDomains", &by_body);

    let rows: Vec<(&str, &str, String)> = vec![
        (
            "ListRepositories",
            "POST",
            format!("/v1/repositories?next-token={UNMINTED}"),
        ),
        (
            "ListRepositoriesInDomain",
            "POST",
            format!("/v1/domain/repositories?domain={domain}&next-token={UNMINTED}"),
        ),
        (
            "ListPackages",
            "POST",
            format!(
                "/v1/packages?domain={domain}&repository={REPOSITORY}&next-token={UNMINTED}"
            ),
        ),
        (
            "ListPackageVersions",
            "POST",
            format!("/v1/package/versions?{coordinate}&next-token={UNMINTED}"),
        ),
        (
            "ListPackageVersionAssets",
            "POST",
            format!(
                "/v1/package/version/assets?{coordinate}&version={VERSION}\
                 &next-token={UNMINTED}"
            ),
        ),
        (
            "ListPackageGroups",
            "POST",
            format!("/v1/package-groups?domain={domain}&next-token={UNMINTED}"),
        ),
        (
            "ListSubPackageGroups",
            "POST",
            format!("/v1/package-groups/sub-groups?domain={domain}&{group}&next-token={UNMINTED}"),
        ),
        (
            "ListAssociatedPackages",
            "GET",
            format!(
                "/v1/list-associated-packages?domain={domain}&{group}&next-token={UNMINTED}"
            ),
        ),
        (
            "ListAllowedRepositoriesForGroup",
            "GET",
            format!(
                "/v1/package-group-allowed-repositories?domain={domain}&{group}\
                 &originRestrictionType=EXTERNAL_UPSTREAM&next-token={UNMINTED}"
            ),
        ),
    ];

    for (label, method, uri) in &rows {
        let body = (*method == "POST").then(|| json!({}));
        let answer = call(&router, method, uri, body).await;
        assert_refused(label, &answer);
    }
}

#[tokio::test]
async fn a_token_minted_by_another_listing_is_refused_the_same_way() {
    let router = given_a_populated_domain().await;
    let domain = DOMAIN;
    // A second domain, so the account-wide domain listing has a page to end and a token to
    // mint.
    assert_eq!(
        create_domain(&router, "token-scopes-two", None).await.status,
        200,
        "setup: a second domain must be created"
    );

    let page = call(
        &router,
        "POST",
        "/v1/domains",
        Some(json!({ "maxResults": 1 })),
    )
    .await;
    assert_eq!(
        page.status, 200,
        "setup: the first page must be served, got {page:?}"
    );
    let minted = page.body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the first page must carry a nextToken, got {page:?}"))
        .to_string();

    // The same token, presented to listings that did not mint it: each refuses it in the one
    // sentence, and none of them resolves it as a place in its own order.
    for (label, method, uri) in [
        (
            "ListRepositories",
            "POST",
            format!("/v1/repositories?next-token={minted}"),
        ),
        (
            "ListRepositoriesInDomain",
            "POST",
            format!("/v1/domain/repositories?domain={domain}&next-token={minted}"),
        ),
        (
            "ListPackageGroups",
            "POST",
            format!("/v1/package-groups?domain={domain}&next-token={minted}"),
        ),
    ] {
        let answer = call(&router, method, &uri, Some(json!({}))).await;
        assert_refused(label, &answer);
    }

    // And the listing that DID mint it still resolves it: the refusal is about the token's
    // scope, not about tokens.
    let resumed = call(
        &router,
        "POST",
        "/v1/domains",
        Some(json!({ "maxResults": 1, "nextToken": minted })),
    )
    .await;
    assert_eq!(
        resumed.status, 200,
        "the minting listing resumes from its own token, got {resumed:?}"
    );
}
