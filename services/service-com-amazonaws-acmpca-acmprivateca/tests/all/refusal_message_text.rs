// SPDX-License-Identifier: CC0-1.0

//! The prose this service refuses with, for the two refusal classes whose wording a
//! caller discriminates on, driven over the wire through the same router the emulator
//! boots.
//!
//! The rules under test, neither of them about one particular request:
//!
//! * a mutation refused because the private CA it names is soft-deleted answers ONE
//!   sentence of its own — the CA is in the DELETED state and has to be restored before
//!   the action can complete — whichever mutation it was, whichever status the CA was
//!   deleted from and whatever restoration window the deletion opened; it is not the
//!   sentence `UpdateCertificateAuthority` refuses the same deleted CA with, because the
//!   two are different refusals under one error code and a caller tells them apart by the
//!   text;
//! * a pagination token a listing did not issue is refused with the service's own
//!   sentence for that class, whose only variable part is the operation that mints the
//!   listing's tokens — not the error shape's API-reference description, and never the
//!   rejected token echoed back; a listing that pages over the items of one private CA is
//!   the pair (operation, CA), so a cursor the same operation minted over another CA's
//!   items is one of those tokens too — refused wherever its resume key happens to sort
//!   among the items of the CA it was handed to, rather than cutting that CA's page at a
//!   key that came from somewhere else;
//! * a CRL configuration that both omits the CRL Distribution Point extension and names
//!   the alias that extension would publish is refused by the request-validation stage
//!   with ONE sentence of its own, whichever call carried the configuration and whatever
//!   else the configuration states, and it is not the sentence another
//!   request-validation refusal of the same call carries.
//!
//! Every message below is FIXED text for its class: it carries no ARN, id, timestamp or
//! day count, so each row of each table expects the same sentence.
//!
//! The harness (the engine, the router, the awsJson1_1 call) is
//! [`crate::private_ca_lifecycle::Emulator`].

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    encode_page_token, STATUS_DELETED, STATUS_DISABLED, STATUS_EXPIRED, STATUS_PENDING_CERTIFICATE,
};

use crate::delete_certificate_authority::force_status;
use crate::private_ca_lifecycle::{
    active_ca, replicas_once_settled, root_ca_request, service_affiliated_ca, string,
    wait_for_the_clock, Emulator, ACCOUNT, REGION,
};
use crate::resource_policy::error_message;

/// What Amazon Web Services Private CA answers a mutation that names a soft-deleted CA.
const DELETED_STATE_MESSAGE: &str =
    "The certificate authority is in the DELETED state and must be restored to complete \
     this action.";

/// What it answers an `UpdateCertificateAuthority` of a CA whose status does not allow an
/// update — the sibling refusal of the one above: same error code, same HTTP status, its
/// own sentence.
const UPDATE_STATE_MESSAGE: &str =
    "The certificate authority must be in the ACTIVE or DISABLED state to be updated";

/// What it answers a `NextToken` the listing paged by `operation` never minted.
fn invalid_next_token_message(operation: &str) -> String {
    format!("The NextToken you provided is invalid. Use a token returned by {operation}.")
}

/// The tag every CA in this suite is created with, so a refused write is observably a
/// write that did not happen.
const BORN_WITH: (&str, &str) = ("owner", "platform");

/// A resource-based policy of `arn` that `PutPolicy` would accept on a CA that is not
/// deleted, so a refusal of it is about the CA's state and nothing else.
fn policy_of(arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": ACCOUNT},
            "Action": "acm-pca:IssueCertificate",
            "Resource": arn
        }]
    })
    .to_string()
}

/// A CA created through the wire carrying [`BORN_WITH`], named after `label`.
async fn created_ca(emulator: &Emulator, case: &str, label: &str) -> String {
    let mut body = root_ca_request(label);
    body["Tags"] = json!([{"Key": BORN_WITH.0, "Value": BORN_WITH.1}]);
    let created = emulator
        .ok(case, "CreateCertificateAuthority", &body)
        .await;
    string(&created, "CertificateAuthorityArn", case)
}

/// The (key, value) pairs `ListTags` reports for `arn`.
async fn listed_tags(emulator: &Emulator, case: &str, arn: &str) -> Vec<(String, String)> {
    let answer = emulator
        .ok(case, "ListTags", &json!({"CertificateAuthorityArn": arn}))
        .await;
    answer
        .get("Tags")
        .and_then(Value::as_array)
        .unwrap_or(&Vec::new())
        .iter()
        .map(|tag| {
            (
                string(tag, "Key", case),
                tag.get("Value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The request body `operation` carries for the CA at `arn`.
fn mutation_request(operation: &str, arn: &str) -> Value {
    match operation {
        "TagCertificateAuthority" => json!({
            "CertificateAuthorityArn": arn,
            "Tags": [{"Key": "stage", "Value": "refused"}],
        }),
        "UntagCertificateAuthority" => json!({
            "CertificateAuthorityArn": arn,
            "Tags": [{"Key": BORN_WITH.0, "Value": BORN_WITH.1}],
        }),
        "PutPolicy" => json!({"ResourceArn": arn, "Policy": policy_of(arn)}),
        // The grant and the revocation name the principal a permission on a private CA is
        // held by, and the grant names every action the renewals it exists for take; a
        // revocation models no `Actions` member.
        "CreatePermission" => json!({
            "CertificateAuthorityArn": arn,
            "Principal": "acm.amazonaws.com",
            "Actions": ["IssueCertificate", "GetCertificate", "ListPermissions"],
        }),
        "DeletePermission" => json!({
            "CertificateAuthorityArn": arn,
            "Principal": "acm.amazonaws.com",
        }),
        other => panic!("no request shape for {other}"),
    }
}

/// Every mutation this emulator refuses against a soft-deleted CA, crossed with the
/// status the CA was deleted from and the restoration window the deletion opened: one
/// sentence for all of them, and the CA left exactly as it was.
#[tokio::test]
async fn a_mutation_against_a_soft_deleted_ca_is_refused_with_the_restore_sentence() {
    let emulator = Emulator::new();

    // The mutations that CHANGE what a CA holds and so are gated on its not being
    // deleted (`is_deleted` in `src/ops/`) — the removal of what it holds included.
    // `DeletePolicy` is not one of them: its contract states no precondition on the CA's
    // status, so it is tabled by `tests/all/resource_policy_rules.rs` instead.
    let mutations = [
        "TagCertificateAuthority",
        "UntagCertificateAuthority",
        "PutPolicy",
        "CreatePermission",
        "DeletePermission",
    ];
    // Statuses a deletion is allowed from and that open a restoration window
    // (`DELETABLE_STATUSES` minus CREATING and FAILED, which assign none).
    let deleted_from = [STATUS_PENDING_CERTIFICATE, STATUS_DISABLED, STATUS_EXPIRED];
    // `PermanentDeletionTimeInDays` is `@range(7..30)`: both published bounds and the
    // absent member the 30-day default covers.
    let windows = [None, Some(7), Some(30)];

    // Every CA is created first, then settled by ONE wait for the clock.
    let mut rows: Vec<(String, &str, String, Option<i32>, &str)> = Vec::new();
    for (index, operation) in mutations.iter().enumerate() {
        for (offset, status) in deleted_from.iter().enumerate() {
            let window = windows[(index + offset) % windows.len()];
            let case = format!("{operation} on a CA deleted from {status} with {window:?} days");
            let label = format!("deleted-{index}-{offset}");
            let arn = created_ca(&emulator, &case, &label).await;
            rows.push((case, operation, arn, window, status));
        }
    }
    wait_for_the_clock();

    for (case, operation, arn, window, status) in &rows {
        let case = case.as_str();
        // The CA reaches the status the row deletes it from: PENDING_CERTIFICATE is where
        // the clock has already left it, the other two are reached through the store the
        // handlers read, since the operation that moves a CA into them is a stub.
        if *status != STATUS_PENDING_CERTIFICATE {
            force_status(&emulator, arn, status, case);
        }

        let mut delete = json!({"CertificateAuthorityArn": arn});
        if let Some(days) = window {
            delete["PermanentDeletionTimeInDays"] = json!(days);
        }
        emulator.ok(case, "DeleteCertificateAuthority", &delete).await;
        let described = emulator
            .ok(
                case,
                "DescribeCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
            )
            .await;
        let described = described
            .get("CertificateAuthority")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no CertificateAuthority in {described:?}"));
        assert_eq!(
            string(&described, "Status", case),
            STATUS_DELETED,
            "case {case:?}: the row needs a soft-deleted CA, got {described:?}"
        );

        let body = emulator
            .refused(
                case,
                operation,
                &mutation_request(operation, arn),
                "InvalidStateException",
            )
            .await;
        let message = error_message(&body, case);
        assert_eq!(
            message, DELETED_STATE_MESSAGE,
            "case {case:?}: expected {DELETED_STATE_MESSAGE:?}, got {message:?}"
        );

        // The refusal wrote nothing: the CA still holds exactly the tag it was born with.
        let tags = listed_tags(&emulator, case, arn).await;
        assert_eq!(
            tags,
            vec![(BORN_WITH.0.to_string(), BORN_WITH.1.to_string())],
            "case {case:?}: a refused mutation must leave the CA as it was, got {tags:?}"
        );

        // The sibling refusal under the same error code and status keeps its own
        // sentence: an update of the same deleted CA is refused about the statuses an
        // update is allowed from, not about the restore.
        let body = emulator
            .refused(
                case,
                "UpdateCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn, "Status": STATUS_DISABLED}),
                "InvalidStateException",
            )
            .await;
        let sibling = error_message(&body, case);
        assert_eq!(
            sibling, UPDATE_STATE_MESSAGE,
            "case {case:?}: expected the update-from-this-status sentence, got {sibling:?}"
        );
        assert_ne!(
            sibling, DELETED_STATE_MESSAGE,
            "case {case:?}: two refusals under one error code must not share one sentence"
        );
    }
}

/// What Amazon Web Services Private CA answers a CRL configuration that both omits the
/// CRL Distribution Point extension and names the alias that extension would publish,
/// spelled out here rather than read off the service's own constant so a re-authored
/// sentence fails this suite.
const OMITTED_DISTRIBUTION_POINT_WITH_CNAME_MESSAGE: &str =
    "You can't set a CustomCname if OmitExtension is set to true.";

/// The request body `entry_point` carries to submit `crl` as the CA's CRL configuration:
/// the create states it on a new CA, the update states it on the one at `arn`.
fn crl_configuration_request(entry_point: &str, arn: &str, crl: &Value) -> Value {
    let revocation = json!({"CrlConfiguration": crl.clone()});
    match entry_point {
        "CreateCertificateAuthority" => {
            let mut body = root_ca_request("omitted-cdp-with-cname");
            body["RevocationConfiguration"] = revocation;
            body
        }
        "UpdateCertificateAuthority" => json!({
            "CertificateAuthorityArn": arn,
            "RevocationConfiguration": revocation,
        }),
        other => panic!("no request shape for {other}"),
    }
}

/// Every string a CRL configuration supplies, so a refusal can be shown to interpolate
/// none of them.
fn supplied_strings(crl: &Value) -> Vec<String> {
    crl.as_object()
        .map(|members| {
            members
                .values()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Both entry points that take a `RevocationConfiguration`, crossed with the CRL
/// configurations that omit the distribution point extension while naming the alias that
/// extension would publish: ONE sentence for all of them, and nothing of the request in it.
///
/// The rows differ along everything the rule does NOT depend on — the alias named, the
/// bucket and the object ACL the CRLs would be published to, the CRL kind, the custom path
/// under the bucket, and the validity period of the CRL
/// (`CrlConfiguration$ExpirationInDays` is `@range(1..5000)`: both published bounds appear
/// below) — because the rule is about the two members that cannot be stated together and
/// about nothing else.
#[tokio::test]
async fn a_cname_beside_an_omitted_distribution_point_is_refused_with_one_sentence() {
    let emulator = Emulator::new();
    let (arn, _) = active_ca(&emulator, "omitted-cdp-with-cname").await;
    // What the CA holds going in, which is what every refusal below must leave it with.
    let held = emulator
        .ok(
            "the CA the updates are refused against",
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await["CertificateAuthority"]["RevocationConfiguration"]
        .clone();

    // Each row is enabled, names a bucket and a period (the members an enabled CRL
    // configuration needs before this rule is reached), omits the extension and names an
    // alias.
    let configurations: [(&str, Value); 5] = [
        (
            "the smallest configuration the rule applies to",
            json!({
                "Enabled": true,
                "S3BucketName": "example-crl-bucket",
                "ExpirationInDays": 1,
                "CustomCname": "crl.example.com",
                "CrlDistributionPointExtensionConfiguration": {"OmitExtension": true},
            }),
        ),
        (
            "a publicly readable CRL at the longest period",
            json!({
                "Enabled": true,
                "S3BucketName": "another.crl-bucket",
                "ExpirationInDays": 5000,
                "S3ObjectAcl": "PUBLIC_READ",
                "CustomCname": "revocation.corp.example",
                "CrlDistributionPointExtensionConfiguration": {"OmitExtension": true},
            }),
        ),
        (
            "a bucket-owner-controlled CRL under a custom path",
            json!({
                "Enabled": true,
                "S3BucketName": "pca-crl-store",
                "ExpirationInDays": 7,
                "S3ObjectAcl": "BUCKET_OWNER_FULL_CONTROL",
                "CustomPath": "crls/root",
                "CustomCname": "cdp.example.net",
                "CrlDistributionPointExtensionConfiguration": {"OmitExtension": true},
            }),
        ),
        (
            "a partitioned CRL behind an alias",
            json!({
                "Enabled": true,
                "S3BucketName": "partitioned-crl-bucket",
                "ExpirationInDays": 30,
                "CrlType": "PARTITIONED",
                "CustomCname": "partition.example.org",
                "CrlDistributionPointExtensionConfiguration": {"OmitExtension": true},
            }),
        ),
        (
            "an alias at the longest the member takes",
            json!({
                "Enabled": true,
                "S3BucketName": "long-cname-crl-bucket",
                "ExpirationInDays": 365,
                // `CrlConfiguration$CustomCname` is @length(0..253).
                "CustomCname": format!("{}.example.com", "a".repeat(253 - ".example.com".len())),
                "CrlDistributionPointExtensionConfiguration": {"OmitExtension": true},
            }),
        ),
    ];

    for (row, crl) in &configurations {
        for entry_point in ["CreateCertificateAuthority", "UpdateCertificateAuthority"] {
            let case = format!("{row} through {entry_point}");
            let body = crl_configuration_request(entry_point, &arn, crl);
            let answer = emulator
                .refused(&case, entry_point, &body, "ValidationException")
                .await;
            let message = error_message(&answer, &case);
            assert_eq!(
                message, OMITTED_DISTRIBUTION_POINT_WITH_CNAME_MESSAGE,
                "case {case:?}: expected {OMITTED_DISTRIBUTION_POINT_WITH_CNAME_MESSAGE:?}, got \
                 {message:?}"
            );
            for supplied in supplied_strings(crl) {
                assert!(
                    !message.contains(&supplied),
                    "case {case:?}: the sentence is fixed text, so it must not carry \
                     {supplied:?}, got {message:?}"
                );
            }
        }
    }

    // A sibling refusal of the same operations under the same error code keeps its own
    // sentence: an enabled CRL configuration naming no bucket is refused about the member
    // it left out, not about the alias.
    for entry_point in ["CreateCertificateAuthority", "UpdateCertificateAuthority"] {
        let case = format!("an enabled CRL with no bucket through {entry_point}");
        let body = crl_configuration_request(
            entry_point,
            &arn,
            &json!({"Enabled": true, "ExpirationInDays": 7}),
        );
        let answer = emulator
            .refused(&case, entry_point, &body, "ValidationException")
            .await;
        let sibling = error_message(&answer, &case);
        assert_ne!(
            sibling, OMITTED_DISTRIBUTION_POINT_WITH_CNAME_MESSAGE,
            "case {case:?}: two refusals under one error code must not share one sentence"
        );
    }

    // None of the refusals wrote: the CA still reports the configuration it held.
    let described = emulator
        .ok(
            "the CA after every refusal",
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let reported = described["CertificateAuthority"]["RevocationConfiguration"].clone();
    assert_eq!(
        reported, held,
        "a refused configuration must leave the CA as it was, got {described:?}"
    );
}

/// Every paginated listing of this service, crossed with the ways a `NextToken` fails to
/// be one of its cursors: one sentence per listing, naming the operation whose tokens
/// resume it, with the rejected token never echoed.
#[tokio::test]
async fn a_next_token_a_listing_never_minted_is_refused_with_the_services_own_sentence() {
    let emulator = Emulator::new();
    let case = "the CA the listings page over";
    let arn = created_ca(&emulator, case, "invalid-next-token").await;
    // A tag and a grant so each listing has something to page, which is not what decides
    // the refusal: a token is judged before any of it is read.
    emulator
        .ok(
            case,
            "CreatePermission",
            &json!({
                "CertificateAuthorityArn": arn,
                "Principal": "acm.amazonaws.com",
                "Actions": ["IssueCertificate", "GetCertificate", "ListPermissions"],
            }),
        )
        .await;

    // The members each listing needs beside `NextToken`. Every paginated listing of this
    // service is a row: a token is judged against the listing it is handed to, whichever
    // listing that is.
    let listings: [(&str, Value); 5] = [
        ("ListCertificateAuthorities", json!({})),
        (
            "ListTags",
            json!({"CertificateAuthorityArn": arn.clone()}),
        ),
        (
            "ListPermissions",
            json!({"CertificateAuthorityArn": arn.clone()}),
        ),
        (
            "ListCertificateAuthorityReplicas",
            json!({"CertificateAuthorityArn": arn.clone()}),
        ),
        (
            "ListCertificateAuthorityAssociations",
            json!({"CertificateAuthorityArn": arn.clone()}),
        ),
    ];

    // The rows differ along HOW the token fails to be a cursor of the listing it is
    // handed to: not this service's encoding at all, a well-formed base64 payload it
    // never minted, hex that is not a whole number of bytes, hex that decodes to no
    // cursor, a payload carrying no cursor separator, and a cursor of another listing.
    let tokens: [(&str, String); 6] = [
        ("a token that is not this service's encoding", "not-a-token-at-all".to_string()),
        (
            "a base64 payload the service never minted",
            aws_smithy_types::base64::encode("behavioral-acm-pca-bogus-cursor".as_bytes()),
        ),
        ("a token of odd hex length", "abc".to_string()),
        ("hex that decodes to no cursor at all", "deadbeef".to_string()),
        ("a payload carrying no cursor separator", hex::encode("certificate-authorities")),
        ("a cursor of another listing", encode_page_token("another-listing", &arn)),
    ];

    for (operation, members) in &listings {
        let expected = invalid_next_token_message(operation);
        for (token_case, token) in &tokens {
            let case = format!("{operation} with {token_case}");
            let mut body = members.clone();
            body["NextToken"] = json!(token);
            let answer = emulator
                .refused(&case, operation, &body, "InvalidNextTokenException")
                .await;
            let message = error_message(&answer, &case);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(token.as_str()),
                "case {case:?}: the rejected token must not be echoed, got {message:?}"
            );
            for member in [
                "CertificateAuthorities",
                "Tags",
                "Permissions",
                "Replicas",
                "Associations",
                "NextToken",
            ] {
                assert!(
                    answer.get(member).is_none(),
                    "case {case:?}: a refusal must report no page, got {answer:?}"
                );
            }
        }
    }
}

/// One paginated listing of this service that reports the items of a SINGLE private CA.
struct CaListing {
    /// The operation one page is asked for with.
    operation: &'static str,
    /// The member a page carries its items in.
    items_member: &'static str,
    /// The member each item is identified by, which is also the key the listing is cut and
    /// resumed on.
    key_member: &'static str,
    /// The CA whose listing mints the cursor under test.
    minted_over: String,
    /// A second CA holding items of the same kind, whose listing that cursor must not
    /// resume.
    other: String,
}

/// The keys `page` reports, in the order it reports them.
fn page_keys(page: &Value, listing: &CaListing, case: &str) -> Vec<String> {
    page.get(listing.items_member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a {} list, got {page:?}",
                listing.items_member
            )
        })
        .iter()
        .map(|item| string(item, listing.key_member, case))
        .collect()
}

/// The first page of ONE item of `listing` over `arn`: the cursor it mints, and the key of
/// the item it reported.
async fn first_page_of_one(
    emulator: &Emulator,
    listing: &CaListing,
    arn: &str,
) -> (String, String) {
    let case = format!("{} over one CA", listing.operation);
    let page = emulator
        .ok(
            &case,
            listing.operation,
            &json!({"CertificateAuthorityArn": arn, "MaxResults": 1}),
        )
        .await;
    let keys = page_keys(&page, listing, &case);
    let key = keys
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected one item on the page, got {page:?}"));
    (string(&page, "NextToken", &case), key)
}

/// A `NextToken` of a listing that reports the items of ONE private CA resumes exactly that
/// listing — the operation AND the CA whose items it pages over — and nothing else.
///
/// The table crosses every paginated listing of this service that pages over a single CA's
/// items with the ways a token fails to be one of ITS cursors while still being well-formed
/// hex of non-empty text: the same operation's cursor minted over another CA's items, in
/// both directions, a cursor stamped with another listing, and the bare resume key carrying
/// no stamp at all. Each is refused with the service's own sentence, and the listing's own
/// cursor still resumes it where its first page stopped.
#[tokio::test]
async fn a_next_token_resumes_only_the_listing_of_the_ca_it_was_minted_over() {
    let emulator = Emulator::new();
    let case = "cursor-scope";

    // Two CAs holding items of every kind such a listing pages over, and two
    // service-affiliated CAs holding associated resources. The items of the two CAs of a
    // pair INTERLEAVE in the listing's own order, so a cursor minted over one lands inside
    // the other's set: a listing that read it as a cursor would answer a page cut at it
    // rather than an empty one.
    let (first_ca, _) = active_ca(&emulator, "cursor-scope-first").await;
    let (second_ca, _) = active_ca(&emulator, "cursor-scope-second").await;

    for (label, arn, regions) in [
        ("first", &first_ca, ["ap-southeast-1", "us-east-2"]),
        ("second", &second_ca, ["eu-central-1", "us-west-2"]),
    ] {
        let replicas: Vec<Value> = regions
            .iter()
            .map(|region| {
                json!({
                    "ReplicaRegion": region,
                    "IdempotencyToken": format!("cursor-scope-{label}-{region}"),
                })
            })
            .collect();
        emulator
            .ok(
                case,
                "BatchCreateCertificateAuthorityReplica",
                &json!({"CertificateAuthorityArn": arn, "Replicas": replicas}),
            )
            .await;
    }
    replicas_once_settled(&emulator, case, &first_ca).await;
    replicas_once_settled(&emulator, case, &second_ca).await;

    for (arn, accounts) in [
        (&first_ca, ["000000000001", "000000000003"]),
        (&second_ca, ["000000000002", "000000000004"]),
    ] {
        for source_account in accounts {
            emulator
                .ok(
                    case,
                    "CreatePermission",
                    &json!({
                        "CertificateAuthorityArn": arn,
                        "Principal": "acm.amazonaws.com",
                        "SourceAccount": source_account,
                        "Actions": ["IssueCertificate", "GetCertificate", "ListPermissions"],
                    }),
                )
                .await;
        }
    }

    for (arn, keys) in [
        (&first_ca, ["alpha", "charlie"]),
        (&second_ca, ["bravo", "delta"]),
    ] {
        let tags: Vec<Value> = keys
            .iter()
            .map(|key| json!({"Key": key, "Value": key}))
            .collect();
        emulator
            .ok(
                case,
                "TagCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn, "Tags": tags}),
            )
            .await;
    }

    let first_affiliated =
        service_affiliated_ca(&emulator, "cursor-scope-affiliated-first", "ACM").await;
    let second_affiliated =
        service_affiliated_ca(&emulator, "cursor-scope-affiliated-second", "ACM").await;
    for (arn, names) in [
        (&first_affiliated, ["alpha", "charlie"]),
        (&second_affiliated, ["bravo", "delta"]),
    ] {
        for name in names {
            emulator
                .ok(
                    case,
                    "CreateCertificateAuthorityAssociation",
                    &json!({
                        "CertificateAuthorityArn": arn,
                        "AssociatedResourceArn":
                            format!("arn:aws:es:{REGION}:{ACCOUNT}:domain/{name}"),
                    }),
                )
                .await;
        }
    }

    // Every paginated listing of this service that pages over the items of ONE CA.
    let listings = [
        CaListing {
            operation: "ListCertificateAuthorityAssociations",
            items_member: "Associations",
            key_member: "AssociatedResourceArn",
            minted_over: first_affiliated.clone(),
            other: second_affiliated.clone(),
        },
        CaListing {
            operation: "ListCertificateAuthorityReplicas",
            items_member: "Replicas",
            key_member: "Region",
            minted_over: first_ca.clone(),
            other: second_ca.clone(),
        },
        CaListing {
            operation: "ListPermissions",
            items_member: "Permissions",
            key_member: "SourceAccount",
            minted_over: first_ca.clone(),
            other: second_ca.clone(),
        },
        CaListing {
            operation: "ListTags",
            items_member: "Tags",
            key_member: "Key",
            minted_over: first_ca.clone(),
            other: second_ca.clone(),
        },
    ];
    // Every member a page of any of these listings carries, so a refusal is checked to
    // report none of them.
    let reported_members = ["Associations", "Replicas", "Permissions", "Tags", "NextToken"];

    for listing in &listings {
        let expected = invalid_next_token_message(listing.operation);
        let (minted_here, first_key) =
            first_page_of_one(&emulator, listing, &listing.minted_over).await;
        let (minted_elsewhere, _) = first_page_of_one(&emulator, listing, &listing.other).await;

        // The rows differ along HOW the token fails to be a cursor of the listing it is
        // handed to, with the CA it is handed to beside each one.
        let rows: [(&str, String, &str); 4] = [
            (
                "a cursor of this listing of another CA",
                minted_elsewhere.clone(),
                listing.minted_over.as_str(),
            ),
            (
                "this CA's own cursor handed to another CA's listing",
                minted_here.clone(),
                listing.other.as_str(),
            ),
            (
                "a cursor stamped with another listing",
                encode_page_token("another-listing", &listing.minted_over),
                listing.minted_over.as_str(),
            ),
            (
                "the bare resume key, carrying no stamp",
                hex::encode(&first_key),
                listing.minted_over.as_str(),
            ),
        ];

        for (token_case, token, arn) in rows {
            let case = format!("{} with {token_case}", listing.operation);
            let answer = emulator
                .refused(
                    &case,
                    listing.operation,
                    &json!({"CertificateAuthorityArn": arn, "NextToken": token}),
                    "InvalidNextTokenException",
                )
                .await;
            let message = error_message(&answer, &case);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(token.as_str()),
                "case {case:?}: the rejected token must not be echoed, got {message:?}"
            );
            for member in reported_members {
                assert!(
                    answer.get(member).is_none(),
                    "case {case:?}: a refusal must report no page, got {answer:?}"
                );
            }
        }

        // Its OWN cursor over its OWN CA is a cursor: it resumes the listing past the item
        // the first page reported, and the two pages together are the whole listing.
        let case = format!("{} resumed on its own cursor", listing.operation);
        let resumed = emulator
            .ok(
                &case,
                listing.operation,
                &json!({
                    "CertificateAuthorityArn": listing.minted_over,
                    "NextToken": minted_here,
                }),
            )
            .await;
        let tail = page_keys(&resumed, listing, &case);
        assert!(
            !tail.is_empty() && tail.iter().all(|key| key.as_str() > first_key.as_str()),
            "case {case:?}: a cursor must resume the listing past {first_key:?}, got {tail:?}"
        );
        let whole = emulator
            .ok(
                &case,
                listing.operation,
                &json!({"CertificateAuthorityArn": listing.minted_over}),
            )
            .await;
        let every = page_keys(&whole, listing, &case);
        let mut walked = vec![first_key.clone()];
        walked.extend(tail.clone());
        assert_eq!(
            walked, every,
            "case {case:?}: the first page and its continuation must be the whole listing \
             {every:?}, got {walked:?}"
        );
    }
}

/// A cursor another CA's listing minted is refused WHEREVER its resume key sorts among the
/// items of the CA it is handed to, so no such cursor ever cuts that CA's page.
///
/// The refusal is the whole guarantee: a cursor read as this CA's own would select the items
/// sorting after its key, which is a short page, an empty one or the whole listing depending
/// only on where that foreign key landed — all of them HTTP 200, and the shorter ones
/// indistinguishable from a CA holding fewer items. The table crosses every paginated listing
/// of this service that pages over one CA's items with the three places a real cursor of
/// another CA's listing of the SAME operation can sort: below every key the CA holds, inside
/// them, and above every one of them. Each cursor is a token the service itself minted (the
/// source CA holds four items straddling the target's two, so how far its page ran decides
/// where its cursor sorts), each row expects the service's own sentence, and after each
/// refusal the CA's own listing still reports every item it holds.
#[tokio::test]
async fn a_cursor_of_another_cas_listing_cuts_no_page_wherever_its_key_sorts() {
    let emulator = Emulator::new();
    let case = "cursor-position";

    // Two ACTIVE CAs for the listings whose items a CA holds directly, and two
    // service-affiliated CAs for the listing of the resources associated with one.
    let (source, _) = active_ca(&emulator, "cursor-position-source").await;
    let (target, _) = active_ca(&emulator, "cursor-position-target").await;

    // Replicas, keyed by Region: the source's four Regions straddle the target's two, so a
    // cursor of the source's listing sorts below, inside or above the target's Regions
    // according to where the source's page stopped.
    for (label, arn, regions) in [
        (
            "source",
            &source,
            ["ap-south-1", "eu-north-1", "us-east-1", "us-west-2"].as_slice(),
        ),
        ("target", &target, ["eu-central-1", "eu-west-3"].as_slice()),
    ] {
        let replicas: Vec<Value> = regions
            .iter()
            .map(|region| {
                json!({
                    "ReplicaRegion": region,
                    "IdempotencyToken": format!("cursor-position-{label}-{region}"),
                })
            })
            .collect();
        emulator
            .ok(
                case,
                "BatchCreateCertificateAuthorityReplica",
                &json!({"CertificateAuthorityArn": arn, "Replicas": replicas}),
            )
            .await;
    }
    replicas_once_settled(&emulator, case, &source).await;
    replicas_once_settled(&emulator, case, &target).await;

    // Tags, keyed by Key, straddling the same way.
    for (arn, keys) in [
        (
            &source,
            ["alpha", "milk", "zulu", "zz-top"].as_slice(),
        ),
        (&target, ["mango", "mint"].as_slice()),
    ] {
        let tags: Vec<Value> = keys
            .iter()
            .map(|key| json!({"Key": key, "Value": key}))
            .collect();
        emulator
            .ok(
                case,
                "TagCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn, "Tags": tags}),
            )
            .await;
    }

    // Grants, keyed by the (principal, source account) pair a cursor of that listing
    // carries: one principal throughout, so the account ids are what order them.
    for (arn, accounts) in [
        (
            &source,
            [
                "000000000001",
                "000000000007",
                "000000000009",
                "000000000011",
            ]
            .as_slice(),
        ),
        (&target, ["000000000006", "000000000008"].as_slice()),
    ] {
        for source_account in accounts {
            emulator
                .ok(
                    case,
                    "CreatePermission",
                    &json!({
                        "CertificateAuthorityArn": arn,
                        "Principal": "acm.amazonaws.com",
                        "SourceAccount": source_account,
                        "Actions": ["IssueCertificate", "GetCertificate", "ListPermissions"],
                    }),
                )
                .await;
        }
    }

    // Associated resources, keyed by the resource ARN: one prefix throughout, so the
    // resource names are what order them.
    let affiliated_source =
        service_affiliated_ca(&emulator, "cursor-position-affiliated-source", "ACM").await;
    let affiliated_target =
        service_affiliated_ca(&emulator, "cursor-position-affiliated-target", "ACM").await;
    for (arn, names) in [
        (
            &affiliated_source,
            ["alpha", "milk", "zulu", "zz-top"].as_slice(),
        ),
        (&affiliated_target, ["mango", "mint"].as_slice()),
    ] {
        for name in names {
            emulator
                .ok(
                    case,
                    "CreateCertificateAuthorityAssociation",
                    &json!({
                        "CertificateAuthorityArn": arn,
                        "AssociatedResourceArn":
                            format!("arn:aws:es:{REGION}:{ACCOUNT}:domain/{name}"),
                    }),
                )
                .await;
        }
    }

    // Every paginated listing of this service that pages over the items of ONE CA, beside
    // the keys the CA under test holds: what its own listing has to keep reporting however
    // many foreign cursors it is handed.
    let listings: [(CaListing, Vec<String>); 4] = [
        (
            CaListing {
                operation: "ListCertificateAuthorityReplicas",
                items_member: "Replicas",
                key_member: "Region",
                minted_over: source.clone(),
                other: target.clone(),
            },
            vec!["eu-central-1".to_string(), "eu-west-3".to_string()],
        ),
        (
            CaListing {
                operation: "ListTags",
                items_member: "Tags",
                key_member: "Key",
                minted_over: source.clone(),
                other: target.clone(),
            },
            vec!["mango".to_string(), "mint".to_string()],
        ),
        (
            CaListing {
                operation: "ListPermissions",
                items_member: "Permissions",
                key_member: "SourceAccount",
                minted_over: source.clone(),
                other: target.clone(),
            },
            vec!["000000000006".to_string(), "000000000008".to_string()],
        ),
        (
            CaListing {
                operation: "ListCertificateAuthorityAssociations",
                items_member: "Associations",
                key_member: "AssociatedResourceArn",
                minted_over: affiliated_source.clone(),
                other: affiliated_target.clone(),
            },
            ["mango", "mint"]
                .iter()
                .map(|name| format!("arn:aws:es:{REGION}:{ACCOUNT}:domain/{name}"))
                .collect(),
        ),
    ];

    // The rows differ along where the foreign cursor's resume key sorts among the keys of
    // the CA it is handed to, which is the page a listing that read it would answer: the
    // whole listing, its tail only, or nothing at all.
    let positions: [(&str, usize); 3] = [
        ("below every key the CA holds", 1),
        ("inside the keys the CA holds", 2),
        ("above every key the CA holds", 3),
    ];

    for (listing, held) in &listings {
        let expected = invalid_next_token_message(listing.operation);
        for (position, stopped_after) in positions {
            let case = format!("{} with a cursor sorting {position}", listing.operation);
            // A cursor the SERVICE minted, over the source CA's items: asking that listing
            // for a page of `stopped_after` items stops it at the key of that position.
            let page = emulator
                .ok(
                    &case,
                    listing.operation,
                    &json!({
                        "CertificateAuthorityArn": listing.minted_over,
                        "MaxResults": stopped_after,
                    }),
                )
                .await;
            let foreign = string(&page, "NextToken", &case);

            let answer = emulator
                .refused(
                    &case,
                    listing.operation,
                    &json!({"CertificateAuthorityArn": listing.other, "NextToken": foreign}),
                    "InvalidNextTokenException",
                )
                .await;
            let message = error_message(&answer, &case);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            for member in ["Associations", "Replicas", "Permissions", "Tags", "NextToken"] {
                assert!(
                    answer.get(member).is_none(),
                    "case {case:?}: a refusal must report no page, got {answer:?}"
                );
            }

            // The CA the cursor was handed to lost nothing to it: its own listing still
            // reports every item it holds, in its own order.
            let whole = emulator
                .ok(
                    &case,
                    listing.operation,
                    &json!({"CertificateAuthorityArn": listing.other}),
                )
                .await;
            let keys = page_keys(&whole, listing, &case);
            assert_eq!(
                &keys, held,
                "case {case:?}: expected the whole listing {held:?}, got {keys:?}"
            );
        }
    }
}

/// The same rule for `ListCertificateAuthorityAssociations`, spanned along the dimension
/// that decides what a handler reading a FOREIGN cursor as one of its own would answer:
/// where the receiving CA's associated-resource ARNs sort against the key the cursor
/// carries.
///
/// Every key at or below it answers an EMPTY page, so the caller concludes the CA has no
/// associated resource at all; keys straddling it silently drop the head of the listing;
/// every key above it serves a page the caller never asked to resume. The cursor belongs to
/// the pair (operation, CA), so all three are refused with the service's own sentence
/// instead, the refusal reports no page, and the receiving CA's listing is untouched by it:
/// its own cursor still walks every association it holds.
///
/// A resource is associated with at most ONE private CA —
/// `CreateCertificateAuthorityAssociation` answers `ConflictException` for a resource
/// another CA already issues for — so each row associates resources of its own.
#[tokio::test]
async fn an_association_cursor_is_refused_by_the_association_listing_of_another_ca() {
    let emulator = Emulator::new();
    let setup = "association-cursor-scope";
    let resource = |name: &str| format!("arn:aws:es:{REGION}:{ACCOUNT}:domain/{name}");

    // The CA whose listing mints the cursor under test. Its first page of one stops at the
    // lower of its two associations, so the key the cursor carries is `.../domain/mike` and
    // the rows below sort their own resources around it.
    let donor = service_affiliated_ca(&emulator, "association-cursor-donor", "ACM").await;
    for name in ["mike", "november"] {
        emulator
            .ok(
                setup,
                "CreateCertificateAuthorityAssociation",
                &json!({
                    "CertificateAuthorityArn": donor,
                    "AssociatedResourceArn": resource(name),
                }),
            )
            .await;
    }

    let expected = invalid_next_token_message("ListCertificateAuthorityAssociations");
    // The rows differ along where the receiving CA's keys sort against that one key.
    let rows: [(&str, [&str; 2]); 3] = [
        ("every association sorting below the cursor", ["alpha", "bravo"]),
        ("associations straddling the cursor", ["charlie", "zulu"]),
        ("every association sorting above the cursor", ["papa", "quebec"]),
    ];

    for (row, names) in rows {
        let receiver = service_affiliated_ca(&emulator, row, "ACM").await;
        for name in names {
            emulator
                .ok(
                    row,
                    "CreateCertificateAuthorityAssociation",
                    &json!({
                        "CertificateAuthorityArn": receiver,
                        "AssociatedResourceArn": resource(name),
                    }),
                )
                .await;
        }
        let listing = CaListing {
            operation: "ListCertificateAuthorityAssociations",
            items_member: "Associations",
            key_member: "AssociatedResourceArn",
            minted_over: donor.clone(),
            other: receiver.clone(),
        };
        let (cursor, donor_key) = first_page_of_one(&emulator, &listing, &donor).await;

        let case = format!("a cursor of another CA's associations, with {row}");
        let answer = emulator
            .refused(
                &case,
                listing.operation,
                &json!({"CertificateAuthorityArn": receiver, "NextToken": cursor}),
                "InvalidNextTokenException",
            )
            .await;
        let message = error_message(&answer, &case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        for member in ["Associations", "NextToken", "ServiceAffiliation"] {
            assert!(
                answer.get(member).is_none(),
                "case {case:?}: a refusal must report no page, got {answer:?}"
            );
        }

        // The receiving CA's own listing is what it was: every association it holds, in
        // resource order, and its own first page plus its continuation are that same set.
        let mut held: Vec<String> = names.iter().map(|name| resource(name)).collect();
        held.sort();
        let whole = emulator
            .ok(
                &case,
                listing.operation,
                &json!({"CertificateAuthorityArn": receiver}),
            )
            .await;
        let every = page_keys(&whole, &listing, &case);
        assert_eq!(
            every, held,
            "case {case:?}: the refusal must leave the listing whole {held:?}, got {every:?}"
        );
        let (own_cursor, own_key) = first_page_of_one(&emulator, &listing, &receiver).await;
        let resumed = emulator
            .ok(
                &case,
                listing.operation,
                &json!({"CertificateAuthorityArn": receiver, "NextToken": own_cursor}),
            )
            .await;
        let mut walked = vec![own_key];
        walked.extend(page_keys(&resumed, &listing, &case));
        assert_eq!(
            walked, held,
            "case {case:?}: this CA's own cursor must walk its own listing {held:?}, \
             got {walked:?}"
        );

        // And the cursor still resumes the listing it WAS minted over, past the key its
        // first page reported: it was refused for being another CA's, not for being spent.
        let donor_case = format!("the cursor on its own CA, with {row}");
        let donor_tail = emulator
            .ok(
                &donor_case,
                listing.operation,
                &json!({"CertificateAuthorityArn": donor, "NextToken": cursor}),
            )
            .await;
        let tail = page_keys(&donor_tail, &listing, &donor_case);
        assert!(
            !tail.is_empty() && tail.iter().all(|key| key.as_str() > donor_key.as_str()),
            "case {donor_case:?}: the cursor must resume its own listing past {donor_key:?}, \
             got {tail:?}"
        );
    }
}
