// SPDX-License-Identifier: CC0-1.0

//! How the two access point listings PARTITION an account's access points by the
//! KIND of bucket each one fronts, driven end to end over HTTP.
//!
//! The rule under test: an access point listing reports only the access points
//! over buckets of the kind the operation names — "to list access points for
//! general purpose buckets, see ListAccesspoints"
//! (`ListAccessPointsForDirectoryBuckets`), while `ListAccessPoints` "is not
//! supported by directory buckets" — and the `directoryBucket` query parameter
//! is a FILTER over that half: a bucket the store holds with none of this
//! listing's access points attached is a successful EMPTY page, and only a
//! bucket the object store does not hold is refused, because there is then no
//! bucket whose access points could be listed.
//!
//! The rows differ along what the rule generalises over: the kind of bucket an
//! access point fronts, the zone a directory bucket is placed in, how many
//! access points front one bucket (two, one, none), whether the listing names a
//! bucket at all and which kind it names, the page size the listing asks for,
//! and which of the two endpoints of this one model the listing is addressed at.
//!
//! The harness is the directory-bucket suite's: both services on one engine
//! ([`crate::object_store::ObjectStore`]), every directory bucket created
//! through Amazon S3's own `CreateBucket` over the wire, and every S3 Control
//! call made through the multi-service router a client reaches.

use std::collections::BTreeSet;

use crate::access_point_lifecycle::{Reply, REGION};
use crate::directory_bucket_access_point_scope::{
    create_body, create_directory_bucket, directory_bucket_name, express, EXPRESS_NAMESPACE,
    OTHER_ZONE, ZONE,
};
use crate::object_store::ObjectStore;

/// The path the directory-bucket listing is bound to
/// (`smithy_query(query="operation",
/// operation="ListAccessPointsForDirectoryBuckets")`: `GET
/// /v20180820/accesspointfordirectory`).
const DIRECTORY_LISTING: &str = "/v20180820/accesspointfordirectory";

/// The path the general purpose listing is bound to
/// (`smithy_query(query="operation", operation="ListAccessPoints")`: `GET
/// /v20180820/accesspoint`).
const GENERAL_LISTING: &str = "/v20180820/accesspoint";

/// The code and the status S3 Control answers a request it will not carry out
/// with.
const INVALID_REQUEST: (u16, &str) = (400, "InvalidRequest");

/// The sentence this service answers a listing naming a bucket it does not hold
/// with. Written out here rather than imported from the implementation, so this
/// suite states the wording a client reads independently of the code that builds
/// it.
const NO_SUCH_BUCKET_TO_SCOPE_BY: &str = "No access point attached to this bucket";

/// The access point names a listing reported.
fn names(reply: &Reply) -> BTreeSet<String> {
    reply.texts("Name").into_iter().collect()
}

/// The names `expected` holds, as the set a listing is compared against.
fn expected_names(expected: &[&str]) -> BTreeSet<String> {
    expected.iter().map(|name| (*name).to_string()).collect()
}

/// Create the access point `name` over `bucket` at the S3 Express control
/// endpoint, and assert it was created: the listings below report what the
/// creates recorded.
async fn create_access_point(store: &ObjectStore, case: &str, name: &str, bucket: &str) {
    let created = express(
        &store.router,
        "PUT",
        &format!("/v20180820/accesspoint/{name}"),
        &create_body(bucket, None),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected the access point {name:?} over {bucket:?} to be created, got \
         {} with body {}",
        created.status, created.body
    );
}

/// The directory-bucket listing, with `query` appended when a row asks for a
/// filter, a page size or a resumed scan.
async fn directory_listing(store: &ObjectStore, query: &str) -> Reply {
    let uri = match query.is_empty() {
        true => DIRECTORY_LISTING.to_string(),
        false => format!("{DIRECTORY_LISTING}?{query}"),
    };
    express(&store.router, "GET", &uri, "").await
}

#[tokio::test]
async fn each_listing_reports_only_the_access_points_over_its_own_kind_of_bucket() {
    let store = ObjectStore::start();

    // Two directory buckets, in two zones of the Region, and one held with no
    // access point at all; two general purpose buckets, one of them with two
    // access points.
    let busy = directory_bucket_name("busy", ZONE);
    let other_zone = directory_bucket_name("elsewhere", OTHER_ZONE);
    let bare = directory_bucket_name("bare", ZONE);
    for (case, bucket, zone) in [
        ("a directory bucket two access points front", &busy, ZONE),
        ("a directory bucket in another zone", &other_zone, OTHER_ZONE),
        ("a directory bucket with none attached", &bare, ZONE),
    ] {
        create_directory_bucket(&store, case, bucket, zone).await;
    }
    store
        .create_bucket("a general purpose bucket", REGION, "reports")
        .await;
    store
        .create_bucket("a general purpose bucket with none attached", REGION, "archive")
        .await;

    let busy_first = format!("busy--{ZONE}--xa-s3");
    let busy_second = format!("busy-audit--{ZONE}--xa-s3");
    let elsewhere = format!("elsewhere--{OTHER_ZONE}--xa-s3");
    for (case, name, bucket) in [
        ("the first access point of a directory bucket", &busy_first, &busy),
        ("the second access point of a directory bucket", &busy_second, &busy),
        ("an access point in another zone", &elsewhere, &other_zone),
    ] {
        create_access_point(&store, case, name, bucket).await;
    }
    for (case, name) in [
        ("the first access point of a general purpose bucket", "reports-ap"),
        ("the second access point of a general purpose bucket", "reports-audit-ap"),
    ] {
        create_access_point(&store, case, name, "reports").await;
    }

    let every_directory = [busy_first.as_str(), busy_second.as_str(), elsewhere.as_str()];

    // (case, the listing's query, the access points it reports, or `None` for
    // the one bucket name it refuses).
    let rows: [(&str, String, Option<Vec<&str>>); 7] = [
        (
            "every access point over a directory bucket",
            String::new(),
            Some(every_directory.to_vec()),
        ),
        (
            "scoped to a directory bucket two access points front",
            format!("directoryBucket={busy}"),
            Some(vec![busy_first.as_str(), busy_second.as_str()]),
        ),
        (
            "scoped to a directory bucket one access point fronts",
            format!("directoryBucket={other_zone}"),
            Some(vec![elsewhere.as_str()]),
        ),
        (
            "scoped to a directory bucket with none attached",
            format!("directoryBucket={bare}"),
            Some(vec![]),
        ),
        (
            // The bucket is held, so there IS a bucket whose access points
            // could be listed; it holds none this listing covers, which the
            // filter answers as an empty page.
            "scoped to a general purpose bucket that is held",
            "directoryBucket=reports".to_string(),
            Some(vec![]),
        ),
        (
            "scoped to a general purpose bucket with none attached",
            "directoryBucket=archive".to_string(),
            Some(vec![]),
        ),
        (
            "scoped to a bucket the object store does not hold",
            "directoryBucket=ghost--usw2-az1--x-s3".to_string(),
            None,
        ),
    ];

    for (case, query, reported) in &rows {
        let listed = directory_listing(&store, query).await;
        let Some(reported) = reported.as_ref() else {
            assert_eq!(
                (
                    listed.status,
                    listed.code().as_str(),
                    listed.text("Message").as_deref()
                ),
                (
                    INVALID_REQUEST.0,
                    INVALID_REQUEST.1,
                    Some(NO_SUCH_BUCKET_TO_SCOPE_BY)
                ),
                "case {case:?}: expected a listing naming a bucket that is not there to be \
                 refused, got {} with body {}",
                listed.status,
                listed.body
            );
            assert!(
                listed.texts("Name").is_empty(),
                "case {case:?}: expected no listing beside the refusal, got body {}",
                listed.body
            );
            continue;
        };
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected the listing to answer 200, got {} with body {}",
            listed.status, listed.body
        );
        assert_eq!(
            names(&listed),
            expected_names(reported),
            "case {case:?}: expected exactly {reported:?}, got body {}",
            listed.body
        );
        assert!(
            listed.text("NextToken").is_none(),
            "case {case:?}: expected no continuation token when the page holds the whole \
             listing, got body {}",
            listed.body
        );
        // Every access point this listing reports is named in the S3 Express
        // namespace, which is what an access point over a directory bucket is
        // named in: the partition is read off the bucket's kind, not off the
        // access point's name.
        for arn in listed.texts("AccessPointArn") {
            assert!(
                arn.starts_with(&format!("arn:aws:{EXPRESS_NAMESPACE}:")),
                "case {case:?}: expected every reported access point to be named in the S3 \
                 Express namespace, got {arn:?}"
            );
        }

        // A read may not change what a later reader sees: the same listing
        // answers the same page again.
        let again = directory_listing(&store, query).await;
        assert_eq!(
            (again.status, names(&again)),
            (listed.status, names(&listed)),
            "case {case:?}: expected a repeated listing to answer identically, got body {}",
            again.body
        );
    }

    // The other half of the partition: the general purpose listing reports the
    // access points over general purpose buckets and none of the directory
    // ones, both unscoped and scoped to a bucket of its own kind.
    for (case, uri, reported) in [
        (
            "the general purpose listing, unscoped",
            GENERAL_LISTING.to_string(),
            vec!["reports-ap", "reports-audit-ap"],
        ),
        (
            "the general purpose listing, scoped to its bucket",
            format!("{GENERAL_LISTING}?bucket=reports"),
            vec!["reports-ap", "reports-audit-ap"],
        ),
        (
            "the general purpose listing, scoped to a bucket with none attached",
            format!("{GENERAL_LISTING}?bucket=archive"),
            vec![],
        ),
    ] {
        let listed = store.s3control(REGION, "GET", &uri, "").await;
        assert_eq!(
            (listed.status, names(&listed)),
            (200, expected_names(&reported)),
            "case {case:?}: expected exactly {reported:?}, got {} with body {}",
            listed.status,
            listed.body
        );
    }

    // And the two halves together are the account's access points: nothing is
    // reported by both listings, and nothing by neither.
    let directory_half = names(&directory_listing(&store, "").await);
    let general_half = names(&store.s3control(REGION, "GET", GENERAL_LISTING, "").await);
    assert!(
        directory_half.is_disjoint(&general_half),
        "expected the two listings to report disjoint sets, got {directory_half:?} and \
         {general_half:?}"
    );
    let both: BTreeSet<String> = directory_half.union(&general_half).cloned().collect();
    assert_eq!(
        both,
        expected_names(&[
            busy_first.as_str(),
            busy_second.as_str(),
            elsewhere.as_str(),
            "reports-ap",
            "reports-audit-ap",
        ]),
        "expected the two listings together to report every access point of the account, got \
         {both:?}"
    );
}

#[tokio::test]
async fn the_directory_listing_pages_through_its_half_at_every_page_size() {
    let store = ObjectStore::start();
    let bucket = directory_bucket_name("paged", ZONE);
    create_directory_bucket(&store, "the paged listing", &bucket, ZONE).await;
    store
        .create_bucket("a general purpose bucket", REGION, "reports")
        .await;

    // Three access points over the directory bucket, and one over a general
    // purpose bucket that no page of this listing may report.
    let paged: Vec<String> = (0..3)
        .map(|at| format!("paged-{at}--{ZONE}--xa-s3"))
        .collect();
    for name in &paged {
        create_access_point(&store, "a paged access point", name, &bucket).await;
    }
    create_access_point(&store, "an access point of the other half", "reports-ap", "reports").await;
    let every_paged: BTreeSet<String> = paged.iter().cloned().collect();

    // One row per page size the member admits: the default (`MaxResults` 0,
    // which names no page size), one, as many as the half holds, and the
    // modelled maximum (`MaxResults`, range 0..1000).
    for page_size in [0usize, 1, 2, 3, 1000] {
        let mut walked: BTreeSet<String> = BTreeSet::new();
        let mut query = match page_size {
            0 => String::new(),
            size => format!("maxResults={size}"),
        };
        let mut pages = 0;
        loop {
            let listed = directory_listing(&store, &query).await;
            assert_eq!(
                listed.status, 200,
                "case page size {page_size}: expected the page to answer 200, got {} with body \
                 {}",
                listed.status, listed.body
            );
            let page = names(&listed);
            let capped = match page_size {
                0 => every_paged.len(),
                size => size.min(every_paged.len()),
            };
            assert!(
                page.len() <= capped,
                "case page size {page_size}: expected at most {capped} entries on a page, got \
                 {page:?}"
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= every_paged.len() + 1,
                "case page size {page_size}: expected the scan to end, got {pages} pages"
            );
            match listed.text("NextToken") {
                Some(token) => {
                    query = match page_size {
                        0 => format!("nextToken={token}"),
                        size => format!("maxResults={size}&nextToken={token}"),
                    }
                }
                None => break,
            }
        }
        assert_eq!(
            walked, every_paged,
            "case page size {page_size}: expected paging to cover exactly the access points \
             over the directory bucket, got {walked:?}"
        );
    }

    // A token this service did not issue names no position in the scan, and is
    // refused as the request this service will not carry out rather than served
    // as a first page — under this service's own code, not the request
    // boundary's.
    let refused = directory_listing(&store, "nextToken=not-a-token").await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (INVALID_REQUEST.0, INVALID_REQUEST.1),
        "expected a token this service did not issue to be refused, got {} with body {}",
        refused.status,
        refused.body
    );
}

#[tokio::test]
async fn the_directory_listing_answers_whichever_endpoint_addressed_it() {
    // One model, two endpoints: the listing is the same operation at both, so
    // the same half of the account's access points is reported at either.
    let store = ObjectStore::start();
    let bucket = directory_bucket_name("either", ZONE);
    create_directory_bucket(&store, "either endpoint", &bucket, ZONE).await;
    let name = format!("either--{ZONE}--xa-s3");
    create_access_point(&store, "either endpoint", &name, &bucket).await;

    let at_express = directory_listing(&store, "").await;
    let at_general = store.s3control(REGION, "GET", DIRECTORY_LISTING, "").await;
    for (case, listed) in [
        ("the S3 Express control endpoint", &at_express),
        ("the general purpose control endpoint", &at_general),
    ] {
        assert_eq!(
            (listed.status, names(listed)),
            (200, expected_names(&[name.as_str()])),
            "case {case:?}: expected the directory listing to report the account's directory \
             access point, got {} with body {}",
            listed.status,
            listed.body
        );
    }
}
