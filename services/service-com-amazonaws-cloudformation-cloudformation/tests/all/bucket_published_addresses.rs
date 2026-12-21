// SPDX-License-Identifier: CC0-1.0

//! The ADDRESSES an `AWS::S3::Bucket` publishes, read off the stack that deployed it.
//!
//! The rule under test: every address a stack publishes for a bucket is the HOST Amazon S3
//! serves that surface of the bucket under, in the form the type's *Return values* section
//! publishes an example of — `DomainName` the global `<bucket>.s3.amazonaws.com`,
//! `DualStackDomainName` the IPv6 `<bucket>.s3.dualstack.<Region>.amazonaws.com`,
//! `RegionalDomainName` the Region's `<bucket>.s3.<Region>.amazonaws.com` and `WebsiteURL` the
//! website endpoint's `http://<bucket>.s3-website-<Region>.amazonaws.com`. The bucket is a LABEL
//! of each of them — the virtual-hosted address of its surface — which is what every client that
//! reads one back relies on: an SDK, a CloudFront origin's `DomainName` and a
//! `LoggingConfig$Bucket` each read the bucket's name out of the labels in front of the
//! endpoint.
//!
//! So each case asserts both halves: the FORM of each published value, and that a request made
//! AT the published REST address really reaches the bucket the stack created — a write and a
//! read back through it, which is what the object store claims for the virtual-hosted address of
//! a bucket it holds (`service::addressed_in_host`).
//!
//! What the rows span: three bucket names of different shape — a plain one, one carrying dots
//! (whose name is then several labels of the published host rather than one), and one spelled
//! like Amazon S3's own endpoint label — each read back from an emulator reached at a different
//! endpoint base (served on no port at all, two loopback addresses with a port, a bracketed IPv6
//! address with a port, a named host with a port), because the address a bucket is published at
//! is the bucket's own and not the endpoint's: the same four values are published whichever base
//! the stack was deployed through.
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter, UNSERVED_URL_BASE};

use crate::stack_lifecycle::{
    create_stack, describe_stack, output_value, router, wait_for_the_transition, xml_text, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The emulator bases the published addresses are read at: the base an emulator embedded in
/// another process reports for itself ([`UNSERVED_URL_BASE`]), and the authority forms a served
/// one is reached at — two loopback addresses, a bracketed IPv6 address, and a name. None of
/// them may change what the stack publishes for its bucket.
const SERVED_BASES: &[(&str, &str)] = &[
    ("served on no port at all", UNSERVED_URL_BASE),
    ("a loopback address with a port", "https://127.0.0.1:9297"),
    ("another loopback address with a port", "https://127.0.0.2:38251"),
    ("a bracketed IPv6 address with a port", "https://[::1]:8443"),
    ("a named host with a port", "https://aws-emulator.test:9297"),
];

/// The bucket names the rule is read over: a plain name, one carrying dots (several labels of
/// the published host, which is one bucket's name and not a host of its own), and one spelled
/// like Amazon S3's own endpoint label.
const BUCKETS: &[(&str, &str, &str)] = &[
    ("a plain name", "Plain", "published-plain-bucket"),
    ("a name carrying dots", "Dotted", "published.dotted.bucket"),
    ("a name spelled like the endpoint", "Endpoint", "s3-published-bucket"),
];

/// The object each case writes through the published address and reads back: a key under a
/// prefix, so the path beneath the bucket carries a separator of its own.
const KEY: &str = "assets/index.html";

/// The bytes of that object.
const BODY: &[u8] = b"<!doctype html><title>published</title>";

/// The status Amazon S3 answers a caller its bucket grants nothing to, and the code it words
/// that refusal with — what an UNSIGNED read of a private bucket earns at the published address.
const ANONYMOUS_READ_STATUS: u16 = 403;
const ANONYMOUS_READ_CODE: &str = "AccessDenied";

/// The DNS suffix Amazon S3's endpoints live in, which every host it publishes for a bucket is
/// named under — read from the template rules rather than spelled again here, so this suite and
/// the values it reads back carry one spelling.
const URL_SUFFIX: &str =
    ::service_com_amazonaws_cloudformation_cloudformation::state::template::URL_SUFFIX;

/// The four attributes that type publishes an address under, which every case reads back as an
/// output of its stack.
const ADDRESS_ATTRIBUTES: [&str; 4] =
    ["DomainName", "DualStackDomainName", "RegionalDomainName", "WebsiteURL"];

/// What each of [`ADDRESS_ATTRIBUTES`] must carry for `bucket` in `region`, in the form that
/// type's *Return values* section publishes an example of (see this module's header) — paired
/// with its attribute, in that same order.
fn published_addresses(bucket: &str, region: &str) -> Vec<(&'static str, String)> {
    vec![
        ("DomainName", format!("{bucket}.s3.{URL_SUFFIX}")),
        (
            "DualStackDomainName",
            format!("{bucket}.s3.dualstack.{region}.{URL_SUFFIX}"),
        ),
        (
            "RegionalDomainName",
            format!("{bucket}.s3.{region}.{URL_SUFFIX}"),
        ),
        (
            "WebsiteURL",
            format!("http://{bucket}.s3-website-{region}.{URL_SUFFIX}"),
        ),
    ]
}

/// The emulator served at `base`, which is what `ctx.endpoint()` answers and so what an address
/// a handler PUBLISHES from the endpoint would be built from.
fn router_served_at(base: &str) -> MultiServiceRouter {
    let mut router = router();
    router.set_url_base(
        EndpointUrl::parse(base).unwrap_or_else(|| panic!("{base:?} is a usable emulator base")),
    );
    router
}

/// One answer of a request made AT a published address.
struct Answered {
    status: u16,
    body: String,
}

/// Drive one request at the published REST host `host`, with `path` beneath it, signed for `s3`
/// when `signed` — which is how a client that was handed the address reaches it.
async fn at_published_host(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    body: &[u8],
    signed: bool,
) -> Answered {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    if signed {
        request = request.header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        );
    }
    let request = request
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed request at the published address");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(&response.into_body()).to_string(),
    }
}

/// The template one case deploys: every bucket of [`BUCKETS`], with each of its four published
/// addresses read back as an output.
fn template() -> String {
    let mut template = String::from("Resources:\n");
    for (_case, logical_id, bucket) in BUCKETS {
        template.push_str(&format!(
            "  {logical_id}:\n    Type: AWS::S3::Bucket\n    Properties:\n      \
             BucketName: {bucket}\n"
        ));
    }
    template.push_str("Outputs:\n");
    for (_case, logical_id, _bucket) in BUCKETS {
        for attribute in ADDRESS_ATTRIBUTES {
            template.push_str(&format!(
                "  {logical_id}{attribute}:\n    Value: !GetAtt {logical_id}.{attribute}\n"
            ));
        }
    }
    template
}

#[tokio::test]
async fn a_buckets_published_addresses_are_the_hosts_amazon_s3_serves_it_under() {
    for (base_case, base) in SERVED_BASES {
        let router = router_served_at(base);
        let stack_name = "published-bucket-addresses";

        let (status_code, created) = create_stack(&router, stack_name, &template(), &[]).await;
        assert_eq!(
            status_code, 200,
            "case {base_case:?}: CreateStack must answer 200, got {status_code} {created}"
        );
        wait_for_the_transition().await;

        let (status_code, described) = describe_stack(&router, stack_name).await;
        assert_eq!(
            status_code, 200,
            "case {base_case:?}: DescribeStacks must answer 200, got {status_code} {described}"
        );
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {base_case:?}: the stack must reach CREATE_COMPLETE, got {described}"
        );

        for (bucket_case, logical_id, bucket) in BUCKETS {
            let case = format!("{base_case} / {bucket_case}");
            for (attribute, expected) in published_addresses(bucket, REGION) {
                let published = output_value(&described, &format!("{logical_id}{attribute}"));
                assert_eq!(
                    published.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: output {attribute} must publish the host Amazon S3 serves \
                     that surface of the bucket under, expected {expected:?}, got {published:?}"
                );
            }

            // The whole of the rule: a client handed the published REST address reaches the
            // bucket the stack created there — it writes an object through it and reads it back.
            let host = format!("{bucket}.s3.{REGION}.{URL_SUFFIX}");
            let written =
                at_published_host(&router, "PUT", &host, &format!("/{KEY}"), BODY, true).await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: a write at the published address {host:?} must answer 200, got {} \
                 {}",
                written.status, written.body
            );
            let read =
                at_published_host(&router, "GET", &host, &format!("/{KEY}"), b"", true).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: a read at the published address {host:?} must answer 200, got {} \
                 {}",
                read.status, read.body
            );
            assert_eq!(
                read.body.as_bytes(),
                BODY,
                "case {case:?}: the object written through {host:?} must read back, got {:?}",
                read.body
            );

            // And an UNSIGNED read of that private bucket is REFUSED there rather than answered:
            // the address answers, and what it answers is Amazon S3's own refusal, which is what
            // a client reading the published address directly is told.
            let anonymous =
                at_published_host(&router, "GET", &host, &format!("/{KEY}"), b"", false).await;
            assert_eq!(
                anonymous.status, ANONYMOUS_READ_STATUS,
                "case {case:?}: an unsigned read at {host:?} must answer \
                 {ANONYMOUS_READ_STATUS}, got {} {}",
                anonymous.status, anonymous.body
            );
            assert!(
                anonymous.body.contains(ANONYMOUS_READ_CODE),
                "case {case:?}: an unsigned read at {host:?} must be refused \
                 {ANONYMOUS_READ_CODE}, got {}",
                anonymous.body
            );
        }
    }
}
