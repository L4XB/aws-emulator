// SPDX-License-Identifier: CC0-1.0

//! The account's CAPTCHA application integration: the URL every operation that reports one
//! publishes, and the integration this emulator SERVES at that URL.
//!
//! `ListAPIKeysResponse$ApplicationIntegrationURL` is "the CAPTCHA application integration
//! URL, for use in your JavaScript implementation" and `GetWebACLResponse$ApplicationIntegrationURL`
//! "the URL to use in SDK integrations" — an address a client LOADS the integration FROM: a
//! script element in a page, a build step that fetches the integration, a host allow-list
//! entry something then loads from. AWS publishes it as
//! `https://<id>.<region>.captcha-sdk.awswaf.com/<id>/`.
//!
//! That is two halves, and both are this module's:
//!
//! * WHAT the URL is. The member is an address a client DIALS: a page loads the integration
//!   from it, so it has to lead back to the process that answers for this account. It is
//!   therefore this emulator's own announced base ([`application_integration_url`],
//!   `service_common::data_plane_addressing::announced_emulator_base`) followed by the PATH
//!   that names the account's integration id and ends in the `/` a client appends an entry
//!   point to ([`integration_path`]) — the path AWS's own URL carries, so a client that
//!   splits the integration id out of the address reads the same id either way, and a client
//!   that fetches the address loads the integration rather than a name no resolver on this
//!   machine answers.
//! * WHERE it is answered. The route that serves the integration claims the PATH this
//!   module composes ([`addressed_integration`], [`crate::service::captcha_integration`])
//!   at whatever authority a request reached this process at — so the published URL loads
//!   the integration from this emulator at any address this emulator answers on, an
//!   operator's front end included. Nothing in this
//!   module dials, resolves or connects to anything: the URL is text a caller
//!   reads, written into a response member and nowhere else, and the documents it names are
//!   served here.
//! * WHAT is served there. An address that answers nothing publishes no integration, so the
//!   documents the plane answers with are here ([`integration_asset`], served by
//!   [`crate::service::captcha_integration`]): the integration URL itself, which IS the
//!   address a page loads the integration from, the two entry points WAF's client application
//!   integration documents a page loading it by — `jsapi.js` for the CAPTCHA API and
//!   `challenge.js` for the challenge API — and an index naming them for a reader that opens
//!   the address in a browser.
//!
//! What the served script carries is what this emulator can BACK: the WAF token the document
//! already holds — the `aws-waf-token` cookie WAF's own scripts keep it in, which is the
//! cookie this service's data plane inspects ([`crate::service::edge`]) — the fetch that
//! carries that cookie, and the reading of the action header that plane stamps on a request it
//! intercepted. It acquires no token of its own: nothing in this emulator solves a CAPTCHA
//! puzzle or runs a challenge, which is the limit the data plane's own token inspection
//! already states, so the script reports a document that holds no token as holding none
//! rather than handing a client a value WAF never issued.

use super::*;

/// The label WAF serves the CAPTCHA and challenge JavaScript integration under, ahead of the
/// zone its names live in: the middle of every integration host AWS publishes
/// (`https://<id>.<region>.captcha-sdk.awswaf.com/<id>/`).
///
/// The one part of the published authority that is neither the integration's own id nor the
/// Region nor the zone the name sits in, so it is the fixed text
/// [`application_integration_url`] writes between them.
pub const CAPTCHA_SDK_LABEL: &str = "captcha-sdk";

/// The DNS zone WAF publishes those names IN: the rightmost labels of every integration
/// host, and the one part of the published authority that names neither the integration nor
/// the Region nor the service's own label.
pub const CAPTCHA_SDK_ZONE: &str = "awswaf.com";

/// The domain AWS serves the CAPTCHA and challenge JavaScript integration under
/// (`captcha-sdk.awswaf.com`), composed from the two parts above so the label the published
/// authority carries and the name the integration is known BY cannot drift apart.
///
/// The NAME of the integration, and so the name the account's own integration id is derived
/// from ([`captcha_integration_id`]), which is what keeps that id a property of the account
/// rather than of any one request.
fn captcha_sdk_domain() -> String {
    format!("{CAPTCHA_SDK_LABEL}.{CAPTCHA_SDK_ZONE}")
}

/// How many lowercase hex characters the integration id in
/// [`application_integration_url`] carries.
///
/// The id WAF publishes the CAPTCHA integration under is a SIX-byte id rendered as
/// hex, so the path segment is twelve characters wide. A client that splits the id
/// out of the URL — to build a script tag, a host allow-list entry or a CSP entry —
/// or that recovers the integration id from it, reads an id of that width, so that is
/// the width the URL is composed from.
pub const CAPTCHA_INTEGRATION_ID_LENGTH: usize = 12;

/// How many bytes of the account digest the id is rendered from: two lowercase hex
/// characters per byte.
const CAPTCHA_INTEGRATION_ID_BYTES: usize = CAPTCHA_INTEGRATION_ID_LENGTH / 2;

/// How many bytes the digest the id is drawn from carries, read off the digest type
/// itself rather than written out, so the bound below stays true of whichever digest
/// [`captcha_integration_id`] renders.
const CAPTCHA_DIGEST_BYTES: usize =
    <<::sha2::Sha256 as ::sha2::digest::OutputSizeUser>::OutputSize as ::sha2::digest::typenum::Unsigned>::USIZE;

/// The id is a whole number of bytes of a digest that HAS that many bytes, so the
/// slice [`captcha_integration_id`] renders is always there and always renders the
/// full width above.
const _: () = assert!(
    CAPTCHA_INTEGRATION_ID_BYTES <= CAPTCHA_DIGEST_BYTES
        && CAPTCHA_INTEGRATION_ID_LENGTH.is_multiple_of(2)
);

/// The id of this account's CAPTCHA integration: the path segment of
/// [`application_integration_url`], and the segment the plane that serves the integration
/// recognises a request for it by ([`addressed_integration`]).
///
/// An account's integration is not a resource a caller creates — nothing in this
/// model mints or names one — so the id is a PROPERTY of the account: the same
/// value on every call, derived from the account the emulator serves (the `sha2`
/// digest this crate renders every other derived value with), never from the
/// request that happens to ask for the URL.
pub fn captcha_integration_id() -> String {
    use ::sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(captcha_sdk_domain().as_bytes());
    hasher.update(::engine::emulator_account_id().as_bytes());
    let digest = hasher.finalize();
    ::hex::encode(&digest[..CAPTCHA_INTEGRATION_ID_BYTES])
}

/// The `ApplicationIntegrationURL` this account's clients load the JavaScript integration
/// from, for a call whose request is `parts` on a process served at `served_base`
/// (`ctx.endpoint()`).
///
/// WAF hosts the integration per ACCOUNT and answers its URL whatever keys the account holds
/// — a client reads the URL from a listing BEFORE it mints its first key — so the integration
/// the URL names is the account's own on every call.
///
/// The member is an address a client LOADS the integration FROM: a script element in a page,
/// a build step that fetches it, a content-security policy that allows it. So it names THIS
/// emulator — the announced base of the endpoint the call reached
/// (`service_common::data_plane_addressing::announced_emulator_base`, the one reading of that
/// question this tree has) — followed by the PATH this service serves the integration at
/// ([`integration_path`], the same path AWS's own URL carries, naming the account's
/// integration id and ending in the `/` a client appends an entry point to). A client that
/// splits the integration id out of the address reads the account's own id either way, and a
/// client that FETCHES the address reaches the documents below
/// ([`addressed_integration`], [`integration_asset`],
/// [`crate::service::captcha_integration`]) rather than a name nothing on this machine
/// answers.
///
/// The value is COMPOSED and never dialled. This module opens no socket, builds no client
/// and resolves no name: the string it returns is reference data a caller reads — it flows
/// into a response body and nowhere else.
pub fn application_integration_url(parts: &::http::request::Parts, served_base: &str) -> String {
    format!(
        "{}{}",
        ::service_common::data_plane_addressing::announced_emulator_base(parts, served_base),
        integration_path()
    )
}

/// The request path this account's CAPTCHA integration is served at: the account's
/// integration id as the path segment and the trailing `/` a client appends an entry point
/// to.
///
/// Shared by the URL every operation publishes ([`application_integration_url`]) and by the
/// route that answers there ([`addressed_integration`]), so the address this service
/// publishes is the address it serves.
pub fn integration_path() -> String {
    format!("/{}/", captcha_integration_id())
}

/// The entry point a request `uri` asks this account's integration for — the path BELOW
/// [`integration_path`], empty for the integration URL itself — or `None` when the request
/// addresses no integration of this account.
///
/// The inverse of the composition above, read through the shared addressing module, so a URL
/// this service published resolves back to the integration it names. The id segment is the
/// account's own, so a path under any other first segment is not this plane's.
pub fn addressed_integration(uri: &str) -> Option<&str> {
    let path = ::service_common::request_path(uri);
    let (segment, within) = ::service_common::data_plane_addressing::first_segment(path)?;
    (segment == captcha_integration_id()).then(|| within.trim_start_matches('/'))
}

/// One document the integration serves: what it is, and the bytes a client loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationAsset {
    /// The media type the document is served as, read off the document's own name through
    /// the tree's one reading of that question
    /// (`service_common::web_media_type::media_type_of_path`) — a script served as anything
    /// else is not executed by a browser that loaded it.
    pub media_type: &'static str,
    /// The document itself.
    pub content: &'static str,
}

/// The entry point WAF's client application integration documents for the CAPTCHA
/// JavaScript API: the page loads `<integration URL>jsapi.js`.
const CAPTCHA_API_ENTRY_POINT: &str = "jsapi.js";

/// The entry point it documents for the challenge JavaScript API:
/// `<integration URL>challenge.js`.
const CHALLENGE_API_ENTRY_POINT: &str = "challenge.js";

/// The name the integration's own index is served under, which is where its media type is
/// read from; the index answers the integration URL itself, which carries no document name.
const INTEGRATION_INDEX_NAME: &str = "index.html";

/// Every document this integration serves: the entry point it is asked for, the name its
/// media type is read from, and the document.
///
/// The integration URL ITSELF (`""`, the URL with nothing appended) answers the client
/// script, because that URL is the integration: "the CAPTCHA application integration URL,
/// for use in your JavaScript implementation" is what a page loads, and a page that appends
/// either of the two entry points WAF documents loads the same integration. The index names
/// those entry points for a reader that opens the address in a browser. Everything else under
/// the integration is a document it does not publish.
const INTEGRATION_ASSETS: &[(&str, &str, &str)] = &[
    ("", CAPTCHA_API_ENTRY_POINT, INTEGRATION_CLIENT_SCRIPT),
    (
        CAPTCHA_API_ENTRY_POINT,
        CAPTCHA_API_ENTRY_POINT,
        INTEGRATION_CLIENT_SCRIPT,
    ),
    (
        CHALLENGE_API_ENTRY_POINT,
        CHALLENGE_API_ENTRY_POINT,
        INTEGRATION_CLIENT_SCRIPT,
    ),
    (
        INTEGRATION_INDEX_NAME,
        INTEGRATION_INDEX_NAME,
        INTEGRATION_INDEX,
    ),
];

/// The document the integration serves for the entry point `within`
/// ([`addressed_integration`]), or `None` for one it publishes nothing at.
pub fn integration_asset(within: &str) -> Option<IntegrationAsset> {
    INTEGRATION_ASSETS
        .iter()
        .find(|(entry_point, _, _)| *entry_point == within)
        .map(|(_, name, content)| IntegrationAsset {
            media_type: ::service_common::web_media_type::media_type_of_path(name),
            content,
        })
}

/// The integration's own index: the document the integration URL itself answers, naming the
/// entry points a page loads the integration by.
const INTEGRATION_INDEX: &str = "<!DOCTYPE html>\n\
    <html lang=\"en\">\n\
    <head><meta charset=\"utf-8\"><title>WAF client application integration</title></head>\n\
    <body>\n\
    <p>This address serves this account's WAF client application integration.</p>\n\
    <ul>\n\
    <li><a href=\"jsapi.js\">jsapi.js</a>: the CAPTCHA JavaScript API.</li>\n\
    <li><a href=\"challenge.js\">challenge.js</a>: the challenge JavaScript API.</li>\n\
    </ul>\n\
    </body>\n\
    </html>\n";

/// The client script the integration URL itself and both documented entry points serve.
///
/// A real script, loadable and runnable by the page that reads the integration URL out of an
/// API answer: it exposes the token this document holds, the fetch that carries it, and the
/// reading of the header the data plane stamps on a request it intercepted. It acquires no
/// token, for the reason the module docs give.
const INTEGRATION_CLIENT_SCRIPT: &str = r#"// The WAF client application integration served
// for this account. It carries the WAF token a document holds and reads what the web ACL in
// front of a protected resource answered; it issues no token of its own.
(function (scope) {
  "use strict";

  // The cookie WAF's own CAPTCHA and challenge scripts keep an acquired token in, and the
  // cookie a web ACL's token inspection reads a request's token out of.
  var TOKEN_COOKIE = "aws-waf-token";
  // The header WAF stamps on a response it served itself for a request a CAPTCHA or a
  // challenge action intercepted.
  var ACTION_HEADER = "x-amzn-waf-action";

  // The token this document holds, or null when it holds none.
  function storedToken() {
    var jar = (scope.document && scope.document.cookie) || "";
    var entries = jar.split(";");
    for (var index = 0; index < entries.length; index++) {
      var entry = entries[index];
      var split = entry.indexOf("=");
      if (split < 0) {
        continue;
      }
      if (entry.slice(0, split).trim() !== TOKEN_COOKIE) {
        continue;
      }
      var value = entry.slice(split + 1).trim();
      if (value.length > 0) {
        return decodeURIComponent(value);
      }
    }
    return null;
  }

  var integration = {
    // Whether this document holds a WAF token at all.
    hasToken: function () {
      return storedToken() !== null;
    },
    // The token this document holds. A document holding none is told so: this integration
    // mints no token, so it hands back no value WAF did not issue.
    getToken: function () {
      var token = storedToken();
      if (token === null) {
        return Promise.reject(new Error("this document holds no " + TOKEN_COOKIE));
      }
      return Promise.resolve(token);
    },
    // A fetch that carries this document's cookies, so the token travels with the request
    // and the web ACL in front of the resource inspects it.
    fetch: function (input, init) {
      var options = {};
      if (init) {
        for (var key in init) {
          if (Object.prototype.hasOwnProperty.call(init, key)) {
            options[key] = init[key];
          }
        }
      }
      options.credentials = "include";
      return scope.fetch(input, options);
    },
    // The action a web ACL took on a response this document already has, or null for a
    // response WAF did not serve itself.
    actionTaken: function (response) {
      var headers = response && response.headers;
      if (!headers || typeof headers.get !== "function") {
        return null;
      }
      return headers.get(ACTION_HEADER);
    }
  };

  scope.AwsWafIntegration = integration;
})(typeof globalThis === "object" ? globalThis : this);
"#;

/// Whether `web_acl` uses the client-application JavaScript integration, which is what
/// decides whether a read of it reports [`application_integration_url`].
///
/// `GetWebACLResponse$ApplicationIntegrationURL` is "the URL to use in SDK integrations
/// with Amazon Web Services managed rule groups … This is only populated if you are
/// using a rule group in your web ACL that integrates with your applications in this
/// way" — so the URL is reported for a web ACL that integrates with the application it
/// protects, and left out for one that does not. Two things make a web ACL one of those:
///
/// * it asks WAF to INJECT the JavaScript SDK into the responses of a protected resource
///   type (`AssociationConfig$ChallengeJavascriptSdkInjection`), which is the integration
///   carried out for the application rather than by it; or
/// * one of its rules runs a managed rule group that integrates with the application —
///   the intelligent-threat-mitigation groups, which acquire their tokens through that
///   SDK ([`ManagedRuleGroupDescriptor::is_advanced_managed_rule_set`]), the group kind
///   the member's own doc names (`AWSManagedRulesATPRuleSet`,
///   `AWSManagedRulesACFPRuleSet`).
///
/// The rule list is walked whole, nestings included ([`nested_statements`]), because a
/// managed rule group reference may sit inside one.
pub fn uses_application_integration(web_acl: &WebACL) -> bool {
    let injects_the_sdk = web_acl.association_config.as_ref().is_some_and(|config| {
        config
            .challenge_javascript_sdk_injection
            .as_ref()
            .is_some_and(|injection| !injection.is_empty())
    });
    if injects_the_sdk {
        return true;
    }
    // A rule group a Firewall Manager policy put in front of or behind this web ACL's
    // own rules runs here too, so a group of that kind integrates with the application
    // just as one of the account's own rules does.
    let managed_for_the_account = web_acl
        .pre_process_firewall_manager_rule_groups
        .iter()
        .chain(web_acl.post_process_firewall_manager_rule_groups.iter())
        .flatten()
        .filter_map(|group| {
            group
                .firewall_manager_statement
                .managed_rule_group_statement
                .as_ref()
        })
        .any(|managed| integrates_with_the_application(&managed.vendor_name, &managed.name));
    if managed_for_the_account {
        return true;
    }
    let mut pending: Vec<&Statement> = web_acl
        .rules
        .iter()
        .flatten()
        .map(|rule| &rule.statement)
        .collect();
    while let Some(statement) = pending.pop() {
        if statement
            .managed_rule_group_statement
            .as_deref()
            .is_some_and(|managed| {
                integrates_with_the_application(&managed.vendor_name, &managed.name)
            })
        {
            return true;
        }
        pending.extend(nested_statements(statement));
    }
    false
}

/// Whether the managed rule group a `(VendorName, Name)` pair names is one that
/// integrates with the protected application: a catalogued group that provides "an
/// advanced set of protections, such as the … rule groups that are used for WAF
/// intelligent threat mitigation"
/// ([`ManagedRuleGroupDescriptor::is_advanced_managed_rule_set`]), which are the groups
/// that acquire their tokens through the client application's SDK. A pair the catalogue
/// holds no group for names nothing that could integrate.
fn integrates_with_the_application(vendor_name: &str, name: &str) -> bool {
    managed_rule_group(vendor_name, name).is_some_and(|group| group.is_advanced_managed_rule_set)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the `ApplicationIntegrationURL` this service publishes is an address of THIS
    /// emulator — the announced base of the endpoint the call reached — followed by the path
    /// that names the account's integration id and ends in `/`, which is the path this
    /// service serves the integration at. So a client that loads the address reaches the
    /// integration, and one that splits the integration id out of it reads the account's own.
    ///
    /// The rows differ along the part a call decides: the endpoint it reached, spanning a
    /// process served on a port, one served on a name, and a request carrying no host at all.
    #[test]
    fn the_published_integration_url_addresses_this_emulator_at_the_served_path() {
        let id = captcha_integration_id();
        for (case, host, served_base) in [
            ("a loopback endpoint with a port", Some("127.0.0.1:9297"), "https://127.0.0.1:9297"),
            ("a named endpoint", Some("waf.test.internal"), "https://127.0.0.1:9297"),
            ("a request carrying no host", None, "https://127.0.0.1:9297"),
        ] {
            let mut request = ::http::Request::builder().uri("/");
            if let Some(host) = host {
                request = request.header("host", host);
            }
            let (parts, ()) = request.body(()).expect("a well-formed request").into_parts();
            let published = application_integration_url(&parts, served_base);
            let expected = format!(
                "{}/{id}/",
                ::service_common::data_plane_addressing::announced_emulator_base(
                    &parts,
                    served_base
                )
            );
            assert_eq!(
                published, expected,
                "case {case:?}: expected the integration published at {expected:?}, got \
                 {published:?}"
            );
            // The two things a client reads the member FOR: an address it can load, and the
            // integration id it splits back out of it.
            assert!(
                published.starts_with("https://") && published.ends_with(&format!("/{id}/")),
                "case {case:?}: the URL must address this emulator at the integration's own \
                 path, got {published:?}"
            );
            // The path the URL carries is the one this service serves the integration at, so
            // the same path fetched from this emulator loads the same documents.
            assert!(
                addressed_integration(&format!("{}jsapi.js", integration_path())).is_some(),
                "case {case:?}: the path the URL carries must be the one this service \
                 serves the integration at, got {published:?}"
            );
        }
    }
}
