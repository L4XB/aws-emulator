// SPDX-License-Identifier: CC0-1.0

//! The REGISTERED issuer is what a read of an IAM OIDC provider reports, over the awsQuery
//! wire, whatever address of this emulator served the call.
//!
//! RULE: `CreateOpenIDConnectProvider` stores the `Url` the request carried with only its
//! `https://` scheme removed, and every read of the provider reports that stored text
//! character for character — "the URL that the IAM OIDC provider resource object is
//! associated with" (`GetOpenIDConnectProvider$Url`) is the URL the provider was REGISTERED
//! with. So the reported value's authority is the registered issuer's host, carrying a port
//! exactly when the registered issuer carried one, and no part of it comes from the endpoint
//! that served the create or the read: a client compares the value with the `iss` claim of
//! the ID tokens it validates and builds the provider's condition keys and web-identity trust
//! policies from it, so an authority the caller never registered makes every one of those
//! comparisons fail.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over — whether the
//! issuer's host is one AWS itself publishes endpoints at (and which zone and service), how
//! many path segments it carries, whether it carries a path or a port at all, and whether it
//! is a third-party host — crossed with the address this emulator is SERVED at, which is the
//! value a call could wrongly lift into the response. Beside the `Url` it pins the rest of the
//! round trip the same calls exercise: the ARN derived from the registered text, the listing
//! that resolves to it, the thumbprint IAM pins when the request named none, the
//! `EntityAlreadyExists` refusal of a second create for the same issuer and that the refusal
//! leaves the held provider untouched, and the `NoSuchEntity` refusal of an ARN the account
//! holds no provider under.
//!
//! The awsQuery harness is `tests/all/user_lifecycle.rs`'s, the served router the one
//! `tests/all/open_id_connect_published_url.rs` owns, and the ARN, absence-message and
//! thumbprint readings are `tests/all/open_id_connect_providers.rs`'s.

use crate::open_id_connect_providers::{
    absence_message, expected_arn, expected_thumbprints, issuer_of, list_members,
};
use crate::open_id_connect_published_url::served_router;
use crate::user_lifecycle::{call, element, elements, error_code};

/// The addresses this emulator is served at across the suite: a loopback address with the
/// default data port and another host on an ephemeral port, the two forms a client on this
/// machine reaches it through. Every row is driven at each, so a value derived from the
/// serving endpoint would have to differ between them.
const SERVED_BASES: &[&str] = &["https://127.0.0.1:9297", "https://localhost:45923"];

/// The issuers registered, spanning the hosts and forms the rule holds over. The AWS endpoint
/// zones are the shared list
/// (`service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`), which carries
/// `api.aws` and `amazonaws.com.cn` beside `amazonaws.com`.
const REGISTERED: &[(&str, &str)] = &[
    (
        "a user-pool issuer, whose path is the pool id",
        "https://cognito-idp.eu-central-1.amazonaws.com/eu-central-1_A1b2C3d4E",
    ),
    (
        "a cluster issuer, whose path carries two segments",
        "https://oidc.eks.ap-southeast-2.amazonaws.com/id/EXAMPLE86B0F0E1C2D3A4B5C6D7E8F90",
    ),
    (
        "an AWS-hosted issuer carrying no path at all",
        "https://oidc.eks.us-east-1.amazonaws.com",
    ),
    (
        "an AWS-hosted issuer in the dual-stack endpoint zone",
        "https://oidc.eks.us-east-2.api.aws/id/9F8E7D6C5B4A",
    ),
    (
        "an AWS-hosted issuer in the China partition's endpoint zone",
        "https://cognito-idp.cn-north-1.amazonaws.com.cn/cn-north-1_Z9y8X7w6V",
    ),
    (
        "a third-party issuer with a path",
        "https://token.actions.githubusercontent.com/oidc",
    ),
    (
        "a third-party issuer whose host carries a port",
        "https://idp.example.net:8443/auth/realms/main",
    ),
];

/// The `host[:port]` of a served base — the authority a call could lift out of its own
/// serving endpoint and report in place of the issuer's.
fn authority_of(base: &str) -> &str {
    let after_scheme = base.split_once("://").map(|(_, rest)| rest).unwrap_or(base);
    after_scheme.split('/').next().unwrap_or(after_scheme)
}

/// The authority of a stored issuer: everything before its first path separator.
fn issuer_authority(stored: &str) -> &str {
    stored.split('/').next().unwrap_or(stored)
}

/// RULE: the reported `Url` is the registered issuer with its scheme removed — its authority
/// included — whichever address of this emulator served the create or the read.
#[tokio::test]
async fn a_read_reports_the_registered_issuers_own_authority() {
    for (case, registered) in REGISTERED {
        let stored = issuer_of(registered);
        let expected_arn = expected_arn(registered);

        for base in SERVED_BASES {
            // One account per pair, so the provider every read reports is this row's.
            let router = served_router(base);
            let serving_authority = authority_of(base);

            let (status, created) = call(
                &router,
                "CreateOpenIDConnectProvider",
                &[
                    ("Url", registered),
                    ("ClientIDList.member.1", "sts.amazonaws.com"),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?} served at {base:?}: CreateOpenIDConnectProvider must succeed, \
                 got {status}: {created}"
            );
            let arn = element(&created, "OpenIDConnectProviderArn");
            assert_eq!(
                arn, expected_arn,
                "case {case:?} served at {base:?}: expected the ARN of the registered issuer \
                 {expected_arn:?}, got {arn:?}"
            );

            let (status, read) = call(
                &router,
                "GetOpenIDConnectProvider",
                &[("OpenIDConnectProviderArn", arn.as_str())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?} served at {base:?}: GetOpenIDConnectProvider must succeed, got \
                 {status}: {read}"
            );
            let url = element(&read, "Url");
            assert_eq!(
                url, stored,
                "case {case:?} served at {base:?}: expected the registered issuer with its \
                 scheme stripped {stored:?}, got {url:?}"
            );
            assert_eq!(
                issuer_authority(&url),
                issuer_authority(stored),
                "case {case:?} served at {base:?}: expected the registered issuer's own \
                 authority {:?}, got {:?}",
                issuer_authority(stored),
                issuer_authority(&url)
            );
            // A reported authority carrying a port the registered issuer never did is the
            // serving endpoint's — "the URL should not contain a port number"
            // (`CreateOpenIDConnectProvider$Url`), so one appears only where the caller put
            // it.
            assert_eq!(
                issuer_authority(&url).contains(':'),
                issuer_authority(stored).contains(':'),
                "case {case:?} served at {base:?}: expected a port in the reported authority \
                 only where the registered issuer carried one, got {url:?}"
            );
            assert!(
                !url.contains(serving_authority),
                "case {case:?} served at {base:?}: expected the reported issuer to carry none \
                 of the serving authority {serving_authority:?}, got {url:?}"
            );

            // The listing reads the SAME record, so the only ARN it reports is the one
            // derived from the registered issuer.
            let (status, listed) = call(&router, "ListOpenIDConnectProviders", &[]).await;
            assert_eq!(
                status, 200,
                "case {case:?} served at {base:?}: ListOpenIDConnectProviders must succeed, \
                 got {status}: {listed}"
            );
            let arns = elements(&listed, "Arn");
            assert_eq!(
                arns,
                vec![expected_arn.clone()],
                "case {case:?} served at {base:?}: expected the listing to report only \
                 {expected_arn:?}, got {arns:?}"
            );

            // "If it is not included, IAM will retrieve and use the top intermediate
            // certificate authority (CA) thumbprint" (`$ThumbprintList`): the provider is
            // pinned to the one derived for its issuer, of the published form — "the
            // hex-encoded SHA-1 hash value of the X.509 certificate", the 40 characters
            // `thumbprintType` declares.
            let thumbprints = list_members(&read, "ThumbprintList");
            assert_eq!(
                thumbprints,
                expected_thumbprints(registered, &[]),
                "case {case:?} served at {base:?}: expected the thumbprint derived for the \
                 registered issuer, got {thumbprints:?}"
            );
            for pinned in &thumbprints {
                assert!(
                    pinned.len() == 40
                        && pinned
                            .chars()
                            .all(|character| character.is_ascii_hexdigit()
                                && !character.is_ascii_uppercase()),
                    "case {case:?} served at {base:?}: expected a 40-character hex \
                     thumbprint, got {pinned:?}"
                );
            }
        }
    }
}

/// RULE: the registered issuer is the provider's identity, so a second create for it is
/// refused on the text the request carried and the held provider keeps the issuer and the
/// thumbprint the first create settled.
#[tokio::test]
async fn a_second_create_for_a_registered_issuer_is_refused_and_changes_nothing() {
    for (case, registered) in REGISTERED {
        let stored = issuer_of(registered);
        let router = served_router(SERVED_BASES[0]);

        let (status, created) =
            call(&router, "CreateOpenIDConnectProvider", &[("Url", registered)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first create must succeed, got {status}: {created}"
        );
        let arn = element(&created, "OpenIDConnectProviderArn");

        // The repeat carries a DIFFERENT thumbprint, so a refusal that overwrote the held
        // record would show in the read below.
        let other_thumbprint = format!("{:040x}", 99);
        let (status, refused) = call(
            &router,
            "CreateOpenIDConnectProvider",
            &[
                ("Url", registered),
                ("ThumbprintList.member.1", other_thumbprint.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: a second create for the same issuer must be refused, got {status}: \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "EntityAlreadyExists",
            "case {case:?}: expected EntityAlreadyExists, got {refused}"
        );
        let message = element(&refused, "Message");
        let expected = format!("Provider with url {registered} already exists.");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        let (status, read) = call(
            &router,
            "GetOpenIDConnectProvider",
            &[("OpenIDConnectProviderArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the held provider must still read back, got {status}: {read}"
        );
        let url = element(&read, "Url");
        assert_eq!(
            url, stored,
            "case {case:?}: a refused create must leave the registered issuer alone, got \
             {url:?}"
        );
        let thumbprints = list_members(&read, "ThumbprintList");
        assert_eq!(
            thumbprints,
            expected_thumbprints(registered, &[]),
            "case {case:?}: a refused create must leave the held thumbprints alone, got \
             {thumbprints:?}"
        );
    }
}

/// RULE: an ARN the account holds no provider under is `NoSuchEntity`, named by the ARN the
/// request carried — the provider's identity is the issuer its ARN is derived from, so an ARN
/// built from an issuer nothing registered resolves to nothing.
#[tokio::test]
async fn an_arn_naming_no_registered_issuer_is_refused() {
    let router = served_router(SERVED_BASES[0]);
    let registered = "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E";
    let (status, created) =
        call(&router, "CreateOpenIDConnectProvider", &[("Url", registered)]).await;
    assert_eq!(
        status, 200,
        "the create must succeed, got {status}: {created}"
    );

    // Unheld ARNs: one derived from another AWS-hosted issuer, one from a third-party
    // issuer, and one from the registered issuer with its path changed.
    for unheld in [
        "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_Nothing0",
        "https://server.example.org/oidc",
        "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4F",
    ] {
        let arn = expected_arn(unheld);
        let (status, refused) = call(
            &router,
            "GetOpenIDConnectProvider",
            &[("OpenIDConnectProviderArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {unheld:?}: expected HTTP 404 for an ARN naming no provider, got {status}: \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "NoSuchEntity",
            "case {unheld:?}: expected NoSuchEntity, got {refused}"
        );
        let message = element(&refused, "Message");
        let expected = absence_message(&arn);
        assert_eq!(
            message, expected,
            "case {unheld:?}: expected {expected:?}, got {message:?}"
        );
    }
}
