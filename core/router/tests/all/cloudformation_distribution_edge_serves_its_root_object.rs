// SPDX-License-Identifier: CC0-1.0

//! A CloudFront distribution a CloudFormation stack PROVISIONED serves its private Amazon S3
//! origin's default root object at the `DomainName` that stack published, across the three
//! services on one engine.
//!
//! RULE: a resource a stack reports created is the resource the owning service holds and
//! serves, so the address a stack publishes for a client to drive traffic through
//! (`Fn::GetAtt <Distribution>.DomainName`) is the address the owning service answers viewer
//! traffic on, and a viewer request there is answered by that distribution's own data plane:
//! the distribution root asks the origin for the object `DefaultRootObject` names, the fetch
//! is made on the distribution's behalf under the origin access control its origin names, and
//! a later declaration of a different `DefaultRootObject`, applied in place, changes what the
//! SAME published address serves while the distribution keeps the identity the stack reported.
//! A reader holding no credential, reading the same object straight at the origin bucket, is
//! refused by Amazon S3 in its own vocabulary, because the bucket's document grants only the
//! distribution.
//!
//! Only a cross-service suite can state this: CloudFormation drives the creates and publishes
//! the outputs, CloudFront mints the id, opens the address and serves the edge, and Amazon S3
//! holds the object and the document that locks it. The CloudFormation crate's own
//! `cloudformation_provisions_cloudfront_resources` suite stops at the control plane — that
//! the ids the stack hands back are the ones CloudFront answers to — and the CloudFront
//! suites beside it (`cloudfront_oac_s3_origin_edge`,
//! `cloudfront_oac_locked_bucket_blocks_direct_reads`) create their distribution through
//! CloudFront's own API, so neither says that a distribution a TEMPLATE declared is serving at
//! the name the stack published.
//!
//! Its closest sibling, `cloudformation_cloudfront_published_edge_address`, DOES dial the
//! address a stack published, over the stack's own S3 origin: what the published address is
//! and that it answers the origin's object is pinned there, and is asserted here only as the
//! ground the three legs this suite owns stand on. Those legs are what no suite in the tree
//! states: that the distribution ROOT resolves to the object `DefaultRootObject` names while a
//! path below the root keeps naming its own object, that an IN-PLACE stack update of that one
//! member changes what the same address serves without changing the resource's identity or its
//! published address, and that the origin the edge reads under the stack's origin access
//! control refuses the same read to a client holding no credential. The post-DELETE leg of the
//! same trajectory — that `GetDistribution` on the deleted stack's distribution is refused
//! `NoSuchDistribution` — is `cloudformation_provisions_cloudfront_resources`' subject, which
//! drives the delete of a declared distribution to that refusal already, so it is not repeated
//! here.
//!
//! The rows differ along what the rule generalises over: the form of the key
//! `DefaultRootObject` names (a bare name, a nested prefix), the bytes of the object, and the
//! template language the declaration is written in (JSON, YAML) — and each row is driven
//! through the whole trajectory, so the one published address is shown serving the declared
//! root object, serving a path below the root unrewritten, serving the NEW root object after an
//! in-place update, and refusing a direct unsigned reader at the origin.
//!
//! Every expected value is computed here from what the row declares. The distribution's id and
//! published address are CloudFront's to mint: what is asserted about the address is its FORM
//! (a `host:port` a client can dial), that the stack's output, CloudFront's own read and the
//! listener this emulator opened all name the same one, and what it answers.

use std::sync::Arc;

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

use super::cloudformation_cloudfront_handler_supplied_config_members::{
    cloudformation, settled_stack,
};
use super::cloudfront_dialled_edge_address_over_a_private_s3_origin::dial;
use super::cloudfront_oac_s3_origin_edge::{
    awaited_deployment, call, edge_listener_authority, is_published_edge_address, put_object,
    regional_endpoint, view, API_VERSION, CLOUDFRONT_HOST,
};
use super::query_wire::{element, opt_element, outputs_of, physical_ids_of};

/// The logical ids every row declares its four resources under.
const BUCKET: &str = "OriginBucket";
const OAC: &str = "OriginAccess";
const DISTRIBUTION: &str = "Cdn";
const BUCKET_POLICY: &str = "OriginBucketPolicy";

/// The AWS-managed cache policy `Managed-CachingDisabled`, whose TTLs are all zero: every
/// viewer request under it reaches the origin, so each row is served the origin's own answer
/// rather than one held at the edge.
const CACHING_DISABLED: &str = "4135ea2d-6df8-44a3-9df3-4b5a84be39ad";

/// The origin id each row's one origin carries, and the one its behaviour targets.
const ORIGIN_ID: &str = "the-origin-bucket";

/// The code and the message Amazon S3 refuses a read nothing granted with (Amazon S3 "Error
/// responses"). Both are entirely fixed text: such a read names no principal, so there is
/// nothing of the request in either.
const ACCESS_DENIED: &str = "AccessDenied";
const ACCESS_DENIED_MESSAGE: &str = "Access Denied";

/// What the edge reports as the outcome of an answer the ORIGIN produced for this request.
const MISS: &str = "Miss from cloudfront";

/// The three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them, with request authentication as `authenticated` says.
fn emulator(engine: &Arc<engine::InMemoryEngine>, authenticated: bool) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(authenticated);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(engine),
    ));
    router
}

/// One row: the key the declaration names as its `DefaultRootObject`, the key it names after
/// the in-place update, the bytes of each, and how the template is written.
struct Row {
    case: &'static str,
    /// The template body, with the bucket and the key `DefaultRootObject` names passed in, so
    /// the create and the update of a row are the SAME declaration but for that one value.
    template: fn(&str, &str) -> String,
    /// The key the create's `DefaultRootObject` names, and the bytes stored under it.
    first_key: &'static str,
    first_body: &'static str,
    /// The key the update's `DefaultRootObject` names, and the bytes stored under it.
    second_key: &'static str,
    second_body: &'static str,
}

/// The JSON row's template: a private, encrypted bucket, an origin access control, a
/// distribution whose one S3 origin reaches that bucket through the control, and the bucket's
/// own document granting only this distribution.
fn json_template(bucket: &str, root_object: &str) -> String {
    ::serde_json::json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": bucket,
                    "BucketEncryption": {"ServerSideEncryptionConfiguration": [
                        {"ServerSideEncryptionByDefault": {"SSEAlgorithm": "AES256"}}
                    ]},
                    "PublicAccessBlockConfiguration": {
                        "BlockPublicAcls": true,
                        "BlockPublicPolicy": true,
                        "IgnorePublicAcls": true,
                        "RestrictPublicBuckets": true
                    }
                }
            },
            OAC: {
                "Type": "AWS::CloudFront::OriginAccessControl",
                "Properties": {"OriginAccessControlConfig": {
                    "Name": format!("{bucket}-origin-access"),
                    "OriginAccessControlOriginType": "s3",
                    "SigningBehavior": "always",
                    "SigningProtocol": "sigv4"
                }}
            },
            DISTRIBUTION: {
                "Type": "AWS::CloudFront::Distribution",
                "Properties": {"DistributionConfig": {
                    "Enabled": true,
                    "Comment": "a stack's own content delivery",
                    "PriceClass": "PriceClass_100",
                    "DefaultRootObject": root_object,
                    "Origins": [{
                        "Id": ORIGIN_ID,
                        "DomainName": {"Fn::GetAtt": [BUCKET, "RegionalDomainName"]},
                        "S3OriginConfig": {"OriginAccessIdentity": ""},
                        "OriginAccessControlId": {"Fn::GetAtt": [OAC, "Id"]}
                    }],
                    "DefaultCacheBehavior": {
                        "TargetOriginId": ORIGIN_ID,
                        "ViewerProtocolPolicy": "allow-all",
                        "CachePolicyId": CACHING_DISABLED,
                        "AllowedMethods": ["GET", "HEAD"]
                    }
                }}
            },
            BUCKET_POLICY: {
                "Type": "AWS::S3::BucketPolicy",
                "Properties": {
                    "Bucket": {"Ref": BUCKET},
                    "PolicyDocument": {"Version": "2012-10-17", "Statement": [{
                        "Sid": "AllowCloudFrontServicePrincipal",
                        "Effect": "Allow",
                        "Principal": {"Service": "cloudfront.amazonaws.com"},
                        "Action": "s3:GetObject",
                        "Resource": {"Fn::Sub": format!("${{{BUCKET}.Arn}}/*")},
                        "Condition": {"StringEquals": {"AWS:SourceArn": {"Fn::Sub":
                            format!(
                                "arn:aws:cloudfront::${{AWS::AccountId}}:distribution/\
                                 ${{{DISTRIBUTION}}}"
                            )
                        }}}
                    }]}
                }
            }
        },
        "Outputs": {
            "DistributionId": {"Value": {"Ref": DISTRIBUTION}},
            "DomainName": {"Value": {"Fn::GetAtt": [DISTRIBUTION, "DomainName"]}},
            "BucketDomainName": {"Value": {"Fn::GetAtt": [BUCKET, "RegionalDomainName"]}}
        }
    })
    .to_string()
}

/// The YAML row's template: the same estate, declared in the other template language, so the
/// rule is shown to hold however the declaration is written.
fn yaml_template(bucket: &str, root_object: &str) -> String {
    [
        "AWSTemplateFormatVersion: '2010-09-09'".to_string(),
        "Resources:".to_string(),
        format!("  {BUCKET}:"),
        "    Type: AWS::S3::Bucket".to_string(),
        "    Properties:".to_string(),
        format!("      BucketName: {bucket}"),
        "      BucketEncryption:".to_string(),
        "        ServerSideEncryptionConfiguration:".to_string(),
        "          - ServerSideEncryptionByDefault:".to_string(),
        "              SSEAlgorithm: AES256".to_string(),
        "      PublicAccessBlockConfiguration:".to_string(),
        "        BlockPublicAcls: true".to_string(),
        "        BlockPublicPolicy: true".to_string(),
        "        IgnorePublicAcls: true".to_string(),
        "        RestrictPublicBuckets: true".to_string(),
        format!("  {OAC}:"),
        "    Type: AWS::CloudFront::OriginAccessControl".to_string(),
        "    Properties:".to_string(),
        "      OriginAccessControlConfig:".to_string(),
        format!("        Name: {bucket}-origin-access"),
        "        OriginAccessControlOriginType: s3".to_string(),
        "        SigningBehavior: always".to_string(),
        "        SigningProtocol: sigv4".to_string(),
        format!("  {DISTRIBUTION}:"),
        "    Type: AWS::CloudFront::Distribution".to_string(),
        "    Properties:".to_string(),
        "      DistributionConfig:".to_string(),
        "        Enabled: true".to_string(),
        "        Comment: a stack's own content delivery".to_string(),
        "        PriceClass: PriceClass_100".to_string(),
        format!("        DefaultRootObject: {root_object}"),
        "        Origins:".to_string(),
        format!("          - Id: {ORIGIN_ID}"),
        format!("            DomainName: !GetAtt {BUCKET}.RegionalDomainName"),
        "            S3OriginConfig:".to_string(),
        "              OriginAccessIdentity: ''".to_string(),
        format!("            OriginAccessControlId: !GetAtt {OAC}.Id"),
        "        DefaultCacheBehavior:".to_string(),
        format!("          TargetOriginId: {ORIGIN_ID}"),
        "          ViewerProtocolPolicy: allow-all".to_string(),
        format!("          CachePolicyId: {CACHING_DISABLED}"),
        "          AllowedMethods:".to_string(),
        "            - GET".to_string(),
        "            - HEAD".to_string(),
        format!("  {BUCKET_POLICY}:"),
        "    Type: AWS::S3::BucketPolicy".to_string(),
        "    Properties:".to_string(),
        format!("      Bucket: !Ref {BUCKET}"),
        "      PolicyDocument:".to_string(),
        "        Version: '2012-10-17'".to_string(),
        "        Statement:".to_string(),
        "          - Sid: AllowCloudFrontServicePrincipal".to_string(),
        "            Effect: Allow".to_string(),
        "            Principal:".to_string(),
        "              Service: cloudfront.amazonaws.com".to_string(),
        "            Action: s3:GetObject".to_string(),
        format!("            Resource: !Sub '${{{BUCKET}.Arn}}/*'"),
        "            Condition:".to_string(),
        "              StringEquals:".to_string(),
        format!(
            "                'AWS:SourceArn': !Sub \
             'arn:aws:cloudfront::${{AWS::AccountId}}:distribution/${{{DISTRIBUTION}}}'"
        ),
        "Outputs:".to_string(),
        "  DistributionId:".to_string(),
        format!("    Value: !Ref {DISTRIBUTION}"),
        "  DomainName:".to_string(),
        format!("    Value: !GetAtt {DISTRIBUTION}.DomainName"),
        "  BucketDomainName:".to_string(),
        format!("    Value: !GetAtt {BUCKET}.RegionalDomainName"),
        String::new(),
    ]
    .join("\n")
}

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a bare root-object key, declared in JSON",
        template: json_template,
        first_key: "first.html",
        first_body: "the first root object\n",
        second_key: "second.html",
        second_body: "the second root object\n",
    },
    Row {
        case: "a root-object key under a nested prefix, declared in YAML",
        template: yaml_template,
        first_key: "site/home/index.html",
        first_body: "<html>the nested root object</html>",
        second_key: "site/home/next.html",
        second_body: "<html>the nested root object, again</html>",
    },
];

/// Every row: the distribution the stack provisioned serves the root object its template
/// declared, at the address the stack published, and an in-place change of that declaration
/// changes what the same address serves.
#[tokio::test]
async fn a_stack_provisioned_distribution_serves_its_declared_root_object() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // The setup plane: authentication off, so each call carries a credential scope (which is
    // what names the Region and routes it) without a computed signature. The VIEWER and the
    // direct reads go through the authenticating plane, which is what makes the signature
    // CloudFront puts on its origin fetch the subject.
    let setup = emulator(&engine, false);
    let readers = emulator(&engine, true);

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack = format!("cfn-edge-estate-{index}");
        let bucket = format!("cfn-edge-origin-{index}");

        // 1. The stack creates the whole estate: the private bucket, the origin access
        //    control, the distribution over it, and the document that admits only that
        //    distribution.
        let (status, created) = cloudformation(
            &setup,
            "CreateStack",
            &[
                ("StackName", &stack),
                ("TemplateBody", &(row.template)(&bucket, row.first_key)),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {created}"
        );
        let described = settled_stack(&setup, &stack, case).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {described}"
        );

        // 2. The content the distribution serves, written into the bucket the stack created.
        for (key, body) in [
            (row.first_key, row.first_body),
            (row.second_key, row.second_body),
        ] {
            put_object(&setup, case, &bucket, key, body, &[]).await;
        }

        // 3. What the stack PUBLISHED: the distribution's id and the address a client drives
        //    traffic through it at.
        let outputs = outputs_of(&described);
        let (_, resources) =
            cloudformation(&setup, "DescribeStackResources", &[("StackName", &stack)]).await;
        let physical = physical_ids_of(&resources);
        let id = physical
            .get(DISTRIBUTION)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no {DISTRIBUTION} in {resources}"));
        assert_eq!(
            outputs.get("DistributionId"),
            Some(&id),
            "case {case:?}: expected the stack to publish the distribution's own id, got {:?}",
            outputs.get("DistributionId")
        );
        let domain = outputs
            .get("DomainName")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no DomainName output in {described}"));

        // The address is one this emulator ANSWERS on — the authority of the listener it
        // opened for this distribution — and CloudFront's own read of the resource reports the
        // same one, so the stack is a relay of the address rather than a second author of it.
        assert!(
            is_published_edge_address(&domain),
            "case {case:?}: expected the published DomainName to be an address a client can \
             dial, got {domain:?}"
        );
        assert_eq!(
            edge_listener_authority(&engine, &id).as_deref(),
            Some(domain.as_str()),
            "case {case:?}: expected the published DomainName to be the address this emulator \
             opened for {id}, got {:?}",
            edge_listener_authority(&engine, &id)
        );
        let read = call(
            &setup,
            "cloudfront",
            CLOUDFRONT_HOST,
            "GET",
            &format!("/{API_VERSION}/distribution/{id}"),
            &[],
            Bytes::new(),
        )
        .await;
        assert_eq!(
            read.element("DomainName"),
            domain,
            "case {case:?}: expected CloudFront's own read to report the published address, got \
             {:?}",
            read.text()
        );
        assert_eq!(
            read.element("DefaultRootObject"),
            row.first_key,
            "case {case:?}: expected the declared DefaultRootObject to reach CloudFront, got \
             {:?}",
            read.text()
        );
        // The host the edge reads the origin at, as CloudFront holds it: what the template's
        // `Fn::GetAtt [<bucket>, RegionalDomainName]` resolved to. The assertion is the
        // PROPERTY the rule needs — the bucket output names the very origin this distribution
        // reads — rather than the spelling that attribute happens to carry, which is the
        // subject of its own open issue.
        let origin_host = element(&element(&read.text(), "Origins"), "DomainName");
        assert!(
            !origin_host.is_empty(),
            "case {case:?}: expected the distribution to report the origin it reads, got {:?}",
            read.text()
        );

        // 4. The viewer: nothing but the published address, no credential of any kind. The
        //    distribution root is answered with the object the declaration named, and a path
        //    BELOW the root is answered with the object that path names — the root object is
        //    what the root resolves to, not a rewrite of every path.
        awaited_deployment(&setup, case, &id).await;
        let served = view(&readers, &domain, "/").await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: expected the root object through the published address, got {} with \
             {:?}",
            served.status,
            served.text()
        );
        assert_eq!(
            served.text(),
            row.first_body,
            "case {case:?}: expected the declared root object's bytes, got {:?}",
            served.text()
        );
        assert_eq!(
            served.header("x-cache"),
            MISS,
            "case {case:?}: expected the answer to be the origin's own, got X-Cache {:?}",
            served.header("x-cache")
        );
        let below = view(&readers, &domain, &format!("/{}", row.second_key)).await;
        assert_eq!(
            below.text(),
            row.second_body,
            "case {case:?}: expected the path below the root to name its own object, got {} with \
             {:?}",
            below.status,
            below.text()
        );

        // … and the same answer to a client that holds nothing but the published address and
        // OPENS A CONNECTION to it, which is the one thing an in-process dispatch cannot show:
        // the address a stack output hands a client is an address this emulator accepts
        // viewer traffic on.
        let dialled = dial(case, &domain, &domain, "/").await;
        assert_eq!(
            dialled.status, 200,
            "case {case:?}: expected the dialled published address to serve the root object, got \
             {} with {:?}",
            dialled.status, dialled.body
        );
        assert_eq!(
            dialled.body, row.first_body,
            "case {case:?}: expected the declared root object's bytes over the viewer's own \
             connection, got {:?}",
            dialled.body
        );

        // 5. The direct reader, holding no credential, at the origin bucket itself: the
        //    document grants the distribution and nobody else, so Amazon S3 refuses it in its
        //    own vocabulary and the object's bytes do not leave the origin. The edge's own
        //    answer above is the positive control — the object is there and readable — so this
        //    refusal is an authorization answer rather than a missing object. WHICH clause of
        //    the document drives it is `cloudfront_oac_locked_bucket_blocks_direct_reads`'s
        //    subject, which tables the conditions; here it is the other half of the one estate:
        //    the content the stack publishes through the distribution is not published beside
        //    it at the origin.
        // The two relays of one value agree: what the stack published for the bucket is the
        // host the distribution's own configuration reads the origin at. A CONSISTENCY check
        // only — it says nothing about whether that host is an address anything answers on,
        // which is the subject of the open issue about that attribute.
        assert_eq!(
            outputs.get("BucketDomainName").map(String::as_str),
            Some(origin_host.as_str()),
            "case {case:?}: expected the bucket output to name the origin the distribution \
             reads, got {:?}",
            outputs.get("BucketDomainName")
        );
        for (addressing, host, path) in [
            (
                "path-style",
                regional_endpoint(),
                format!("/{bucket}/{}", row.first_key),
            ),
            (
                "virtual-hosted-style",
                origin_host.clone(),
                format!("/{}", row.first_key),
            ),
        ] {
            let direct = view(&readers, &host, &path).await;
            assert_eq!(
                direct.status,
                403,
                "case {case:?} ({addressing}): expected HTTP 403 from a credential-free read of \
                 the origin, got {} with {:?}",
                direct.status,
                direct.text()
            );
            assert_eq!(
                direct.element("Code"),
                ACCESS_DENIED,
                "case {case:?} ({addressing}): expected {ACCESS_DENIED}, got {:?}",
                direct.text()
            );
            assert_eq!(
                direct.element("Message"),
                ACCESS_DENIED_MESSAGE,
                "case {case:?} ({addressing}): expected {ACCESS_DENIED_MESSAGE:?}, got {:?}",
                direct.element("Message")
            );
            assert!(
                !direct.text().contains(row.first_body),
                "case {case:?} ({addressing}): a refused read must not carry the object's bytes, \
                 got {:?}",
                direct.text()
            );
        }

        // 6. The IN-PLACE update: the same declaration naming the other key as its root
        //    object. The distribution keeps the identity and the address the stack published,
        //    and the same address now serves the other object.
        let (status, updated) = cloudformation(
            &setup,
            "UpdateStack",
            &[
                ("StackName", &stack),
                ("TemplateBody", &(row.template)(&bucket, row.second_key)),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {updated}"
        );
        let described = settled_stack(&setup, &stack, case).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("UPDATE_COMPLETE"),
            "case {case:?}: expected the stack to reach UPDATE_COMPLETE, got {described}"
        );
        let outputs = outputs_of(&described);
        assert_eq!(
            outputs.get("DistributionId"),
            Some(&id),
            "case {case:?}: expected the in-place update to keep the distribution's id, got {:?}",
            outputs.get("DistributionId")
        );
        assert_eq!(
            outputs.get("DomainName"),
            Some(&domain),
            "case {case:?}: expected the in-place update to keep the published address, got {:?}",
            outputs.get("DomainName")
        );
        awaited_deployment(&setup, case, &id).await;
        let served = view(&readers, &domain, "/").await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: expected the new root object through the same address, got {} with \
             {:?}",
            served.status,
            served.text()
        );
        assert_eq!(
            served.text(),
            row.second_body,
            "case {case:?}: expected the UPDATED root object's bytes, got {:?}",
            served.text()
        );
        let dialled = dial(case, &domain, &domain, "/").await;
        assert_eq!(
            dialled.body, row.second_body,
            "case {case:?}: expected the UPDATED root object over the viewer's own connection to \
             the same published address, got {} with {:?}",
            dialled.status, dialled.body
        );
    }
}
