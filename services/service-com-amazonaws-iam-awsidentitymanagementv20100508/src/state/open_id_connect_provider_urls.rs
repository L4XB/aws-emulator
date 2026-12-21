// SPDX-License-Identifier: CC0-1.0

//! The URL an OIDC provider of this account is REGISTERED under, and the one a read of it
//! REPORTS.
//!
//! A provider's URL is a value its registration CARRIED: "the URL of the identity provider.
//! The URL must begin with https:// and should correspond to the iss claim in the provider's
//! OpenID Connect ID tokens. Per the OIDC standard, path components are allowed but query
//! parameters are not" (`CreateOpenIDConnectProvider$Url`). IAM stores it with the scheme
//! removed — the host-and-path form the provider's ARN is built from
//! ([`super::open_id_connect_provider_arn`]) and the form a relying party compares a token's
//! `iss` claim against — and a read of the provider reports that stored host-and-path
//! unchanged: "the URL that the IAM OIDC provider resource object is associated with"
//! (`GetOpenIDConnectProvider$Url`) is the URL the provider was REGISTERED with.
//!
//! So the authority of the reported URL — its host, and the port it does or does not carry —
//! is the REGISTERED issuer's, never the address of the endpoint that served the create or
//! the read. A client reads the value back to compare it with the `iss` claim of the tokens
//! it validates, to build the provider's condition keys and to key a web-identity trust
//! policy, and all of those compare against the issuer the caller registered.
//!
//! Where the documents UNDER that announced issuer are served is the other half, and it is
//! not this member's: a relying party dereferences the value — it fetches
//! `<Url>/.well-known/openid-configuration` and then the key set that document locates — and
//! those two documents are published by whichever service of this emulator holds the resource
//! the registered issuer names, at the very authority and path the announced value carries,
//! each document stating as its own `issuer` the base it was fetched under (RFC 8414 §3.3).
//! So an account that registers the issuer of a user pool of this emulator reads back an
//! issuer this emulator itself answers discovery and key-set requests for, in either spelling
//! of that pool's locator, without this read rewriting anything
//! (`core/router/tests/all/iam_oidc_provider_issuer_is_served_by_this_emulator.rs` drives
//! both ends). A provider registered on an identity provider NOTHING here hosts is a
//! registration of an issuer outside this emulated environment, exactly as the account wrote
//! it, and no part of it is replaced with an address of this process: the member carries the
//! provider's identity, which a client compares with a token's `iss` claim and writes into the
//! provider's condition keys, and `CreateOpenIDConnectProvider$Url` states the registered form
//! itself — "typically the URL consists of only a hostname… The URL should not contain a port
//! number".
//!
//! Split out of [`super`] so the readings of a provider's URL live beside the record it is
//! stored in.

#[allow(unused_imports)]
use super::*;

/// The host-and-path form of the registered URL `url` — what the account STORES for a
/// provider and what its ARN is derived from — or `None` for a value outside the published
/// form of `CreateOpenIDConnectProvider$Url`.
///
/// Three readings, each the doc sentence's own: the value has to begin with the scheme the
/// URL "must begin with" ([`OPEN_ID_CONNECT_URL_SCHEME`]), it may not carry the query the
/// standard does not allow, and it has to name a host, since a URL "typically consists of
/// only a hostname" and one whose first path segment is empty identifies no provider.
///
/// Everything after the scheme is kept character for character — the host, any port it
/// carries and the whole path — because that text is the provider's identity.
///
/// The ONE place a registered URL is read into its stored form, so the text the ARN is
/// derived from, the text a second create collides with and the text a read is built from
/// cannot diverge.
#[must_use]
pub fn registered_open_id_connect_url(url: &str) -> Option<&str> {
    let host_and_path = url.strip_prefix(OPEN_ID_CONNECT_URL_SCHEME)?;
    if host_and_path.contains('?') {
        return None;
    }
    let host = host_and_path.split('/').next().unwrap_or_default();
    (!host.is_empty()).then_some(host_and_path)
}

impl OpenIdConnectProviderRecord {
    /// "The URL that the IAM OIDC provider resource object is associated with"
    /// (`GetOpenIDConnectProvider$Url`), as a read of this provider reports it: the
    /// registered host-and-path, exactly as the create stored it
    /// ([`registered_open_id_connect_url`]).
    ///
    /// A READ: the value is built from what the create stored and nothing else — no part of
    /// it comes from the request reporting it — so two reads of one provider report one URL,
    /// whatever address either read was served at.
    #[must_use]
    pub fn reported_url(&self) -> String {
        self.url.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a registered URL inside the published form is stored as its host-and-path, with
    /// the scheme removed and every other character kept; one outside that form is read as
    /// naming no provider.
    #[test]
    fn a_registered_url_is_stored_as_its_host_and_path() {
        // The rows differ along what the rule generalises over: whether the scheme is the
        // one the URL must begin with, how many path segments the issuer carries, whether it
        // carries a path at all, whether it names a host, and whether it carries a query.
        let rows: [(&str, &str, Option<&str>); 9] = [
            (
                "a host alone",
                "https://server.example.org",
                Some("server.example.org"),
            ),
            (
                "a host and one path segment",
                "https://server.example.org/oidc",
                Some("server.example.org/oidc"),
            ),
            (
                "a host and several path segments",
                "https://oidc.eks.eu-west-1.amazonaws.com/id/7A1B2C3D/extra",
                Some("oidc.eks.eu-west-1.amazonaws.com/id/7A1B2C3D/extra"),
            ),
            (
                "an issuer of a service AWS itself hosts, which is stored as registered",
                "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
                Some("cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E"),
            ),
            (
                "a host with a port, kept as written",
                "https://server.example.org:8443/oidc",
                Some("server.example.org:8443/oidc"),
            ),
            ("the other scheme", "http://server.example.org", None),
            ("no scheme at all", "server.example.org", None),
            (
                "a query, which the standard does not allow",
                "https://server.example.org/oidc?audience=a",
                None,
            ),
            ("no host at all", "https:///oidc", None),
        ];

        for (case, registered, expected) in rows {
            let stored = registered_open_id_connect_url(registered);
            assert_eq!(
                stored, expected,
                "case {case:?}: expected {expected:?}, got {stored:?}"
            );
        }
    }

    /// RULE, as the record reports it: a provider reports the registered host-and-path its
    /// create stored, whichever host that issuer sits on.
    #[test]
    fn a_provider_reports_the_registered_issuer_its_create_stored() {
        let record = |url: &str| OpenIdConnectProviderRecord {
            url: url.to_string(),
            client_id_list: Vec::new(),
            thumbprint_list: Vec::new(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            tags: None,
            context_provider: None,
            identity_center_instance_arn: None,
        };
        // The rows differ along what the rule generalises over: whether the issuer's host is
        // one AWS itself publishes endpoints at, which zone it sits in, how many path
        // segments it carries, whether it carries a path or a port at all, and whether its
        // authority is a loopback address of the kind this emulator answers on.
        for (case, stored) in [
            (
                "a user pool's issuer, whose path is the pool id",
                "cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
            ),
            (
                "a cluster's issuer, whose path carries two segments",
                "oidc.eks.eu-west-1.amazonaws.com/id/2B6EB643B85E6AAD92C38B3A3EF35FAE",
            ),
            ("an AWS host with no path at all", "cognito-idp.us-west-2.amazonaws.com"),
            ("an AWS host in the dual-stack zone", "oidc.eks.us-east-1.api.aws/id/ABCDEF"),
            (
                "an AWS host in the China partition's zone",
                "cognito-idp.cn-north-1.amazonaws.com.cn/cn-north-1_Pool",
            ),
            (
                "a third-party identity provider",
                "token.actions.githubusercontent.com",
            ),
            ("a third-party issuer carrying a port", "idp.example.net:8443/auth"),
            ("an issuer registered on a loopback address", "127.0.0.1:9297/tenant-oidc"),
        ] {
            let reported = record(stored).reported_url();
            assert_eq!(
                reported, stored,
                "case {case:?}: expected {stored:?}, got {reported:?}"
            );
        }
    }
}
