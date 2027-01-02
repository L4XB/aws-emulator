// SPDX-License-Identifier: CC0-1.0

//! What a read of a policy AWS OWNS reports once that policy's publication data has been
//! read: its id, the version it is currently published at, its two instants, the sentence
//! AWS describes it by, and the TEXT of the version `DefaultVersionId` names.
//!
//! RULE: every member a read of an `arn:aws:iam::aws:policy/` policy reports is that
//! policy's PUBLISHED value — a fact of AWS's global catalog, the same for the ARN in every
//! account and every run — so
//!
//! * `Policy$PolicyId` is the id AWS assigned the policy ("the stable and unique string
//!   identifying the policy"), not an id read off the row it sits in;
//! * `Policy$DefaultVersionId` is the version AWS currently publishes the policy at, and
//!   `Policy$CreateDate`/`Policy$UpdateDate` are the instants it was published and last
//!   revised;
//! * `Policy$Description` is the sentence AWS publishes for the policy, reported ("this
//!   element is included in the response to the GetPolicy operation") whenever the catalog
//!   holds it and absent only where it does not;
//! * `GetPolicyVersion` for the version `DefaultVersionId` names answers 200 — never the
//!   `NoSuchEntity` that is right only for a version AWS does not publish — flagged as the
//!   default, carrying the instant of that revision and the DOCUMENT the catalog holds for
//!   that version, so a 200 never drops the text a reader of the policy's grant needs.
//!
//! The suites are TABLES whose rows differ along what the rule generalises over: the path
//! the policy is published under, how far AWS has revised it (a policy still at its first
//! version through one well into the double digits), whether its description and its text
//! are read yet, and how many statements its document carries. Policies this project has
//! read AWS's data for are pinned member by member; the whole catalog is walked for the
//! last clause, so an entry that holds a version's text and serves a 200 without it fails
//! here whichever policy it is.
//!
//! What the sibling suites own and this one does not repeat: the whole-catalog projection
//! and its order (`tests/all/aws_reference_catalog_metadata.rs`), the stored LAYOUT of a
//! served document (`tests/all/published_version_stored_text.rs`) and the catalog's
//! MEMBERSHIP (`tests/all/published_catalog_membership.rs`).
//!
//! The awsQuery harness (`router`, `call`, `element`, `elements`, `document_element`) is the
//! one `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::aws_reference_catalog_metadata::assert_published_policy_id;
use crate::user_lifecycle::{call, document_element, element, elements, router};

/// One policy of AWS's catalog and the publication data a read of it must report.
struct Published {
    /// The path AWS files the policy under, as its ARN spells it.
    path: &'static str,
    /// The friendly name that identifies the policy.
    policy_name: &'static str,
    /// `Policy$PolicyId`, or `None` for a policy whose published id this project has not
    /// read — the entry then carries an id of the published FORM, which is all this suite
    /// can hold it to.
    policy_id: Option<&'static str>,
    /// `Policy$DefaultVersionId`: the version AWS currently publishes the policy at.
    default_version_id: &'static str,
    /// `Policy$CreateDate`: the instant AWS published the policy.
    created: &'static str,
    /// `Policy$UpdateDate`: the instant of the revision `default_version_id` names, which is
    /// also that version's own `PolicyVersion$CreateDate`.
    updated: &'static str,
    /// `Policy$Description`, or `None` for a policy whose published sentence this project
    /// has not read.
    description: Option<&'static str>,
}

/// The description AWS publishes for the grant the AWS X-Ray daemon relays trace segments
/// under — a sentence carrying an apostrophe, a parenthetical and an abbreviation, so the row
/// spans punctuation a reader has to reproduce as AWS writes it.
const XRAY_DAEMON_DESCRIPTION: &str = "Allow the AWS X-Ray Daemon to relay raw trace segments \
                                       data to the service's API and retrieve sampling data \
                                       (rules, targets, etc.) to be used by the X-Ray SDK.";

/// The rows.
///
/// SOURCE: the AWS Managed Policy Reference (the per-policy pages of the IAM User Guide) and
/// the data AWS's own reads of these ARNs report — each policy's id, the version it is
/// published at, the two instants of its publication history and the sentence AWS describes
/// it by. The values are written out here rather than read off the catalog, so an entry that
/// falls behind what AWS publishes fails this suite instead of agreeing with itself.
///
/// The rows span both paths an attachable policy of this catalog is published under, a
/// policy AWS has never revised through one revised fifteen times, both halves of the
/// described/undescribed split, and policies the trace sweep this suite was written for did
/// not name (`AdministratorAccess`, `AmazonSSMManagedInstanceCore`, `PowerUserAccess`).
const PUBLISHED: &[Published] = &[
    // Never revised: its default is its first version, so its two instants are one instant.
    Published {
        path: "/",
        policy_name: "AdministratorAccess",
        policy_id: Some("ANPAIWMBCKSKIEE64ZLYK"),
        default_version_id: "v1",
        created: "2015-02-06T18:39:46Z",
        updated: "2015-02-06T18:39:46Z",
        description: Some("Provides full access to AWS services and resources."),
    },
    Published {
        path: "/",
        policy_name: "AWSCloudFormationReadOnlyAccess",
        policy_id: Some("ANPAJWVBEE4I2POWLODLW"),
        default_version_id: "v7",
        created: "2015-02-06T18:39:49Z",
        updated: "2026-02-12T18:02:00Z",
        description: Some(
            "Provides access to AWS CloudFormation via the AWS Management Console.",
        ),
    },
    // Revised once: it stands at its SECOND version, so its two instants are two instants,
    // and AWS describes it in the shortest sentence of the table.
    Published {
        path: "/",
        policy_name: "AWSDenyAll",
        policy_id: Some("ANPAZKAPJZG4P43IUQ5E5"),
        default_version_id: "v2",
        created: "2019-05-01T22:36:14Z",
        updated: "2023-12-18T16:42:05Z",
        description: Some("Deny all access."),
    },
    // Revised once, years after it was published, so its two instants are years apart while its
    // default is still a single-digit version.
    Published {
        path: "/",
        policy_name: "AWSXRayDaemonWriteAccess",
        policy_id: Some("ANPAIOE47HSUE5AVBNEDM"),
        default_version_id: "v2",
        created: "2018-08-28T23:00:33Z",
        updated: "2024-02-13T21:58:30Z",
        description: Some(XRAY_DAEMON_DESCRIPTION),
    },
    Published {
        path: "/",
        policy_name: "AmazonDynamoDBFullAccess",
        policy_id: Some("ANPAINUGF2JSOSUY76KYA"),
        default_version_id: "v15",
        created: "2015-02-06T18:40:11Z",
        updated: "2021-01-29T17:38:30Z",
        description: Some(
            "Provides full access to Amazon DynamoDB via the AWS Management Console.",
        ),
    },
    Published {
        path: "/",
        policy_name: "AmazonEKS_CNI_Policy",
        policy_id: Some("ANPAJWLAS474LDBXNNTM4"),
        default_version_id: "v6",
        created: "2018-05-27T21:07:42Z",
        updated: "2026-03-04T19:12:14Z",
        description: Some(
            "This policy provides the Amazon VPC CNI Plugin (amazon-vpc-cni-k8s) the \
             permissions it requires to modify the IP address configuration on your EKS \
             worker nodes. This permission set allows the CNI to list, describe, and modify \
             Elastic Network Interfaces on your behalf. More information on the AWS VPC CNI \
             Plugin is available here: https://github.com/aws/amazon-vpc-cni-k8s",
        ),
    },
    Published {
        path: "/",
        policy_name: "AmazonSSMManagedInstanceCore",
        policy_id: Some("ANPAIXSHM2BNB2D3AXXRU"),
        default_version_id: "v2",
        created: "2019-03-15T17:22:12Z",
        updated: "2019-05-23T16:54:21Z",
        description: Some(
            "The policy for Amazon EC2 Role to enable AWS Systems Manager service core \
             functionality.",
        ),
    },
    Published {
        path: "/",
        policy_name: "PowerUserAccess",
        policy_id: Some("ANPAJYRXTHIB4FOVS3ZXS"),
        default_version_id: "v12",
        created: "2015-02-06T18:39:47Z",
        updated: "2026-02-12T17:59:14Z",
        description: Some(
            "Provides full access to AWS services and resources, but does not allow \
             management of Users and groups.",
        ),
    },
    Published {
        path: "/service-role/",
        policy_name: "AWSLambdaVPCAccessExecutionRole",
        policy_id: Some("ANPAJVTME3YLVNL72YR2K"),
        default_version_id: "v3",
        created: "2016-02-11T23:15:26Z",
        updated: "2024-01-05T22:38:26Z",
        description: Some(
            "Provides minimum permissions for a Lambda function to execute while accessing a \
             resource within a VPC - create, describe, delete network interfaces and write \
             permissions to CloudWatch Logs.",
        ),
    },
    // Two policies whose version and instants are AWS's and whose id and description this
    // project has not read: the reported id is held to the published FORM, and no
    // `Description` is reported rather than prose invented for them.
    Published {
        path: "/",
        policy_name: "AWSIoTFullAccess",
        policy_id: None,
        default_version_id: "v2",
        created: "2015-10-08T15:19:49Z",
        updated: "2022-05-19T21:39:11Z",
        description: None,
    },
    Published {
        path: "/",
        policy_name: "AmazonSSMFullAccess",
        policy_id: None,
        default_version_id: "v4",
        created: "2015-05-29T17:39:47Z",
        updated: "2023-02-23T18:04:51Z",
        description: None,
    },
];

/// One policy of AWS's catalog whose version TEXT this project has read, and actions the
/// document AWS publishes for the version its `DefaultVersionId` names grants.
///
/// SOURCE: the AWS Managed Policy Reference entry for each policy, at the version the table
/// above pins. The actions are ones that version's document carries and an earlier revision
/// of the same policy does not, so a document that fell behind the published version fails
/// here; the whole text is the catalog's, and the suite that pins its stored bytes is
/// `tests/all/published_version_stored_text.rs`.
const SERVED_ACTIONS: &[(&str, &str, &[&str])] = &[
    ("/", "AdministratorAccess", &["*"]),
    (
        "/",
        "AWSCloudFormationReadOnlyAccess",
        &["cloudformation:BatchDescribe*", "cloudformation:Detect*"],
    ),
    ("/", "AWSDenyAll", &["*"]),
    (
        "/",
        "AmazonEKS_CNI_Policy",
        &["ec2:CreateNetworkInterface", "ec2:CreateTags"],
    ),
    (
        "/",
        "AmazonSSMFullAccess",
        &[
            "ssm:*",
            "iam:GetServiceLinkedRoleDeletionStatus",
            "ssmmessages:OpenDataChannel",
        ],
    ),
    (
        "/",
        "AmazonSSMManagedInstanceCore",
        &["ssm:UpdateInstanceInformation", "ec2messages:GetMessages"],
    ),
    (
        "/",
        "PowerUserAccess",
        &[
            "account:GetGovCloudAccountInformation",
            "account:GetPrimaryEmail",
            "organizations:DescribeEffectivePolicy",
        ],
    ),
];

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(path: &str, policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{path}{policy_name}")
}

/// `GetPolicy` for `arn`, which must resolve.
async fn get_policy(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let (status, body) = call(router, "GetPolicy", &[("PolicyArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPolicy must serve a published policy, got {status}: {body}"
    );
    body
}

/// `GetPolicyVersion` for one version of `arn`.
async fn get_policy_version(
    router: &MultiServiceRouter,
    arn: &str,
    version_id: &str,
) -> (u16, String) {
    call(
        router,
        "GetPolicyVersion",
        &[("PolicyArn", arn), ("VersionId", version_id)],
    )
    .await
}

/// RULE: a published policy's id, version, instants and description are the values AWS
/// publishes for that ARN — and where a value is not read yet, the reported id still has the
/// published form and no description is invented.
#[tokio::test]
async fn a_published_policy_reports_the_metadata_aws_publishes_for_it() {
    let router = router();

    for row in PUBLISHED {
        let arn = published_arn(row.path, row.policy_name);
        let case = arn.clone();
        let body = get_policy(&router, &case, &arn).await;

        let policy_id = element(&body, "PolicyId");
        match row.policy_id {
            Some(published) => assert_eq!(
                policy_id, published,
                "case {case:?}: expected the id AWS assigned this policy, got {policy_id:?}"
            ),
            None => assert_published_policy_id(&case, &policy_id),
        }

        let version = element(&body, "DefaultVersionId");
        assert_eq!(
            version, row.default_version_id,
            "case {case:?}: expected the version AWS publishes this policy at, got \
             {version:?}"
        );
        let created = element(&body, "CreateDate");
        assert_eq!(
            created, row.created,
            "case {case:?}: expected the instant AWS published this policy, got {created:?}"
        );
        let updated = element(&body, "UpdateDate");
        assert_eq!(
            updated, row.updated,
            "case {case:?}: expected the instant of the published revision, got {updated:?}"
        );

        let described = elements(&body, "Description");
        match row.description {
            Some(sentence) => assert_eq!(
                described,
                vec![sentence.to_string()],
                "case {case:?}: expected the sentence AWS describes this policy by, got \
                 {described:?}"
            ),
            None => assert!(
                described.is_empty(),
                "case {case:?}: a policy whose description is not read reports none, got \
                 {described:?}"
            ),
        }
    }

    // The rows are not one policy's data repeated: they span several published version
    // numbers, both described and undescribed policies, and both published paths.
    let versions: ::std::collections::BTreeSet<&str> = PUBLISHED
        .iter()
        .map(|row| row.default_version_id)
        .collect();
    assert!(
        versions.len() > 3,
        "expected each policy's own published version, got {versions:?}"
    );
    let paths: ::std::collections::BTreeSet<&str> =
        PUBLISHED.iter().map(|row| row.path).collect();
    assert!(
        paths.len() > 1,
        "expected rows from more than one published path, got {paths:?}"
    );
    assert!(
        PUBLISHED.iter().any(|row| row.description.is_none())
            && PUBLISHED.iter().any(|row| row.description.is_some()),
        "expected both a described and an undescribed policy among the rows"
    );
}

/// RULE: the version a policy is published at serves the document AWS publishes for THAT
/// version — the grant a client reading a managed policy evaluates — flagged as the default
/// and carrying the instant of that revision.
#[tokio::test]
async fn the_published_version_serves_the_document_of_that_version() {
    let router = router();

    for (path, policy_name, actions) in SERVED_ACTIONS {
        let arn = published_arn(path, policy_name);
        let entry = state::aws_managed_policy(&arn)
            .unwrap_or_else(|| panic!("case {arn:?}: the catalog must publish this policy"));
        let case = format!("{arn} {}", entry.default_version_id);

        let (status, body) = get_policy_version(&router, &arn, entry.default_version_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the version AWS publishes must be served, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "IsDefaultVersion"),
            "true",
            "case {case:?}: the version GetPolicy names is the default one, got {body}"
        );
        let created = element(&body, "CreateDate");
        assert_eq!(
            created, entry.revised,
            "case {case:?}: expected the instant this version came into being, got \
             {created:?}"
        );

        let document = document_element(&body, "Document");
        for action in *actions {
            assert!(
                document.contains(&format!("\"{action}\"")),
                "case {case:?}: the published document grants {action:?}, got {document:?}"
            );
        }
    }
}

/// RULE as an invariant: wherever the catalog holds a version's text, the read of that
/// version serves it — a 200 that drops the document is the one answer no reader can act on
/// — asserted over EVERY entry of the catalog rather than over a row of it.
#[tokio::test]
async fn every_entry_whose_text_is_held_serves_it_with_its_version() {
    let router = router();
    let mut served = 0_usize;

    for entry in state::AWS_MANAGED_POLICIES {
        let Some(stored) = entry.stored_document() else {
            continue;
        };
        let arn = entry.arn();
        let case = format!("{arn} {}", entry.default_version_id);

        let (status, body) = get_policy_version(&router, &arn, entry.default_version_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the version this policy is published at must resolve, got \
             {status}: {body}"
        );
        let document = document_element(&body, "Document");
        assert_eq!(
            document, stored,
            "case {case:?}: expected the text the catalog holds for this version, got \
             {document:?}"
        );
        served += 1;
    }

    assert!(
        served > 100,
        "the catalog must hold the text of many published versions, got {served}"
    );
}
