// SPDX-License-Identifier: CC0-1.0

//! What a bucket or an object holds after a write whose DOCUMENT S3 does not accept, and in
//! what order an access control list's grants are reported.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle suite in this crate owns), so what is pinned is the wire behaviour —
//! status, error code, error message and what the matching read serves afterwards.
//!
//! The rules under test, with their sources:
//!
//! * A request document is judged against the schema the API publishes for its payload: the
//!   schema declares, for each container, the elements that may appear INSIDE it, how many
//!   times each may appear and the ones it must carry, so a document that misspells, misnests
//!   or invents an element, that repeats one declared once, that leaves out a required child,
//!   or that names a LIST container with no entry in it, does not validate — and a codec reads
//!   an element it does not know by IGNORING it, so such a document parses to a configuration
//!   MISSING the member that element was meant to carry. S3 answers that the document did not
//!   validate rather than storing that configuration: `MalformedXML` (`MalformedACLError` for
//!   an access control list) at HTTP 400, under that code's own fixed published sentence, and
//!   the matching read still serves exactly what was there before.
//! * "Unique identifier for the rule" (`CORSRule$ID`): one cors configuration cannot name two
//!   rules by one id, and the refusal names the id the document repeated.
//! * An access control list is "a list of grants" (`AccessControlPolicy$Grants`), each naming
//!   a grantee and the one permission it is given, and a read reports them in the published
//!   permission order — `READ`, `WRITE`, `READ_ACP`, `WRITE_ACP`, `FULL_CONTROL` (Amazon S3
//!   User Guide, *Access control list (ACL) overview*) — whichever order the write that set
//!   them named them in.

use service_com_amazonaws_s3_amazons3::state::{
    canonical_user_id, ALL_USERS_GROUP_URI, LOG_DELIVERY_GROUP_URI, MALFORMED_ACL_CODE,
    MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE, PERMISSION_FULL_CONTROL, PERMISSION_READ,
    PERMISSION_READ_ACP, PERMISSION_WRITE, PERMISSION_WRITE_ACP, REPORTED_PERMISSION_ORDER,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_acl::{
    access_control_policy, group_grant, put_acl, reported_grants, user_grant, GrantXml,
    ReportedGrant,
};
use super::bucket_cors::{get_cors, put_cors, simple_rule};
use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::bucket_ownership_controls::put_ownership_controls;
use super::bucket_public_access_block::put_public_access_block;
use super::object_and_tagging_roundtrip::text;

/// The XML namespace a client's XML writer puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The cors configuration every document-refusal row below must leave in place.
fn kept_cors_rule() -> String {
    format!(
        "<CORSRule><ID>kept</ID>{}</CORSRule>",
        "<AllowedMethod>HEAD</AllowedMethod>\
         <AllowedOrigin>https://kept.example.com</AllowedOrigin>"
    )
}

/// `PUT /<bucket>?ownershipControls` with `body` exactly as the case spells it.
async fn put_ownership_document(
    router: &MultiServiceRouter,
    bucket: &str,
    body: &str,
) -> Answer {
    send(
        router,
        "PUT",
        &format!("/{bucket}?ownershipControls"),
        &[],
        body,
    )
    .await
}

/// `GET /<bucket>?ownershipControls` — the `ObjectOwnership` it reports.
async fn reported_ownership(router: &MultiServiceRouter, bucket: &str) -> Option<String> {
    let read = send(
        router,
        "GET",
        &format!("/{bucket}?ownershipControls"),
        &[],
        "",
    )
    .await;
    read.element("ObjectOwnership")
}

/// `GET /<bucket>?acl` — `GetBucketAcl`.
async fn get_acl(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?acl"), &[], "").await
}

/// The permissions of `grants`, in the order they were reported.
fn permissions(grants: &[ReportedGrant]) -> Vec<String> {
    grants
        .iter()
        .map(|grant| grant.permission.clone())
        .collect()
}

/// A bucket whose ACLs affect permissions and whose Block Public Access settings leave a
/// PUBLIC grant alone, so the ACL a case writes is the ACL a read reports.
///
/// "With `BlockPublicAcls` on, PUT Object calls fail if the request includes a public ACL" and
/// `IgnorePublicAcls` "causes Amazon S3 to ignore all public ACLs" — both would make a row
/// carrying a grant to a predefined group say something about the guardrails rather than about
/// the ORDER under test, so both are off here; the other two switches stay on.
async fn bucket_whose_acl_is_its_own(router: &MultiServiceRouter, bucket: &str) {
    create_bucket(router, bucket, None, None).await;
    let enabled = put_ownership_controls(router, bucket, &["ObjectWriter"]).await;
    assert_eq!(
        enabled.status,
        200,
        "the bucket {bucket:?} must take the setting that enables ACLs, got {} with body {:?}",
        enabled.status,
        text(&enabled)
    );
    let guardrails = put_public_access_block(
        router,
        bucket,
        &[
            ("BlockPublicAcls", false),
            ("IgnorePublicAcls", false),
            ("BlockPublicPolicy", true),
            ("RestrictPublicBuckets", true),
        ],
        &[],
    )
    .await;
    assert_eq!(
        guardrails.status,
        200,
        "the bucket {bucket:?} must take the posture that leaves a public grant alone, got {} \
         with body {:?}",
        guardrails.status,
        text(&guardrails)
    );
}

/// RULE: a `CORSConfiguration` the published schema does not admit is refused `MalformedXML`
/// and the bucket keeps the cors configuration it had.
///
/// The rows differ along WHICH way a document can fail that schema — an element it does not
/// declare at all, a declared element in a position it is not declared in, a single member
/// named twice, a container missing a child it requires, and bytes that are no XML document —
/// and along WHICH member of the rule carries the fault, none of which is the element the
/// issue's own recorded call named.
#[tokio::test]
async fn a_cors_document_outside_the_published_schema_is_refused_and_stores_nothing() {
    let router = router();
    let bucket = "cors-document-schema";
    create_bucket(&router, bucket, None, None).await;

    let kept = put_cors(&router, bucket, &kept_cors_rule()).await;
    assert_eq!(
        kept.status,
        200,
        "the configuration the rows must leave in place has to be stored first, got {} with \
         body {:?}",
        kept.status,
        text(&kept)
    );

    // (case, the body sent as it stands).
    let rows: Vec<(&str, String)> = vec![
        (
            "an element the schema does not declare inside a rule",
            format!(
                "<CORSConfiguration xmlns=\"{XMLNS}\"><CORSRule>\
                 <AllowedMethod>GET</AllowedMethod><AllowedOrigin>*</AllowedOrigin>\
                 <Favicon>icon.png</Favicon></CORSRule></CORSConfiguration>"
            ),
        ),
        (
            "a member spelled one level too high",
            format!(
                "<CORSConfiguration xmlns=\"{XMLNS}\">\
                 <AllowedMethod>GET</AllowedMethod><AllowedOrigin>*</AllowedOrigin>\
                 </CORSConfiguration>"
            ),
        ),
        (
            "the rule container misspelled",
            format!(
                "<CORSConfiguration xmlns=\"{XMLNS}\"><CORSRules>\
                 <AllowedMethod>GET</AllowedMethod><AllowedOrigin>*</AllowedOrigin>\
                 </CORSRules></CORSConfiguration>"
            ),
        ),
        (
            "a rule inside a rule",
            format!(
                "<CORSConfiguration xmlns=\"{XMLNS}\"><CORSRule>\
                 <AllowedMethod>GET</AllowedMethod><AllowedOrigin>*</AllowedOrigin>\
                 <CORSRule><AllowedMethod>PUT</AllowedMethod>\
                 <AllowedOrigin>*</AllowedOrigin></CORSRule></CORSRule></CORSConfiguration>"
            ),
        ),
        (
            "the rule's id named twice",
            format!(
                "<CORSConfiguration xmlns=\"{XMLNS}\"><CORSRule><ID>one</ID><ID>two</ID>\
                 <AllowedMethod>GET</AllowedMethod><AllowedOrigin>*</AllowedOrigin>\
                 </CORSRule></CORSConfiguration>"
            ),
        ),
        (
            "the cache time named twice",
            format!(
                "<CORSConfiguration xmlns=\"{XMLNS}\"><CORSRule>\
                 <AllowedMethod>GET</AllowedMethod><AllowedOrigin>*</AllowedOrigin>\
                 <MaxAgeSeconds>60</MaxAgeSeconds><MaxAgeSeconds>120</MaxAgeSeconds>\
                 </CORSRule></CORSConfiguration>"
            ),
        ),
        (
            "a rule naming no allowed origin",
            format!(
                "<CORSConfiguration xmlns=\"{XMLNS}\"><CORSRule>\
                 <AllowedMethod>GET</AllowedMethod></CORSRule></CORSConfiguration>"
            ),
        ),
        (
            "bytes that are no XML document at all",
            "not a document".to_string(),
        ),
    ];

    for (case, body) in rows {
        let refused = send(&router, "PUT", &format!("/{bucket}?cors"), &[], &body).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code().as_str(),
                refused.error_message().as_str()
            ),
            (400, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE),
            "case {case:?}: expected HTTP 400 {MALFORMED_XML_CODE} with the published \
             sentence, got {} {:?} with body {:?}",
            refused.status,
            refused.error_code(),
            text(&refused)
        );

        let read = get_cors(&router, bucket).await;
        assert_eq!(
            (read.status, read.element("ID")),
            (200, Some("kept".to_string())),
            "case {case:?}: the refused document must leave the stored configuration exactly \
             as it was, got {} with body {:?}",
            read.status,
            text(&read)
        );
        assert_eq!(
            read.elements("AllowedOrigin"),
            vec!["https://kept.example.com".to_string()],
            "case {case:?}: the refused document must not reach the stored rules, got body \
             {:?}",
            text(&read)
        );
    }

    // The other half of the rule: a document the schema DOES admit — every declared member of
    // a rule named once, and two rules in one container — is stored and read back.
    let accepted = put_cors(
        &router,
        bucket,
        &format!(
            "<CORSRule><ID>every-member</ID>\
             <AllowedHeader>x-amz-*</AllowedHeader>\
             <AllowedMethod>GET</AllowedMethod>\
             <AllowedOrigin>https://accepted.example.com</AllowedOrigin>\
             <ExposeHeader>ETag</ExposeHeader>\
             <MaxAgeSeconds>3000</MaxAgeSeconds></CORSRule>{}",
            simple_rule("PUT", "https://second.example.com")
        ),
    )
    .await;
    assert_eq!(
        accepted.status,
        200,
        "a document the published schema admits must be stored, got {} with body {:?}",
        accepted.status,
        text(&accepted)
    );
    let read = get_cors(&router, bucket).await;
    assert_eq!(
        read.elements("AllowedOrigin"),
        vec![
            "https://accepted.example.com".to_string(),
            "https://second.example.com".to_string()
        ],
        "the accepted document must replace the stored configuration in full, got body {:?}",
        text(&read)
    );
}

/// RULE: "unique identifier for the rule" (`CORSRule$ID`) — one cors configuration cannot
/// name two rules by one id, and the refusal names the id the document repeated.
///
/// The rows differ along WHERE the repeat is (adjacent rules, rules with another between
/// them), along the id itself, and along the count of rules, beside the rows that carry no
/// repeat at all: distinct ids, and several rules naming NO id, which repeat nothing.
#[tokio::test]
async fn a_cors_configuration_names_each_rule_by_a_unique_id() {
    let router = router();
    let bucket = "cors-rule-ids";
    create_bucket(&router, bucket, None, None).await;

    /// A rule carrying `id` beside the two required members.
    fn identified(id: &str, origin: &str) -> String {
        format!(
            "<CORSRule><ID>{id}</ID><AllowedMethod>GET</AllowedMethod>\
             <AllowedOrigin>{origin}</AllowedOrigin></CORSRule>"
        )
    }

    // (case, the rules of the document, the id the refusal must name — `None` for a document
    // that repeats none).
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "two adjacent rules sharing an id",
            format!(
                "{}{}",
                identified("shared", "https://one.example.com"),
                identified("shared", "https://two.example.com")
            ),
            Some("shared"),
        ),
        (
            "two rules sharing an id with another between them",
            format!(
                "{}{}{}",
                identified("first", "https://one.example.com"),
                identified("between", "https://two.example.com"),
                identified("first", "https://three.example.com")
            ),
            Some("first"),
        ),
        (
            "an id that is a single character",
            format!(
                "{}{}",
                identified("a", "https://one.example.com"),
                identified("a", "https://two.example.com")
            ),
            Some("a"),
        ),
        (
            "three rules with distinct ids",
            format!(
                "{}{}{}",
                identified("one", "https://one.example.com"),
                identified("two", "https://two.example.com"),
                identified("three", "https://three.example.com")
            ),
            None,
        ),
        (
            "three rules naming no id at all",
            format!(
                "{}{}{}",
                simple_rule("GET", "https://one.example.com"),
                simple_rule("PUT", "https://two.example.com"),
                simple_rule("HEAD", "https://three.example.com")
            ),
            None,
        ),
    ];

    // The configuration a refused document must leave in place.
    let kept = put_cors(&router, bucket, &kept_cors_rule()).await;
    assert_eq!(
        kept.status,
        200,
        "the configuration the rows must leave in place has to be stored first, got {} with \
         body {:?}",
        kept.status,
        text(&kept)
    );

    for (case, rules, repeated) in rows {
        let answer = put_cors(&router, bucket, &rules).await;
        let Some(repeated) = repeated else {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: a configuration naming no id twice must be stored, got {} \
                 with body {:?}",
                answer.status,
                text(&answer)
            );
            // And it is what the bucket now holds, so the row above was served rather than
            // quietly dropped.
            let read = get_cors(&router, bucket).await;
            assert_eq!(
                read.elements("AllowedOrigin").len(),
                3,
                "case {case:?}: the stored configuration must carry the three rules it \
                 named, got body {:?}",
                text(&read)
            );
            // Put the kept configuration back for the rows that follow.
            put_cors(&router, bucket, &kept_cors_rule()).await;
            continue;
        };
        assert_eq!(
            (
                answer.status,
                answer.error_code().as_str(),
                answer.error_message().as_str()
            ),
            (
                400,
                "InvalidRequest",
                format!(
                    "CORS rule ID \"{repeated}\" is not unique. Each CORS rule ID must be \
                     unique."
                )
                .as_str()
            ),
            "case {case:?}: expected the refusal naming the repeated id, got {} {:?} with \
             body {:?}",
            answer.status,
            answer.error_code(),
            text(&answer)
        );
        let read = get_cors(&router, bucket).await;
        assert_eq!(
            read.element("ID"),
            Some("kept".to_string()),
            "case {case:?}: the refused configuration must change nothing, got body {:?}",
            text(&read)
        );
    }
}

/// RULE: an `OwnershipControls` document the published schema does not admit is refused
/// `MalformedXML`, and the bucket keeps the Object Ownership setting it had — which is what
/// decides whether it accepts an access control list at all.
///
/// The rows differ along the way the document fails the schema: an undeclared element inside
/// the rule, one beside it, the rule's single member named twice, and a rule naming none of
/// it.
#[tokio::test]
async fn an_ownership_controls_document_outside_the_published_schema_is_refused() {
    let router = router();
    let bucket = "ownership-document-schema";
    create_bucket(&router, bucket, None, None).await;

    let kept = put_ownership_controls(&router, bucket, &["ObjectWriter"]).await;
    assert_eq!(
        kept.status,
        200,
        "the setting the rows must leave in place has to be stored first, got {} with body \
         {:?}",
        kept.status,
        text(&kept)
    );

    // (case, the body sent as it stands).
    let rows: Vec<(&str, String)> = vec![
        (
            "an element the schema does not declare inside the rule",
            format!(
                "<OwnershipControls xmlns=\"{XMLNS}\"><Rule>\
                 <ObjectOwnership>BucketOwnerEnforced</ObjectOwnership>\
                 <AppliesTo>everything</AppliesTo></Rule></OwnershipControls>"
            ),
        ),
        (
            "an element the schema does not declare beside the rule",
            format!(
                "<OwnershipControls xmlns=\"{XMLNS}\"><Rule>\
                 <ObjectOwnership>BucketOwnerEnforced</ObjectOwnership></Rule>\
                 <Comment>why</Comment></OwnershipControls>"
            ),
        ),
        (
            "the rule's setting named twice",
            format!(
                "<OwnershipControls xmlns=\"{XMLNS}\"><Rule>\
                 <ObjectOwnership>BucketOwnerEnforced</ObjectOwnership>\
                 <ObjectOwnership>BucketOwnerPreferred</ObjectOwnership></Rule>\
                 </OwnershipControls>"
            ),
        ),
        (
            "a rule naming no setting",
            format!("<OwnershipControls xmlns=\"{XMLNS}\"><Rule></Rule></OwnershipControls>"),
        ),
    ];

    for (case, body) in rows {
        let refused = put_ownership_document(&router, bucket, &body).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, MALFORMED_XML_CODE),
            "case {case:?}: expected HTTP 400 {MALFORMED_XML_CODE}, got {} {:?} with body {:?}",
            refused.status,
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            reported_ownership(&router, bucket).await,
            Some("ObjectWriter".to_string()),
            "case {case:?}: the refused document must leave the bucket's ownership setting \
             exactly as it was"
        );
    }

    // The other half: the document the schema admits is stored, so the rows above were
    // refused for their shape rather than for the subresource being closed.
    let accepted = put_ownership_controls(&router, bucket, &["BucketOwnerEnforced"]).await;
    assert_eq!(
        accepted.status,
        200,
        "a document the published schema admits must be stored, got {} with body {:?}",
        accepted.status,
        text(&accepted)
    );
    assert_eq!(
        reported_ownership(&router, bucket).await,
        Some("BucketOwnerEnforced".to_string()),
        "the accepted document must become the bucket's ownership setting"
    );
}

/// RULE: an `AccessControlPolicy` the published schema does not admit is refused
/// `MalformedACLError`, and the resource keeps the access control list it had.
///
/// The rows differ along WHERE the fault is — in the policy, in the grant, in the grantee —
/// and along its kind: an element the schema does not declare, a single member named twice,
/// and the kind of grantee spelled as an ELEMENT where the API publishes it as the `xsi:type`
/// ATTRIBUTE of `<Grantee>`.
#[tokio::test]
async fn an_acl_document_outside_the_published_schema_is_refused_and_the_acl_stands() {
    let router = router();
    let bucket = "acl-document-schema";
    create_bucket(&router, bucket, None, None).await;
    let owner = canonical_user_id();
    // ACLs affect permissions on this bucket, so the ACL below is the bucket's own rather
    // than the one a read of an ACL-disabled bucket reports.
    let enabled = put_ownership_controls(&router, bucket, &["ObjectWriter"]).await;
    assert_eq!(
        enabled.status,
        200,
        "the bucket must take the setting that enables ACLs, got {} with body {:?}",
        enabled.status,
        text(&enabled)
    );

    let kept = put_acl(
        &router,
        bucket,
        &[("x-amz-grant-write", &format!("uri={LOG_DELIVERY_GROUP_URI}"))],
        "",
    )
    .await;
    assert_eq!(
        kept.status,
        200,
        "the ACL the rows must leave in place has to be set first, got {} with body {:?}",
        kept.status,
        text(&kept)
    );
    let stored = vec![group_grant(LOG_DELIVERY_GROUP_URI, PERMISSION_WRITE)];

    // (case, the body sent as it stands).
    let rows: Vec<(&str, String)> = vec![
        (
            "an element the schema does not declare inside the policy",
            format!(
                "<AccessControlPolicy xmlns=\"{XMLNS}\"><Owner><ID>{owner}</ID></Owner>\
                 <AccessControlList><Grant><Grantee xsi:type=\"CanonicalUser\" \
                 xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><ID>{owner}</ID>\
                 </Grantee><Permission>FULL_CONTROL</Permission></Grant></AccessControlList>\
                 <Comment>why</Comment></AccessControlPolicy>"
            ),
        ),
        (
            "an element the schema does not declare inside a grant",
            format!(
                "<AccessControlPolicy xmlns=\"{XMLNS}\"><Owner><ID>{owner}</ID></Owner>\
                 <AccessControlList><Grant><Grantee xsi:type=\"CanonicalUser\" \
                 xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><ID>{owner}</ID>\
                 </Grantee><Permission>FULL_CONTROL</Permission><Expires>never</Expires>\
                 </Grant></AccessControlList></AccessControlPolicy>"
            ),
        ),
        (
            "the grant's permission named twice",
            format!(
                "<AccessControlPolicy xmlns=\"{XMLNS}\"><Owner><ID>{owner}</ID></Owner>\
                 <AccessControlList><Grant><Grantee xsi:type=\"CanonicalUser\" \
                 xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><ID>{owner}</ID>\
                 </Grantee><Permission>READ</Permission><Permission>FULL_CONTROL</Permission>\
                 </Grant></AccessControlList></AccessControlPolicy>"
            ),
        ),
        (
            "the owner container named twice",
            format!(
                "<AccessControlPolicy xmlns=\"{XMLNS}\"><Owner><ID>{owner}</ID></Owner>\
                 <Owner><ID>{owner}</ID></Owner><AccessControlList><Grant>\
                 <Grantee xsi:type=\"CanonicalUser\" \
                 xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><ID>{owner}</ID>\
                 </Grantee><Permission>FULL_CONTROL</Permission></Grant></AccessControlList>\
                 </AccessControlPolicy>"
            ),
        ),
        (
            "the kind of grantee spelled as an element rather than the published attribute",
            format!(
                "<AccessControlPolicy xmlns=\"{XMLNS}\"><Owner><ID>{owner}</ID></Owner>\
                 <AccessControlList><Grant><Grantee><Type>CanonicalUser</Type>\
                 <ID>{owner}</ID></Grantee><Permission>FULL_CONTROL</Permission></Grant>\
                 </AccessControlList></AccessControlPolicy>"
            ),
        ),
        (
            "a grant spelled outside the list container",
            format!(
                "<AccessControlPolicy xmlns=\"{XMLNS}\"><Owner><ID>{owner}</ID></Owner>\
                 <Grant><Grantee xsi:type=\"CanonicalUser\" \
                 xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><ID>{owner}</ID>\
                 </Grantee><Permission>FULL_CONTROL</Permission></Grant>\
                 </AccessControlPolicy>"
            ),
        ),
    ];

    for (case, body) in rows {
        let refused = send(&router, "PUT", &format!("/{bucket}?acl"), &[], &body).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code().as_str(),
                refused.error_message().as_str()
            ),
            (400, MALFORMED_ACL_CODE, MALFORMED_XML_MESSAGE),
            "case {case:?}: expected HTTP 400 {MALFORMED_ACL_CODE} with the published \
             sentence, got {} {:?} with body {:?}",
            refused.status,
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            reported_grants(&get_acl(&router, bucket).await),
            stored,
            "case {case:?}: the refused document must leave the stored ACL exactly as it was"
        );
    }

    // The other half: the same ACL spelled the way the API publishes it is applied.
    let accepted = send(
        &router,
        "PUT",
        &format!("/{bucket}?acl"),
        &[],
        &access_control_policy(
            Some(&owner),
            &[GrantXml::user(&owner, PERMISSION_FULL_CONTROL)],
        ),
    )
    .await;
    assert_eq!(
        accepted.status,
        200,
        "a document the published schema admits must be applied, got {} with body {:?}",
        accepted.status,
        text(&accepted)
    );
    assert_eq!(
        reported_grants(&get_acl(&router, bucket).await),
        vec![user_grant(&owner, PERMISSION_FULL_CONTROL)],
        "the accepted document must become the bucket's ACL"
    );
}

/// One row of the grant-HEADER half of the order table: the case, the headers that name the
/// ACL, and the permissions the read must report in that order.
type HeaderOrderRow = (&'static str, Vec<(&'static str, String)>, Vec<&'static str>);

/// RULE: a read of an access control list reports its grants in the published permission
/// order — `READ`, `WRITE`, `READ_ACP`, `WRITE_ACP`, `FULL_CONTROL` — whichever order the
/// write that set them named them in.
///
/// The rows differ along the way the ACL was named (an `AccessControlPolicy` document and the
/// explicit grant headers), along WHICH permissions it carries, along HOW MANY grants it
/// names, and along the order the write stated them in — including the published order
/// itself, which must come back unchanged.
#[tokio::test]
async fn an_acl_read_reports_the_grants_in_the_published_permission_order() {
    let router = router();
    let owner = canonical_user_id();

    // (case, the grants the document names in the order it names them, the permissions the
    // read must report in that order).
    let documents: Vec<(&str, Vec<GrantXml<'_>>, Vec<&str>)> = vec![
        (
            "a document naming the owner's FULL_CONTROL before a group's READ",
            vec![
                GrantXml::user(&owner, PERMISSION_FULL_CONTROL),
                GrantXml::group(ALL_USERS_GROUP_URI, PERMISSION_READ),
            ],
            vec![PERMISSION_READ, PERMISSION_FULL_CONTROL],
        ),
        (
            "a document naming the same two in the published order",
            vec![
                GrantXml::group(ALL_USERS_GROUP_URI, PERMISSION_READ),
                GrantXml::user(&owner, PERMISSION_FULL_CONTROL),
            ],
            vec![PERMISSION_READ, PERMISSION_FULL_CONTROL],
        ),
        (
            "a document naming every published permission in reverse",
            vec![
                GrantXml::user(&owner, PERMISSION_FULL_CONTROL),
                GrantXml::group(LOG_DELIVERY_GROUP_URI, PERMISSION_WRITE_ACP),
                GrantXml::group(LOG_DELIVERY_GROUP_URI, PERMISSION_READ_ACP),
                GrantXml::group(LOG_DELIVERY_GROUP_URI, PERMISSION_WRITE),
                GrantXml::group(ALL_USERS_GROUP_URI, PERMISSION_READ),
            ],
            REPORTED_PERMISSION_ORDER.to_vec(),
        ),
        (
            "a document naming one grant",
            vec![GrantXml::group(LOG_DELIVERY_GROUP_URI, PERMISSION_WRITE)],
            vec![PERMISSION_WRITE],
        ),
        (
            "a document naming two grants of the SAME permission",
            vec![
                GrantXml::group(ALL_USERS_GROUP_URI, PERMISSION_READ),
                GrantXml::group(LOG_DELIVERY_GROUP_URI, PERMISSION_READ),
            ],
            vec![PERMISSION_READ, PERMISSION_READ],
        ),
    ];

    for (index, (case, grants, expected)) in documents.into_iter().enumerate() {
        let bucket = format!("acl-order-document-{index}");
        bucket_whose_acl_is_its_own(&router, &bucket).await;
        let applied = send(
            &router,
            "PUT",
            &format!("/{bucket}?acl"),
            &[],
            &access_control_policy(Some(&owner), &grants),
        )
        .await;
        assert_eq!(
            applied.status,
            200,
            "case {case:?}: the ACL must be applied, got {} with body {:?}",
            applied.status,
            text(&applied)
        );
        let reported = permissions(&reported_grants(&get_acl(&router, &bucket).await));
        assert_eq!(
            reported,
            expected,
            "case {case:?}: expected the grants in the published permission order {expected:?}, \
             got {reported:?}"
        );
    }

    // The same rule over the OTHER form an ACL arrives in: the explicit grant headers, whose
    // own order is the model's member order (`GrantFullControl` first), which the read does
    // not keep either.
    let headers_rows: Vec<HeaderOrderRow> = vec![
        (
            "the full-control and read headers together",
            vec![
                ("x-amz-grant-full-control", format!("id={owner}")),
                ("x-amz-grant-read", format!("uri={ALL_USERS_GROUP_URI}")),
            ],
            vec![PERMISSION_READ, PERMISSION_FULL_CONTROL],
        ),
        (
            "the write and read-acp headers of a log-delivery grant",
            vec![
                (
                    "x-amz-grant-read-acp",
                    format!("uri={LOG_DELIVERY_GROUP_URI}"),
                ),
                ("x-amz-grant-write", format!("uri={LOG_DELIVERY_GROUP_URI}")),
            ],
            vec![PERMISSION_WRITE, PERMISSION_READ_ACP],
        ),
    ];

    for (index, (case, headers, expected)) in headers_rows.into_iter().enumerate() {
        let bucket = format!("acl-order-headers-{index}");
        bucket_whose_acl_is_its_own(&router, &bucket).await;
        let borrowed: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let applied = put_acl(&router, &bucket, &borrowed, "").await;
        assert_eq!(
            applied.status,
            200,
            "case {case:?}: the ACL must be applied, got {} with body {:?}",
            applied.status,
            text(&applied)
        );
        let reported = permissions(&reported_grants(&get_acl(&router, &bucket).await));
        assert_eq!(
            reported,
            expected,
            "case {case:?}: expected the grants in the published permission order {expected:?}, \
             got {reported:?}"
        );
    }
}
