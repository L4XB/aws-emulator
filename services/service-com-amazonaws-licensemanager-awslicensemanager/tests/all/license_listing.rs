// SPDX-License-Identifier: CC0-1.0

//! `ListLicenses` over the wire, driven as awsJson1_1 requests (`POST /`,
//! `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same
//! `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: a paged read of this service reports the stored records of
//! its resource in one stable total order — here, every license the store holds,
//! each as the same `License` projection `GetLicense` reports — scoped by the ARNs
//! the request selects on and by the filter names the operation's own documentation
//! publishes, one page at a time, with a `NextToken` emitted only while a further
//! page exists. A selection element, a page size, a filter name or a filter value
//! the read cannot serve is refused with the modelled 400 rather than answered with a
//! page that silently means something else.
//!
//! Each table row differs in what the rule generalises over: which member a filter
//! scopes on, how many licenses match it, how large a page is, where a walk resumes,
//! and whether the license's status is the one a create left or the one a recorded
//! deletion moved it to.
//!
//! Every assertion is about STORED state: a listed license is checked against what an
//! earlier, different call persisted and against what the implemented `GetLicense`
//! reads back, never against a value this file hands the service and reads straight
//! out of the same response.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.licensemanager#AWSLicenseManager`.
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region the harness signs for.
const SIGNING_REGION: &str = "us-east-1";

/// The canonical account id every emulated ARN carries
/// (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// The last segment of the issuer key fingerprint License Manager reports: fixed
/// text, so the whole fingerprint is spelled out by the account and the issuer name.
const ISSUER_FINGERPRINT_SUFFIX: &str = "issuer-fingerprint";

/// The smallest and largest page this service pages in
/// (`crate::state::MIN_PAGE_SIZE`/`MAX_PAGE_SIZE`, the model's own `MaxSize100`
/// range for this operation's `MaxResults`,
/// `smithy_query(query="operation",operation="ListLicenses")`).
const MIN_PAGE_SIZE: i64 = 1;

/// See [`MIN_PAGE_SIZE`].
const MAX_PAGE_SIZE: i64 = 100;

/// The status a license carries from the moment a create mints it, and the
/// non-terminal one an accepted delete moves it to — both values of the modelled
/// `LicenseStatus` (`smithy_query(query="shape",shape="LicenseStatus")`).
const STATUS_AVAILABLE: &str = "AVAILABLE";

/// See [`STATUS_AVAILABLE`].
const STATUS_PENDING_DELETE: &str = "PENDING_DELETE";

/// One emulator: a single shared engine behind the router, exactly as `core/router`
/// assembles it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_licensemanager_awslicensemanager::EmulatedService::new(engine),
    );
    router
}

/// Send one awsJson1_1 request and return its status and body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{SIGNING_REGION}/license-manager/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{operation}: response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of a failure body: the last segment of awsJson's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|t| t.split('#').next_back().unwrap_or(t).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"))
}

/// The `Message` of a failure body.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One license this suite stores: the members the documented filters scope on, each
/// row differing in every one of them.
struct Row {
    /// The case name every assertion about this license reports.
    case: &'static str,
    product_sku: &'static str,
    issuer_name: &'static str,
    beneficiary: &'static str,
}

/// The table: one row per license the store holds. The rows differ in the product
/// SKU, the issuer name the reported fingerprint is spelled from, and the
/// beneficiary — and two rows share a SKU, two share an issuer and two share a
/// beneficiary, so a filter that matched by position rather than by value could not
/// pass.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "first license of the shared SKU",
            product_sku: "sku-shared",
            issuer_name: "listing-issuer",
            beneficiary: "arn:aws:iam::000000000000:role/first",
        },
        Row {
            case: "second license of the shared SKU",
            product_sku: "sku-shared",
            issuer_name: "other-issuer",
            beneficiary: "arn:aws:iam::000000000000:role/second",
        },
        Row {
            case: "license of its own SKU, sharing an issuer",
            product_sku: "sku-alone",
            issuer_name: "listing-issuer",
            beneficiary: "arn:aws:iam::000000000000:role/second",
        },
        Row {
            case: "license with a non-ASCII issuer name",
            product_sku: "sku-unicode",
            issuer_name: "Ünïcödé Issuer ✓",
            beneficiary: "arn:aws:iam::000000000000:role/third",
        },
        Row {
            case: "license with an empty issuer name",
            product_sku: "sku-empty-issuer",
            issuer_name: "",
            beneficiary: "arn:aws:iam::000000000000:role/third",
        },
    ]
}

/// The issuer key fingerprint a license whose create named `issuer_name` is reported
/// with, as a CLIENT constructs it without reading any response: the account, that
/// name, and the fixed final segment.
fn constructed_key_fingerprint(issuer_name: &str) -> String {
    format!("aws:{ACCOUNT_ID}:{issuer_name}:{ISSUER_FINGERPRINT_SUFFIX}")
}

/// The create body for `row`, keyed by an idempotency token of its own.
fn create_body(row: &Row, index: usize) -> Value {
    json!({
        "LicenseName": format!("listing-license-{index}"),
        "ProductName": "Listing Suite",
        "ProductSKU": row.product_sku,
        "Issuer": {"Name": row.issuer_name},
        "HomeRegion": SIGNING_REGION,
        "Validity": {"Begin": "2026-01-01T00:00:00Z", "End": "2027-01-01T00:00:00Z"},
        "Entitlements": [{"Name": "seats", "Unit": "Count", "MaxCount": 10, "AllowCheckIn": true}],
        "Beneficiary": row.beneficiary,
        "ConsumptionConfiguration": {"ProvisionalConfiguration": {"MaxTimeToLiveInMinutes": 60}},
        "ClientToken": format!("listing-token-{index}"),
    })
}

/// Create every row's license and return its ARN, keyed by the row's case name.
async fn stored_licenses(router: &MultiServiceRouter) -> BTreeMap<&'static str, String> {
    let mut arns = BTreeMap::new();
    for (index, row) in rows().iter().enumerate() {
        let body = create_body(row, index);
        let (status, response) = call(router, "CreateLicense", &body).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected CreateLicense to answer 200, got {status} {response}",
            row.case
        );
        let arn = response["LicenseArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: CreateLicense answered no LicenseArn: {response}",
                    row.case
                )
            })
            .to_string();
        arns.insert(row.case, arn);
    }
    arns
}

/// List one page, failing the case when the read did not succeed.
async fn list_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let (status, response) = call(router, "ListLicenses", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListLicenses to answer 200, got {status} {response}"
    );
    response
}

/// The `LicenseArn` of every element of one page, in the order the page reports them.
fn page_arns(case: &str, page: &Value) -> Vec<String> {
    page["Licenses"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListLicenses answered no Licenses: {page}"))
        .iter()
        .map(|license| {
            license["LicenseArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a listed license carries no ARN: {page}"))
                .to_string()
        })
        .collect()
}

/// Every license the listing reports for `body`, walked to the last page, as
/// (ARN, element) pairs in the order the walk reported them.
async fn walk(router: &MultiServiceRouter, case: &str, body: &Value) -> Vec<(String, Value)> {
    let mut reported = Vec::new();
    let mut next_token: Option<String> = None;
    // Bounded by the rows this suite stores, so a listing that never ends fails the
    // case instead of spinning.
    for _ in 0..(rows().len() + 2) {
        let mut request = body.clone();
        if let Some(token) = &next_token {
            request["NextToken"] = json!(token);
        }
        let page = list_ok(router, case, &request).await;
        for license in page["Licenses"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: ListLicenses answered no Licenses: {page}"))
        {
            let arn = license["LicenseArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a listed license carries no ARN: {page}"))
                .to_string();
            reported.push((arn, license.clone()));
        }
        match page.get("NextToken").and_then(Value::as_str) {
            Some(token) => next_token = Some(token.to_string()),
            None => return reported,
        }
    }
    panic!("case {case:?}: the listing never reached a last page");
}

/// Read one license back through the implemented reader.
async fn reported_license(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) = call(router, "GetLicense", &json!({"LicenseArn": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetLicense to answer 200, got {status} {response}"
    );
    response["License"].clone()
}

#[tokio::test]
async fn the_listing_reports_every_stored_license_as_a_read_of_it_does() {
    let router = emulator();
    let arns = stored_licenses(&router).await;

    let reported = walk(&router, "unscoped listing", &json!({})).await;
    let listed: Vec<String> = reported.iter().map(|(arn, _)| arn.clone()).collect();
    let unique: BTreeSet<String> = listed.iter().cloned().collect();
    assert_eq!(
        listed.len(),
        unique.len(),
        "case {:?}: the listing reported a license twice: {listed:?}",
        "unscoped listing"
    );
    assert_eq!(
        unique,
        arns.values().cloned().collect::<BTreeSet<String>>(),
        "case {:?}: expected the listing to report exactly the stored licenses, got {listed:?}",
        "unscoped listing"
    );

    // The store is keyed by ARN, so the one order the walk reports is ascending ARN.
    let mut ascending = listed.clone();
    ascending.sort();
    assert_eq!(
        listed, ascending,
        "case {:?}: expected the walk in ascending ARN order, got {listed:?}",
        "unscoped listing"
    );

    // Every element is the projection the implemented reader reports for that ARN.
    for (arn, element) in &reported {
        let read_back = reported_license(&router, arn, arn).await;
        assert_eq!(
            *element, read_back,
            "case {arn:?}: the listed license differs from the one GetLicense reports \
             ({element:?} vs {read_back:?})"
        );
    }
}

#[tokio::test]
async fn the_documented_filters_scope_the_listing() {
    let router = emulator();
    let arns = stored_licenses(&router).await;
    let rows = rows();

    // One case per documented filter name, each asked for a value some stored license
    // carries and a value none does. The expected set is computed from the table, so
    // it is the rule that is asserted rather than a hand-copied answer.
    let cases: Vec<(&str, &str, String)> = vec![
        ("ProductSKU", "a SKU two licenses share", "sku-shared".to_string()),
        ("ProductSKU", "a SKU one license carries", "sku-alone".to_string()),
        ("ProductSKU", "a SKU no license carries", "sku-absent".to_string()),
        (
            "Beneficiary",
            "a beneficiary two licenses share",
            "arn:aws:iam::000000000000:role/second".to_string(),
        ),
        (
            "Beneficiary",
            "a beneficiary no license carries",
            "arn:aws:iam::000000000000:role/nobody".to_string(),
        ),
        (
            "Fingerprint",
            "the fingerprint of an issuer two licenses share",
            constructed_key_fingerprint("listing-issuer"),
        ),
        (
            "Fingerprint",
            "the fingerprint of a non-ASCII issuer name",
            constructed_key_fingerprint("Ünïcödé Issuer ✓"),
        ),
        (
            "Fingerprint",
            "the fingerprint of an empty issuer name",
            constructed_key_fingerprint(""),
        ),
        (
            "Fingerprint",
            "the fingerprint of an issuer no license names",
            constructed_key_fingerprint("absent-issuer"),
        ),
        (
            "Status",
            "the status every stored license carries",
            STATUS_AVAILABLE.to_string(),
        ),
        (
            "Status",
            "a status no stored license carries",
            STATUS_PENDING_DELETE.to_string(),
        ),
    ];

    for (name, what, value) in cases {
        let case = format!("filter {name} on {what}");
        let expected: BTreeSet<String> = rows
            .iter()
            .filter(|row| {
                let scoped_on = match name {
                    "ProductSKU" => row.product_sku.to_string(),
                    "Beneficiary" => row.beneficiary.to_string(),
                    "Fingerprint" => constructed_key_fingerprint(row.issuer_name),
                    _ => STATUS_AVAILABLE.to_string(),
                };
                scoped_on == value
            })
            .map(|row| arns[row.case].clone())
            .collect();

        let body = json!({"Filters": [{"Name": name, "Values": [value.clone()]}]});
        let reported = walk(&router, &case, &body).await;
        let listed: BTreeSet<String> = reported.iter().map(|(arn, _)| arn.clone()).collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the licenses whose {name} is {value:?}, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_filter_the_listing_does_not_scope_on_is_refused() {
    let router = emulator();
    stored_licenses(&router).await;

    // Filter names are case-sensitive, so a documented name in another case is not a
    // name this read scopes on; neither is a name a SIBLING list operation scopes on.
    for name in ["status", "productSKU", "licenseCountingType", "LicenseName"] {
        let case = format!("filter name {name:?}");
        let (status, response) = call(
            &router,
            "ListLicenses",
            &json!({"Filters": [{"Name": name, "Values": ["anything"]}]}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected an unsupported filter to be refused with 400, got \
             {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "InvalidParameterValueException",
            "case {case:?}: unexpected error code in {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("{name} is not a supported filter."),
            "case {case:?}: unexpected message in {response}"
        );
    }

    // A `Status` value outside the modelled `LicenseStatus` catalog names no status a
    // license can carry, so it is refused rather than matching nothing.
    let (status, response) = call(
        &router,
        "ListLicenses",
        &json!({"Filters": [{"Name": "Status", "Values": ["NOT_A_STATUS"]}]}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {:?}: expected an unmodelled status to be refused with 400, got {status} {response}",
        "status value outside the catalog"
    );
    assert_eq!(
        error_code(&response),
        "InvalidParameterValueException",
        "case {:?}: unexpected error code in {response}",
        "status value outside the catalog"
    );

    // One value per filter, as the `Values` member documents.
    for values in [json!([]), json!(["a", "b"])] {
        let case = format!("filter carrying {} values", values.as_array().map_or(0, Vec::len));
        let (status, response) = call(
            &router,
            "ListLicenses",
            &json!({"Filters": [{"Name": "ProductSKU", "Values": values}]}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a filter with no single value to be refused with 400, got \
             {status} {response}"
        );
    }
}

#[tokio::test]
async fn a_paged_walk_reports_every_license_exactly_once() {
    let router = emulator();
    let arns = stored_licenses(&router).await;
    let stored: BTreeSet<String> = arns.values().cloned().collect();

    // One row per page size: the smallest page, a size that divides the store, one
    // that does not, the store's own size and a size larger than it — so the rule is
    // asserted wherever the page boundary falls.
    for page_size in [1i64, 2, 3, stored.len() as i64, stored.len() as i64 + 5] {
        let case = format!("page size {page_size}");
        let reported = walk(&router, &case, &json!({"MaxResults": page_size})).await;
        let listed: Vec<String> = reported.iter().map(|(arn, _)| arn.clone()).collect();
        let unique: BTreeSet<String> = listed.iter().cloned().collect();
        assert_eq!(
            listed.len(),
            unique.len(),
            "case {case:?}: the walk reported a license twice: {listed:?}"
        );
        assert_eq!(
            unique, stored,
            "case {case:?}: expected every stored license exactly once, got {listed:?}"
        );
    }

    // A page that is not the last one carries a token and is exactly the size asked
    // for; the last one carries none.
    let first = list_ok(&router, "first page of one", &json!({"MaxResults": 1})).await;
    assert_eq!(
        page_arns("first page of one", &first).len(),
        1,
        "case {:?}: expected a page of one license, got {first}",
        "first page of one"
    );
    assert!(
        first.get("NextToken").and_then(Value::as_str).is_some(),
        "case {:?}: expected a further page to be announced, got {first}",
        "first page of one"
    );
    let last = list_ok(
        &router,
        "whole store in one page",
        &json!({"MaxResults": stored.len()}),
    )
    .await;
    assert!(
        last.get("NextToken").and_then(Value::as_str).is_none(),
        "case {:?}: expected no further page to be announced, got {last}",
        "whole store in one page"
    );
}

#[tokio::test]
async fn a_page_size_outside_the_range_it_pages_in_is_refused() {
    let router = emulator();
    stored_licenses(&router).await;

    // Each published bound, and one past it on each side.
    for accepted in [MIN_PAGE_SIZE, MAX_PAGE_SIZE] {
        let case = format!("page size {accepted}");
        let page = list_ok(&router, &case, &json!({"MaxResults": accepted})).await;
        assert!(
            !page_arns(&case, &page).is_empty(),
            "case {case:?}: expected a page of licenses, got {page}"
        );
    }
    for refused in [MIN_PAGE_SIZE - 1, MAX_PAGE_SIZE + 1] {
        let case = format!("page size {refused}");
        let (status, response) =
            call(&router, "ListLicenses", &json!({"MaxResults": refused})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a page size outside the range to be refused with 400, got \
             {status} {response}"
        );
        assert!(
            error_message(&response).to_lowercase().contains("maxresults"),
            "case {case:?}: expected the refusal to name the member, got {response}"
        );
    }
}

#[tokio::test]
async fn a_page_token_the_listing_did_not_issue_for_this_query_is_refused() {
    let router = emulator();
    stored_licenses(&router).await;

    let scoped = json!({
        "MaxResults": 1,
        "Filters": [{"Name": "ProductSKU", "Values": ["sku-shared"]}],
    });
    let first = list_ok(&router, "scoped first page", &scoped).await;
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the scoped first page announced no further page: {first}"))
        .to_string();

    // The SAME query resumes where the page ended.
    let mut resumed_request = scoped.clone();
    resumed_request["NextToken"] = json!(token);
    let resumed = list_ok(&router, "scoped second page", &resumed_request).await;
    let resumed_arns = page_arns("scoped second page", &resumed);
    assert_eq!(
        resumed_arns.len(),
        1,
        "case {:?}: expected the walk to resume with one license, got {resumed}",
        "scoped second page"
    );
    assert!(
        page_arns("scoped first page", &first) != resumed_arns,
        "case {:?}: expected the second page to report another license, got {resumed_arns:?}",
        "scoped second page"
    );

    // A token presented with another scope, and text this listing never issued, are
    // both refused rather than resuming some other walk.
    let forged: Vec<(&str, Value)> = vec![
        ("another filter value", {
            let mut other = scoped.clone();
            other["Filters"] = json!([{"Name": "ProductSKU", "Values": ["sku-alone"]}]);
            other["NextToken"] = json!(token);
            other
        }),
        ("no filter at all", json!({"MaxResults": 1, "NextToken": token})),
        ("text this listing never issued", json!({"NextToken": "not-a-token"})),
    ];
    for (case, body) in forged {
        let (status, response) = call(&router, "ListLicenses", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a token outside this query to be refused with 400, got \
             {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "InvalidParameterValueException",
            "case {case:?}: unexpected error code in {response}"
        );
        assert_eq!(
            error_message(&response),
            "Invalid value for nextToken parameter.",
            "case {case:?}: unexpected message in {response}"
        );
    }
}

#[tokio::test]
async fn the_selection_scopes_the_listing_and_an_arn_naming_no_license_is_refused() {
    let router = emulator();
    let arns = stored_licenses(&router).await;
    let rows = rows();

    // One row per selection size: one ARN, a proper subset, and every stored ARN.
    let selections: Vec<(&str, Vec<String>)> = vec![
        ("one ARN", vec![arns[rows[0].case].clone()]),
        (
            "a subset of the store",
            vec![arns[rows[1].case].clone(), arns[rows[3].case].clone()],
        ),
        ("every stored ARN", arns.values().cloned().collect()),
    ];
    for (case, selection) in selections {
        let expected: BTreeSet<String> = selection.iter().cloned().collect();
        let reported = walk(&router, case, &json!({"LicenseArns": selection})).await;
        let listed: BTreeSet<String> = reported.iter().map(|(arn, _)| arn.clone()).collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected exactly the selected licenses, got {listed:?}"
        );
    }

    // An element that identifies no stored license refuses the whole call, so a
    // caller is never handed a short page it would read as "that one is absent".
    let absent = format!(
        "arn:aws:license-manager::{ACCOUNT_ID}:license:l-{}",
        "0".repeat(32)
    );
    let (status, response) = call(
        &router,
        "ListLicenses",
        &json!({"LicenseArns": [arns[rows[0].case].clone(), absent]}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {:?}: expected an unresolvable selection element to be refused with 400, got \
         {status} {response}",
        "an ARN naming no license"
    );
    assert_eq!(
        error_message(&response),
        "LicenseArns contains an invalid ARN.",
        "case {:?}: unexpected message in {response}",
        "an ARN naming no license"
    );

    // A selection the request carries has to carry a usable choice.
    let (status, response) = call(&router, "ListLicenses", &json!({"LicenseArns": []})).await;
    assert_eq!(
        status, 400,
        "case {:?}: expected an empty selection to be refused with 400, got {status} {response}",
        "an empty selection"
    );
}

#[tokio::test]
async fn a_license_a_delete_moved_is_listed_under_the_status_a_read_reports() {
    let router = emulator();
    let arns = stored_licenses(&router).await;
    let rows = rows();
    let deleted = arns[rows[0].case].clone();

    let before = reported_license(&router, "before the delete", &deleted).await;
    let source_version = before["Version"]
        .as_str()
        .unwrap_or_else(|| panic!("GetLicense reported no Version: {before}"))
        .to_string();
    let (status, response) = call(
        &router,
        "DeleteLicense",
        &json!({"LicenseArn": deleted, "SourceVersion": source_version}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected DeleteLicense to answer 200, got {status} {response}",
        "accepted delete"
    );

    // The listing reports the status a READ of the license reports, so the filter over
    // the modelled statuses moves with it: the deleted license leaves the AVAILABLE
    // scope and joins the one the delete moved it to.
    for (case, wanted, should_hold) in [
        ("still AVAILABLE", STATUS_AVAILABLE, false),
        ("now PENDING_DELETE", STATUS_PENDING_DELETE, true),
    ] {
        let body = json!({"Filters": [{"Name": "Status", "Values": [wanted]}]});
        let reported = walk(&router, case, &body).await;
        let listed: BTreeSet<String> = reported.iter().map(|(arn, _)| arn.clone()).collect();
        assert_eq!(
            listed.contains(&deleted),
            should_hold,
            "case {case:?}: expected the deleted license to be {} the {wanted} scope, got \
             {listed:?}",
            if should_hold { "in" } else { "out of" }
        );
    }

    // And the element the listing reports for it is still the projection the reader
    // reports, status and version included.
    let read_back = reported_license(&router, "after the delete", &deleted).await;
    let reported = walk(&router, "after the delete", &json!({})).await;
    let element = reported
        .iter()
        .find(|(arn, _)| *arn == deleted)
        .map(|(_, element)| element.clone())
        .unwrap_or_else(|| panic!("the listing no longer reports {deleted}"));
    assert_eq!(
        element, read_back,
        "case {:?}: the listed license differs from the one GetLicense reports ({element:?} vs \
         {read_back:?})",
        "after the delete"
    );
}
