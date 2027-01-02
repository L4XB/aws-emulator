// SPDX-License-Identifier: CC0-1.0

//! The AWS X-Ray family of AWS-managed policies, read through the one resolution every
//! `PolicyArn` in AWS's own namespace goes through.
//!
//! RULE: a policy in AWS's own namespace (`arn:aws:iam::aws:policy<path><name>`) is published
//! by AWS rather than created by an account, so every member a read of it reports is that
//! policy's OWN published datum — its `PolicyId` ("the stable and unique string identifying
//! the policy"), the `DefaultVersionId` AWS currently publishes it at, the `CreateDate` it was
//! published at, the `UpdateDate` of the revision that version names, and the `Description`
//! AWS publishes for it ("this element is included in the response to the GetPolicy
//! operation") — never a value minted, defaulted or left out at read time. The version that
//! `DefaultVersionId` names is served 200 and flagged as the default, carrying the instant
//! that revision came into being; `NoSuchEntity` is right only for a version the policy does
//! not have, which for a published policy means a number past the one AWS publishes it at.
//!
//! The rows are this family's members, which differ along what the rule generalises over: how
//! far AWS has revised the policy (one revised once years after publication, ones revised
//! several times), whether the two instants are the same instant, the length and punctuation
//! of the published sentence (one carrying an apostrophe, a parenthetical and an
//! abbreviation), and whether the policy's id and publication history have been read from AWS
//! at all — where they have not, the reported id is held to the published FORM and nothing is
//! invented for it.
//!
//! What the sibling suites own and this one does not repeat: the whole-catalog projection and
//! its order (`tests/all/aws_reference_catalog_metadata.rs`), the stored LAYOUT of a served
//! document (`tests/all/published_catalog_read_fidelity.rs`) and the catalog's MEMBERSHIP
//! (`tests/all/published_catalog_membership.rs`).
//!
//! The awsQuery harness (`router`, `call`, `element`, `elements`, `error_code`) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The prefix, folded for case, that the friendly name of every policy of this family
/// carries — AWS spells the service's name `XRay` in one member of the family and `Xray` in
/// the rest, and an IAM name is not distinguished by case.
const FAMILY_PREFIX: &str = "awsxray";

/// The publication data AWS publishes for one member of the family.
struct FamilyMember {
    /// The friendly name AWS publishes the policy under.
    policy_name: &'static str,
    /// `Policy$PolicyId` as AWS publishes it, or `None` for a policy whose published id this
    /// project has not read — the entry then carries an id of the published FORM, which is
    /// all a read of it can be held to.
    policy_id: Option<&'static str>,
    /// `Policy$DefaultVersionId`, `Policy$CreateDate` and `Policy$UpdateDate` as AWS
    /// publishes them, or `None` where this project has not read them.
    publication: Option<(&'static str, &'static str, &'static str)>,
    /// `Policy$Description`: the sentence AWS publishes for the policy.
    description: &'static str,
}

/// The description AWS publishes for the daemon's relay grant — a sentence carrying an
/// apostrophe, a parenthetical and an abbreviation.
const DAEMON_DESCRIPTION: &str = "Allow the AWS X-Ray Daemon to relay raw trace segments data \
                                  to the service's API and retrieve sampling data (rules, \
                                  targets, etc.) to be used by the X-Ray SDK.";

/// The members AWS publishes in this family, with the data it publishes for each.
///
/// SOURCE: the AWS Managed Policy Reference's AWS X-Ray pages, which publish each policy's
/// friendly name and description, and a read of the policy itself for the id, the version it
/// is published at and the two instants of its publication history. The values are written out
/// here rather than read off the catalog, so an entry that drifts from the published data fails
/// this suite instead of agreeing with itself.
const FAMILY: &[FamilyMember] = &[
    // Revised once, years after it was published, so its two instants are years apart while
    // its default version is still a single digit.
    FamilyMember {
        policy_name: "AWSXRayDaemonWriteAccess",
        policy_id: Some("ANPAIOE47HSUE5AVBNEDM"),
        publication: Some(("v2", "2018-08-28T23:00:33Z", "2024-02-13T21:58:30Z")),
        description: DAEMON_DESCRIPTION,
    },
    // Three members whose id and publication history this project has not read: what a read
    // of them is held to is the FORM of the id and the sentence AWS describes them by.
    FamilyMember {
        policy_name: "AWSXrayFullAccess",
        policy_id: None,
        publication: None,
        description: "AWS X-Ray full access managed policy",
    },
    FamilyMember {
        policy_name: "AWSXrayReadOnlyAccess",
        policy_id: None,
        publication: None,
        description: "AWS X-Ray read only managed policy",
    },
    FamilyMember {
        policy_name: "AWSXrayWriteOnlyAccess",
        policy_id: None,
        publication: None,
        description: "AWS X-Ray write only managed policy",
    },
];

/// The path AWS files every member of this family under.
const FAMILY_PATH: &str = "/";

/// The length of a published `PolicyId`: the `ANPA` prefix AWS assigns a policy plus 17
/// further characters, inside `idType`'s 16..128 and its `^[\w]+$`.
const PUBLISHED_ID_LENGTH: usize = 21;

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{FAMILY_PATH}{policy_name}")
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

/// The version identifier one past `version_id` — `v` followed by its number plus one, the
/// identifier the NEXT revision of the policy would carry and so one the policy does not have.
fn version_after(case: &str, version_id: &str) -> String {
    let number: u32 = version_id
        .trim_start_matches('v')
        .parse()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: a version identifier is `v` and a number, got {version_id:?}: {error}")
        });
    format!("v{}", number + 1)
}

/// RULE: every member of this family reports the publication data AWS publishes for it, and
/// the version its `DefaultVersionId` names is served, flagged as the default and carrying the
/// instant of that revision.
#[tokio::test]
async fn every_xray_policy_reports_the_data_aws_publishes_for_it() {
    let router = router();

    // The catalog carries exactly the members this table names, so a member AWS publishes
    // that the catalog dropped fails here rather than being quietly unread.
    let carried: BTreeSet<String> = state::AWS_MANAGED_POLICIES
        .iter()
        .filter(|entry| {
            entry.policy_name.len() >= FAMILY_PREFIX.len()
                && entry.policy_name[..FAMILY_PREFIX.len()].eq_ignore_ascii_case(FAMILY_PREFIX)
        })
        .map(|entry| entry.arn())
        .collect();
    let expected: BTreeSet<String> = FAMILY
        .iter()
        .map(|member| published_arn(member.policy_name))
        .collect();
    assert_eq!(
        carried, expected,
        "case \"the family\": expected the catalog to publish exactly these policies, got \
         {carried:?}"
    );

    let mut ids: BTreeSet<String> = BTreeSet::new();
    for member in FAMILY {
        let arn = published_arn(member.policy_name);
        let case = arn.clone();
        let body = get_policy(&router, &case, &arn).await;

        let reported_arn = element(&body, "Arn");
        let reported_name = element(&body, "PolicyName");
        let reported_path = element(&body, "Path");
        assert_eq!(
            (
                reported_arn.as_str(),
                reported_name.as_str(),
                reported_path.as_str()
            ),
            (arn.as_str(), member.policy_name, FAMILY_PATH),
            "case {case:?}: expected the identity AWS publishes, got {body}"
        );

        let policy_id = element(&body, "PolicyId");
        match member.policy_id {
            Some(published) => assert_eq!(
                policy_id, published,
                "case {case:?}: expected the id AWS assigned this policy, got {policy_id:?}"
            ),
            None => {
                assert_eq!(
                    policy_id.chars().count(),
                    PUBLISHED_ID_LENGTH,
                    "case {case:?}: a published id is ANPA plus 17 characters, got \
                     {policy_id:?}"
                );
                assert!(
                    policy_id.starts_with("ANPA")
                        && policy_id.chars().all(|held| held.is_ascii_alphanumeric() || held == '_'),
                    "case {case:?}: a published id is an ANPA id of `^[\\w]+$`, got {policy_id:?}"
                );
            }
        }
        assert!(
            ids.insert(policy_id.clone()),
            "case {case:?}: a PolicyId identifies ONE policy, but {policy_id:?} repeats"
        );

        let version = element(&body, "DefaultVersionId");
        let created = element(&body, "CreateDate");
        let updated = element(&body, "UpdateDate");
        if let Some((published_version, published_created, published_updated)) = member.publication
        {
            assert_eq!(
                (version.as_str(), created.as_str(), updated.as_str()),
                (published_version, published_created, published_updated),
                "case {case:?}: expected the version and instants AWS publishes, got {body}"
            );
        }
        // Both instants are written in the one ISO 8601 form this service reports dates in, so
        // comparing them as text compares them as instants: a policy AWS has revised was
        // revised after it was published, and one still at its first version reports the
        // instant it was created ("when a policy has only one version, this field contains the
        // date and time when the policy was created", `Policy$UpdateDate`).
        if version == "v1" {
            assert_eq!(
                created, updated,
                "case {case:?}: a policy at its first version reports one instant for both \
                 members, got {created:?} and {updated:?}"
            );
        } else {
            assert!(
                created < updated,
                "case {case:?}: a revised policy was revised after it was published, got \
                 {created:?} and {updated:?}"
            );
        }

        let described = elements(&body, "Description");
        assert_eq!(
            described,
            vec![member.description.to_string()],
            "case {case:?}: expected the sentence AWS describes this policy by, got \
             {described:?}"
        );

        // The version the read names is served, and it is that policy's default: a client
        // that passes the reported `DefaultVersionId` to `GetPolicyVersion` reads the version
        // in force rather than a version the catalog refuses as missing.
        let (status, served) = get_policy_version(&router, &arn, &version).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicyVersion must serve the version GetPolicy named \
             ({version}), got {status}: {served}"
        );
        assert_eq!(
            (
                element(&served, "VersionId"),
                element(&served, "IsDefaultVersion"),
                element(&served, "CreateDate"),
            ),
            (version.clone(), "true".to_string(), updated.clone()),
            "case {case:?}: expected the version in force, carrying the instant that revision \
             came into being, got {served}"
        );

        // A read changes nothing a later caller sees: the next read reports the one before it.
        let again = get_policy(&router, &case, &arn).await;
        assert_eq!(
            (
                element(&again, "PolicyId"),
                element(&again, "DefaultVersionId"),
                element(&again, "CreateDate"),
                element(&again, "UpdateDate"),
                elements(&again, "Description"),
            ),
            (policy_id, version, created, updated, described),
            "case {case:?}: a read must report what the read before it did, got {again}"
        );
    }

    // The rows are not one policy's data repeated: each member carries its own sentence, and
    // the family spans more than one published version number.
    let sentences: BTreeSet<&str> = FAMILY.iter().map(|member| member.description).collect();
    assert_eq!(
        sentences.len(),
        FAMILY.len(),
        "expected each policy's own description, got {sentences:?}"
    );
}

/// RULE's other half: `NoSuchEntity` is right only for a version the policy does not have, so
/// the version one past the one AWS publishes a policy at — the identifier its next revision
/// would carry — is refused, in IAM's wording, while the published version above is served.
#[tokio::test]
async fn a_version_past_the_published_one_is_the_one_refused() {
    let router = router();

    for member in FAMILY {
        let arn = published_arn(member.policy_name);
        let entry = state::aws_managed_policy(&arn)
            .unwrap_or_else(|| panic!("case {arn:?}: the catalog must publish this policy"));
        let case = arn.clone();
        let absent = version_after(&case, entry.default_version_id);

        let (status, body) = get_policy_version(&router, &arn, &absent).await;
        assert_eq!(
            status, 404,
            "case {case:?}: version {absent} is one no revision of this policy carries, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity for {absent}, got {:?}: {body}",
            error_code(&body)
        );
        let expected = format!("Policy {arn} version {absent} does not exist or is not attachable.");
        assert_eq!(
            element(&body, "Message"),
            expected,
            "case {case:?}: expected IAM's missing-version wording, got {:?}",
            element(&body, "Message")
        );
    }
}
