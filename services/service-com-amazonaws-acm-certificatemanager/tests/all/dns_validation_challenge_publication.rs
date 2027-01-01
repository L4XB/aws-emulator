// SPDX-License-Identifier: CC0-1.0

//! WHERE a `ListCertificateDomainValidations` challenge and the certificate's own detail
//! each report the CNAME a DNS-validated name is proved by, end to end over the wire
//! (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE under test: the CNAME a DNS-validated name is proved by is ONE record reported by
//! every surface that describes that name while ACM is validating it — the certificate's own
//! detail, at `DomainValidationOptions[*].ResourceRecord`, from the first read after the call
//! that minted the validation, and the `DNS` arm of the validation configuration the summary
//! reports as being IN EFFECT, `DnsValidationChallenge$ResourceRecord`, from the instant the
//! configuration the request asked for becomes it — while the validation goes on standing at
//! `PENDING_VALIDATION`. A configuration that has only been REQUESTED names that arm and
//! reports no record in it. So a client reading any surface that reports the record is handed
//! the same CNAME, and they cannot disagree about it.
//!
//! The rows span what the rule generalises over: the form of each covered name (apex,
//! subdomain, deep label, wildcard), how many names one certificate covers, how the method
//! was chosen (the top-level member, `Options`, a later `UpdateCertificateOptions`
//! migration onto DNS), whether the request needs proof of control at all (public against
//! private-CA), the page a summary falls on, and the two methods whose challenge carries no
//! CNAME at all.
//!
//! Nothing here sleeps or reads the wall clock: the outcome the clock owes the request is
//! held out so every row observes the pending validation, and every record is read back
//! twice, so no value here
//! can pass on something a reporting call minted;
//! [`crate::dns_validation_challenge_record`] holds the same rows against the certificate's
//! own detail.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_domain_validations::{
    assert_resource_record, described_validations, summaries, ACTIVE_CONFIGURATION_MEMBER,
    CONFIGURATION_MEMBER, PRIVATE_CA_ARN,
};
use crate::certificate_lifecycle::{
    call, hold_pending_validations, put_validation_configurations_in_effect_now,
    request_certificate, router_with_engine, validation_zone,
};
use crate::certificate_validation_state_machine::make_validation_due_now;
use crate::dns_validation_record_sharing::distinct_validation_records;

/// The status a validation that has not resolved stands at
/// (`com.amazonaws.acm#DomainStatus`).
const PENDING_VALIDATION: &str = "PENDING_VALIDATION";

/// One row: what it is, the `RequestCertificate` body, and the names the certificate
/// covers.
type PublicationCase<'a> = (&'a str, Value, &'a [&'a str]);

/// The `member` configuration of the summary `domain` falls on, from a whole list.
fn configuration(case: &str, list: &[Value], domain: &str, member: &str) -> Value {
    let summary = list
        .iter()
        .find(|summary| {
            summary["DomainName"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(domain))
        })
        .unwrap_or_else(|| panic!("case {case}: no summary for {domain} in {list:?}"));
    summary[member].clone()
}

/// The `DnsValidationChallenge` the configuration IN EFFECT publishes for `domain`, from a
/// whole list — asserting on the way that the configuration the request ASKED for, having
/// become the one in effect, names the same arm and reports the same record in it.
fn dns_challenge(case: &str, list: &[Value], domain: &str) -> Value {
    let requested = configuration(case, list, domain, CONFIGURATION_MEMBER);
    let active = configuration(case, list, domain, ACTIVE_CONFIGURATION_MEMBER)
        ["ValidationChallenge"]["DnsValidationChallenge"]
        .clone();
    assert_eq!(
        requested["ValidationChallenge"]["DnsValidationChallenge"],
        active,
        "case {case}: the requested configuration names the DNS arm and carries the same \
         record in it, got {requested}"
    );
    active
}

/// Every summary of one certificate, walked one page at a time, so a challenge that is
/// right only on the first page cannot pass.
async fn paged_summaries(router: &MultiServiceRouter, arn: &str, max_items: usize) -> Vec<Value> {
    let mut walked: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut body = json!({ "CertificateArn": arn, "MaxItems": max_items });
        if let Some(token) = next.as_ref() {
            body["NextToken"] = json!(token);
        }
        let (page, token) = summaries(router, &body).await;
        walked.extend(page);
        next = token;
        if next.is_none() {
            return walked;
        }
        assert!(
            walked.len() <= 64,
            "paging did not terminate after {} summaries",
            walked.len()
        );
    }
}

/// Assert the DNS arm carries the created CNAME and that the certificate's detail
/// publishes the SAME record for the name: fully populated, pointing at a target in the
/// zone this service answers challenges from.
fn assert_detail_publishes_record(case: &str, challenge: &Value, described: &Value, domain: &str) {
    let record = &described["ResourceRecord"];
    assert_eq!(
        &challenge["ResourceRecord"],
        record,
        "case {case}: the challenge carries the record the detail publishes for the name, \
         got {challenge}"
    );
    assert_resource_record(case, record, &json!(domain));
    let name = record["Name"].as_str().unwrap_or_default();
    let value = record["Value"].as_str().unwrap_or_default();
    assert!(
        !name.is_empty() && !value.is_empty(),
        "case {case}: both halves of the CNAME to publish are reported, got {record}"
    );
    // The target is a name under the validation zone the challenge surface answers from,
    // which is the zone every caller is handed whatever endpoint it reached.
    let zone = validation_zone();
    assert!(
        value.starts_with('_') && value.ends_with(&format!(".{zone}.")),
        "case {case}: expected a CNAME target in {zone}, got {value:?}"
    );
}

/// Call `UpdateCertificateOptions` with one `Options` body, requiring success.
async fn migrate_to(router: &MultiServiceRouter, case: &str, arn: &str, method: &str) {
    let (status, response) = call(
        router,
        "UpdateCertificateOptions",
        &json!({ "CertificateArn": arn, "Options": { "ValidationMethod": method } }),
    )
    .await;
    assert_eq!(
        (status, &response),
        (200, &json!({})),
        "case {case}: migrating onto {method} must succeed, got {status} {response}"
    );
}

/// The rows the rule is asserted over.
fn publication_cases() -> Vec<PublicationCase<'static>> {
    vec![
        (
            "one apex name",
            json!({ "DomainName": "example.com", "ValidationMethod": "DNS" }),
            &["example.com"],
        ),
        (
            "an apex and its www name",
            json!({
                "DomainName": "apex.example.net",
                "SubjectAlternativeNames": ["www.apex.example.net"],
                "ValidationMethod": "DNS",
            }),
            &["apex.example.net", "www.apex.example.net"],
        ),
        (
            "a wildcard beside two names, one of them deep",
            json!({
                "DomainName": "*.wild.example.org",
                "SubjectAlternativeNames": ["wild.example.org", "a.b.wild.example.org"],
                "ValidationMethod": "DNS",
            }),
            &["*.wild.example.org", "wild.example.org", "a.b.wild.example.org"],
        ),
        (
            "the method named through Options rather than the top-level member",
            json!({
                "DomainName": "options.example.io",
                "Options": { "ValidationMethod": "DNS" },
            }),
            &["options.example.io"],
        ),
        (
            "a private certificate authority, which needs no proof of control",
            json!({
                "DomainName": "private.example.co",
                "ValidationMethod": "DNS",
                "CertificateAuthorityArn": PRIVATE_CA_ARN,
            }),
            &["private.example.co"],
        ),
    ]
}

/// RULE: a DNS-validated name's summary carries the DNS arm on every page, with the
/// validation still standing at `PENDING_VALIDATION`; the certificate's own detail publishes
/// the CNAME ACM created with the challenge from the FIRST read after the call that minted
/// the validation, and so does the configuration the summary reports it UNDER — the one in
/// effect, from the instant it is in effect, while the merely asked-for configuration names the
/// arm with nothing in it until it becomes that one.
#[tokio::test]
async fn a_dns_challenge_publishes_the_cname_acm_created_with_it() {
    for (case, body, names) in publication_cases() {
        // A fresh store per row, so one row's certificate cannot explain another's.
        let (router, engine) = router_with_engine();
        let arn = request_certificate(&router, &body).await;
        // The row is about the record a PENDING validation is waiting on, so the outcome
        // the clock owes the request is held out rather than raced.
        hold_pending_validations(&engine);

        // The certificate's own detail carries every name's record on the FIRST read,
        // before any configuration is in effect — while the configuration the request ASKED for,
        // the only one reported that early, names its arm and carries nothing in it.
        let described = described_validations(&router, &arn).await;
        let (requested_only, _next) = summaries(&router, &json!({ "CertificateArn": arn })).await;
        for name in names {
            let entry = described.get(*name).unwrap_or_else(|| {
                panic!("case {case}/{name}: {name} is not a described validation")
            });
            assert_resource_record(&format!("{case}/{name}/first read"), &entry["ResourceRecord"], &json!(name));
            let requested = configuration(
                &format!("{case}/{name}/first read"),
                &requested_only,
                name,
                CONFIGURATION_MEMBER,
            );
            assert!(
                requested["ValidationChallenge"]["DnsValidationChallenge"].is_object()
                    && requested["ValidationChallenge"]["DnsValidationChallenge"]
                        ["ResourceRecord"]
                        .is_null(),
                "case {case}/{name}/first read: the configuration the request asked for names \
                 the DNS arm and carries no record under it, got {requested}"
            );
            assert!(
                configuration(
                    &format!("{case}/{name}/first read"),
                    &requested_only,
                    name,
                    ACTIVE_CONFIGURATION_MEMBER,
                )
                .is_null(),
                "case {case}/{name}/first read: no configuration is in effect yet, so none may \
                 be reported, got {requested_only:?}"
            );
        }

        // Once the requested configuration is in effect, the summary publishes that record
        // through it — whole and one summary per page alike.
        put_validation_configurations_in_effect_now(&engine);
        let (published, _next) = summaries(&router, &json!({ "CertificateArn": arn })).await;
        let paged = paged_summaries(&router, &arn, 1).await;

        let mut records: BTreeSet<String> = BTreeSet::new();
        for name in names {
            let row = format!("{case}/{name}");
            let entry = described
                .get(*name)
                .unwrap_or_else(|| panic!("case {row}: {name} is not a described validation"));
            let challenge = dns_challenge(&row, &published, name);
            assert_detail_publishes_record(&row, &challenge, entry, name);
            assert_eq!(
                dns_challenge(&format!("{row}/paged"), &paged, name),
                challenge,
                "case {row}: a page of one must carry the same challenge as the whole list"
            );
            // The record is the evidence a PENDING validation is waiting on, so the
            // configuration carrying it still stands at the pending status.
            assert_eq!(
                configuration(&row, &published, name, ACTIVE_CONFIGURATION_MEMBER)
                    ["ValidationStatus"]
                    .as_str(),
                Some(PENDING_VALIDATION),
                "case {row}: the challenge is published while the validation is still \
                 pending, got {challenge}"
            );
            records.insert(entry["ResourceRecord"]["Name"].to_string());
        }
        assert_eq!(
            records.len(),
            distinct_validation_records(names),
            "case {case}: each name being PROVEN is proved by a record of its own \
             (a wildcard name and the name it covers share one), got {records:?}"
        );

        // Reading mints nothing here either: the published challenges and the detail
        // read the same a second time.
        let (twice, _next) = summaries(&router, &json!({ "CertificateArn": arn })).await;
        assert_eq!(
            twice, published,
            "case {case}: reading the published challenges again must report the same \
             summaries"
        );
        assert_eq!(
            described_validations(&router, &arn).await,
            described,
            "case {case}: reading the detail again must report the same records"
        );
    }
}

/// RULE, on the other call that mints a challenge: a certificate MIGRATED onto DNS has its
/// challenges minted by that migration, so the first read after it reports the migration's
/// own record on the summary's arm and on the detail alike.
#[tokio::test]
async fn a_migration_onto_dns_publishes_the_challenge_it_minted() {
    let case = "a private certificate authority migrated onto DNS";
    let names = ["migrated.example.com", "alt.migrated.example.com"];
    let (router, engine) = router_with_engine();
    // Reconfiguring a certificate's options is for one ACM has issued, which a private-CA
    // request becomes once the outcome it is owed falls due.
    let arn = request_certificate(
        &router,
        &json!({
            "DomainName": names[0],
            "SubjectAlternativeNames": [names[1]],
            "ValidationMethod": "EMAIL",
            "CertificateAuthorityArn": PRIVATE_CA_ARN,
        }),
    )
    .await;
    make_validation_due_now(&engine);
    migrate_to(&router, case, &arn, "DNS").await;
    // The migration re-mints each name's validation, so the configuration it stands under
    // is one ACM has yet to put into effect.
    put_validation_configurations_in_effect_now(&engine);

    // The migration minted the records, so the first read after it carries each one.
    let (published, _next) = summaries(&router, &json!({ "CertificateArn": arn })).await;
    let described = described_validations(&router, &arn).await;
    for name in names {
        let row = format!("{case}/{name}");
        let entry = described
            .get(name)
            .unwrap_or_else(|| panic!("case {row}: {name} is not a described validation"));
        assert_detail_publishes_record(&row, &dns_challenge(&row, &published, name), entry, name);
    }
}

/// RULE, on the methods whose challenge carries no CNAME: an email-validated name's
/// challenge carries its mailbox list and validation domain alone, and an HTTP-validated
/// one carries no challenge at all, the union modelling no member for it — however long
/// the clock runs on.
#[tokio::test]
async fn the_other_challenges_carry_no_record() {
    let cases: &[(&str, &str)] = &[
        ("EMAIL", "EmailValidationChallenge"),
        ("HTTP", "DnsValidationChallenge"),
    ];
    for (method, arm) in cases {
        let (router, engine) = router_with_engine();
        let lowered = method.to_lowercase();
        let arn = request_certificate(
            &router,
            &json!({
                "DomainName": format!("{lowered}.example.com"),
                "SubjectAlternativeNames": [format!("alt.{lowered}.example.com")],
                "ValidationMethod": method,
            }),
        )
        .await;
        // Neither method mints a CNAME for a name, so neither challenge carries one. The
        // configurations are put in effect, since what a challenge reports is what ACM has done
        // under the configuration reporting it.
        put_validation_configurations_in_effect_now(&engine);

        let (list, _next) = summaries(&router, &json!({ "CertificateArn": arn })).await;
        assert_eq!(
            list.len(),
            2,
            "case {method}: both covered names are summarised, got {list:?}"
        );
        for summary in &list {
            let challenge = &summary["RequestedValidationConfiguration"]["ValidationChallenge"];
            match *method {
                "EMAIL" => {
                    let email = &challenge[arm];
                    assert!(
                        email["ResourceRecord"].is_null(),
                        "case {method}: an email challenge carries no CNAME, got {summary}"
                    );
                    assert_eq!(
                        email["ValidationDomain"],
                        summary["DomainName"],
                        "case {method}: the challenge names the domain it is about, got {summary}"
                    );
                }
                _ => assert!(
                    challenge.is_null(),
                    "case {method}: the challenge union models no member for it, got {summary}"
                ),
            }
        }
    }
}
