// SPDX-License-Identifier: CC0-1.0

//! A DEPLOYED CloudFront distribution's standard logging, over the log bucket the same stack
//! declares: the grant CloudFront leaves on that bucket, read back through Amazon S3.
//!
//! RULE: a resource CloudFormation provisions carries, in the service that OWNS it, every
//! effect that service's own API gives it — so an `AWS::CloudFront::Distribution` whose
//! `Logging` names a bucket this emulator holds leaves the log-delivery account holding
//! `FULL_CONTROL` on that bucket, exactly as a distribution created through CloudFront's own
//! API does, and a declaration naming a bucket whose ACLs are DISABLED is refused by that
//! service and fails the resource.
//!
//! What makes this stack's own case worth pinning: the address a template hands CloudFront is
//! the one an `AWS::S3::Bucket`'s address attributes publish — the endpoint THIS emulator is
//! reached at with the bucket beneath it, not the host form Amazon S3's zone gives a bucket
//! (`crate::state::provisioner::data_and_storage::bucket_addresses`) — so a stack is how a
//! logging configuration comes to name a bucket in that form.
//!
//! The rows differ along what the rule generalises over: WHICH address attribute the
//! declaration takes the bucket's address from (each of the three the type publishes for its
//! REST surface) and which Object Ownership setting the bucket carries.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::LOG_DELIVERY_CANONICAL_USER_ID;

use crate::harness::{
    create_stack, failed_resource_reason, physical_resource_id, quoted_and_class, router,
    settled_stack_status, xml_blocks, xml_text, REGION,
};
use crate::stack_resource_provisioning::s3;

/// The logical ids this suite's templates use.
const LOG_BUCKET: &str = "LogBucket";
const DISTRIBUTION: &str = "Cdn";

/// The template of one case: a versioned bucket carrying `ownership`, and a distribution
/// logging into it at the address `attribute` publishes.
fn template(ownership: &str, attribute: &str) -> String {
    serde_json::json!({
        "Resources": {
            LOG_BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "VersioningConfiguration": {"Status": "Enabled"},
                    "OwnershipControls": {"Rules": [{"ObjectOwnership": ownership}]},
                },
            },
            DISTRIBUTION: {
                "Type": "AWS::CloudFront::Distribution",
                "Properties": {"DistributionConfig": {
                    "Enabled": true,
                    "Comment": "a distribution logging into the estate bucket",
                    "Logging": {
                        "Bucket": {"Fn::GetAtt": [LOG_BUCKET, attribute]},
                        "Prefix": "",
                        "IncludeCookies": false,
                    },
                    "Origins": [{
                        "Id": "the-origin",
                        "DomainName": "origin.example.com",
                        "CustomOriginConfig": {
                            "HTTPPort": 80,
                            "HTTPSPort": 443,
                            "OriginProtocolPolicy": "https-only",
                        },
                    }],
                    "DefaultCacheBehavior": {
                        "TargetOriginId": "the-origin",
                        "ViewerProtocolPolicy": "allow-all",
                        "MinTTL": 0,
                        "ForwardedValues": {
                            "QueryString": false,
                            "Cookies": {"Forward": "none"},
                        },
                    },
                }},
            },
        }
    })
    .to_string()
}

/// Every `(grantee id, permission)` pair the bucket's access control list grants, as Amazon S3
/// reports it.
async fn acl_grants(router: &MultiServiceRouter, case: &str, bucket: &str) -> Vec<(String, String)> {
    let answered = s3(router, "GET", &format!("/{bucket}?acl"), b"").await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: GetBucketAcl({bucket}) must answer 200, got {} {}",
        answered.status, answered.body
    );
    xml_blocks(&answered.body, "Grant")
        .iter()
        .map(|grant| {
            (
                xml_text(grant, "ID").unwrap_or_default(),
                xml_text(grant, "Permission").unwrap_or_default(),
            )
        })
        .collect()
}

/// RULE, for a bucket whose ACLs are ENABLED: once the stack has deployed, the log bucket's
/// ACL carries the log-delivery account's `FULL_CONTROL` beside the owner's own grant, and the
/// distribution CloudFront holds reports logging enabled against that bucket.
#[tokio::test]
async fn a_deployed_distribution_grants_log_delivery_on_the_bucket_it_logs_into() {
    let router = router();
    // Each of the three address attributes `AWS::S3::Bucket` publishes for its REST surface
    // (`published_attributes`: DomainName, DualStackDomainName, RegionalDomainName), against
    // the two Object Ownership settings that leave a bucket's ACLs enabled
    // (`smithy_query(query="shape",shape="ObjectOwnership")`).
    let rows: &[(&str, &str, &str)] = &[
        ("the IPv4 name, the bucket owner preferred", "BucketOwnerPreferred", "DomainName"),
        (
            "the dual-stack name, the bucket owner preferred",
            "BucketOwnerPreferred",
            "DualStackDomainName",
        ),
        ("the Region's name, the object writer owns", "ObjectWriter", "RegionalDomainName"),
    ];
    for (index, (case, ownership, attribute)) in rows.iter().enumerate() {
        let stack = format!("cfn-logging-estate-{index}");
        let (code, body) = create_stack(&router, &stack, &template(ownership, attribute), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?}"
        );

        let bucket = physical_resource_id(&router, case, &stack, LOG_BUCKET).await;
        let distribution = physical_resource_id(&router, case, &stack, DISTRIBUTION).await;
        let grants = acl_grants(&router, case, &bucket).await;
        assert!(
            grants.iter().any(|(id, permission)| id == LOG_DELIVERY_CANONICAL_USER_ID
                && permission == "FULL_CONTROL"),
            "case {case:?}: expected the log-delivery account to hold FULL_CONTROL on {bucket}, \
             got {grants:?}"
        );
        assert!(
            grants.len() > 1,
            "case {case:?}: expected the owner's own grant to be kept beside it, got {grants:?}"
        );

        // The distribution really runs that logging configuration: the grant is the side
        // effect of a configuration CloudFront stored, not of the template alone.
        let (code, config) = crate::harness::cloudfront(
            &router,
            "GET",
            &format!(
                "/{version}/distribution/{distribution}/config",
                version = crate::harness::CLOUDFRONT_API_VERSION
            ),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetDistributionConfig({distribution}) must answer 200, got {code} \
             {config}"
        );
        let logging = xml_blocks(&config, "Logging")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected a Logging element, got {config}"));
        assert_eq!(
            xml_text(&logging, "Enabled").as_deref(),
            Some("true"),
            "case {case:?}: expected logging to read back enabled, got {logging}"
        );
        let named = xml_text(&logging, "Bucket").unwrap_or_default();
        assert!(
            named.starts_with(&format!("{bucket}.")),
            "case {case:?}: expected the logging bucket to be the estate bucket's published \
             host, got {named:?}"
        );
    }
}

/// The complement: a declaration logging into a bucket whose ACLs are DISABLED names a bucket
/// no log could be delivered to, so CloudFront refuses the distribution and the resource fails
/// with that service's own sentence — the refusal follows the same reading of the address.
#[tokio::test]
async fn a_declaration_logging_into_a_bucket_with_acls_disabled_fails_the_resource() {
    let case = "a log bucket whose Object Ownership disables its ACLs";
    let router = router();
    let stack = "cfn-logging-estate-acls-disabled";
    let (code, body) = create_stack(
        &router,
        stack,
        &template("BucketOwnerEnforced", "DomainName"),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must be accepted, got {code} {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "case {case:?}: the stack must roll back, got {settled:?}"
    );
    let reason = failed_resource_reason(
        case,
        &router,
        REGION,
        stack,
        DISTRIBUTION,
        status::CREATE_FAILED,
    )
    .await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert!(
        quoted.contains("does not enable ACL access"),
        "case {case:?}: expected CloudFront's own sentence about the log bucket, got {quoted:?}"
    );
    assert_eq!(
        class, "InvalidRequest",
        "case {case:?}: expected the refusal to be classified as the client's, got {class:?}"
    );
}
