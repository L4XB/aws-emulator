// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RESOLUTION every instant this service reports carries.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a
//! client sees, not what a handler returns. The harness comes from
//! [`super::domain_lifecycle`] and the package helpers from
//! [`super::package_associations`] and [`super::package_association_state`]; this
//! suite adds no second copy of either.
//!
//! The rule under test, over a SET of answers rather than one recorded call: a
//! timestamp this service's answers carry is published at the resolution the service
//! reports one at — millisecond, the granularity its recorded answers carry — and never
//! at the finer resolution the host clock reads. Asserted over every epoch-second
//! number in the whole answer of seven operations spanning the package, the association
//! and the domain surfaces, because one encoder writes them all.

use serde_json::{json, Value};

use super::domain_lifecycle::{create_baseline, Answer, Emulator, PREFIX};
use super::package_association_state::{content_in_place, in_place};
use super::package_associations::{
    create_package, package_key, PACKAGE_BUCKET, PACKAGE_CONTENT, PACKAGE_TYPES,
};
use super::package_dissociation::{dissociate_one, domains_of_package, packages_of_domain};

/// Above this many seconds since the epoch a number in one of these answers is an
/// instant: 2001-09-09, long before any instant this emulator can report, and far above
/// every counted or sized value these shapes carry.
const EARLIEST_INSTANT: f64 = 1_000_000_000.0;

/// How many digits after the decimal point an instant at millisecond resolution carries.
const MILLISECOND_DIGITS: usize = 3;

/// Every epoch-second instant `value` carries, with the path it sits at and the TEXT the
/// answer carried it as — the text, rather than a scaled double, is what says how many
/// digits were published, and a failure names the member that carried it.
fn instants(value: &Value, path: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Number(number) => {
            if number.as_f64().is_some_and(|seconds| seconds >= EARLIEST_INSTANT) {
                found.push((path.to_string(), number.to_string()));
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                instants(item, &format!("{path}[{index}]"), found);
            }
        }
        Value::Object(members) => {
            for (name, member) in members {
                instants(member, &format!("{path}.{name}"), found);
            }
        }
        _ => {}
    }
}

/// Assert every instant `body` carries sits on a whole millisecond, and that it carries
/// at least one — so a row cannot pass by reporting no instant at all.
fn reports_whole_milliseconds(body: &Value, case: &str) {
    let mut found: Vec<(String, String)> = Vec::new();
    instants(body, "$", &mut found);
    assert!(
        !found.is_empty(),
        "case {case}: expected the answer to carry an instant, got {body:?}"
    );
    for (path, seconds) in found {
        // The shortest rendering that round-trips the published double, so an instant
        // written at millisecond resolution renders with at most three decimals and one
        // carrying the host clock's finer precision renders with more.
        let decimals = seconds
            .split_once('.')
            .map(|(_, fraction)| fraction.len())
            .unwrap_or_default();
        assert!(
            decimals <= MILLISECOND_DIGITS,
            "case {case}: expected {path} at millisecond resolution (at most \
             {MILLISECOND_DIGITS} decimals), got {seconds}"
        );
    }
}

/// `CreatePackage`: `POST /2021-01-01/packages`, answered in full — the sibling helper
/// answers only the id the create minted, and this suite asserts over the whole body.
async fn created_package(emulator: &Emulator, name: &str, package_type: &str) -> Answer {
    emulator.given_object(PACKAGE_BUCKET, &package_key(name), PACKAGE_CONTENT);
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages"),
            Some(json!({
                "PackageName": name,
                "PackageType": package_type,
                "PackageSource": {
                    "S3BucketName": PACKAGE_BUCKET,
                    "S3Key": package_key(name),
                },
            })),
        )
        .await
}

#[tokio::test]
async fn every_reported_instant_sits_on_a_whole_millisecond() {
    let emulator = Emulator::new();
    let domain = "instant-resolution";
    create_baseline(&emulator, domain).await;

    // The create's own answer, which carries the two instants a package record keeps.
    let created = created_package(&emulator, "instant-package", PACKAGE_TYPES[0]).await;
    assert_eq!(
        created.status, 200,
        "case CreatePackage: expected 200, got {} with {:?}",
        created.status, created.body
    );
    reports_whole_milliseconds(&created.body, "CreatePackage");
    let package_id = created.body["PackageDetails"]["PackageID"]
        .as_str()
        .expect("the create answers with the id it minted")
        .to_string();
    content_in_place(&emulator, &package_id, "CreatePackage").await;

    // A second package, so the read of the whole set reports more than one row.
    let other = create_package(&emulator, "instant-other", PACKAGE_TYPES[1]).await;
    content_in_place(&emulator, &other, "the second package").await;

    let described = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({})),
        )
        .await;
    reports_whole_milliseconds(&described.body, "DescribePackages");

    let history = emulator
        .call(
            "GET",
            &format!("{PREFIX}/packages/{package_id}/history"),
            None,
        )
        .await;
    reports_whole_milliseconds(&history.body, "GetPackageVersionHistory");

    // The association's own answer, and then each of the two listings that report it.
    let associated = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/associate/{package_id}/{domain}"),
            Some(json!({})),
        )
        .await;
    reports_whole_milliseconds(&associated.body, "AssociatePackage");

    // Once the association is in place, each of the two listings reports it — and the
    // removal below is a change the domain can take, the one it started having landed.
    in_place(&emulator, domain, &package_id, "the association landing").await;

    let for_package = domains_of_package(&emulator, &package_id, "ListDomainsForPackage").await;
    reports_whole_milliseconds(&json!(for_package), "ListDomainsForPackage");

    let for_domain = packages_of_domain(&emulator, domain, "ListPackagesForDomain").await;
    reports_whole_milliseconds(&json!(for_domain), "ListPackagesForDomain");

    // The removal's answer carries the instant the association was last touched at, so
    // the rule holds for the call that takes a package off a domain as well.
    let removed = dissociate_one(&emulator, domain, &package_id).await;
    reports_whole_milliseconds(&removed.body, "DissociatePackage");

    // And a read of the domain itself, whose own records carry instants of their own.
    let read = emulator.describe(domain).await;
    reports_whole_milliseconds(&read.body, "DescribeDomain");
}
