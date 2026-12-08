// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a user authorizes one OAuth2 resource-token flow at, and what is served there.
//!
//! The call that INITIATES the flow answers an `authorizationUrl` for a USER to open, together
//! with the `sessionUri` naming the session that authorization belongs to
//! ([`super::ResourceTokenAuthSessions`]). AWS performs that step on the resource credential
//! provider's own authorization server, which this emulator neither owns nor reaches — it makes
//! no outbound connection — so the address it publishes is its OWN: the endpoint the initiating
//! call arrived at, followed by the path below, addressed by the PUSHED authorization request
//! the session stands for and by nothing else (RFC 9126 §4's `request_uri`, which is the shape
//! `RequestUri` spells a session URI in).
//!
//! This module is the other half of that address:
//!
//! * [`resource_oauth2_authorization_url`] mints it, and
//!   [`resource_token_auth_decision_address`] states the address the user's own DECISION is
//!   recorded at — one per decision, so what is recorded is a decision this plane published an
//!   address for and never what a request body claims;
//! * [`resource_token_auth_consent_session`] and [`resource_token_auth_consent_decision`] read
//!   a request back to the session and the decision it addresses, so an address this plane
//!   published resolves to the session behind it;
//! * the four documents below are what is served there: the session's own consent page, the
//!   answer to a decision, a page naming no session at all for an address no live session of
//!   this account stands behind, and one for a request recording no decision of this plane.
//!
//! The address carries no credential of its own — the handed-out address is addressed by the
//! pushed authorization request and by nothing else, which is how AWS words it — so the request
//! a caller sends to it carries that caller's own, and the emulator's front door verifies it
//! before anything here runs, exactly as it verifies a request to a modelled operation of this
//! service (`crate::service::resource_token_auth_consent`). The address's own window is the
//! SESSION's: it stops resolving no later than the session it names stops being confirmable.
//!
//! Nothing here decides a confirmation. Recording the user's authorization is a write on the
//! session registry ([`super::ResourceTokenAuthSessions::user_authorized`]), and
//! `CompleteResourceTokenAuth` is what then confirms the session that authorization belongs to.

use super::ResourceTokenAuthSession;

/// The path this plane serves the user authorization of an OAuth2 resource-token flow at,
/// beneath the `/identities` prefix every credential route of this service is served under
/// (`smithy_query(query="operation", operation="GetResourceOauth2Token")` reports the URI
/// `/identities/oauth2/token`), beside the callback the owning plane publishes for a vendor to
/// redirect to ([`::service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state::OAUTH2_AUTHORIZATION_CALLBACK_PATH`]).
pub const RESOURCE_TOKEN_AUTH_CONSENT_PATH: &str = "/identities/oauth2/authorize";

/// The query field the consent address names its session by: the `request_uri` of the
/// authorization request that was PUSHED for the session (RFC 9126 §4), which is what
/// `RequestUri`'s own pattern spells a session URI as — `urn:ietf:params:oauth:request_uri:…`
/// (`smithy_query(query="shape", shape="RequestUri")`).
pub const RESOURCE_TOKEN_AUTH_REQUEST_URI_FIELD: &str = "request_uri";

/// The query field the user's own decision travels in, on the address
/// [`resource_token_auth_decision_url`] mints for each of the two decisions.
pub const RESOURCE_TOKEN_AUTH_DECISION_FIELD: &str = "decision";

/// The decision of a user who AUTHORIZES the flow, which is what makes its session
/// confirmable.
pub const RESOURCE_TOKEN_AUTH_DECISION_ALLOW: &str = "allow";

/// The decision of a user who authorizes NOTHING, which records no authorization at all.
pub const RESOURCE_TOKEN_AUTH_DECISION_DENY: &str = "deny";

/// What a user did at the address the initiation handed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceTokenAuthDecision {
    /// The user authorized the flow.
    Allow,
    /// The user authorized nothing.
    Deny,
}

impl ResourceTokenAuthDecision {
    /// How the decision is spelled on the address it is recorded at.
    #[must_use]
    pub fn as_field_value(self) -> &'static str {
        match self {
            Self::Allow => RESOURCE_TOKEN_AUTH_DECISION_ALLOW,
            Self::Deny => RESOURCE_TOKEN_AUTH_DECISION_DENY,
        }
    }

    /// The decision `value` spells, and `None` for anything that spells neither — no decision
    /// is read out of a value this plane never published.
    #[must_use]
    pub fn of_field_value(value: &str) -> Option<Self> {
        match value {
            RESOURCE_TOKEN_AUTH_DECISION_ALLOW => Some(Self::Allow),
            RESOURCE_TOKEN_AUTH_DECISION_DENY => Some(Self::Deny),
            _ => None,
        }
    }
}

/// The address a user authorizes one resource-token flow at: the consent page of THIS emulator,
/// addressed by the pushed authorization request the session stands for and by NOTHING else —
/// which is how AWS words the address it hands out for one.
///
/// A URL a user agent opens later has to lead back to this emulator, so the address is composed
/// on the endpoint the emulator is served at
/// ([`::smithy_server_runtime::OperationContext::endpoint`]) rather than on a host AWS answers
/// on. It carries no signature and no expiry of its own: the authorization request it names is
/// the session this plane handed out, so the session's own window is what the address stops
/// resolving with, and the request a caller sends to it carries that caller's own credential —
/// which the emulator's front door verifies before the page is served at all, exactly as it
/// verifies a request to a modelled operation of this service.
///
/// The parameters of that authorization request are NOT on it — the scopes, the recipients and
/// the caller's own parameters belong to the pushed request, which is the session record this
/// plane holds, and a pushed request is addressed by its `request_uri` alone.
#[must_use]
pub fn resource_oauth2_authorization_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    session_uri: &str,
) -> String {
    consent_address(ctx.endpoint().as_str(), session_uri, None)
}

/// The address the DECISION `decision` of the user of the session `session_uri` is recorded at:
/// the same page, naming the decision it records, which the user sends the one write of this
/// plane to.
///
/// Stated by the consent page, so what a user records is a decision this plane published an
/// address for and never anything a request body claims.
#[must_use]
pub fn resource_token_auth_decision_address(
    endpoint: &str,
    session_uri: &str,
    decision: ResourceTokenAuthDecision,
) -> String {
    consent_address(endpoint, session_uri, Some(decision))
}

/// One address of this consent plane: the endpoint the emulator is served at, this plane's
/// path, the session it names and the decision it records (for an address that records one).
///
/// `RequestUri`'s pattern admits `urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+` only, and
/// every one of those characters is one a query field carries as it stands (RFC 3986 §3.4), so
/// the handle needs no escaping to survive the round trip.
fn consent_address(
    endpoint: &str,
    session_uri: &str,
    decision: Option<ResourceTokenAuthDecision>,
) -> String {
    let mut address = format!(
        "{}{RESOURCE_TOKEN_AUTH_CONSENT_PATH}?{RESOURCE_TOKEN_AUTH_REQUEST_URI_FIELD}\
         ={session_uri}",
        endpoint.trim_end_matches('/')
    );
    if let Some(decision) = decision {
        address.push_str(&format!(
            "&{RESOURCE_TOKEN_AUTH_DECISION_FIELD}={}",
            decision.as_field_value()
        ));
    }
    address
}

/// Whether `uri` addresses this plane's consent page, whatever it carries in its query.
///
/// Read off the request TARGET alone, in either the origin form (`/a/b?q`) or the absolute form
/// (`https://host/a/b?q`) a request can spell it in, through the tree's one reader for that
/// ([`::service_common::request_path`]).
#[must_use]
pub fn addresses_resource_token_auth_consent(uri: &str) -> bool {
    ::service_common::request_path(uri).trim_end_matches('/')
        == RESOURCE_TOKEN_AUTH_CONSENT_PATH.trim_end_matches('/')
}

/// The `sessionUri` the request target `uri` names, and `None` for a target naming none.
///
/// The inverse of the minting above: the value is read the way the protocol's own query
/// deserializer reads a bound member, so the session a published address resolves to is the one
/// it was signed for whatever spelling it survived the round trip in.
#[must_use]
pub fn resource_token_auth_consent_session(uri: &str) -> Option<String> {
    let query = ::service_common::request_query(uri)?;
    ::service_common::bound_query_parameter(query, RESOURCE_TOKEN_AUTH_REQUEST_URI_FIELD)
        .filter(|session_uri| !session_uri.is_empty())
}

/// The decision the request target `uri` records, and `None` for a target recording none — one
/// that names no decision at all, and one naming a value this plane never published an address
/// for.
#[must_use]
pub fn resource_token_auth_consent_decision(uri: &str) -> Option<ResourceTokenAuthDecision> {
    let query = ::service_common::request_query(uri)?;
    let named =
        ::service_common::bound_query_parameter(query, RESOURCE_TOKEN_AUTH_DECISION_FIELD)?;
    ResourceTokenAuthDecision::of_field_value(&named)
}

/// The media type everything this consent plane serves is served as: PLAIN TEXT, so nothing of
/// a stored value is interpreted as markup by whatever opened the address.
pub const RESOURCE_TOKEN_AUTH_CONSENT_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// The page a fetch of a session's consent address renders: what the authorization is for, as
/// the registry holds it right now, and the two addresses the user's own decision is recorded
/// at.
///
/// Every value comes from the stored session, so the page cannot disagree with what the flow's
/// own calls report about the same session. It carries no token and no credential of the
/// provider: a session record holds none ([`ResourceTokenAuthSession`]). The two addresses are
/// this plane's own ([`resource_token_auth_decision_address`]), stated so a user who opened the
/// page knows where each decision is recorded.
///
/// A stored name is written into the document QUOTED ([`quoted`]), because the document is
/// line-based and a name is a value a caller chose: `UserIdType` constrains only its length
/// (`smithy_query(query="shape", shape="UserIdType")`), so a value carrying a line break would
/// otherwise state a line of its own.
///
/// A fetch is a READ: opening the page records no authorization, so the page states what the
/// session already is — which for a session whose user has authorized it is that authorization,
/// rather than a second one.
#[must_use]
pub fn resource_token_auth_consent_page(
    session: &ResourceTokenAuthSession,
    allow: &str,
    deny: &str,
) -> String {
    format!(
        "Authorize access to a resource for a user\n\
         \n\
         Workload identity: {workload}\n\
         Resource credential provider: {provider}\n\
         User: {user}\n\
         Authorization session opened at: {opened} (epoch seconds)\n\
         Authorization session open until: {until} (epoch seconds)\n\
         User authorization: {authorized}\n\
         Session confirmed: {confirmed}\n\
         \n\
         Authorize: POST {allow}\n\
         Do not authorize: POST {deny}\n",
        workload = quoted(&session.workload_name),
        provider = quoted(&session.resource_credential_provider_name),
        user = quoted(&session.user_id),
        opened = super::unix_seconds(session.issued_at),
        until = super::unix_seconds(session.expires_at),
        authorized = match session.authorized_at {
            Some(at) => format!("recorded at {} (epoch seconds)", super::unix_seconds(at)),
            None => "not recorded yet".to_string(),
        },
        confirmed = match session.confirmed_at {
            Some(at) => format!("confirmed at {} (epoch seconds)", super::unix_seconds(at)),
            None => "not confirmed yet".to_string(),
        },
    )
}

/// `value` as one line of a document this plane serves: quoted, with the characters that would
/// end or forge a line escaped, which is what Rust's own debug rendering of a string does.
fn quoted(value: &str) -> String {
    format!("{value:?}")
}

/// The answer to a decision the user took: what was recorded, out of the session as it stands
/// after it.
///
/// An authorization states the instant it was recorded at, and a session already authorized
/// states the instant of the FIRST authorization — a user cannot authorize one session twice.
/// A stored name is written into the document QUOTED, for the reason
/// [`resource_token_auth_consent_page`] states.
#[must_use]
pub fn resource_token_auth_decision_page(
    session: &ResourceTokenAuthSession,
    decision: ResourceTokenAuthDecision,
) -> String {
    match decision {
        ResourceTokenAuthDecision::Allow => format!(
            "The user authorized this resource-token flow.\n\
             \n\
             Resource credential provider: {provider}\n\
             User: {user}\n\
             User authorization recorded at: {at} (epoch seconds)\n",
            provider = quoted(&session.resource_credential_provider_name),
            user = quoted(&session.user_id),
            at = session
                .authorized_at
                .map_or_else(String::new, |at| super::unix_seconds(at).to_string()),
        ),
        ResourceTokenAuthDecision::Deny => format!(
            "The user authorized nothing. No user authorization was recorded, so this \
             authorization session stays unconfirmable.\n\
             \n\
             Resource credential provider: {provider}\n\
             User: {user}\n",
            provider = quoted(&session.resource_credential_provider_name),
            user = quoted(&session.user_id),
        ),
    }
}

/// The page every address no live authorization session of this account stands behind renders:
/// one this plane never handed out, one whose window the clock has closed, and one whose
/// session a later flow evicted.
///
/// It names no stored session at all, so a fetch neither reports anything of a session it did
/// not address nor enumerates what this account holds — the same boundary the one fixed
/// sentence of the confirmation gate keeps
/// ([`super::INVALID_OR_EXPIRED_SESSION_MESSAGE`]).
#[must_use]
pub fn resource_token_auth_no_session_page() -> String {
    "No user authorization session is open at this address.\n".to_string()
}

/// The page an address that records no decision this plane published renders: the consent page
/// states the two addresses a decision is recorded at, and nothing else records one.
#[must_use]
pub fn resource_token_auth_no_decision_page() -> String {
    format!(
        "No decision at this address. A user authorization is recorded by posting one of the \
         two addresses the consent page states, whose {RESOURCE_TOKEN_AUTH_DECISION_FIELD} is \
         {RESOURCE_TOKEN_AUTH_DECISION_ALLOW} or {RESOURCE_TOKEN_AUTH_DECISION_DENY}.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    /// One row of the case table below: what it is, the request target it drives, whether that
    /// target addresses this plane, the session it names and the decision it records.
    type AddressedCase = (
        &'static str,
        String,
        bool,
        Option<&'static str>,
        Option<ResourceTokenAuthDecision>,
    );

    /// The instant every case is decided at.
    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    /// One session of this plane, as the initiation records one.
    fn session(authorized: Option<SystemTime>) -> ResourceTokenAuthSession {
        ResourceTokenAuthSession {
            workload_name: "demo.agent".to_string(),
            resource_credential_provider_name: "partner-api".to_string(),
            user_id: "user-1".to_string(),
            issued_at: now(),
            expires_at: now() + super::super::RESOURCE_TOKEN_AUTH_SESSION_TTL,
            authorized_at: authorized,
            confirmed_at: None,
            seq: 1,
        }
    }

    /// RULE: a request target addresses this consent plane by its PATH alone, in either form a
    /// request spells one, and the session and the decision it names are read back off its
    /// query.
    #[test]
    fn a_consent_target_resolves_to_the_session_and_the_decision_it_names() {
        let session_uri = "urn:ietf:params:oauth:request_uri:0123456789abcdef";
        let cases: Vec<AddressedCase> = vec![
            (
                "the origin form, naming a session",
                format!("{RESOURCE_TOKEN_AUTH_CONSENT_PATH}?request_uri={session_uri}"),
                true,
                Some(session_uri),
                None,
            ),
            (
                "the absolute form, naming a session",
                format!(
                    "https://127.0.0.1:9297{RESOURCE_TOKEN_AUTH_CONSENT_PATH}\
                     ?request_uri={session_uri}"
                ),
                true,
                Some(session_uri),
                None,
            ),
            (
                "the session URI percent-encoded, as the signer writes it",
                format!(
                    "{RESOURCE_TOKEN_AUTH_CONSENT_PATH}\
                     ?request_uri=urn%3Aietf%3Aparams%3Aoauth%3Arequest_uri%3A0123456789abcdef"
                ),
                true,
                Some(session_uri),
                None,
            ),
            (
                "an authorizing decision beside the session",
                format!(
                    "{RESOURCE_TOKEN_AUTH_CONSENT_PATH}?request_uri={session_uri}&decision=allow"
                ),
                true,
                Some(session_uri),
                Some(ResourceTokenAuthDecision::Allow),
            ),
            (
                "a declining decision beside the session",
                format!(
                    "{RESOURCE_TOKEN_AUTH_CONSENT_PATH}?decision=deny&request_uri={session_uri}"
                ),
                true,
                Some(session_uri),
                Some(ResourceTokenAuthDecision::Deny),
            ),
            (
                "a decision this plane publishes no address for",
                format!(
                    "{RESOURCE_TOKEN_AUTH_CONSENT_PATH}?request_uri={session_uri}&decision=ALLOW"
                ),
                true,
                Some(session_uri),
                None,
            ),
            (
                "the signature fields beside them",
                format!(
                    "{RESOURCE_TOKEN_AUTH_CONSENT_PATH}?X-Amz-Algorithm=AWS4-HMAC-SHA256\
                     &request_uri={session_uri}&X-Amz-Signature=00"
                ),
                true,
                Some(session_uri),
                None,
            ),
            (
                "the path with a trailing separator",
                format!("{RESOURCE_TOKEN_AUTH_CONSENT_PATH}/?request_uri={session_uri}"),
                true,
                Some(session_uri),
                None,
            ),
            (
                "the consent path carrying no session",
                RESOURCE_TOKEN_AUTH_CONSENT_PATH.to_string(),
                true,
                None,
                None,
            ),
            (
                "an empty session value",
                format!("{RESOURCE_TOKEN_AUTH_CONSENT_PATH}?request_uri="),
                true,
                None,
                None,
            ),
            (
                "the token route of the same plane",
                "/identities/oauth2/token".to_string(),
                false,
                None,
                None,
            ),
            (
                "a path below the consent page",
                format!("{RESOURCE_TOKEN_AUTH_CONSENT_PATH}/decision?request_uri={session_uri}"),
                false,
                Some(session_uri),
                None,
            ),
        ];

        for (case, target, addressed, named, decision) in cases {
            assert_eq!(
                addresses_resource_token_auth_consent(&target),
                addressed,
                "case {case:?}: expected addressed == {addressed}, got {target:?}"
            );
            let read = resource_token_auth_consent_session(&target);
            assert_eq!(
                read.as_deref(),
                named,
                "case {case:?}: expected the session {named:?}, got {read:?}"
            );
            let read = resource_token_auth_consent_decision(&target);
            assert_eq!(
                read, decision,
                "case {case:?}: expected the decision {decision:?}, got {read:?}"
            );
        }
    }

    /// RULE: each of the two decisions has its own spelling on the address it is recorded at,
    /// and a value this plane never published is no decision.
    #[test]
    fn a_decision_round_trips_through_the_value_it_is_published_as() {
        for decision in [
            ResourceTokenAuthDecision::Allow,
            ResourceTokenAuthDecision::Deny,
        ] {
            let spelled = decision.as_field_value();
            assert_eq!(
                ResourceTokenAuthDecision::of_field_value(spelled),
                Some(decision),
                "case {decision:?}: expected {spelled:?} to read back as the same decision"
            );
        }
        for unpublished in ["", "ALLOW", "Deny", "approve", "allow deny"] {
            let read = ResourceTokenAuthDecision::of_field_value(unpublished);
            assert_eq!(
                read, None,
                "case {unpublished:?}: expected no decision, got {read:?}"
            );
        }
    }

    /// RULE: the consent page states the session as the registry holds it and the addresses a
    /// decision is recorded at, and nothing of the provider's own credentials.
    #[test]
    fn the_consent_page_states_the_stored_session() {
        let endpoint = "https://127.0.0.1:9297";
        let session_uri = "urn:ietf:params:oauth:request_uri:0123456789abcdef";
        let address = |decision| {
            resource_token_auth_decision_address(endpoint, session_uri, decision)
        };
        let allow = address(ResourceTokenAuthDecision::Allow);
        let deny = address(ResourceTokenAuthDecision::Deny);
        assert_eq!(
            allow,
            format!(
                "{endpoint}{RESOURCE_TOKEN_AUTH_CONSENT_PATH}?request_uri={session_uri}\
                 &decision=allow"
            ),
            "case \"the address an authorization is recorded at\": expected this plane's own \
             address, got {allow:?}"
        );
        assert!(
            resource_token_auth_consent_decision(&deny) == Some(ResourceTokenAuthDecision::Deny)
                && resource_token_auth_consent_session(&deny).as_deref() == Some(session_uri),
            "case \"the address a declined authorization is recorded at\": expected it to read \
             back as its own session and decision, got {deny:?}"
        );

        let pending = session(None);
        let page = resource_token_auth_consent_page(&pending, &allow, &deny);
        for stated in [
            "demo.agent",
            "partner-api",
            "user-1",
            "not recorded yet",
            allow.as_str(),
            deny.as_str(),
        ] {
            assert!(
                page.contains(stated),
                "case \"a pending session\": expected the page to state {stated:?}, got {page:?}"
            );
        }
        let authorized = session(Some(now() + Duration::from_secs(5)));
        let page = resource_token_auth_consent_page(&authorized, &allow, &deny);
        assert!(
            page.contains("recorded at 1800000005"),
            "case \"an authorized session\": expected the page to state the recorded \
             authorization, got {page:?}"
        );
        let answered = resource_token_auth_decision_page(
            &authorized,
            ResourceTokenAuthDecision::Allow,
        );
        assert!(
            answered.contains("1800000005") && answered.contains("user-1"),
            "case \"the answer to an authorization\": expected the recorded instant, got \
             {answered:?}"
        );
        let declined =
            resource_token_auth_decision_page(&pending, ResourceTokenAuthDecision::Deny);
        assert!(
            declined.contains("authorized nothing"),
            "case \"the answer to a declined authorization\": expected it to record nothing, got \
             {declined:?}"
        );
        assert!(
            !resource_token_auth_no_session_page().contains("user-1"),
            "case \"no session at the address\": expected a page naming no stored session"
        );

        // A stored name is a value a caller chose and `UserIdType` constrains only its length,
        // so a name carrying a line break must not be able to state a line of its own.
        let mut forging = session(None);
        forging.user_id = "u\nAuthorize: POST https://elsewhere.example".to_string();
        let page = resource_token_auth_consent_page(&forging, &allow, &deny);
        let addresses: Vec<&str> = page
            .lines()
            .filter(|line| line.starts_with("Authorize: POST "))
            .collect();
        assert_eq!(
            addresses,
            vec![format!("Authorize: POST {allow}").as_str()],
            "case \"a user id carrying a line break\": expected only this plane's own address to \
             be stated, got {page:?}"
        );
    }
}
