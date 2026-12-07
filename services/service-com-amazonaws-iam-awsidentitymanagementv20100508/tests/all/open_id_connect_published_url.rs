// SPDX-License-Identifier: CC0-1.0

//! The `Url` a read of an IAM OIDC provider REPORTS, end to end over the awsQuery wire.
//!
//! RULE: a provider's reported URL is the registered issuer with its `https://` scheme
//! removed and nothing else rewritten — "the URL of the identity provider … should correspond
//! to the iss claim in the provider's OpenID Connect ID tokens"
//! (`CreateOpenIDConnectProvider$Url`), and "the URL that the IAM OIDC provider resource
//! object is associated with" (`GetOpenIDConnectProvider$Url`) is that registered URL. So the
//! authority of the reported value — its host, and the port it does or does not carry — is
//! the registered issuer's, whichever host that is and whichever address of this emulator
//! served the create or the read: a relying party compares the value with the `iss` claim of
//! the tokens it validates and builds the provider's condition keys and trust policies from
//! it, and all of those name the issuer the caller registered.
//!
//! The URL is also the provider's identity: its ARN is derived from the registered text, and
//! "you cannot register the same provider multiple times in a single Amazon Web Services
//! account", so the second create for one issuer collides on the text the request carried.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: whether the
//! host is one AWS itself publishes an endpoint at, which service's endpoint it is, which AWS
//! endpoint zone it sits in, how many path segments the issuer carries, whether it carries a
//! path or a port at all, and whether the host is a third-party one.
//!
//! The awsQuery harness is `tests/all/user_lifecycle.rs`'s, driven here against a router
//! SERVED at an address — which is what the production router is, and what gives a read an
//! endpoint authority it could wrongly report in place of the issuer's.

use std::sync::Arc;

use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::user_lifecycle::{account_id, call, element};

/// The address the emulator under test is served at: a loopback address with a port, the one
/// form a client on this machine can reach.
const SERVED_BASE: &str = "https://127.0.0.1:9297";

/// Its `host:port` — the authority of the endpoint serving every call here, which no
/// registered issuer below carries and which therefore may appear in no reported `Url`.
const SERVED_AUTHORITY: &str = "127.0.0.1:9297";

/// A router serving only this service over one shared engine, SERVED at `base` — the state
/// the production router is in once the data port is bound.
///
/// `base` is a parameter rather than [`SERVED_BASE`] because the serving address is itself an
/// axis the rule generalises over, which
/// `tests/all/open_id_connect_url_survives_the_serving_address.rs` spans by taking this same
/// constructor with every address in its table.
pub(crate) fn served_router(base: &str) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.set_url_base(EndpointUrl::parse(base).expect("a served endpoint"));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One row: the issuer URL the create registers and the host-and-path every read of the
/// provider must report, which is also what its ARN names.
struct Reported {
    case: &'static str,
    /// The `Url` the create carries, scheme included, as a caller supplies one.
    registered: &'static str,
    /// The registered host-and-path: what a read must report, and what the provider's ARN
    /// names.
    identity: &'static str,
}

/// Rows spanning the hosts an issuer is registered under, including hosts under AWS's own
/// endpoint zones (the shared list
/// `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES` carries `api.aws` and
/// `amazonaws.com.cn` beside `amazonaws.com`), whose authority is reported as registered like
/// any other.
const REPORTED: &[Reported] = &[
    Reported {
        case: "a user-pool issuer of a service this emulator also emulates",
        registered: "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
        identity: "cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
    },
    Reported {
        case: "an issuer of another AWS service, with several path segments",
        registered: "https://oidc.eks.eu-west-1.amazonaws.com/id/7A1B2C3D4E5F",
        identity: "oidc.eks.eu-west-1.amazonaws.com/id/7A1B2C3D4E5F",
    },
    Reported {
        case: "an AWS-hosted issuer carrying no path at all",
        registered: "https://oidc.eks.us-east-1.amazonaws.com",
        identity: "oidc.eks.us-east-1.amazonaws.com",
    },
    Reported {
        case: "an AWS-hosted issuer in the dual-stack endpoint zone",
        registered: "https://oidc.eks.us-east-2.api.aws/id/9F8E7D6C5B4A",
        identity: "oidc.eks.us-east-2.api.aws/id/9F8E7D6C5B4A",
    },
    Reported {
        case: "an AWS-hosted issuer in the China partition's endpoint zone",
        registered: "https://cognito-idp.cn-north-1.amazonaws.com.cn/cn-north-1_A1b2C3d4E",
        identity: "cognito-idp.cn-north-1.amazonaws.com.cn/cn-north-1_A1b2C3d4E",
    },
    Reported {
        case: "a third-party issuer",
        registered: "https://server.example.com/oidc",
        identity: "server.example.com/oidc",
    },
    Reported {
        case: "a third-party host that merely ends in an AWS zone's label",
        registered: "https://amazonaws.com.example.net/oidc",
        identity: "amazonaws.com.example.net/oidc",
    },
    Reported {
        case: "an issuer whose host carries a port",
        registered: "https://server.example.com:8443/oidc",
        identity: "server.example.com:8443/oidc",
    },
];

/// RULE: the `Url` a read reports is the registered host-and-path, whichever host the issuer
/// sits on — and the provider's ARN names that same registered text.
#[tokio::test]
async fn a_read_reports_the_registered_issuer() {
    for row in REPORTED {
        // One account per row, so the provider a read reports is this row's.
        let router = served_router(SERVED_BASE);
        let (status, created) = call(
            &router,
            "CreateOpenIDConnectProvider",
            &[("Url", row.registered)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateOpenIDConnectProvider must succeed, got {status}: {created}",
            row.case
        );

        // The provider's identity is the URL as it was REGISTERED, and the ARN is derived
        // from it.
        let arn = element(&created, "OpenIDConnectProviderArn");
        let expected_arn = format!(
            "arn:aws:iam::{}:oidc-provider/{}",
            account_id(),
            row.identity
        );
        assert_eq!(
            arn, expected_arn,
            "case {:?}: expected the ARN {expected_arn:?} of the registered issuer, got \
             {arn:?}",
            row.case
        );

        // Two reads, because what a provider reports must not move under a caller that read
        // it twice — and a third after a WRITE on the provider that is not about its URL, so
        // a registration whose client IDs change still reports one issuer.
        for attempt in 1..=3 {
            if attempt == 3 {
                let (status, added) = call(
                    &router,
                    "AddClientIDToOpenIDConnectProvider",
                    &[
                        ("OpenIDConnectProviderArn", arn.as_str()),
                        ("ClientID", "sts.amazonaws.com"),
                    ],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: AddClientIDToOpenIDConnectProvider must succeed, got {status}: \
                     {added}",
                    row.case
                );
            }
            let (status, body) = call(
                &router,
                "GetOpenIDConnectProvider",
                &[("OpenIDConnectProviderArn", arn.as_str())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: read {attempt} must succeed, got {status}: {body}",
                row.case
            );
            let url = element(&body, "Url");
            assert_eq!(
                url, row.identity,
                "case {:?}: expected read {attempt} to report {:?}, got {url:?}",
                row.case, row.identity
            );
            // No registered issuer here is addressed at this emulator's own endpoint, so a
            // reported URL carrying that endpoint's authority is one derived from the call
            // rather than from the registration.
            assert!(
                !url.contains(SERVED_AUTHORITY),
                "case {:?}: expected read {attempt} to carry none of this emulator's own \
                 address {SERVED_AUTHORITY:?}, got {url:?}",
                row.case
            );
        }
    }
}

/// RULE: the registered URL is the provider's identity, so registering the SAME issuer twice
/// collides on the issuer the request named.
#[tokio::test]
async fn the_registered_issuer_is_the_providers_identity() {
    let router = served_router(SERVED_BASE);
    let issuer = "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_Z9y8X7w6V";
    let (status, created) = call(&router, "CreateOpenIDConnectProvider", &[("Url", issuer)]).await;
    assert_eq!(
        status, 200,
        "the first create must succeed, got {status}: {created}"
    );

    let (status, refused) = call(&router, "CreateOpenIDConnectProvider", &[("Url", issuer)]).await;
    assert_eq!(
        status, 409,
        "a second create for the same issuer must be refused, got {status}: {refused}"
    );
    let message = element(&refused, "Message");
    let expected = format!("Provider with url {issuer} already exists.");
    assert_eq!(
        message, expected,
        "expected the refusal to name the issuer the request carried, got {message:?}"
    );
}
