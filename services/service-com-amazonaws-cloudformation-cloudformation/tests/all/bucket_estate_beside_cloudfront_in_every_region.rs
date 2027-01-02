// SPDX-License-Identifier: CC0-1.0

//! A stack that declares an Amazon S3 BUCKET beside the Amazon CloudFront resources of the
//! same estate comes up in the Region its caller addressed, whatever Region that is.
//!
//! RULE under test: **CloudFormation provisions an `AWS::S3::Bucket` by asking Amazon S3 for a
//! bucket in the STACK'S OWN Region — the create and every follow-on call a declared
//! sub-resource configuration takes — so the bucket resource reaches `CREATE_COMPLETE`, the
//! stack reaches `CREATE_COMPLETE`, `Ref` resolves to the bucket's own name, `Fn::GetAtt`
//! resolves each address that type publishes, and Amazon S3 itself holds the bucket in that
//! Region.** No resource of such a stack fails, so the resources deployed BESIDE the bucket —
//! an origin access control and the distribution over it — are reachable in their owning
//! service afterwards.
//!
//! The reported case deployed exactly that estate from a non-`us-east-1` endpoint: the bucket
//! ended `CREATE_FAILED` with Amazon S3's `AuthorizationHeaderMalformed` ("the region
//! '<signed>' is wrong; expecting '<expected>'"), its rollback could not delete the bucket
//! again, and the whole stack reached `ROLLBACK_COMPLETE` — so no CloudFront resource beside
//! it was ever reachable, although each of them had come up cleanly. A credential scope is
//! part of the signing key a request was built under, so a call signed for one Region and
//! addressed at another's endpoint is refused for its authorization header rather than served;
//! a deployment's own calls are therefore addressed at the endpoint of the Region they are
//! signed for, which is the stack's.
//!
//! What this suite adds to `crate::stack_deploys_in_the_callers_region`, which reads the same
//! Region rule over a bucket and a role: the BUCKET's own estate — the sub-resource
//! configurations whose provisioning is a further Amazon S3 call on the created bucket, the
//! values the type publishes for a client to address it by, and the CloudFront resources of the
//! reported group standing beside it, each read back from the service that owns it.
//!
//! The rows differ along what the rule generalises over: the Region the caller addresses (the
//! default one, which could never show the defect, the Region of the reported deployment, and
//! two Regions of other geographies).
//!
//! Nothing is waited out: each stack is polled to the status it settles on.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call_in, cloudfront, member, physical_resource_id_in, reported_failures, settled_stack,
    xml_blocks, xml_text, AMBIENT_ACCESS_KEY_ID, CLOUDFRONT_API_VERSION,
};
use crate::stack_lifecycle::output_value;

/// One row: the Region the caller addresses, and the stack it deploys there.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
}

/// The Regions the rule is read over. `us-east-1` is the Region a bucket carries no location
/// constraint for and the one every other suite of this target deploys in, so it is the
/// control: a deployment there reaches the same endpoint whether or not the rule holds.
const ROWS: &[Row] = &[
    Row {
        case: "the default Region, where the endpoint and the scope agree either way",
        region: "us-east-1",
        stack: "cdn-estate-default",
    },
    Row {
        case: "the Region of the reported deployment",
        region: "us-west-2",
        stack: "cdn-estate-us-west-2",
    },
    Row {
        case: "a Region of another geography",
        region: "eu-central-1",
        stack: "cdn-estate-eu-central-1",
    },
    Row {
        case: "a Region on the other side of the world",
        region: "ap-southeast-2",
        stack: "cdn-estate-ap-southeast-2",
    },
];

/// The bucket a row declares: one name per row, because a bucket name names one bucket.
fn bucket_of(row: &Row) -> String {
    format!("{}-origin", row.stack)
}

/// The AWS-managed cache policy `Managed-CachingDisabled`, named so the declared behaviour
/// carries a cache policy the service holds rather than a legacy forwarding configuration.
const CACHING_DISABLED: &str = "4135ea2d-6df8-44a3-9df3-4b5a84be39ad";

/// The origin id the row's one origin carries, and the one its behaviour targets.
const ORIGIN_ID: &str = "bucket-origin";

/// The template a row deploys: a bucket carrying the sub-resource configurations whose
/// provisioning is a FURTHER Amazon S3 call on the created bucket — its tag set
/// (`PutBucketTagging`), its versioning (`PutBucketVersioning`) and its public-access block
/// (`PutPublicAccessBlock`) — beside the CloudFront resources of the reported estate: the
/// origin access control its origin is read through and the distribution over the bucket's own
/// regional address.
fn template(row: &Row) -> String {
    json!({
        "Resources": {
            "Bucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": bucket_of(row),
                    "Tags": [{"Key": "Estate", "Value": row.stack}],
                    "VersioningConfiguration": {"Status": "Enabled"},
                    "PublicAccessBlockConfiguration": {
                        "BlockPublicAcls": true,
                        "BlockPublicPolicy": true,
                        "IgnorePublicAcls": true,
                        "RestrictPublicBuckets": true,
                    },
                },
            },
            "Access": {
                "Type": "AWS::CloudFront::OriginAccessControl",
                "Properties": {
                    "OriginAccessControlConfig": {
                        "Name": format!("{}-access", row.stack),
                        "SigningProtocol": "sigv4",
                        "SigningBehavior": "always",
                        "OriginAccessControlOriginType": "s3",
                    },
                },
            },
            "Distribution": {
                "Type": "AWS::CloudFront::Distribution",
                "Properties": {
                    "DistributionConfig": {
                        "Enabled": true,
                        "Comment": row.stack,
                        "Origins": [{
                            "Id": ORIGIN_ID,
                            "DomainName": {"Fn::GetAtt": ["Bucket", "RegionalDomainName"]},
                            "S3OriginConfig": {"OriginAccessIdentity": ""},
                            "OriginAccessControlId": {"Fn::GetAtt": ["Access", "Id"]},
                        }],
                        "DefaultCacheBehavior": {
                            "TargetOriginId": ORIGIN_ID,
                            "ViewerProtocolPolicy": "allow-all",
                            "CachePolicyId": CACHING_DISABLED,
                        },
                    },
                },
            },
        },
        "Outputs": {
            "BucketName": {"Value": {"Ref": "Bucket"}},
            "DomainName": {"Value": {"Fn::GetAtt": ["Bucket", "DomainName"]}},
            "RegionalDomainName": {"Value": {"Fn::GetAtt": ["Bucket", "RegionalDomainName"]}},
            "DualStackDomainName": {
                "Value": {"Fn::GetAtt": ["Bucket", "DualStackDomainName"]}
            },
        },
    })
    .to_string()
}

/// The attribute names the NEGATIVE arm writes in place of a declared one, none of which
/// `AWS::S3::Bucket` publishes (the type publishes `Arn`, `DomainName`,
/// `DualStackDomainName`, `RegionalDomainName` and `WebsiteURL`): a near miss of each of the
/// two address attributes, and the name a stack's own OUTPUT for such an address usually
/// carries, which is not an attribute of the bucket at all.
const UNDECLARED_ATTRIBUTES: [&str; 3] = ["RegionalDomain", "DualStackDomain", "BucketDomainName"];

/// The template the NEGATIVE arm deploys: the same bucket, and a distribution whose origin is
/// built from `attribute` — a value the bucket does not publish — so the failure belongs to the
/// DISTRIBUTION and the bucket is taken away again by the rollback.
fn template_over_an_undeclared_attribute(row: &Row, attribute: &str) -> String {
    json!({
        "Resources": {
            "Bucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": bucket_of(row)},
            },
            "Distribution": {
                "Type": "AWS::CloudFront::Distribution",
                "Properties": {
                    "DistributionConfig": {
                        "Enabled": true,
                        "Comment": row.stack,
                        "Origins": [{
                            "Id": ORIGIN_ID,
                            "DomainName": {"Fn::GetAtt": ["Bucket", attribute]},
                            "S3OriginConfig": {"OriginAccessIdentity": ""},
                        }],
                        "DefaultCacheBehavior": {
                            "TargetOriginId": ORIGIN_ID,
                            "ViewerProtocolPolicy": "allow-all",
                            "CachePolicyId": CACHING_DISABLED,
                        },
                    },
                },
            },
        },
    })
    .to_string()
}

/// One Amazon S3 request for `bucket`, at `region`'s own endpoint and signed for that Region —
/// the call a client makes to ask whether the bucket is really there, made the way a client
/// that addressed the same endpoint as the deployment makes it.
async fn bucket_read(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
    query: &str,
) -> (u16, String) {
    let host = format!("s3.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}/{bucket}{query}"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/s3/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed S3 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// Every `(LogicalResourceId, ResourceStatus)` row the stack reported, in the order
/// `DescribeStackEvents` answers them — what a client watching a deployment reads to see which
/// resource carried a failure and what became of the ones beside it.
async fn reported_rows(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (_, events) = call_in(
        router,
        region,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&events, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
            )
        })
        .collect()
}

/// The value the stack published under `key`, or a panic naming the case: every row reads its
/// outputs, and an absent one is the defect rather than a value to compare.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key).unwrap_or_else(|| {
        panic!("case {case:?}: the stack published no {key} output in {described}")
    })
}

#[tokio::test]
async fn a_bucket_estate_comes_up_in_the_region_its_caller_addressed() {
    for row in ROWS {
        let case = row.case;
        let router = crate::harness::router();
        let bucket = bucket_of(row);

        let (code, created) = call_in(
            &router,
            row.region,
            "CreateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &template(row)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        // Nothing of the estate fails, and the stack completes: the reported defect showed as a
        // failed BUCKET and a rolled-back stack, so the failures are named in the message.
        let described = settled_stack(case, &router, row.region, row.stack).await;
        let failures = reported_failures(&router, row.region, row.stack).await;
        assert!(
            failures.is_empty(),
            "case {case:?}: no resource of a stack deployed at {}'s endpoint may fail, got \
             {failures:?}",
            row.region
        );
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: a stack deployed at {}'s endpoint must reach CREATE_COMPLETE, got \
             {described}",
            row.region
        );

        // The bucket is really there, in the Region the caller addressed, and Amazon S3 says so
        // at that Region's own endpoint — for the create and for each follow-on call the
        // declared sub-resources took: the versioning the template asked for reads back.
        let (code, versioning) = bucket_read(&router, row.region, &bucket, "?versioning").await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetBucketVersioning({bucket:?}) at {}'s endpoint must answer 200, \
             got {code} {versioning}",
            row.region
        );
        assert!(
            versioning.contains("<Status>Enabled</Status>"),
            "case {case:?}: expected the declared versioning on the deployed bucket, got \
             {versioning}"
        );

        // `Ref` returns the bucket name, and each address attribute resolves to a value that
        // names that bucket — the regional and dual-stack ones naming the Region the stack
        // deployed in, and all three distinct, because they address three different surfaces.
        let published_name = published(case, &described, "BucketName");
        assert_eq!(
            published_name, bucket,
            "case {case:?}: expected Ref on the bucket to return its name, got \
             {published_name:?}"
        );
        let global = published(case, &described, "DomainName");
        let regional = published(case, &described, "RegionalDomainName");
        let dual_stack = published(case, &described, "DualStackDomainName");
        for (attribute, value) in [
            ("DomainName", &global),
            ("RegionalDomainName", &regional),
            ("DualStackDomainName", &dual_stack),
        ] {
            assert!(
                value.contains(&bucket),
                "case {case:?}: expected the {attribute} attribute to address the bucket \
                 {bucket:?}, got {value:?}"
            );
        }
        for (attribute, value) in [
            ("RegionalDomainName", &regional),
            ("DualStackDomainName", &dual_stack),
        ] {
            assert!(
                value.contains(row.region),
                "case {case:?}: expected the {attribute} attribute to address the bucket in \
                 {}, got {value:?}",
                row.region
            );
        }
        assert!(
            global != regional && regional != dual_stack && global != dual_stack,
            "case {case:?}: expected the three address attributes to differ, got {global:?}, \
             {regional:?} and {dual_stack:?}"
        );

        // ...and the CloudFront resources deployed BESIDE the bucket are reachable in the
        // service that owns them, which is what the rolled-back stack took away.
        let access = physical_resource_id_in(&router, case, row.region, row.stack, "Access").await;
        let (code, read) = cloudfront(
            &router,
            "GET",
            &format!("/{CLOUDFRONT_API_VERSION}/origin-access-control/{access}"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CloudFront must hold the origin access control {access:?} the stack \
             created, got {code} {read}"
        );
        let distribution =
            physical_resource_id_in(&router, case, row.region, row.stack, "Distribution").await;
        let (code, read) = cloudfront(
            &router,
            "GET",
            &format!("/{CLOUDFRONT_API_VERSION}/distribution/{distribution}/config"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CloudFront must hold the distribution {distribution:?} the stack \
             created, got {code} {read}"
        );
        assert!(
            read.contains(&format!("<DomainName>{regional}</DomainName>")),
            "case {case:?}: expected the distribution's origin to be the bucket's published \
             regional address {regional:?}, got {read}"
        );
    }
}

/// The other half of the same rule: a declaration the bucket's own provisioning has nothing
/// wrong with comes up even when ANOTHER resource of the stack cannot, so the failure is
/// attributed to the resource that carried it.
///
/// A distribution origin built from a bucket attribute the type does not publish is such a
/// declaration: the bucket is created, the DISTRIBUTION is what fails, and the rollback takes
/// the bucket away again — so the bucket's own rows read `CREATE_COMPLETE` then
/// `DELETE_COMPLETE` and a reader of the failed stack is pointed at the property error rather
/// than at the bucket.
///
/// The rows differ along the undeclared attribute named ([`UNDECLARED_ATTRIBUTES`]) and,
/// because the reported defect was a Region one, the deployment is made at the Region of the
/// reported case.
#[tokio::test]
async fn a_bucket_comes_up_and_is_removed_again_when_another_resource_fails() {
    let region = "us-west-2";
    for attribute in UNDECLARED_ATTRIBUTES {
        let case = attribute;
        let router = crate::harness::router();
        let row = Row {
            case,
            region,
            stack: "cdn-estate-undeclared",
        };
        let bucket = bucket_of(&row);

        let (code, created) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", row.stack),
                member(
                    "TemplateBody",
                    &template_over_an_undeclared_attribute(&row, attribute),
                ),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let described = settled_stack(case, &router, region, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::ROLLBACK_COMPLETE),
            "case {case:?}: a stack whose origin names an attribute the bucket does not publish \
             must roll back, got {described}"
        );

        // The failure belongs to the DISTRIBUTION, and to nothing else.
        let failures = reported_failures(&router, region, row.stack).await;
        let failed: Vec<&str> = failures
            .iter()
            .map(|(logical_id, _, _)| logical_id.as_str())
            .filter(|logical_id| *logical_id != row.stack)
            .collect();
        assert_eq!(
            failed,
            vec!["Distribution"],
            "case {case:?}: expected the distribution to carry the failure, got {failures:?}"
        );

        // ...while the bucket came up and was taken away again by the rollback.
        let rows = reported_rows(&router, region, row.stack).await;
        let bucket_rows: Vec<&str> = rows
            .iter()
            .filter(|(logical_id, _)| logical_id == "Bucket")
            .map(|(_, reported)| reported.as_str())
            .collect();
        for wanted in [status::CREATE_COMPLETE, status::DELETE_COMPLETE] {
            assert!(
                bucket_rows.contains(&wanted),
                "case {case:?}: expected the bucket's rows to carry {wanted}, got \
                 {bucket_rows:?}"
            );
        }
        assert!(
            !bucket_rows.contains(&status::CREATE_FAILED),
            "case {case:?}: the bucket must not be the resource that failed, got \
             {bucket_rows:?} with {failures:?}"
        );

        // And the rollback really took it away: Amazon S3 holds no bucket under that name.
        let (code, gone) = bucket_read(&router, region, &bucket, "?versioning").await;
        assert_eq!(
            code, 404,
            "case {case:?}: the rolled-back stack's bucket must be gone from Amazon S3, got \
             {code} {gone}"
        );
    }
}
