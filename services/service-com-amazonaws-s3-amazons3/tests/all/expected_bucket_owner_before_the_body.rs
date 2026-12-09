// SPDX-License-Identifier: CC0-1.0

//! WHEN the EXPECTED BUCKET OWNER guard is judged: before the request's own DOCUMENT.
//!
//! RULE: "the account ID of the expected bucket owner. If the account ID that you provide does
//! not match the actual owner of the bucket, the request fails with the HTTP status code 403
//! Forbidden (access denied)" (`x-amz-expected-bucket-owner`, the member almost every bucket
//! and object operation of this model binds). The guard is a statement about the request's
//! HEAD, and it is judged BEFORE the body is validated: a confused deputy's document is never
//! read, so a request whose expected owner is wrong AND whose body is one S3 would refuse is
//! answered about the OWNER — 403 `AccessDenied` — and the subresource it addressed is left
//! exactly as it was. A value that is no account id at all is the malformed PARAMETER instead
//! (400 `InvalidBucketOwnerAWSAccountID`), which is judged before the owner is compared.
//!
//! What the rule generalises over, and what the rows below therefore differ along: WHICH
//! operation carries the header, WHAT is wrong with the body (a value outside a published enum,
//! a container naming more than the one element the subresource holds, an element the published
//! schema declares nowhere, a configuration naming nothing at all), and WHICH class of wrong
//! value the header carries (a foreign account id, a value that is no account id).
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle suite in this crate owns), so what is pinned is the wire behaviour.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::bucket_ownership_controls::put_ownership_controls;

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// An account id that is NOT the one this emulator serves, so it names an owner no bucket here
/// has: twelve decimal digits, as `AccountId` carries.
const ANOTHER_ACCOUNT: &str = "123456789012";

/// A value that is no account id at all, which earns the malformed-parameter refusal instead.
const NOT_AN_ACCOUNT: &str = "not-an-account";

/// One request: the case, the subresource it addresses, and the body it carries.
struct Request {
    case: &'static str,
    uri: &'static str,
    body: String,
}

/// The requests the rule is asserted over, each carrying a body S3 would refuse on its own
/// merits — one per way a document can be wrong.
fn requests(bucket: &str) -> Vec<Request> {
    vec![
        Request {
            case: "an ObjectOwnership value outside the published set",
            uri: "?ownershipControls",
            body: format!(
                "<OwnershipControls xmlns=\"{XMLNS}\">\
                 <Rule><ObjectOwnership>NotASetting</ObjectOwnership></Rule>\
                 </OwnershipControls>"
            ),
        },
        Request {
            case: "two ownership rules, where the container describes one setting",
            uri: "?ownershipControls",
            body: format!(
                "<OwnershipControls xmlns=\"{XMLNS}\">\
                 <Rule><ObjectOwnership>ObjectWriter</ObjectOwnership></Rule>\
                 <Rule><ObjectOwnership>BucketOwnerPreferred</ObjectOwnership></Rule>\
                 </OwnershipControls>"
            ),
        },
        Request {
            case: "a Block Public Access element the published schema declares nowhere",
            uri: "?publicAccessBlock",
            body: format!(
                "<PublicAccessBlockConfiguration xmlns=\"{XMLNS}\">\
                 <BlockEverything>true</BlockEverything>\
                 </PublicAccessBlockConfiguration>"
            ),
        },
        Request {
            case: "a Block Public Access configuration naming no switch at all",
            uri: "?publicAccessBlock",
            body: format!("<PublicAccessBlockConfiguration xmlns=\"{XMLNS}\"/>"),
        },
        Request {
            case: "a tag set whose Tag names no Key",
            uri: "?tagging",
            body: format!(
                "<Tagging xmlns=\"{XMLNS}\"><TagSet><Tag><Value>v</Value></Tag></TagSet></Tagging>"
            ),
        },
        Request {
            case: "a bucket policy that is not a policy document",
            uri: "?policy",
            body: "{\"Statement\":\"not a statement\"}".to_string(),
        },
        Request {
            case: "a bucket policy that is not JSON at all",
            uri: "?policy",
            body: format!("not json for {bucket}"),
        },
    ]
}

/// `PUT /<bucket><uri>` carrying `body` and the expected-owner header when one is named.
async fn put_with_expected_owner(
    router: &MultiServiceRouter,
    bucket: &str,
    uri: &str,
    body: &str,
    expected_owner: Option<&str>,
) -> Answer {
    let headers: Vec<(&str, &str)> = expected_owner
        .map(|owner| vec![("x-amz-expected-bucket-owner", owner)])
        .unwrap_or_default();
    send(router, "PUT", &format!("/{bucket}{uri}"), &headers, body).await
}

/// The ownership controls `bucket` reports, as the payload bytes `GetBucketOwnershipControls`
/// answered — what every refused row must leave untouched.
async fn reported_ownership(router: &MultiServiceRouter, bucket: &str) -> String {
    let read = send(
        router,
        "GET",
        &format!("/{bucket}?ownershipControls"),
        &[],
        "",
    )
    .await;
    String::from_utf8_lossy(&read.body).to_string()
}

#[tokio::test]
async fn a_foreign_expected_bucket_owner_wins_over_a_body_s3_would_refuse() {
    let router = router();
    let bucket = "expected-owner-before-body";
    let created = create_bucket(&router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    // The state every refused row must leave exactly as it is: one ownership rule, put before
    // any of the rows below runs.
    let stored = put_ownership_controls(&router, bucket, &["ObjectWriter"]).await;
    assert_eq!(
        stored.status, 200,
        "the setup put must succeed, got {} with body {:?}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );
    let held = reported_ownership(&router, bucket).await;
    assert!(
        held.contains("ObjectWriter"),
        "the setup put must leave the rule the rows are asserted against, got {held:?}"
    );

    for request in requests(bucket) {
        // With the header naming another account, the OWNER is what the request is refused
        // for — never the body.
        let refused = put_with_expected_owner(
            &router,
            bucket,
            request.uri,
            &request.body,
            Some(ANOTHER_ACCOUNT),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (403, "AccessDenied".to_string()),
            "case {:?}: a foreign expected owner must win over the body, got {} {:?} with body \
             {:?}",
            request.case,
            refused.status,
            refused.error_code(),
            String::from_utf8_lossy(&refused.body)
        );

        // A value that is no account id at all is the malformed parameter, judged before the
        // owner is compared and before the body as well.
        let malformed = put_with_expected_owner(
            &router,
            bucket,
            request.uri,
            &request.body,
            Some(NOT_AN_ACCOUNT),
        )
        .await;
        assert_eq!(
            (malformed.status, malformed.error_code()),
            (400, "InvalidBucketOwnerAWSAccountID".to_string()),
            "case {:?}: a value that is no account id must be refused for the parameter, got {} \
             {:?} with body {:?}",
            request.case,
            malformed.status,
            malformed.error_code(),
            String::from_utf8_lossy(&malformed.body)
        );

        // And with NO header the body is what answers: the request is refused for the document
        // rather than for an owner, which is what makes the two rows above an ORDERING and not
        // a blanket refusal.
        let body_refusal =
            put_with_expected_owner(&router, bucket, request.uri, &request.body, None).await;
        assert_eq!(
            body_refusal.status, 400,
            "case {:?}: with no expected owner the body must be what refuses the request, got \
             {} with body {:?}",
            request.case,
            body_refusal.status,
            String::from_utf8_lossy(&body_refusal.body)
        );

        // No row of the three touched the bucket's ownership controls.
        let after = reported_ownership(&router, bucket).await;
        assert_eq!(
            after, held,
            "case {:?}: a refused request must leave the stored ownership controls as they \
             were, got {after:?}",
            request.case
        );
    }
}

#[tokio::test]
async fn the_owners_own_account_id_leaves_the_body_to_answer() {
    let router = router();
    let bucket = "expected-owner-own-account";
    create_bucket(&router, bucket, None, None).await;
    let owner = engine::emulator_account_id();

    // The guard admits the owner's own id, so a request naming it is answered by its body —
    // refused for a document S3 would refuse, served for one it accepts.
    let refused = put_with_expected_owner(
        &router,
        bucket,
        "?ownershipControls",
        &format!(
            "<OwnershipControls xmlns=\"{XMLNS}\">\
             <Rule><ObjectOwnership>NotASetting</ObjectOwnership></Rule>\
             </OwnershipControls>"
        ),
        Some(owner),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "the owner's own id must leave the body to answer, got {} with body {:?}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );

    let accepted = put_with_expected_owner(
        &router,
        bucket,
        "?ownershipControls",
        &format!(
            "<OwnershipControls xmlns=\"{XMLNS}\">\
             <Rule><ObjectOwnership>ObjectWriter</ObjectOwnership></Rule>\
             </OwnershipControls>"
        ),
        Some(owner),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "the owner's own id must let a document the API accepts through, got {} with body {:?}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );
    let held = reported_ownership(&router, bucket).await;
    assert!(
        held.contains("ObjectWriter"),
        "the accepted put must be what the bucket reports, got {held:?}"
    );
}
