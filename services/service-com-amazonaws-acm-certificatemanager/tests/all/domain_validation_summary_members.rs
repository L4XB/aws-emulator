// SPDX-License-Identifier: CC0-1.0

//! WHICH MEMBER of a `DomainValidationSummary` carries a domain's validation
//! configuration, over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.ListCertificateDomainValidations`, awsJson1_1).
//!
//! RULE: every summary carries `DomainName` plus `RequestedValidationConfiguration` — the
//! method the certificate was requested with, the status that validation stands at, and the
//! challenge ARM of that method — and carries `ActiveValidationConfiguration`, the
//! configuration "currently in effect", exactly while one is: not on a read that follows the
//! request straight away, and from the instant the requested configuration takes effect on,
//! which is where the CNAME ACM minted for a DNS-validated name is reported.
//!
//! The table spans what the rule generalises over: every modelled `ValidationMethod`
//! and the absence of one, a public request (whose names nobody can prove control of)
//! against a private-CA request (which needs no proof at all), one name against three,
//! plain and wildcard names, the transient status against the clock-owed terminal one,
//! and pages cut by `MaxItems` so a member that is right only on the first element of
//! the first page cannot pass.
//!
//! The per-domain projection, the refusal classes and the paging walk are the subject
//! of [`crate::certificate_domain_validations`], whose helpers and cross-check against
//! `DescribeCertificate` this suite reuses.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::certificate_domain_validations::{
    assert_summary_matches_record, described_validations, names, reported_mailboxes, summaries,
    ACTIVE_CONFIGURATION_MEMBER, CONFIGURATION_MEMBER, DEFAULT_VALIDATION_METHOD, FAILED,
    PENDING_VALIDATION, PRIVATE_CA_ARN, VALIDATION_METHODS,
};
use crate::certificate_lifecycle::{
    hold_pending_validations, put_validation_configurations_in_effect_now, request_certificate,
    router_with_engine,
};
use crate::certificate_validation_state_machine::make_validation_due_now;

/// One row of the member table: what it is, the `RequestCertificate` body, the names
/// the certificate covers in stored order, the `ValidationMethod` its domains are
/// validated by, and the terminal `DomainStatus` the clock owes each of them.
type MemberCase<'a> = (String, Value, Vec<String>, &'a str, &'a str);

/// The member names one summary carries.
fn members(summary: &Value) -> BTreeSet<String> {
    summary
        .as_object()
        .unwrap_or_else(|| panic!("a summary is a structure, got {summary}"))
        .keys()
        .cloned()
        .collect()
}

/// Every summary of one certificate, walked one page at a time with `MaxItems`, so a
/// member that is right only on the first element of the first page cannot pass.
async fn paged_summaries(
    router: &smithy_server_runtime::MultiServiceRouter,
    arn: &str,
    max_items: usize,
) -> Vec<Value> {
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
            break walked;
        }
        assert!(
            walked.len() <= 64,
            "paging did not terminate after {} summaries",
            walked.len()
        );
    }
}

/// Assert the member rule on one summary: `DomainName` plus the requested configuration,
/// the configuration in effect beside it exactly while one is (`in_effect`), and the method,
/// status and challenge arm the stored record implies — with the CNAME ACM minted for the name
/// reported by the configuration in EFFECT, and the summary itself carrying none of it beside
/// them.
fn assert_configuration_member(
    case: &str,
    summary: &Value,
    method: &str,
    status: &str,
    in_effect: bool,
) {
    let mut expected = BTreeSet::from(["DomainName".to_string(), CONFIGURATION_MEMBER.to_string()]);
    if in_effect {
        expected.insert(ACTIVE_CONFIGURATION_MEMBER.to_string());
    }
    assert_eq!(
        members(summary),
        expected,
        "case {case}: expected exactly {expected:?}, got {summary}"
    );

    for member in [CONFIGURATION_MEMBER, ACTIVE_CONFIGURATION_MEMBER] {
        let configuration = &summary[member];
        if configuration.is_null() {
            continue;
        }
        // Whether THIS member is a configuration ACM has acted under: the one in effect always
        // is, and the asked-for one is exactly once it has come into effect.
        let carries_evidence = member == ACTIVE_CONFIGURATION_MEMBER || in_effect;
        assert_eq!(
            configuration["ValidationMethod"].as_str(),
            Some(method),
            "case {case}: expected {member} to report the ValidationMethod {method}, got {summary}"
        );
        assert_eq!(
            configuration["ValidationStatus"].as_str(),
            Some(status),
            "case {case}: expected {member} to report ValidationStatus {status}, got {summary}"
        );

        // The challenge lives under the arm of that same configuration, never beside it,
        // and the record ACM created for the name is reported by the configuration it is
        // validating the name under.
        let challenge = &configuration["ValidationChallenge"];
        match method {
            "EMAIL" => {
                let arm = &challenge["EmailValidationChallenge"];
                assert!(
                    arm.is_object(),
                    "case {case}: an email-validated domain carries the EmailValidationChallenge \
                     arm under {member}, got {summary}"
                );
                match carries_evidence {
                    // The arm names the domain this summary is ABOUT, beside whatever mailbox
                    // list the stored record holds.
                    true => {
                        assert_eq!(
                            arm["ValidationDomain"], summary["DomainName"],
                            "case {case}: {member}'s challenge names the domain it is about, got \
                             {summary}"
                        );
                        assert!(
                            reported_mailboxes(&arm["ValidationEmails"])
                                .iter()
                                .all(|mailbox| mailbox.contains('@')),
                            "case {case}: {member} names mailboxes, got {summary}"
                        );
                    }
                    // A configuration ACM has not acted under reports the arm and nothing in it.
                    false => assert!(
                        arm["ValidationDomain"].is_null() && arm["ValidationEmails"].is_null(),
                        "case {case}: {member} is not in effect, so its arm carries nothing, got \
                         {summary}"
                    ),
                }
            }
            "DNS" => {
                // The arm names the method the name stands under under either member, and the
                // CNAME ACM created for the name — the record the certificate's own detail
                // publishes at `DomainValidationOptions[*].ResourceRecord` — is reported by the
                // configuration ACM is validating the name under.
                let arm = &challenge["DnsValidationChallenge"];
                assert!(
                    arm.is_object(),
                    "case {case}: a DNS-validated domain names the DNS arm under {member}, got \
                     {summary}"
                );
                let record = &arm["ResourceRecord"];
                match carries_evidence {
                    true => {
                        assert_eq!(
                            record["Type"].as_str(),
                            Some("CNAME"),
                            "case {case}: {member} carries the CNAME to publish, got {summary}"
                        );
                        assert!(
                            !record["Name"].as_str().unwrap_or_default().is_empty()
                                && !record["Value"].as_str().unwrap_or_default().is_empty(),
                            "case {case}: both halves of that CNAME are reported, got {summary}"
                        );
                    }
                    false => assert!(
                        record.is_null(),
                        "case {case}: {member} is not in effect, so its arm carries no record, \
                         got {summary}"
                    ),
                }
            }
            "HTTP" => assert!(
                challenge.is_null(),
                "case {case}: the challenge union models no HTTP member, got {summary}"
            ),
            other => panic!("case {case}: the table named an unmodelled method {other}"),
        }
    }
}

/// The rows the member rule is asserted over: every modelled method and the absence of
/// one, against a public request (whose names the registries reserve, so nobody can
/// publish the evidence and the request fails on the first of them) and against a
/// private-CA request (which needs no proof of domain control at all, so every domain
/// ends `SUCCESS`), over one name and over three.
fn member_cases() -> Vec<MemberCase<'static>> {
    let mut cases: Vec<MemberCase<'static>> = Vec::new();
    for method in VALIDATION_METHODS {
        let lowered = method.to_lowercase();
        cases.push((
            format!("public certificate, {method} validation, three names"),
            json!({
                "DomainName": format!("*.{lowered}.example.com"),
                "SubjectAlternativeNames": [
                    format!("{lowered}.example.com"),
                    format!("api.{lowered}.example.com"),
                ],
                "ValidationMethod": method,
            }),
            vec![
                format!("*.{lowered}.example.com"),
                format!("{lowered}.example.com"),
                format!("api.{lowered}.example.com"),
            ],
            method,
            "FAILED",
        ));
        cases.push((
            format!("private certificate authority, {method} validation, one name"),
            json!({
                "DomainName": format!("private-{lowered}.example.net"),
                "ValidationMethod": method,
                "CertificateAuthorityArn": PRIVATE_CA_ARN,
            }),
            vec![format!("private-{lowered}.example.net")],
            method,
            "SUCCESS",
        ));
    }
    cases.push((
        "no validation method named, two names".to_string(),
        json!({
            "DomainName": "defaulted.example.org",
            "SubjectAlternativeNames": ["alt.defaulted.example.org"],
        }),
        vec![
            "defaulted.example.org".to_string(),
            "alt.defaulted.example.org".to_string(),
        ],
        DEFAULT_VALIDATION_METHOD,
        "FAILED",
    ));
    cases
}

/// RULE: every summary carries its requested configuration with the evidence ACM published,
/// and carries the configuration in effect — which carries that same evidence —
/// exactly while one is in effect, in the transient status and in the terminal one alike,
/// whatever the method and wherever in a page the summary falls.
#[tokio::test]
async fn every_summary_reports_the_requested_configuration() {
    for (case, body, expected_names, method, terminal) in member_cases() {
        // A fresh store per row, so one row's certificate cannot explain another's.
        let (router, engine) = router_with_engine();
        let arn = request_certificate(&router, &body).await;

        // While the outcome is still owed, the transient status is reported under that
        // same member.
        hold_pending_validations(&engine);
        let pending = paged_summaries(&router, &arn, 1).await;
        // Every covered name, in the domain-name order this operation pages in.
        let mut in_name_order = expected_names.clone();
        in_name_order.sort();
        assert_eq!(
            names(&pending),
            in_name_order,
            "case {case}: expected one summary per covered name in domain-name order, got {pending:?}"
        );
        for summary in &pending {
            let domain = summary["DomainName"].as_str().unwrap_or_default();
            assert_configuration_member(
                &format!("{case}/{domain}/pending"),
                summary,
                method,
                PENDING_VALIDATION,
                false,
            );
        }

        // Once the requested configuration has taken effect it is reported beside it, with
        // the evidence ACM published under it.
        put_validation_configurations_in_effect_now(&engine);
        for summary in &paged_summaries(&router, &arn, 1).await {
            let domain = summary["DomainName"].as_str().unwrap_or_default();
            assert_configuration_member(
                &format!("{case}/{domain}/in effect"),
                summary,
                method,
                PENDING_VALIDATION,
                true,
            );
        }

        // Once the stored instant has passed the outcome is owed whether or not anybody
        // polled, and it is reported at the very same paths.
        make_validation_due_now(&engine);
        let settled = paged_summaries(&router, &arn, 2).await;
        assert_eq!(
            settled.len(),
            pending.len(),
            "case {case}: the outcome changes statuses, never the set of names, got {settled:?}"
        );
        let described = described_validations(&router, &arn).await;
        // The name the request made primary, which is the first name ACM judges.
        let primary = body["DomainName"].as_str().unwrap_or_default().to_string();
        for summary in settled.iter() {
            let domain = summary["DomainName"].as_str().unwrap_or_default();
            let row = format!("{case}/{domain}/terminal");
            // A request ACM refuses up front carries the failed verdict on the one name
            // it stopped at — the first it could not validate, which is the primary name
            // here — so the names behind it keep the status they were waiting in, while
            // an issuance proves them all.
            let status = if terminal == FAILED && domain != primary {
                PENDING_VALIDATION
            } else {
                terminal
            };
            assert_configuration_member(&row, summary, method, status, true);

            // The other reader of the same stored record reports the same values, so
            // the member cannot be carrying a projection of its own.
            let record = described
                .get(domain)
                .unwrap_or_else(|| panic!("case {row}: {domain} is not a described domain"));
            assert_summary_matches_record(&row, summary, record, method, true);
        }
    }
}
