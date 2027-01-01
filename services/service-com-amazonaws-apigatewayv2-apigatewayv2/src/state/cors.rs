// SPDX-License-Identifier: CC0-1.0

//! The CORS configuration an api carries: which apis may carry one at all, and what the
//! values of the lists it holds have to be.
//!
//! A module of its own under [`crate::state`], because the question is one every writer of
//! an api's CORS document asks — `CreateApi` and `UpdateApi` from the modelled `Cors`, and
//! `ImportApi`/`ReimportApi` from the definition's own CORS extension — so the rules and
//! their wording live in one place and cannot differ between them. [`crate::state`]
//! re-exports the entry points, so a handler reaches them the way it reaches the rest of
//! that module.
//!
//! What a configuration is FOR is the answer an api's data plane decorates a cross-origin
//! request with (`crate::service::invoke`): each list it holds becomes an
//! `Access-Control-Allow-…` response header. So a value that could never go into the header
//! it belongs to describes a policy the api could not apply, and the service refuses the
//! write rather than storing it:
//!
//! * `AllowOrigins` carries ORIGINS, whose grammar is the reading beside this one
//!   ([`super::cors_origin`]);
//! * `AllowMethods` carries HTTP METHODS, which is what `Access-Control-Allow-Methods`
//!   lists ([`validate_cors_methods`]), read from the single catalog of the methods this
//!   control plane serves a route for (`crate::ops::import_api::route_methods`) — a method
//!   NAMES one of them whatever case it is written in, and the configuration the api carries
//!   holds the canonical spelling ([`canonical_cors_configuration`]);
//! * either list may carry the wildcard [`CORS_WILDCARD`] instead, "the special value `*`
//!   which allows all" of them;
//! * and a configuration that allows CREDENTIALED requests may carry the wildcard in
//!   `AllowOrigins` (see [`validate_cors_configuration`]).
//!
//! `AllowHeaders` and `ExposeHeaders` carry header NAMES, which the HTTP field-name grammar
//! admits almost any token for, and `MaxAge` is a number the member's own schema bounds —
//! so neither has a value rule of its own here.

use super::*;

/// The entry a CORS list carries to stand for "every value": the wildcard.
pub const CORS_WILDCARD: &str = "*";

/// `Ok(())`, or why an api of this `ProtocolType` cannot carry a CORS configuration at
/// all — the message for the operation's `BadRequestException`.
///
/// `CorsConfiguration` is documented "Supported only for HTTP APIs", so a request that
/// configures one on an api of another protocol asks for a setting that protocol has no
/// behaviour for. API Gateway words THIS member's refusal in the member's own terms,
/// naming the CORS feature and the protocol type that does not support it, rather than
/// with either of the sentences [`validate_protocol_restricted_members`] builds for a
/// restricted member: the refusal a WEBSOCKET create carrying a CORS configuration is
/// answered with is `Cors is not supported for WEBSOCKET protocolType ` — the fixed text
/// `Cors is not supported for `, the protocol type the request asked for, then the fixed
/// text ` protocolType ` down to its trailing space, which API Gateway emits and a client
/// comparing the sentence byte for byte requires. The protocol type is the only variable
/// part, so an api of any future non-HTTP protocol is refused in its own name.
///
/// Shared by every writer of an api's CORS document, so the create and the patch cannot
/// word or gate it differently. `configured` is whether THIS request carries one; a
/// request that carries none asks for nothing.
pub fn validate_cors_protocol(protocol_type: &str, configured: bool) -> Result<(), String> {
    if configured && protocol_type != HTTP_PROTOCOL_TYPE {
        return Err(format!(
            "Cors is not supported for {protocol_type} protocolType "
        ));
    }
    Ok(())
}

/// `Ok(())`, or why this CORS configuration cannot hold together — the message for the
/// operation's `BadRequestException`.
///
/// Three rules, each about a document the api could never apply:
///
/// * every `AllowOrigins` entry is an ORIGIN — the wildcard, or a value carrying the scheme
///   and host an origin names an endpoint by ([`super::cors_origin`]). A value stating
///   neither matches no request's `Origin` and goes into no `Access-Control-Allow-Origin`;
/// * every `AllowMethods` entry is an HTTP method the gateway serves, or the wildcard
///   ([`validate_cors_methods`]): a preflight's `Access-Control-Allow-Methods` lists the
///   methods a route may be called with, and a value that is no method names none of them;
/// * a configuration that allows CREDENTIALED cross-origin requests cannot answer them with
///   the wildcard ORIGIN. A browser rejects a credentialed response whose
///   `Access-Control-Allow-Origin` is `*`, so the pair describes a policy no client could
///   ever use and the service refuses it instead of storing a document that would never work.
///   It is the origin alone: API Gateway serves a credentialed configuration whose
///   `AllowHeaders` or `AllowMethods` carries the wildcard (201, the document reported back),
///   so neither is weighed here.
///
/// What is NOT a rule here is an upper bound on `MaxAge`: see the note on the schema that
/// shape's `maxAge` member is validated against (`crate::ops::types::Cors`).
///
/// Shared by every writer of an api's CORS document, so the requirement cannot differ
/// between the create and a later update; an update checks the MERGED configuration,
/// which is the one the api would carry.
pub fn validate_cors_configuration(cors: &wire::Cors) -> Result<(), String> {
    // The VALUES of each list first: a value that names no origin and one that names no
    // method are malformed whatever the rest of the document says.
    if let Some(origins) = cors.allow_origins.as_ref() {
        cors_origin::validate_cors_origins(origins.iter().map(String::as_str))?;
    }
    if let Some(methods) = cors.allow_methods.as_ref() {
        validate_cors_methods(methods.iter().map(String::as_str))?;
    }
    if cors.allow_credentials != Some(true) {
        return Ok(());
    }
    // The message names the response header the wildcard would go into, which is what
    // the browser rule it states is about: `access-control-allow-origin: *` cannot
    // answer a credentialed request.
    if cors
        .allow_origins
        .as_ref()
        .is_some_and(|values| values.iter().any(|value| value == CORS_WILDCARD))
    {
        return Err(format!(
            "allow-credentials is not supported if 'allow-origin' is {CORS_WILDCARD}"
        ));
    }
    Ok(())
}

/// `Ok(())`, or the sentence a configuration naming a value that is not a method is refused
/// with — the message for the operation's `BadRequestException`.
///
/// The methods a configuration may allow are the ones this control plane serves a route
/// for, read from their single source — the OpenAPI operation keys this service's own import
/// maps to a verb (`crate::ops::import_api::route_methods`) — so the two cannot drift. An
/// entry NAMES one of them whatever case it is written in: an HTTP method is a case-insensitive
/// token to this member, which is why API Gateway answers a configuration spelled in lower case
/// with the canonical upper-case method ([`canonical_cors_configuration`]). The catch-all a
/// route key may name instead of a method is not one of them: it is no HTTP method, so no
/// `Access-Control-Allow-Methods` lists it.
///
/// As with the origins, the FIRST offending entry in the order the request lists them is the
/// one reported.
pub fn validate_cors_methods<'a, I>(methods: I) -> Result<(), String>
where
    I: IntoIterator<Item = &'a str>,
{
    for method in methods {
        if method != CORS_WILDCARD && served_cors_method(method).is_none() {
            return Err(unsupported_method_message(method));
        }
    }
    Ok(())
}

/// The method of the catalog `method` names, whatever case it is written in, or `None` when
/// it names none — the ONE reading of a method entry, so what [`validate_cors_methods`]
/// admits and what [`canonical_cors_configuration`] stores cannot differ.
fn served_cors_method(method: &str) -> Option<&'static str> {
    crate::ops::import_api::route_methods().find(|served| served.eq_ignore_ascii_case(method))
}

/// The configuration an api CARRIES for the one this request describes: the same document,
/// member for member, with every `AllowMethods` entry spelled as the method it names.
///
/// One reading, about what a later reader of the api REPORTS: a method entry is admitted in
/// any case (see [`validate_cors_methods`]) and API Gateway reports the configuration back
/// with the method's own canonical spelling, which is also the spelling a preflight's
/// `Access-Control-Allow-Methods` carries — so the document is canonicalised where it is
/// STORED and every later reader reports one spelling. The wildcard is no method and is left
/// as it came.
///
/// Nothing else about the document changes here, and in particular NO member is materialised.
/// Not one member of the `Cors` shape carries a `@default` or is `@required`
/// (`crate::ops::types::Cors`), so a member the request left unsaid has no modelled value and
/// the resource holds exactly the key set that was configured: a reader of the api —
/// `GetApi`, `GetApis`, the create's and the patch's own answer — echoes back the members the
/// writer supplied and no others, which is what a client diffing the policy it just wrote
/// compares against. Where a reader has to state a policy IN FULL — the `allowCredentials`
/// key of an exported definition's CORS extension (`crate::ops::export_api`) — the value a
/// configuration without the member stands on is supplied by that serializer, and a
/// behaviour that reads the flag reads an absent one as allowing no credentialed request
/// (`crate::service::invoke`).
///
/// Shared by every writer of an api's CORS document, so the create, the patch and an import
/// cannot store the same configuration differently.
#[must_use]
pub fn canonical_cors_configuration(mut cors: wire::Cors) -> wire::Cors {
    if let Some(methods) = cors.allow_methods.as_mut() {
        for method in methods.iter_mut() {
            if let Some(served) = served_cors_method(method) {
                *method = served.to_string();
            }
        }
    }
    cors
}

/// How API Gateway words the refusal of one value that is not a method it serves: the fixed
/// text `Method `, the value the REQUEST sent, and ` is not supported`.
pub fn unsupported_method_message(method: &str) -> String {
    format!("Method {method} is not supported")
}

/// The configuration an api CARRIES once a patch reaches the one it already holds: `patch`
/// member for member, with every member the patch left unsaid taken from `stored`.
///
/// `UpdateApi` is a PATCH (`PATCH /v2/apis/{ApiId}`), and what the patch rule says of an api's
/// members holds of the members of the document it patches: a member the request carries
/// replaces the stored one, and a member it omits leaves the stored value exactly as it was.
/// So widening `AllowOrigins` alone keeps the methods, the headers and the `MaxAge` the api
/// was serving, instead of dropping a policy the caller never asked to change — a client that
/// sends one member is narrowing its request, not clearing the rest of the document.
///
/// Not one member of `Cors` carries a `@default` or is `@required` (`crate::ops::types::Cors`),
/// so "unsaid" is exactly an absent member here, and a patch naming a member with an EMPTY
/// collection states that collection: an empty list is a value, not the absence of one.
/// An api carrying no configuration at all has nothing to keep, so such a patch is the whole
/// document.
#[must_use]
pub fn patched_cors_configuration(stored: Option<wire::Cors>, patch: wire::Cors) -> wire::Cors {
    let Some(stored) = stored else {
        return patch;
    };
    wire::Cors {
        allow_credentials: patch.allow_credentials.or(stored.allow_credentials),
        allow_headers: patch.allow_headers.or(stored.allow_headers),
        allow_methods: patch.allow_methods.or(stored.allow_methods),
        allow_origins: patch.allow_origins.or(stored.allow_origins),
        expose_headers: patch.expose_headers.or(stored.expose_headers),
        max_age: patch.max_age.or(stored.max_age),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_allowed_method_is_the_wildcard_or_a_method_this_gateway_serves() {
        // Every method of the catalog, the wildcard, the case forms a method is written in,
        // and the ways a value stops being one: another verb, the catch-all a route key names
        // (which is no HTTP method), a list written as one value, and the empty value.
        let mut rows: Vec<(&str, bool)> = crate::ops::import_api::route_methods()
            .map(|method| (method, true))
            .collect();
        rows.extend([
            ("*", true),
            ("get", true),
            ("Get", true),
            ("BOGUS", false),
            (crate::ops::import_api::ANY_METHOD, false),
            ("TRACE", false),
            ("CONNECT", false),
            ("GET,POST", false),
            ("", false),
        ]);
        for (method, expected) in rows {
            let validated = validate_cors_methods([method]);
            assert_eq!(
                validated.is_ok(),
                expected,
                "case {method:?}: expected accepted={expected}, got {validated:?}"
            );
            if !expected {
                assert_eq!(
                    validated,
                    Err(format!("Method {method} is not supported")),
                    "case {method:?}: expected the unsupported-method sentence"
                );
            }
        }
    }

    #[test]
    fn the_first_unsupported_method_is_the_one_the_refusal_names() {
        let validated = validate_cors_methods(["GET", "BOGUS", "ALSO-BOGUS"]);
        assert_eq!(
            validated,
            Err("Method BOGUS is not supported".to_string()),
            "expected the first unsupported entry to be named, got {validated:?}"
        );
    }

    /// One document to canonicalise and the `AllowMethods` the api carries afterwards. The
    /// rows vary what the rule generalises over: the CASE each entry is written in, how many
    /// entries the list carries, and the entry that is no method at all.
    #[test]
    fn a_stored_configuration_spells_every_method_it_allows_canonically() {
        let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
            ("one method in lower case", vec!["get"], vec!["GET"]),
            ("one method in mixed case", vec!["pAtCh"], vec!["PATCH"]),
            (
                "a method already canonical",
                vec!["DELETE"],
                vec!["DELETE"],
            ),
            (
                "several entries in several cases, in the order given",
                vec!["post", "Head", "OPTIONS"],
                vec!["POST", "HEAD", "OPTIONS"],
            ),
            ("the wildcard, which is no method", vec!["*"], vec!["*"]),
            ("no entry at all", vec![], vec![]),
        ];
        for (case, written, expected) in rows {
            let cors = wire::Cors {
                allow_methods: Some(written.iter().map(|value| (*value).to_string()).collect()),
                ..wire::Cors::default()
            };
            let stored = canonical_cors_configuration(cors);
            assert_eq!(
                stored.allow_methods.as_deref(),
                Some(
                    expected
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect::<Vec<String>>()
                        .as_slice()
                ),
                "case {case:?}: expected {expected:?}, got {:?}",
                stored.allow_methods
            );
        }
        // A document that configures no methods at all is carried as it came.
        let without = canonical_cors_configuration(wire::Cors::default());
        assert!(
            without.allow_methods.is_none(),
            "case \"no AllowMethods member\": expected the member to stay absent, got {:?}",
            without.allow_methods
        );
    }

    /// RULE: a patch of a stored configuration replaces the members it names and keeps the
    /// members it does not, so a caller that widens one collection keeps the rest of the
    /// policy.
    ///
    /// The rows span what the rule generalises over: which member the patch names, how many it
    /// names, a member it names with a value that is the other's opposite (the credentials
    /// flag), a collection it names as empty (which is a value, not an absence), a patch that
    /// names nothing, and an api that stored no configuration for the patch to keep anything
    /// of.
    #[test]
    fn a_patched_configuration_keeps_every_member_the_patch_does_not_name() {
        let stored = || wire::Cors {
            allow_origins: Some(vec!["https://ok.example.com".to_string()]),
            allow_methods: Some(vec!["PUT".to_string()]),
            allow_headers: Some(vec!["content-type".to_string()]),
            expose_headers: Some(vec!["x-trace".to_string()]),
            allow_credentials: Some(true),
            max_age: Some(-1),
        };

        let widened = patched_cors_configuration(
            Some(stored()),
            wire::Cors {
                allow_origins: Some(vec!["https://ok.example.com".to_string(), "*".to_string()]),
                ..wire::Cors::default()
            },
        );
        assert_eq!(
            (
                widened.allow_origins.as_deref(),
                widened.allow_methods.as_deref(),
                widened.max_age,
                widened.allow_credentials,
            ),
            (
                Some(["https://ok.example.com".to_string(), "*".to_string()].as_slice()),
                Some(["PUT".to_string()].as_slice()),
                Some(-1),
                Some(true),
            ),
            "case \"a patch naming only the origins\": expected the other members kept, got \
             {widened:?}"
        );

        let flagged = patched_cors_configuration(
            Some(stored()),
            wire::Cors {
                allow_credentials: Some(false),
                ..wire::Cors::default()
            },
        );
        assert_eq!(
            (flagged.allow_credentials, flagged.allow_origins.as_deref()),
            (
                Some(false),
                Some(["https://ok.example.com".to_string()].as_slice())
            ),
            "case \"a patch naming only the credentials flag\": expected it replaced and the \
             origins kept, got {flagged:?}"
        );

        let emptied = patched_cors_configuration(
            Some(stored()),
            wire::Cors {
                allow_methods: Some(Vec::new()),
                ..wire::Cors::default()
            },
        );
        assert_eq!(
            (emptied.allow_methods.as_deref(), emptied.max_age),
            (Some([].as_slice()), Some(-1)),
            "case \"a patch naming a collection as empty\": an empty collection is a value, got \
             {emptied:?}"
        );

        let unchanged = patched_cors_configuration(Some(stored()), wire::Cors::default());
        assert_eq!(
            (
                unchanged.allow_origins.as_deref(),
                unchanged.allow_methods.as_deref(),
                unchanged.allow_headers.as_deref(),
                unchanged.expose_headers.as_deref(),
                unchanged.allow_credentials,
                unchanged.max_age,
            ),
            (
                Some(["https://ok.example.com".to_string()].as_slice()),
                Some(["PUT".to_string()].as_slice()),
                Some(["content-type".to_string()].as_slice()),
                Some(["x-trace".to_string()].as_slice()),
                Some(true),
                Some(-1),
            ),
            "case \"a patch naming nothing\": expected the stored document, got {unchanged:?}"
        );

        let first = patched_cors_configuration(
            None,
            wire::Cors {
                allow_origins: Some(vec!["*".to_string()]),
                ..wire::Cors::default()
            },
        );
        assert_eq!(
            (first.allow_origins.as_deref(), first.allow_methods.as_deref()),
            (Some(["*".to_string()].as_slice()), None),
            "case \"an api carrying no configuration\": expected the patch itself, got {first:?}"
        );
    }

    /// The members a stored configuration carries, over the ways a document can be written:
    /// with the credentials flag off, with it on, and without it at all, each beside a
    /// different set of the document's other members — because a stored configuration holds
    /// exactly the members that were configured, whatever else the policy says.
    #[test]
    fn a_stored_configuration_holds_exactly_the_members_the_document_configured() {
        let rows: Vec<(&str, wire::Cors, Option<bool>)> = vec![
            (
                "no member at all",
                wire::Cors::default(),
                // Nothing was configured, so nothing is reported.
                None,
            ),
            (
                "the flag left unsaid beside one allowed origin",
                wire::Cors {
                    allow_origins: Some(vec!["https://example.com".to_string()]),
                    ..wire::Cors::default()
                },
                None,
            ),
            (
                "the flag left unsaid beside every other member",
                wire::Cors {
                    allow_headers: Some(vec!["authorization".to_string()]),
                    allow_methods: Some(vec!["get".to_string()]),
                    allow_origins: Some(vec!["https://example.com".to_string()]),
                    expose_headers: Some(vec!["x-trace".to_string()]),
                    max_age: Some(120),
                    allow_credentials: None,
                },
                None,
            ),
            (
                "the flag written off",
                wire::Cors {
                    allow_credentials: Some(false),
                    allow_origins: Some(vec![CORS_WILDCARD.to_string()]),
                    ..wire::Cors::default()
                },
                Some(false),
            ),
            (
                "the flag written on",
                wire::Cors {
                    allow_credentials: Some(true),
                    allow_origins: Some(vec!["https://example.com".to_string()]),
                    ..wire::Cors::default()
                },
                Some(true),
            ),
            (
                "the flag written on beside nothing else",
                wire::Cors {
                    allow_credentials: Some(true),
                    ..wire::Cors::default()
                },
                Some(true),
            ),
        ];
        for (case, written, expected) in rows {
            let stored = canonical_cors_configuration(written);
            assert_eq!(
                stored.allow_credentials, expected,
                "case {case:?}: expected the stored flag to be {expected:?}, got {:?}",
                stored.allow_credentials
            );
        }

        // And the lists are not materialised either: every member the document never
        // configured stays absent.
        let stored = canonical_cors_configuration(wire::Cors {
            allow_origins: Some(vec!["https://example.com".to_string()]),
            ..wire::Cors::default()
        });
        for (member, value) in [
            ("allowCredentials", stored.allow_credentials.is_none()),
            ("allowHeaders", stored.allow_headers.is_none()),
            ("allowMethods", stored.allow_methods.is_none()),
            ("exposeHeaders", stored.expose_headers.is_none()),
            ("maxAge", stored.max_age.is_none()),
        ] {
            assert!(
                value,
                "case {member:?}: a member the document never configured must stay absent, \
                 got {stored:?}"
            );
        }
    }
}
