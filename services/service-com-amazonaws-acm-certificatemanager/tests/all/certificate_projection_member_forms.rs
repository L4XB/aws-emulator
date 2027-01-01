// SPDX-License-Identifier: CC0-1.0

//! WHAT FORM the ACM certificate projections give three modelled members, end to end over
//! the wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULES under test, each asserted over a table that spans what it generalises over:
//!
//! 1. A `ListCertificateDomainValidations` summary's requested configuration names the
//!    challenge ARM of the domain's validation method, carrying the record ACM created for
//!    that name: for a DNS-validated name the
//!    `DnsValidationChallenge` with the CNAME to publish
//!    (`ValidationConfiguration$ValidationChallenge` — "for DNS validation, contains a
//!    `DnsValidationChallenge` with the CNAME record to add"), which is the same record the
//!    certificate's own detail reports at `CertificateDetail$DomainValidationOptions[*]
//!    .ResourceRecord`.
//! 2. `DomainValidation$ValidationDomain` is the validation domain the REQUEST fixed for
//!    that name (`DomainValidationOption$ValidationDomain`, "the domain name that you want
//!    ACM to use to send you validation emails"), reported whatever validation method the
//!    certificate stands under; only a name the request named no option for falls back to
//!    what ACM derives.
//! 3. The key-usage extension lists are LISTS on every projection that models them —
//!    `CertificateDetail$KeyUsages` / `$ExtendedKeyUsages`,
//!    `CertificateSummary$KeyUsages` / `$ExtendedKeyUsages` and
//!    `X509Attributes$KeyUsages` / `$ExtendedKeyUsages` — so a certificate carrying no
//!    key-usage extension reports them EMPTY rather than leaving the member absent, and
//!    the three projections of one certificate report one set of names.
//!
//! Nothing here sleeps or reads the wall clock: a row that must observe a certificate
//! before the outcome the clock owes it holds that transition out, and a row that needs an
//! issued certificate moves the due instant the emulator itself stores.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_domain_validations::{assert_resource_record, summaries, PRIVATE_CA_ARN};
use crate::certificate_import::{generate, import, import_body, Blueprint};
use crate::certificate_lifecycle::{
    call, describe, hold_pending_validations, put_validation_configurations_in_effect_now,
    request_certificate, router_with_engine,
};
use crate::certificate_validation_state_machine::make_validation_due_now;

/// One validation-domain row: what it exercises, the `RequestCertificate` body, and the
/// `name -> ValidationDomain` pairs the certificate's detail must report.
type ValidationDomainCase<'a> = (&'a str, Value, &'a [(&'a str, &'a str)]);

/// One key-usage row: what it exercises, and the `ValidationMethod` its request asks for.
type PendingUsageCase<'a> = (&'a str, &'a str);

/// A described certificate's `DomainValidationOptions` entry for `domain`.
fn described(case: &str, detail: &Value, domain: &str) -> Value {
    detail["DomainValidationOptions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: no DomainValidationOptions in {detail}"))
        .iter()
        .find(|entry| {
            entry["DomainName"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(domain))
        })
        .unwrap_or_else(|| panic!("case {case}: {domain} is not a described validation"))
        .clone()
}

/// The summary `ListCertificateDomainValidations` reports for `domain`.
async fn summary(router: &MultiServiceRouter, case: &str, arn: &str, domain: &str) -> Value {
    let (list, _next) = summaries(router, &json!({ "CertificateArn": arn })).await;
    list.iter()
        .find(|summary| {
            summary["DomainName"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(domain))
        })
        .unwrap_or_else(|| panic!("case {case}: no summary for {domain} in {list:?}"))
        .clone()
}

/// The `CertificateSummary` `ListCertificates` reports for `arn`, listed by `body` — which
/// a certificate outside the operation's documented default key-algorithm set has to name
/// an `Includes.keyTypes` in to be listed at all.
async fn listed(router: &MultiServiceRouter, case: &str, arn: &str, body: &Value) -> Value {
    let (status, response) = call(router, "ListCertificates", body).await;
    assert_eq!(
        status, 200,
        "case {case}: ListCertificates must succeed, got {status} {response}"
    );
    response["CertificateSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: no CertificateSummaryList in {response}"))
        .iter()
        .find(|summary| summary["CertificateArn"].as_str() == Some(arn))
        .unwrap_or_else(|| panic!("case {case}: {arn} is missing from {response}"))
        .clone()
}

/// The `X509Attributes` `SearchCertificates` reports for `arn`.
async fn searched(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) = call(
        router,
        "SearchCertificates",
        &json!({ "FilterStatement": { "Filter": { "CertificateArn": arn } } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: SearchCertificates must succeed, got {status} {response}"
    );
    let results = response["Results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: no Results in {response}"));
    let result = results
        .iter()
        .find(|result| result["CertificateArn"].as_str() == Some(arn))
        .unwrap_or_else(|| panic!("case {case}: {arn} is missing from {response}"));
    result["X509Attributes"].clone()
}

/// The names a list of `{Name, ...}` objects carries — the form the DETAIL reports both
/// key-usage members in — failing the case when the member is absent rather than a list.
fn names_of_objects(case: &str, carrier: &Value, member: &str) -> Vec<String> {
    carrier[member]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: {member} must be a list, got {carrier}"))
        .iter()
        .map(|entry| entry["Name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The names a list of plain strings carries — the form the SUMMARY and the search
/// attributes report both key-usage members in — failing the case when the member is
/// absent rather than a list.
fn names_of_strings(case: &str, carrier: &Value, member: &str) -> Vec<String> {
    carrier[member]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: {member} must be a list, got {carrier}"))
        .iter()
        .map(|entry| entry.as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE 1: a DNS-validated name's configuration IN EFFECT carries the DNS challenge with
/// the CNAME to publish, which is the record the certificate's own detail reports for that
/// same name, while the configuration the request merely asked for names the arm and carries
/// no record.
#[tokio::test]
async fn a_dns_challenge_carries_the_cname_the_detail_publishes() {
    // Rows differ along the form of each covered name, how many names one certificate
    // covers, how the method was chosen (the top-level member or `Options`), and whether
    // the request needs proof of control at all.
    let cases: &[(&str, Value, &[&str])] = &[
        (
            "one apex name",
            json!({ "DomainName": "apex.example.com", "ValidationMethod": "DNS" }),
            &["apex.example.com"],
        ),
        (
            "a wildcard beside two names, one of them deep",
            json!({
                "DomainName": "*.wild.example.net",
                "SubjectAlternativeNames": ["wild.example.net", "a.b.wild.example.net"],
                "ValidationMethod": "DNS",
            }),
            &["*.wild.example.net", "wild.example.net", "a.b.wild.example.net"],
        ),
        (
            "the method named through Options rather than the top-level member",
            json!({
                "DomainName": "options.example.org",
                "Options": { "ValidationMethod": "DNS" },
            }),
            &["options.example.org"],
        ),
        (
            "a private certificate authority, which needs no proof of control",
            json!({
                "DomainName": "private.example.io",
                "ValidationMethod": "DNS",
                "CertificateAuthorityArn": PRIVATE_CA_ARN,
            }),
            &["private.example.io"],
        ),
    ];

    for (case, body, names) in cases {
        // A fresh store per row, so one row's certificate cannot explain another's.
        let (router, engine) = router_with_engine();
        let arn = request_certificate(&router, body).await;
        // The row is about what the request minted, so the outcome the clock owes it is
        // held out rather than raced.
        hold_pending_validations(&engine);
        let detail = describe(&router, &arn).await;

        for name in *names {
            let row = format!("{case}/{name}");
            let requested = summary(&router, &row, &arn, name).await
                ["RequestedValidationConfiguration"]
                .clone();
            assert_eq!(
                requested["ValidationChallenge"],
                json!({ "DnsValidationChallenge": {} }),
                "case {row}: the requested configuration names the DNS arm the request stated, \
                 carrying nothing under a configuration ACM is not validating the name under \
                 yet, got {requested}"
            );
        }

        // Once that configuration is in effect it is reported too, carrying that same CNAME.
        put_validation_configurations_in_effect_now(&engine);
        for name in *names {
            let row = format!("{case}/{name}");
            let entry = described(&row, &detail, name);
            let record = entry["ResourceRecord"].clone();
            let configuration = summary(&router, &row, &arn, name).await
                ["ActiveValidationConfiguration"]
                .clone();
            assert_eq!(
                configuration["ValidationChallenge"],
                json!({ "DnsValidationChallenge": { "ResourceRecord": record } }),
                "case {row}: the DNS arm carries the CNAME the detail publishes for the name, \
                 got {configuration}"
            );
            // And that record is the CNAME a client publishes for the name.
            assert_resource_record(&row, &entry["ResourceRecord"], &entry["DomainName"]);
        }
    }
}

/// RULE 2: the validation domain a request named for a name is reported for that name
/// whatever validation method the certificate stands under, and a name the request named
/// none for reports what ACM derives.
#[tokio::test]
async fn the_requested_validation_domain_is_reported_whatever_the_method() {
    // Rows span every modelled `ValidationMethod`
    // (`smithy_query(query="shape", shape="com.amazonaws.acm#ValidationMethod")`) and the
    // absence of one, a named option that is the parent, the grandparent and the name
    // itself, a wildcard name validated through the domain it covers, and names the
    // request named no option for at all.
    let mut cases: Vec<ValidationDomainCase<'static>> = Vec::new();
    for (case, method) in [
        ("DNS", Some("DNS")),
        ("EMAIL", Some("EMAIL")),
        ("HTTP", Some("HTTP")),
        ("no method named", None),
    ] {
        let mut body = json!({
            "DomainName": "named.a.deep.example.com",
            "SubjectAlternativeNames": [
                "apex.a.deep.example.com",
                "itself.a.deep.example.com",
                "*.wild.a.deep.example.com",
                "unnamed.a.deep.example.com",
            ],
            "DomainValidationOptions": [
                // The parent of the name.
                { "DomainName": "named.a.deep.example.com", "ValidationDomain": "a.deep.example.com" },
                // Two labels above it.
                { "DomainName": "apex.a.deep.example.com", "ValidationDomain": "deep.example.com" },
                // The name itself, which `ValidationDomain` also admits.
                { "DomainName": "itself.a.deep.example.com", "ValidationDomain": "itself.a.deep.example.com" },
                // A wildcard name is validated through the domain it covers, so a mail
                // suffix carries no wildcard label.
                { "DomainName": "*.wild.a.deep.example.com", "ValidationDomain": "*.wild.a.deep.example.com" },
            ],
        });
        if let Some(method) = method {
            body["ValidationMethod"] = json!(method);
        }
        // The last name carries no option, so it reports what ACM derives: the name
        // itself, which for every method here is also the domain whose control is proven.
        cases.push((
            case,
            body,
            &[
                ("named.a.deep.example.com", "a.deep.example.com"),
                ("apex.a.deep.example.com", "deep.example.com"),
                ("itself.a.deep.example.com", "itself.a.deep.example.com"),
                ("*.wild.a.deep.example.com", "wild.a.deep.example.com"),
                ("unnamed.a.deep.example.com", "unnamed.a.deep.example.com"),
            ],
        ));
    }

    for (case, body, expected) in &cases {
        let (router, engine) = router_with_engine();
        let arn = request_certificate(&router, body).await;
        // The row is about the validation domains the request fixed, so the clock-owed
        // mail dispatch is held out: nothing has been mailed yet.
        hold_pending_validations(&engine);
        let detail = describe(&router, &arn).await;

        for (name, validation_domain) in *expected {
            let row = format!("{case}/{name}");
            let entry = described(&row, &detail, name);
            assert_eq!(
                entry["ValidationDomain"].as_str(),
                Some(*validation_domain),
                "case {row}: expected ValidationDomain {validation_domain}, got {entry}"
            );
        }

        // A read reports; it does not change what the next read reports.
        assert_eq!(
            describe(&router, &arn).await,
            detail,
            "case {case}: two describes of one certificate must agree"
        );
    }
}

/// RULE 3: every projection reports both key-usage members as lists — empty for a
/// certificate that carries no key-usage extension — and the three projections of one
/// certificate report one set of names.
#[tokio::test]
async fn every_projection_reports_the_key_usage_lists() {
    // The names ACM reports for a certificate it issued: the Key Usage extension of a TLS
    // server certificate, and the two purposes its Extended Key Usage extension asserts
    // (`smithy_query(query="shape", shape="com.amazonaws.acm#KeyUsageName")` and
    // `...#ExtendedKeyUsageName`).
    const ISSUED_USAGES: &[&str] = &["DIGITAL_SIGNATURE", "KEY_ENCIPHERMENT"];
    const ISSUED_PURPOSES: &[&str] = &[
        "TLS_WEB_SERVER_AUTHENTICATION",
        "TLS_WEB_CLIENT_AUTHENTICATION",
    ];

    // Rows differ along what the certificate's key-usage extensions are: none at all
    // (a request ACM has not issued yet, by either of two validation methods), the set ACM
    // puts in a certificate it issues, and the set an imported certificate's own material
    // asserts.
    let pending: &[PendingUsageCase<'static>] = &[
        ("a DNS-validated request, not yet issued", "DNS"),
        ("an email-validated request, not yet issued", "EMAIL"),
    ];

    for (index, (case, method)) in pending.iter().enumerate() {
        let (router, engine) = router_with_engine();
        let arn = request_certificate(
            &router,
            &json!({
                "DomainName": format!("pending{index}.example.com"),
                "ValidationMethod": method,
            }),
        )
        .await;
        // The row is about a certificate ACM has NOT issued, so the outcome the clock
        // owes the request is held out rather than raced. Such a certificate carries no
        // key-usage extension at all, which is the EMPTY list on every projection.
        hold_pending_validations(&engine);
        assert_key_usage_members(&router, case, &arn, &json!({}), &[], &[]).await;
    }

    // A certificate ACM issued: a private-CA request needs no proof of domain control, so
    // the issuance the clock owes it is all that stands between the request and ISSUED.
    let (router, engine) = router_with_engine();
    let arn = request_certificate(
        &router,
        &json!({
            "DomainName": "issued.example.com",
            "ValidationMethod": "DNS",
            "CertificateAuthorityArn": PRIVATE_CA_ARN,
        }),
    )
    .await;
    make_validation_due_now(&engine);
    let detail = describe(&router, &arn).await;
    assert_eq!(
        detail["Status"].as_str(),
        Some("ISSUED"),
        "case an issued certificate: the fixture must reach ISSUED, got {detail}"
    );
    assert_key_usage_members(
        &router,
        "an issued certificate",
        &arn,
        &json!({}),
        ISSUED_USAGES,
        ISSUED_PURPOSES,
    )
    .await;

    // An imported certificate reports the extensions its own material asserts, which the
    // blueprint below puts in it.
    let (router, _engine) = router_with_engine();
    let generated = generate(&Blueprint {
        common_name: Some("imported.example.com"),
        key_usages: true,
        ..Blueprint::default()
    });
    let arn = import(&router, "an imported certificate", &import_body(&generated)).await;
    assert_key_usage_members(
        &router,
        "an imported certificate",
        &arn,
        // The generated material carries an EC key, which the operation's documented
        // default key-algorithm set does not cover, so the listing asks for it by name.
        &json!({ "Includes": { "keyTypes": ["EC_prime256v1"] } }),
        ISSUED_USAGES,
        ISSUED_PURPOSES,
    )
    .await;
}

/// Assert the three projections of `arn` report `usages` and `purposes` as their two
/// key-usage lists: the detail as `{Name}` objects, the listing summary and the search
/// attributes as plain names. Every member must be a LIST, so an empty expectation is the
/// empty list and never an absent member.
async fn assert_key_usage_members(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    list_body: &Value,
    usages: &[&str],
    purposes: &[&str],
) {
    let expected_usages: Vec<String> = usages.iter().map(|name| (*name).to_string()).collect();
    let expected_purposes: Vec<String> = purposes.iter().map(|name| (*name).to_string()).collect();

    let detail = describe(router, arn).await;
    let summary = listed(router, case, arn, list_body).await;
    let attributes = searched(router, case, arn).await;

    for (projection, carrier, from_objects) in [
        ("DescribeCertificate", &detail, true),
        ("ListCertificates", &summary, false),
        ("SearchCertificates", &attributes, false),
    ] {
        let row = format!("{case}/{projection}");
        let read = |member: &str| {
            if from_objects {
                names_of_objects(&row, carrier, member)
            } else {
                names_of_strings(&row, carrier, member)
            }
        };
        assert_eq!(
            read("KeyUsages"),
            expected_usages,
            "case {row}: expected KeyUsages {expected_usages:?}, got {carrier}"
        );
        assert_eq!(
            read("ExtendedKeyUsages"),
            expected_purposes,
            "case {row}: expected ExtendedKeyUsages {expected_purposes:?}, got {carrier}"
        );
    }
}
