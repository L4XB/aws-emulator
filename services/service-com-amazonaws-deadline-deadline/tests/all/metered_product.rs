// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the METERED-PRODUCT slice of AWS Deadline Cloud:
//! `PutMeteredProduct`, `ListMeteredProducts` and `DeleteMeteredProduct`.
//!
//! The rules under test:
//!
//! * the products a licence endpoint meters are a SUBSET of the catalog this service publishes
//!   (`ListAvailableMeteredProducts`), so a put whose `productId` names a published row binds
//!   that product to that endpoint and a put whose `productId` names none is refused as a
//!   problem of the REQUEST — the envelope every such refusal of this service carries, quoting
//!   the id it was given — rather than stored;
//! * a metered product hangs off ONE licence endpoint, so every call about one first resolves
//!   that endpoint: a licence endpoint this account does not hold is the same 404, and one
//!   endpoint's products are reported for that endpoint alone;
//! * what a read reports for a metered product is the CATALOG's row for it — the product id,
//!   the family, the vendor and the licence port — never a value stored per endpoint;
//! * `PutMeteredProduct` is `@idempotent`: metering a product the endpoint already meters
//!   changes nothing and answers the same empty success;
//! * `DeleteMeteredProduct` takes the binding away, after which the product is in no listing
//!   and a second delete naming it is a 404;
//! * the listing pages over one endpoint's products with `maxResults`/`nextToken`, in the
//!   catalog's published order, and a token that names no row of it is a 400
//!   `ValidationException`.
//!
//! Every value a row names is stated BY VALUE rather than read out of the crate's own catalog,
//! so this suite disagrees with a wrong row instead of repeating it.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! these tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};

/// Collection path of the license-endpoint resource, from
/// `smithy_query(query="operation", operation="CreateLicenseEndpoint")`.
const ENDPOINTS_PATH: &str = "/2023-10-12/license-endpoints";

/// The sub-collection one endpoint's metered products are addressed under, from
/// `smithy_query(query="operation", operation="ListMeteredProducts")`:
/// `/2023-10-12/license-endpoints/{licenseEndpointId}/metered-products`.
fn products_path(license_endpoint_id: &str) -> String {
    format!("{ENDPOINTS_PATH}/{license_endpoint_id}/metered-products")
}

/// The path ONE metered product of one endpoint is addressed at, from
/// `smithy_query(query="operation", operation="PutMeteredProduct")` — the same path
/// `DeleteMeteredProduct` takes.
fn product_path(license_endpoint_id: &str, product_id: &str) -> String {
    format!("{}/{product_id}", products_path(license_endpoint_id))
}

/// The wire error codes this slice answers, as the model declares them.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const VALIDATION: &str = "ValidationException";

/// The resource types a refusal of this slice reports, each spelled as the API path spells it.
const LICENSE_ENDPOINT_TYPE: &str = "license-endpoint";
const METERED_PRODUCT_TYPE: &str = "metered-product";

/// The prefix every published `family` carries: a family is the application name under it, not
/// the bare application name.
const FAMILY_PREFIX: &str = "product-";

/// Published rows this suite meters, as `(productId, vendor, port)`, stated BY VALUE.
///
/// Source: the applications, releases and licence-server ports AWS Deadline Cloud publishes for
/// usage-based licensing — the same catalog `list_available_metered_products` states row by row.
/// The set spans what the rule generalises over: five vendors, a release numbered as a plain
/// number, as a `<major>.<minor>` number and as a year, two applications one vendor publishes
/// side by side on two ports, and a publication order that is not the alphabetical order of the
/// product ids.
const PUBLISHED: &[(&str, &str, i64)] = &[
    ("nuke-16", "foundry", 6101),
    ("maya-2024", "autodesk", 2702),
    ("arnold-7.3", "autodesk", 2701),
    ("houdini-21.0", "sidefx", 1715),
    ("karma-21.0", "sidefx", 1716),
    ("3dsmax-2025", "autodesk", 2704),
    ("cinema4d-2027", "maxon", 7057),
    ("vray-7", "chaos", 30304),
];

/// The published order of [`PUBLISHED`]'s rows inside the whole catalog, which is the order a
/// listing of one endpoint's products reports them in: the families run in publication order
/// (nuke, maya, arnold, houdini, karma, mantra, 3dsmax, redshift, cinema4d, redgiant, vray) and
/// each family's releases oldest first.
const PUBLISHED_ORDER: &[&str] = &[
    "nuke-16",
    "maya-2024",
    "arnold-7.3",
    "houdini-21.0",
    "karma-21.0",
    "3dsmax-2025",
    "cinema4d-2027",
    "vray-7",
];

/// Product ids the catalog publishes no row for, each matching the modelled
/// `MeteredProductId` pattern `^[0-9a-z]{1,32}-[.0-9a-z]{1,32}$`, so only the catalog can
/// refuse them: an application this service meters nothing of, and a RELEASE of a published
/// application that it does not meter.
const UNPUBLISHED: &[&str] = &[
    "notaproduct-1",
    "blender-4.2",
    "maya-1999",
    "nuke-99",
    "vray-6",
];

/// Create a licence endpoint and answer its id.
async fn create_endpoint(emulator: &Emulator, case: &str) -> String {
    let (status, body) = emulator
        .post(
            ENDPOINTS_PATH,
            json!({
                "vpcId": "vpc-0123456789abcdef0",
                "subnetIds": ["subnet-0123456789abcdef0"],
                "securityGroupIds": ["sg-0123456789abcdef0"],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLicenseEndpoint to answer 200, got {status} with {body}"
    );
    string_at(&body, "licenseEndpointId")
}

/// `PutMeteredProduct` for one product of one endpoint.
async fn put_product(emulator: &Emulator, endpoint: &str, product_id: &str) -> (u16, Value) {
    emulator
        .call("PUT", &product_path(endpoint, product_id), None, None)
        .await
}

/// `DeleteMeteredProduct` for one product of one endpoint.
async fn delete_product(emulator: &Emulator, endpoint: &str, product_id: &str) -> (u16, Value) {
    emulator
        .call("DELETE", &product_path(endpoint, product_id), None, None)
        .await
}

/// `ListMeteredProducts` with `query` appended to its path (empty for no parameters).
async fn list_products(emulator: &Emulator, endpoint: &str, query: &str) -> (u16, Value) {
    let path = match query.is_empty() {
        true => products_path(endpoint),
        false => format!("{}?{query}", products_path(endpoint)),
    };
    emulator.get(&path).await
}

/// The product ids one endpoint's listing reports, in the order it reports them.
fn listed_ids(body: &Value) -> Vec<String> {
    body.get("meteredProducts")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a meteredProducts list in {body}"))
        .iter()
        .map(|summary| string_at(summary, "productId"))
        .collect()
}

/// RULE: a put whose product id names a published row binds it to the endpoint, the listing
/// reports the CATALOG's row for it in published order, and a repeat of the put changes nothing.
#[tokio::test]
async fn metering_a_published_product_binds_the_catalog_row_to_the_endpoint() {
    let emulator = Emulator::new();
    let case = "every published row this suite meters";
    let endpoint = create_endpoint(&emulator, case).await;

    for (product_id, _, _) in PUBLISHED {
        let (status, body) = put_product(&emulator, &endpoint, product_id).await;
        assert_eq!(
            status, 200,
            "case {case:?} / {product_id:?}: expected PutMeteredProduct to answer 200, got \
             {status} with {body}"
        );
        // `@idempotent`: the second put of the same product is the same empty success.
        let (repeated, body) = put_product(&emulator, &endpoint, product_id).await;
        assert_eq!(
            repeated, 200,
            "case {case:?} / {product_id:?}: expected a repeated put to answer 200, got \
             {repeated} with {body}"
        );
    }

    let (status, body) = list_products(&emulator, &endpoint, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListMeteredProducts to answer 200, got {status} with {body}"
    );
    assert_eq!(
        listed_ids(&body),
        PUBLISHED_ORDER
            .iter()
            .map(|id| (*id).to_string())
            .collect::<Vec<String>>(),
        "case {case:?}: expected each product once, in the catalog's published order, got {body}"
    );

    // Each reported row is the CATALOG's: the family is the application under the published
    // prefix, and the vendor and the port are the family's.
    let reported = body
        .get("meteredProducts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (product_id, vendor, port) in PUBLISHED {
        let summary = reported
            .iter()
            .find(|summary| string_at(summary, "productId") == *product_id)
            .unwrap_or_else(|| panic!("case {case:?} / {product_id:?}: not reported in {body}"));
        let application = product_id
            .split_once('-')
            .map(|(application, _)| application)
            .unwrap_or_default();
        assert_eq!(
            string_at(summary, "family"),
            format!("{FAMILY_PREFIX}{application}"),
            "case {case:?} / {product_id:?}: expected the published family, got {summary}"
        );
        assert_eq!(
            string_at(summary, "vendor"),
            *vendor,
            "case {case:?} / {product_id:?}: expected the publishing vendor, got {summary}"
        );
        assert_eq!(
            summary.get("port").and_then(Value::as_i64),
            Some(*port),
            "case {case:?} / {product_id:?}: expected the published licence port, got {summary}"
        );
    }
}

/// RULE: a product id the catalog publishes no row for names no product this service could
/// meter, so the put is refused as a problem of the REQUEST — the envelope every such refusal of
/// this service carries, quoting the id it was given — and the endpoint goes on metering nothing.
#[tokio::test]
async fn an_unpublished_product_id_is_refused_and_meters_nothing() {
    let emulator = Emulator::new();
    let case = "an unpublished product id";
    let endpoint = create_endpoint(&emulator, case).await;

    for product_id in UNPUBLISHED {
        let (status, body) = put_product(&emulator, &endpoint, product_id).await;
        assert_eq!(
            status, 400,
            "case {case:?} / {product_id:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION,
            "case {case:?} / {product_id:?}: expected {VALIDATION}, got {body}"
        );
        assert_eq!(
            string_at(&body, "message"),
            format!(
                "The request contains the following problems: ['Product id \"{product_id}\" does \
                 not correspond to a supported product']"
            ),
            "case {case:?} / {product_id:?}: expected this service's own problem envelope, got \
             {body}"
        );
    }

    let (status, body) = list_products(&emulator, &endpoint, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListMeteredProducts to answer 200, got {status} with {body}"
    );
    assert!(
        listed_ids(&body).is_empty(),
        "case {case:?}: expected a refused put to meter nothing, got {body}"
    );
}

/// RULE: a metered product hangs off ONE licence endpoint, so a call naming an endpoint this
/// account does not hold is the 404 naming THAT endpoint, whichever of the three calls it is —
/// and one endpoint's products are reported for that endpoint alone.
#[tokio::test]
async fn a_call_about_an_endpoint_this_account_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let case = "an endpoint this account does not hold";
    let missing = absent_id("le", "0123456789abcdef0123456789abcdef");
    let product_id = PUBLISHED[0].0;

    let calls: Vec<(&str, (u16, Value))> = vec![
        ("PutMeteredProduct", put_product(&emulator, &missing, product_id).await),
        ("DeleteMeteredProduct", delete_product(&emulator, &missing, product_id).await),
        ("ListMeteredProducts", list_products(&emulator, &missing, "").await),
    ];
    for (operation, (status, body)) in calls {
        assert_eq!(
            status, 404,
            "case {case:?} / {operation}: expected HTTP 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            RESOURCE_NOT_FOUND,
            "case {case:?} / {operation}: expected {RESOURCE_NOT_FOUND}, got {body}"
        );
        assert_eq!(
            (
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId")
            ),
            (LICENSE_ENDPOINT_TYPE.to_string(), missing.clone()),
            "case {case:?} / {operation}: expected the refusal to report the licence endpoint, \
             got {body}"
        );
    }

    // One endpoint's products are its own: a product metered against one endpoint is in no
    // other endpoint's listing.
    let first = create_endpoint(&emulator, case).await;
    let second = create_endpoint(&emulator, case).await;
    let (status, body) = put_product(&emulator, &first, product_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMeteredProduct to answer 200, got {status} with {body}"
    );
    let (_, first_listing) = list_products(&emulator, &first, "").await;
    let (_, second_listing) = list_products(&emulator, &second, "").await;
    assert_eq!(
        listed_ids(&first_listing),
        vec![product_id.to_string()],
        "case {case:?}: expected the product on the endpoint it was metered against, got \
         {first_listing}"
    );
    assert!(
        listed_ids(&second_listing).is_empty(),
        "case {case:?}: expected no product on the other endpoint, got {second_listing}"
    );
}

/// RULE: the delete takes the binding away, and a delete naming a product the endpoint does not
/// meter is the 404 the operation models.
#[tokio::test]
async fn deleting_a_metered_product_takes_the_binding_away() {
    let emulator = Emulator::new();
    let case = "a metered product deleted";
    let endpoint = create_endpoint(&emulator, case).await;
    let kept = PUBLISHED[1].0;
    let removed = PUBLISHED[2].0;

    for product_id in [kept, removed] {
        let (status, body) = put_product(&emulator, &endpoint, product_id).await;
        assert_eq!(
            status, 200,
            "case {case:?} / {product_id:?}: expected PutMeteredProduct to answer 200, got \
             {status} with {body}"
        );
    }

    let (status, body) = delete_product(&emulator, &endpoint, removed).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteMeteredProduct to answer 200, got {status} with {body}"
    );
    let (_, listing) = list_products(&emulator, &endpoint, "").await;
    assert_eq!(
        listed_ids(&listing),
        vec![kept.to_string()],
        "case {case:?}: expected only the product that was not deleted, got {listing}"
    );

    // A second delete names a product this endpoint no longer meters, which is the modelled
    // 404 — and so does a delete of a published product it never metered.
    for product_id in [removed, PUBLISHED[3].0] {
        let (status, body) = delete_product(&emulator, &endpoint, product_id).await;
        assert_eq!(
            status, 404,
            "case {case:?} / {product_id:?}: expected HTTP 404 for a product this endpoint does \
             not meter, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            RESOURCE_NOT_FOUND,
            "case {case:?} / {product_id:?}: expected {RESOURCE_NOT_FOUND}, got {body}"
        );
        assert_eq!(
            string_at(&body, "resourceType"),
            METERED_PRODUCT_TYPE,
            "case {case:?} / {product_id:?}: expected the refusal to report the metered product, \
             got {body}"
        );
    }
}

/// RULE: the listing pages over one endpoint's products in the catalog's published order, hands
/// each back exactly once, stops handing back a token at the end, and refuses a token that names
/// no row of it with the 400 every listing of this service answers.
#[tokio::test]
async fn the_listing_pages_over_one_endpoints_products() {
    let emulator = Emulator::new();
    let case = "paging over one endpoint's products";
    let endpoint = create_endpoint(&emulator, case).await;
    for (product_id, _, _) in PUBLISHED {
        let (status, body) = put_product(&emulator, &endpoint, product_id).await;
        assert_eq!(
            status, 200,
            "case {case:?} / {product_id:?}: expected PutMeteredProduct to answer 200, got \
             {status} with {body}"
        );
    }

    for page_size in [1usize, 3, PUBLISHED.len(), PUBLISHED.len() + 1] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // Bounded: one page of at least one row is handed back per turn, so the whole set is
        // paged in at most this many turns however small the page is.
        for _ in 0..=PUBLISHED.len() {
            let query = match &token {
                Some(next) => format!("maxResults={page_size}&nextToken={next}"),
                None => format!("maxResults={page_size}"),
            };
            let (status, body) = list_products(&emulator, &endpoint, &query).await;
            assert_eq!(
                status, 200,
                "case {case:?} / page {page_size}: expected 200, got {status} with {body}"
            );
            let page = listed_ids(&body);
            assert!(
                page.len() <= page_size,
                "case {case:?} / page {page_size}: expected at most {page_size} rows, got {body}"
            );
            seen.extend(page);
            token = body
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?} / page {page_size}: expected the paging to end, it was still handing \
             back {token:?}"
        );
        assert_eq!(
            seen,
            PUBLISHED_ORDER
                .iter()
                .map(|id| (*id).to_string())
                .collect::<Vec<String>>(),
            "case {case:?} / page {page_size}: expected every row exactly once, in the catalog's \
             published order, got {seen:?}"
        );
    }

    // A token that names no row of this endpoint's sequence is a malformed request, worded the
    // way every listing of this service words one.
    for token in ["not-a-token", PUBLISHED[0].0, UNPUBLISHED[0]] {
        let (status, body) =
            list_products(&emulator, &endpoint, &format!("nextToken={token}")).await;
        let expected = match token == PUBLISHED[0].0 {
            // The first published row IS a row of the sequence, so it names a page.
            true => 200,
            false => 400,
        };
        assert_eq!(
            status, expected,
            "case {case:?} / token {token:?}: expected HTTP {expected}, got {status} with {body}"
        );
        if expected == 400 {
            assert_eq!(
                error_code(&body),
                VALIDATION,
                "case {case:?} / token {token:?}: expected {VALIDATION}, got {body}"
            );
        }
    }
}
