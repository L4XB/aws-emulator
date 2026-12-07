// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a domain's deletion does to the exports of that
//! domain.
//!
//! The rule under test: an export is a resource of its own, so removing the domain it
//! exported (the 2009-04-15 `DeleteDomain` this endpoint also serves) removes the domain
//! and its items and nothing else — and a report over the stored export records resolves
//! its `domainName` filter against those records as well as the account's domain
//! registry, so the filtered answer is never a refusal for a domain the same operation
//! reports summaries for. A name the service holds no record of at all — no domain of
//! the account and no stored export — is still the modelled `NoSuchDomainException`,
//! and a call that ACTS on a domain (`StartDomainExport` mints an export against a live
//! domain) still resolves the registry alone, so it is refused until the domain is
//! created again.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, the
//! 2009-04-15 form-encoded wire for the domain actions, restJson1 for the modelled
//! export operations, the modelled-constraint walk and the handlers.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::state::refusal_message::{
    no_such_resource, DOMAIN_RESOURCE,
};
use service_com_amazonaws_simpledbv2_simpledbv2::state::simpledb_domains::{
    MAX_DOMAIN_NAME_LEN, MIN_DOMAIN_NAME_LEN,
};

use crate::domain_export_lifecycle::{
    call, emulator, error_code, member, ok_call, summary_arns,
};
use crate::simpledb_query_api::{create_domain, served, texts_of};

/// The bucket every start below exports to — a name the modelled `S3BucketName` pattern
/// `^[a-z0-9A-Z]+[\.\-\w]*[a-z0-9A-Z]+$` admits, so no case is refused on it.
const BUCKET: &str = "exports-outlive-bucket";

/// One row of the table: a domain name, and how many exports of it are started before
/// its domain is deleted.
///
/// The rows differ along the FORM and SIZE of the name and along the NUMBER of records
/// the deleted domain leaves behind, because that is what the rule generalises over.
/// `DomainName` carries only `@length(min: 1)` and is documented as "the domain name
/// that uniquely identifies a SimpleDB domain within your account" (source:
/// `smithy_query(query="doc",shape="DomainName")`), so every name here is one the
/// syntax Amazon SimpleDB documents for a domain name admits (3 to 255 characters of
/// `a-z`, `A-Z`, `0-9`, `_`, `-` and `.`), including both published length bounds.
fn deleted_domain_rows() -> Vec<(&'static str, String, usize)> {
    vec![
        (
            "a name at the documented minimum length, one export",
            "d".repeat(MIN_DOMAIN_NAME_LEN),
            1,
        ),
        ("a plain lower-case name, one export", "orders".to_string(), 1),
        (
            "mixed case with the punctuation a name may carry, two exports",
            "Mixed-Case.Domain_1".to_string(),
            2,
        ),
        ("a digits-only name, three exports", "2026".to_string(), 3),
        (
            "a name at the documented maximum length, one export",
            "l".repeat(MAX_DOMAIN_NAME_LEN),
            1,
        ),
    ]
}

/// Assert that `(status, body)` is the modelled `NoSuchDomainException`.
fn assert_no_such_domain(case: &str, answered: (u16, Value)) {
    let (status, body) = answered;
    let documented = no_such_resource(DOMAIN_RESOURCE);
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "NoSuchDomainException",
        "case {case}: expected the NoSuchDomainException shape, got {body:?}"
    );
    assert_eq!(
        member(&body, "message").as_deref(),
        Some(documented.as_str()),
        "case {case}: expected the sentence the service states for a domain that does not \
         exist ({documented:?}), got {body:?}"
    );
}

/// Start one export of `domain` and hand back the ARN it minted.
async fn start_export(router: &MultiServiceRouter, case: &str, domain: &str) -> String {
    let started = ok_call(
        router,
        "StartDomainExport",
        &json!({ "domainName": domain, "s3Bucket": BUCKET }),
    )
    .await;
    member(&started, "exportArn")
        .unwrap_or_else(|| panic!("case {case}: no exportArn in {started:?}"))
}

/// Delete `domain` on the 2009-04-15 wire.
async fn delete_domain(router: &MultiServiceRouter, domain: &str) {
    served(router, "DeleteDomain", &[("DomainName", domain)]).await;
}

/// Every `(exportArn, domainName)` pair the unfiltered enumeration reports, following
/// `nextToken` to the last page.
async fn every_summary(router: &MultiServiceRouter, request: &Value) -> Vec<(String, String)> {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..64 {
        let mut body = request.clone();
        let object = body.as_object_mut().expect("a JSON object");
        match &token {
            Some(value) => {
                object.insert("nextToken".to_string(), json!(value));
            }
            None => {
                object.remove("nextToken");
            }
        }
        let listed = ok_call(router, "ListExports", &body).await;
        let summaries = listed
            .get("exportSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("exportSummaries is required, got {listed:?}"))
            .clone();
        for summary in &summaries {
            let arn = member(summary, "exportArn")
                .unwrap_or_else(|| panic!("a summary without an exportArn: {summary:?}"));
            let domain = member(summary, "domainName")
                .unwrap_or_else(|| panic!("a summary without a domainName: {summary:?}"));
            seen.push((arn, domain));
        }
        token = member(&listed, "nextToken");
        if token.is_none() {
            return seen;
        }
    }
    panic!("the enumeration never reached its last page: {seen:?}");
}

/// Deleting a domain leaves every export of it reported, and the filter on that domain
/// keeps answering with exactly those exports instead of refusing — whatever form the
/// name takes and however many records it left behind.
#[tokio::test]
async fn a_filter_resolves_every_domain_the_enumeration_still_reports() {
    for (case, domain, count) in deleted_domain_rows() {
        let router = emulator();
        create_domain(&router, &domain).await;

        let mut expected = Vec::new();
        for _ in 0..count {
            expected.push(start_export(&router, case, &domain).await);
        }

        delete_domain(&router, &domain).await;

        // The domain really is gone from the registry the 2009-04-15 API reports.
        let listed_domains = texts_of(&served(&router, "ListDomains", &[]).await, "DomainName");
        assert!(
            !listed_domains.contains(&domain),
            "case {case}: the deleted domain must be gone from ListDomains, got \
             {listed_domains:?}"
        );

        // Unfiltered, the records of the deleted domain are still reported...
        let reported = every_summary(&router, &json!({})).await;
        let arns: Vec<String> = reported.iter().map(|(arn, _)| arn.clone()).collect();
        assert_eq!(
            arns, expected,
            "case {case}: the exports of a deleted domain stay reported, got {reported:?}"
        );

        // ...and the filter on every domain those summaries name answers with exactly
        // that domain's records rather than a refusal.
        for (_, reported_domain) in &reported {
            let filtered = ok_call(
                &router,
                "ListExports",
                &json!({ "domainName": reported_domain }),
            )
            .await;
            assert_eq!(
                summary_arns(&filtered),
                expected,
                "case {case}: the filter on {reported_domain:?}, a domain this enumeration \
                 reports, must answer its exports, got {filtered:?}"
            );
        }

        // The filter pages like any other enumeration: one record per page, following
        // the token to the end, reaches the same records.
        let paged = every_summary(&router, &json!({ "domainName": domain, "maxResults": 1 })).await;
        let paged_arns: Vec<String> = paged.iter().map(|(arn, _)| arn.clone()).collect();
        assert_eq!(
            paged_arns, expected,
            "case {case}: a one-record-per-page walk under the filter must reach every \
             export, got {paged:?}"
        );

        // And each record is still reportable in its own right.
        for arn in &expected {
            let fetched = ok_call(&router, "GetExport", &json!({ "exportArn": arn })).await;
            assert_eq!(
                member(&fetched, "domainName").as_deref(),
                Some(domain.as_str()),
                "case {case}: GetExport must still report the exported domain for {arn}, got \
                 {fetched:?}"
            );
        }
    }
}

/// One deleted domain does not disturb the others: the surviving domains keep their own
/// filters, and the deleted one answers only its own records.
#[tokio::test]
async fn deleting_one_domain_leaves_every_other_filter_as_it_was() {
    let router = emulator();
    let domains = ["orders", "customers", "inventory"];
    let mut arns = Vec::new();
    for domain in domains {
        create_domain(&router, domain).await;
        arns.push(start_export(&router, domain, domain).await);
    }

    // The middle one goes, twice over: "running the function multiple times using the
    // same domain name will not result in an error response", and neither call may
    // change what is reported.
    delete_domain(&router, domains[1]).await;
    delete_domain(&router, domains[1]).await;

    for (index, domain) in domains.iter().enumerate() {
        let filtered = ok_call(&router, "ListExports", &json!({ "domainName": domain })).await;
        assert_eq!(
            summary_arns(&filtered),
            vec![arns[index].clone()],
            "case the filter on {domain}: expected its own single export, got {filtered:?}"
        );
    }

    let reported = every_summary(&router, &json!({})).await;
    let listed: Vec<String> = reported.iter().map(|(arn, _)| arn.clone()).collect();
    assert_eq!(
        listed, arns,
        "case the unfiltered enumeration: every export of every domain stays reported, got \
         {reported:?}"
    );
}

/// A name the service holds NO record of — neither a domain of the account nor a stored
/// export — is still the modelled refusal, including every near miss of a name whose
/// domain was deleted.
#[tokio::test]
async fn a_name_no_record_names_is_still_refused() {
    let router = emulator();
    create_domain(&router, "orders").await;
    let arn = start_export(&router, "the exported domain", "orders").await;
    delete_domain(&router, "orders").await;

    let no_record = [
        ("a name nothing ever created", "never-created"),
        ("a prefix of the deleted name", "order"),
        ("the deleted name with a suffix", "orders2"),
        ("the deleted name capitalised", "Orders"),
        ("the deleted name upper-cased", "ORDERS"),
        ("the deleted name with a trailing separator", "orders-"),
        ("a domain that was created and deleted with no export", "transient"),
    ];
    create_domain(&router, "transient").await;
    delete_domain(&router, "transient").await;

    for (case, domain) in no_record {
        assert_no_such_domain(
            &format!("ListExports filtered on {case}"),
            call(&router, "ListExports", &json!({ "domainName": domain })).await,
        );
    }

    // The one name a record DOES name is served.
    assert_eq!(
        summary_arns(&ok_call(&router, "ListExports", &json!({ "domainName": "orders" })).await),
        vec![arn],
        "case the deleted domain its export names: expected that export back"
    );
}

/// A start ACTS on a domain, so it resolves the registry alone: a deleted domain is
/// refused however many exports of it are still reported, and creating the name again
/// makes the next start succeed and join that domain's page.
#[tokio::test]
async fn a_start_naming_a_deleted_domain_is_refused_until_it_exists_again() {
    let router = emulator();
    create_domain(&router, "orders").await;
    let first = start_export(&router, "the first export", "orders").await;
    delete_domain(&router, "orders").await;

    assert_no_such_domain(
        "StartDomainExport naming a deleted domain",
        call(
            &router,
            "StartDomainExport",
            &json!({ "domainName": "orders", "s3Bucket": BUCKET }),
        )
        .await,
    );
    assert_eq!(
        summary_arns(&ok_call(&router, "ListExports", &json!({ "domainName": "orders" })).await),
        vec![first.clone()],
        "case after the refused start: nothing was stored for it"
    );

    // Created again, the same name is a domain to export once more, and the new record
    // joins the ones the old domain left behind.
    create_domain(&router, "orders").await;
    let second = start_export(&router, "the export after re-creation", "orders").await;
    assert_eq!(
        summary_arns(&ok_call(&router, "ListExports", &json!({ "domainName": "orders" })).await),
        vec![first, second],
        "case after re-creating the domain: both exports are reported under its filter"
    );
}
