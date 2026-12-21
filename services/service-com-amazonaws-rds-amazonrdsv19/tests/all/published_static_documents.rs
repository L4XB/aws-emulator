// SPDX-License-Identifier: CC0-1.0

//! The AWS-owned STATIC DOCUMENTS this emulator serves beside the RDS API: the published
//! IP-range document and the published RDS CA truststore bundles, driven through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! The rules under test:
//!
//! 1. A `GET` of `ip-ranges.json` answers HTTP 200 and a JSON body carrying the published
//!    envelope — `syncToken`, a `createDate` written `YYYY-MM-DD-HH-MM-SS`, a `prefixes` array
//!    whose entries each carry `ip_prefix` with a Region, an upper-case service code and a
//!    network border group, and an `ipv6_prefixes` array whose entries carry `ipv6_prefix` and
//!    the same three labels — with every CIDR parsing in its own address family.
//! 2. A `GET` of a published truststore bundle answers HTTP 200 and a PEM body whose every
//!    block is an X.509 CERTIFICATE, and a bundle path the truststore publishes nothing at is
//!    REFUSED rather than served.
//! 3. Both documents are reached the two ways a client reaches them: at the host AWS publishes
//!    each at, and — for a client configured with this emulator's one endpoint, which resolves
//!    no such name — at the same path on that endpoint. A `HEAD` answers the same response
//!    without its body.
//! 4. Both are READS: fetching one twice answers the same bytes, and neither carries a
//!    credential.
//!
//! Each table row is a distinct input along what the rules generalise over — the host the
//! request addresses, the method, which bundle is asked for, and which paths are published —
//! so no row is the specification.

use std::net::IpAddr;
use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_rds_amazonrdsv19::state::ip_ranges_document::{
    IP_RANGES_HOST, IP_RANGES_PATH,
};
use service_com_amazonaws_rds_amazonrdsv19::state::rds_truststore::{
    region_bundle_path, GLOBAL_BUNDLE_PATH, TRUSTSTORE_HOST,
};
use service_com_amazonaws_rds_amazonrdsv19::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::REGION;

/// The PEM header and footer every block of a bundle carries.
const PEM_BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const PEM_END: &str = "-----END CERTIFICATE-----";

/// A router carrying this service, with request authentication ON: these documents are fetched
/// anonymously, so the claim has to hold for a request that presents no credential at all.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

/// One document fetch, as `(status, content-type, body)`.
async fn fetch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
) -> (u16, Option<String>, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .body(bytes::Bytes::new())
        .expect("a well-formed document fetch");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    (
        status,
        content_type,
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The hosts one document is reached at: the one AWS publishes it at, and this emulator's own
/// endpoint, which a client configured with one endpoint reaches instead.
fn hosts(published: &str) -> [(&'static str, String); 2] {
    [
        ("the host AWS publishes it at", published.to_string()),
        (
            "this emulator's own endpoint",
            "127.0.0.1:9297".to_string(),
        ),
    ]
}

/// RULE 1 and 3: the IP-range document answers at either host, under a JSON media type, with
/// the published envelope and prefixes that parse in their own address family.
#[tokio::test]
async fn the_ip_range_document_is_served_with_its_published_envelope() {
    let router = emulator();

    for (case, host) in hosts(IP_RANGES_HOST) {
        let (status, content_type, body) = fetch(&router, "GET", &host, IP_RANGES_PATH).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the document answers 200, got {status} with body {body}"
        );
        assert_eq!(
            content_type.as_deref(),
            Some("application/json"),
            "case {case:?}: the document is served as JSON"
        );
        let document: Value = serde_json::from_str(&body)
            .unwrap_or_else(|error| panic!("case {case:?}: the body is JSON ({error}): {body}"));

        let token = document["syncToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the document carries a syncToken: {body}"));
        assert!(
            !token.is_empty() && token.chars().all(|character| character.is_ascii_digit()),
            "case {case:?}: syncToken is the publication time in epoch seconds, got {token:?}"
        );
        let created = document["createDate"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the document carries a createDate: {body}"));
        let fields: Vec<&str> = created.split('-').collect();
        assert_eq!(
            fields.len(),
            6,
            "case {case:?}: createDate is written YYYY-MM-DD-HH-MM-SS, got {created:?}"
        );
        assert!(
            fields
                .iter()
                .all(|field| field.chars().all(|character| character.is_ascii_digit())),
            "case {case:?}: every field of createDate is numeric, got {created:?}"
        );

        // (the list, the member its entries carry the CIDR under, whether it is IPv6)
        let lists = [
            ("prefixes", "ip_prefix", false),
            ("ipv6_prefixes", "ipv6_prefix", true),
        ];
        for (list, member, expects_v6) in lists {
            let entries = document[list]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: the document carries {list}: {body}"));
            assert!(
                !entries.is_empty(),
                "case {case:?}: {list} carries at least one prefix"
            );
            for entry in entries {
                let prefix = entry[member].as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: an entry of {list} carries {member}, got {entry}")
                });
                let (address, bits) = prefix.split_once('/').unwrap_or_else(|| {
                    panic!("case {case:?}: {prefix:?} of {list} is a CIDR block")
                });
                let parsed: IpAddr = address.parse().unwrap_or_else(|_| {
                    panic!("case {case:?}: {address:?} of {list} is an address")
                });
                assert_eq!(
                    parsed.is_ipv6(),
                    expects_v6,
                    "case {case:?}: {prefix:?} is in the list of its own address family"
                );
                let widest = if expects_v6 { 128 } else { 32 };
                assert!(
                    bits.parse::<u8>().is_ok_and(|bits| bits <= widest),
                    "case {case:?}: {prefix:?} carries a prefix length of its own family"
                );
                let service = entry["service"].as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: an entry of {list} carries a service, got {entry}")
                });
                assert_eq!(
                    service,
                    service.to_ascii_uppercase(),
                    "case {case:?}: a service code is upper case, got {service:?}"
                );
                let region = entry["region"].as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: an entry of {list} carries a region, got {entry}")
                });
                assert_eq!(
                    entry["network_border_group"].as_str(),
                    Some(region),
                    "case {case:?}: an entry carries its own network border group, got {entry}"
                );
            }
        }

        // RULE 4: the document is a READ — fetched twice it answers the same bytes.
        let (_, _, again) = fetch(&router, "GET", &host, IP_RANGES_PATH).await;
        assert_eq!(
            again, body,
            "case {case:?}: two fetches of the document answer the same bytes"
        );
        // RULE 3: a HEAD answers the same response without its body.
        let (head_status, head_type, head_body) =
            fetch(&router, "HEAD", &host, IP_RANGES_PATH).await;
        assert_eq!(
            (head_status, head_type.as_deref(), head_body.as_str()),
            (200, Some("application/json"), ""),
            "case {case:?}: a HEAD answers the same response without its body"
        );
    }
}

/// RULE 2 and 3: a published truststore bundle answers a PEM body of X.509 certificates at
/// either host, and a path the truststore publishes nothing at is refused.
#[tokio::test]
async fn every_published_truststore_bundle_is_served_as_pem() {
    let router = emulator();

    // (case, the path, whether a bundle is published there)
    let rows = [
        ("the global bundle", GLOBAL_BUNDLE_PATH.to_string(), true),
        (
            "the bundle of the Region these tests are signed for",
            region_bundle_path(REGION),
            true,
        ),
        (
            "another Region's bundle",
            region_bundle_path("eu-west-1"),
            true,
        ),
        (
            "a Region this emulator serves no endpoint in",
            region_bundle_path("xx-nowhere-9"),
            false,
        ),
        (
            "a bundle name no Region publishes",
            format!("/{REGION}/other-bundle.pem"),
            false,
        ),
        ("the host's root", "/".to_string(), false),
    ];

    for (case, path, published) in rows {
        for (where_from, host) in hosts(TRUSTSTORE_HOST) {
            // A path nothing is published at is only CLAIMED on the truststore's own host: on
            // this emulator's endpoint such a path belongs to no document at all.
            let addressed_by_host = host == TRUSTSTORE_HOST;
            if !published && !addressed_by_host {
                continue;
            }
            let case = format!("{case}, {where_from}");
            let (status, content_type, body) = fetch(&router, "GET", &host, &path).await;
            if !published {
                assert_eq!(
                    status, 404,
                    "case {case:?}: a path the truststore publishes nothing at is refused, got \
                     {status} with body {body}"
                );
                assert!(
                    body.is_empty(),
                    "case {case:?}: an absent document carries no body, got {body:?}"
                );
                continue;
            }
            assert_eq!(
                status, 200,
                "case {case:?}: the bundle answers 200, got {status} with body {body}"
            );
            assert_eq!(
                content_type.as_deref(),
                Some("application/x-pem-file"),
                "case {case:?}: the bundle is served as PEM"
            );
            let blocks = body.matches(PEM_BEGIN).count();
            assert!(
                blocks >= 1,
                "case {case:?}: the bundle carries at least one certificate, got {body:?}"
            );
            assert_eq!(
                body.matches(PEM_END).count(),
                blocks,
                "case {case:?}: every block the bundle opens is closed, got {body:?}"
            );
            // Every block is a CERTIFICATE and nothing else — no key and no other PEM label.
            assert_eq!(
                body.matches("-----BEGIN").count(),
                blocks,
                "case {case:?}: the bundle carries certificate blocks only, got {body:?}"
            );

            // RULE 4: the bundle is a READ — fetched twice it answers the same bytes.
            let (_, _, again) = fetch(&router, "GET", &host, &path).await;
            assert_eq!(
                again, body,
                "case {case:?}: two fetches of one bundle answer the same bytes"
            );
            // RULE 3: a HEAD answers the same response without its body.
            let (head_status, _, head_body) = fetch(&router, "HEAD", &host, &path).await;
            assert_eq!(
                (head_status, head_body.as_str()),
                (200, ""),
                "case {case:?}: a HEAD answers the same response without its body"
            );
        }
    }
}
