// SPDX-License-Identifier: CC0-1.0

//! The BROWSER-facing endpoints a user pool serves on its DOMAIN: the authorization
//! endpoint, the managed sign-in pages, the sign-out endpoint and the error page.
//!
//! A user pool domain "hosts managed login, an authorization server and web server for
//! authentication in your application" (`CreateUserPoolDomain` in this service's model), so
//! a pool that holds a domain serves the half of OAuth 2.0 a BROWSER drives beside the
//! endpoints a back end calls ([`super::oauth2`]):
//!
//! * **`GET /oauth2/authorize`** — the authorization endpoint (RFC 6749 §3.1). It judges the
//!   app client, the `redirect_uri` and the scopes the request asks for, and then either
//!   issues the grant straight away — for a browser that carries a live session of this
//!   pool's sign-in pages, which is what makes a second visit single sign-on — or redirects
//!   the browser to the pool's own sign-in page, carrying the request's parameters so the
//!   page can complete the request the client made.
//! * **`GET`/`POST /login`** — the managed sign-in page and the credential it is submitted
//!   with. A sign-in that completes establishes the browser's session and redirects to the
//!   app client's callback with the grant the authorization request asked for: a single-use
//!   `code` (RFC 6749 §4.1.2) or, for the implicit flow, the tokens themselves in the
//!   fragment (RFC 6749 §4.2.2).
//! * **`GET /logout`** — the sign-out endpoint. It ends the browser's session and redirects
//!   to exactly the `logout_uri` the app client registered.
//! * **`GET /error`** — the page the authorization endpoint sends a browser to when the
//!   request it was given names no callback the app client registered, which is where the
//!   `error` naming that mismatch is reported.
//!
//! ## Where they are served
//!
//! On THIS emulator's endpoint, at the paths a pool's hosted authorization server answers
//! them at, exactly as its OAuth2 endpoints are ([`super::oauth2`], whose module docs state
//! the rule): on AWS the DOMAIN is the HOST those paths are served on and the path never
//! carries the domain name, so they are served at the root of the one endpoint this
//! emulator is reached on, with the DOMAIN-prefixed paths (`<endpoint>/<domain>/login`)
//! beside them for a client that was handed one of those addresses. WHICH pool's
//! authorization server answers is read from the request the same way: the domain the path
//! or the `Host` carries, else the app client the request names.
//!
//! Every locator these pages hand a browser — the sign-in page the authorization endpoint
//! redirects to, the error page, the form's own action — is rooted at the address the
//! request itself reached, so the address this emulator announces is the address it is
//! reached on.
//!
//! ## What these endpoints write
//!
//! The authorization endpoint and the sign-in page MINT: "the authorization endpoint is used to
//! interact with the resource owner and obtain an authorization grant" (RFC 6749 §3.1), so
//! issuing one is what these endpoints DO — a visit that completes an authorization request
//! records the grant it hands the browser ([`crate::state::AuthorizationCode`]), and a sign-in
//! that completes establishes the browser's session. The sign-out endpoint ends that session,
//! which is what signing out is. Nothing else of the pool is written: judging a request reads
//! the app client's stored configuration and changes none of it, and the error page reads no
//! state at all.
//!
//! ## What a refused request is answered with
//!
//! The authorization endpoint's refusals are OAuth 2.0's own: a request whose `redirect_uri`
//! is not one the app client registered cannot be answered by redirecting to it, so the
//! browser goes to the pool's error page carrying `error=redirect_mismatch`; once the
//! callback IS one the client registered, every other refusal of the request goes BACK to
//! that callback as the `error` of RFC 6749 §4.1.2.1 beside the request's own `state`, which
//! is where a client reads it.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;

/// This service's state, as these pages hold it under the lock.
type State =
    crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState;

/// The path segment the authorization endpoint lives under, and its own last segment:
/// `/oauth2/authorize`.
const OAUTH2_SEGMENT: &str = "oauth2";
/// See [`OAUTH2_SEGMENT`].
const AUTHORIZE_SEGMENT: &str = "authorize";
/// The sign-in page's own path segment.
const LOGIN_SEGMENT: &str = "login";
/// The sign-out endpoint's own path segment, which is the one the pool's discovery document
/// announces as its `end_session_endpoint`.
const LOGOUT_SEGMENT: &str = "logout";
/// The error page's own path segment.
const ERROR_SEGMENT: &str = "error";

/// The parameters an authorization request states (RFC 6749 §4.1.1, §4.2.1) and the proof key
/// it may bind the grant to (RFC 7636 §4.3).
const CLIENT_ID_PARAMETER: &str = "client_id";
/// See [`CLIENT_ID_PARAMETER`].
const REDIRECT_URI_PARAMETER: &str = "redirect_uri";
/// See [`CLIENT_ID_PARAMETER`].
const RESPONSE_TYPE_PARAMETER: &str = "response_type";
/// See [`CLIENT_ID_PARAMETER`].
const STATE_PARAMETER: &str = "state";
/// See [`CLIENT_ID_PARAMETER`].
const SCOPE_PARAMETER: &str = "scope";
/// See [`CLIENT_ID_PARAMETER`].
const CODE_CHALLENGE_PARAMETER: &str = "code_challenge";
/// See [`CLIENT_ID_PARAMETER`].
const CODE_CHALLENGE_METHOD_PARAMETER: &str = "code_challenge_method";
/// The parameter the sign-out endpoint takes the address to return to in: "the URL that you
/// want to redirect your user to after sign-out" must be "one of the URLs in your app
/// client's allowed sign-out URLs" (Amazon Cognito Developer Guide, "Logout endpoint").
const LOGOUT_URI_PARAMETER: &str = "logout_uri";
/// The parameter the error page names the refused request's `error` in.
const ERROR_PARAMETER: &str = "error";
/// The parameter a redirect back to the app client's callback carries the code in.
const CODE_PARAMETER: &str = "code";

/// The two `response_type` values a pool's authorization endpoint serves, each the grant of
/// one `AllowedOAuthFlows` value: "`code` — Issue a code that your application can exchange
/// for user pool tokens" and "`implicit` — Issue the access token, and the ID token when
/// scopes like `openid` and `profile` are requested, directly to your user"
/// (`CreateUserPoolClient.AllowedOAuthFlows` in this service's model).
const CODE_RESPONSE_TYPE: &str = "code";
/// See [`CODE_RESPONSE_TYPE`].
const TOKEN_RESPONSE_TYPE: &str = "token";
/// The `AllowedOAuthFlows` value that permits [`CODE_RESPONSE_TYPE`].
const CODE_FLOW: &str = "code";
/// The `AllowedOAuthFlows` value that permits [`TOKEN_RESPONSE_TYPE`].
const IMPLICIT_FLOW: &str = "implicit";

/// The fields the sign-in page's form is submitted with: the two credentials and the submit
/// button, named as the pool's own sign-in form names them.
const USERNAME_FIELD: &str = "username";
/// See [`USERNAME_FIELD`].
const PASSWORD_FIELD: &str = "password";
/// See [`USERNAME_FIELD`].
const SUBMIT_FIELD: &str = "signInSubmitButton";

/// The cookie a browser carries its session of a pool's sign-in pages in: the session
/// `/login` establishes, `/oauth2/authorize` reads and `/logout` ends.
const SESSION_COOKIE: &str = "cognito";

/// The `error` the authorization endpoint reports for a `redirect_uri` that is not one the
/// app client registered. The value is the one a pool's error page carries for that
/// mismatch, which is what a client reads off the page's query.
const REDIRECT_MISMATCH_ERROR: &str = "redirect_mismatch";
/// RFC 6749 §4.1.2.1: "the request is missing a required parameter ... or is otherwise
/// malformed".
const INVALID_REQUEST_ERROR: &str = "invalid_request";
/// RFC 6749 §4.1.2.1: "the client is not authorized to request an authorization code using
/// this method".
const UNAUTHORIZED_CLIENT_ERROR: &str = "unauthorized_client";
/// RFC 6749 §4.1.2.1: "the authorization server does not support obtaining an authorization
/// code using this method".
const UNSUPPORTED_RESPONSE_TYPE_ERROR: &str = "unsupported_response_type";
/// RFC 6749 §4.1.2.1: "the requested scope is invalid, unknown, or malformed".
const INVALID_SCOPE_ERROR: &str = "invalid_scope";

/// The media type the sign-in and error pages are served in.
const HTML_MEDIA_TYPE: &str = "text/html; charset=UTF-8";

/// The scope separator OAuth 2.0 states a scope list in: "a list of space-delimited,
/// case-sensitive strings" (RFC 6749 §3.3).
const SCOPE_SEPARATOR: char = ' ';

/// Which browser-facing page of a pool's hosted authorization server a request addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    /// `/oauth2/authorize`, and `/<domain>/oauth2/authorize`.
    Authorize,
    /// `/login`, and `/<domain>/login`.
    Login,
    /// `/logout`, and `/<domain>/logout`.
    Logout,
    /// `/error`, and `/<domain>/error`.
    Error,
}

impl Page {
    /// Whether this page answers a request made with `method`: the sign-in page takes the
    /// `POST` its form travels in beside the `GET` that renders it, and the rest are
    /// addresses a browser is redirected to, which it follows with a `GET`.
    fn answers(self, method: &str) -> bool {
        match self {
            Self::Login => {
                method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("POST")
            }
            _ => method.eq_ignore_ascii_case("GET"),
        }
    }
}

/// The page `path` addresses and the DOMAIN it names it under where it names one, by the same
/// reading the OAuth2 endpoints' paths are read with ([`super::oauth2`]): the page's own path,
/// and `/<domain>/<page>` beside it — and nothing else, so a path of any other shape is no
/// page of an authorization server.
fn addressed(path: &str) -> Option<(Option<&str>, Page)> {
    let segments: Vec<&str> = path
        .trim_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    match segments.as_slice() {
        [OAUTH2_SEGMENT, AUTHORIZE_SEGMENT] => Some((None, Page::Authorize)),
        [domain, OAUTH2_SEGMENT, AUTHORIZE_SEGMENT] => Some((Some(domain), Page::Authorize)),
        [page] => page_of(page).map(|page| (None, page)),
        [domain, page] => page_of(page).map(|page| (Some(*domain), page)),
        _ => None,
    }
}

/// The page a single path segment names, or `None` for a segment that names none.
fn page_of(segment: &str) -> Option<Page> {
    match segment {
        LOGIN_SEGMENT => Some(Page::Login),
        LOGOUT_SEGMENT => Some(Page::Logout),
        ERROR_SEGMENT => Some(Page::Error),
        _ => None,
    }
}

/// Whether `parts` addresses one of these pages OF A POOL THIS EMULATOR HOLDS — the request
/// [`answer`] answers.
///
/// Read over the buffered parts, which is what the claiming seam
/// ([`super::EmulatedService::can_handle`]) is handed, by the same rules [`answer`] applies to
/// the request dispatch builds — the path's shape, the method, and the pool the request
/// resolves ([`resolved_pool`]) — so the request this service CLAIMS and the request it
/// ANSWERS cannot drift apart.
///
/// The pool is part of the claim because these pages live at paths a BROWSER addresses rather
/// than at an operation's: a request to `/login` that resolves no pool of this emulator is not
/// this endpoint's, and claiming it would take it from whatever else serves it.
pub fn claims<Eng: Send + Sync + 'static>(engine: &Eng, parts: &::http::request::Parts) -> bool {
    let uri = parts.uri.to_string();
    let Some((domain, page)) = addressed(super::request_path::of(&uri)) else {
        return false;
    };
    if !page.answers(parts.method.as_str()) {
        return false;
    }
    let parameters = super::oauth2::parsed_form(super::request_path::query(&uri).as_bytes());
    let Some(state) = crate::state::service_state(engine) else {
        return false;
    };
    let host = parts
        .headers
        .get("host")
        .and_then(|host| host.to_str().ok());
    let guard = state.lock();
    resolved_pool(
        &guard,
        host,
        domain,
        super::oauth2::field(&parameters, CLIENT_ID_PARAMETER),
    )
    .is_some()
}

/// What this service answers the hosted-UI request `req`, or `None` for a request that
/// addresses none of these pages, addresses one with a method it does not answer, or names a
/// DOMAIN this emulator holds no pool under — each of which keeps whatever answer the caller
/// would otherwise give.
pub fn answer<Eng: Send + Sync + 'static>(engine: &Eng, req: &RtRequest) -> Option<RtResponse> {
    let uri = req.uri().to_string();
    let path = super::request_path::of(&uri);
    let (domain, page) = addressed(path)?;
    if !page.answers(req.method()) {
        return None;
    }
    // A request a BROWSER sent from another site is refused before any of these pages acts on
    // it, by the core's own classification of the headers a browser sets: the sign-in page is
    // submitted with a form `POST`, which a page may send cross-site with no preflight, and
    // the grant it issues is a credential. The rule and the reading are the OAuth2 plane's
    // ([`super::oauth2::cross_site_browser`]), so this plane cannot be a hole in it.
    if let Some(refused) = super::oauth2::cross_site_browser(req) {
        return Some(refused);
    }
    let parameters = super::oauth2::parsed_form(super::request_path::query(&uri).as_bytes());
    let fields = super::oauth2::parsed_form(req.body().bytes().unwrap_or_default());
    // Where every locator these pages hand out is rooted: the address this request reached,
    // under the same path prefix it arrived on.
    let base = served_base(req, domain);
    let state = crate::state::service_state(engine)?;
    let now = ::std::time::SystemTime::now();
    let mut guard = state.lock();
    // The pool whose authorization server answers, resolved before anything else of the
    // request is read, by the reading the OAuth2 endpoints share: the domain the path names,
    // else the one the `Host` carries, else the pool of the app client the request names. A
    // request that resolves none addresses no authorization server of this emulator, so it is
    // not answered here at all and keeps whatever answer the caller would otherwise give —
    // the same question the claim asked ([`claims`]).
    let user_pool_id = resolved_pool(
        &guard,
        req.headers().get("host"),
        domain,
        super::oauth2::field(&parameters, CLIENT_ID_PARAMETER),
    )?;
    Some(match page {
        Page::Authorize => authorize(&mut guard, &base, &user_pool_id, &parameters, req, now),
        Page::Login => login(&mut guard, &base, &user_pool_id, &parameters, &fields, now),
        Page::Logout => logout(&mut guard, &base, &user_pool_id, &parameters, req),
        // The error page states what the request sent here was refused for and reads nothing
        // of the pool it resolved.
        Page::Error => error_page(&parameters),
    })
}

/// The pool whose hosted authorization server answers this request, by the same reading
/// [`super::oauth2`] resolves one with.
fn resolved_pool(
    state: &State,
    host: Option<&str>,
    domain: Option<&str>,
    client_id: Option<&str>,
) -> Option<String> {
    if let Some(domain) = domain {
        return state.domain(domain).map(|stored| stored.user_pool_id.clone());
    }
    let by_host = super::oauth2::domains_of_host(host)
        .into_iter()
        .flatten()
        .find_map(|named| state.domain(named))
        .map(|stored| stored.user_pool_id.clone());
    by_host.or_else(|| {
        state
            .pool_of_client(client_id?)
            .map(|pool| pool.id.clone())
    })
}

/// The origin and path prefix every locator these pages hand a browser is rooted at: the
/// address this request reached — the `Host` it carried, which for a browser is the authority
/// it dialled — carrying the DOMAIN prefix the request arrived under where it arrived under
/// one.
///
/// A request that names no host at all is answered with ROOT-RELATIVE locators, which a
/// browser resolves against the address it dialled — the same address, stated the only way a
/// request that named none allows.
fn served_base(req: &RtRequest, domain: Option<&str>) -> String {
    let prefix = domain
        .map(|domain| format!("/{domain}"))
        .unwrap_or_default();
    let host = req
        .headers()
        .get("host")
        .map(str::trim)
        .filter(|host| !host.is_empty());
    match host {
        Some(host) => format!("https://{host}{prefix}"),
        None => prefix,
    }
}

/// The parameters a request states, in the order it states them: its QUERY (RFC 6749 §3.1) and
/// the sign-in form's own body alike, read by the one reader of that encoding this plane keeps
/// ([`super::oauth2::parsed_form`], with [`super::oauth2::field`] and
/// [`super::oauth2::stated_field`] over the result).
type Stated = [(String, String)];

/// What an authorization request asks for, once it is read off the request.
struct Requested {
    client_id: String,
    redirect_uri: String,
    /// Whether the request STATED that address, which is what the exchange then owes
    /// (RFC 6749 §4.1.3).
    redirect_uri_stated: bool,
    response_type: String,
    state: Option<String>,
    scopes: Vec<String>,
    code_challenge: Option<String>,
    code_challenge_method: String,
}

/// The authorization endpoint's answer, and the sign-in page's once a credential completes the
/// sign-in: the request is judged, and then the grant is either issued or the browser is sent
/// to the sign-in page.
fn authorize(
    state: &mut State,
    base: &str,
    user_pool_id: &str,
    parameters: &Stated,
    req: &RtRequest,
    now: ::std::time::SystemTime,
) -> RtResponse {
    let requested = match judged(state, base, user_pool_id, parameters) {
        Ok(requested) => requested,
        Err(refused) => return *refused,
    };
    // A browser that already holds a live session of THIS pool's sign-in pages has signed in
    // already, so the grant it asked for is issued without asking for the credential again —
    // which is what makes a second visit to this endpoint single sign-on.
    let signed_in = session_of(req)
        .and_then(|id| state.hosted_session(&id, now))
        .filter(|session| session.user_pool_id == user_pool_id)
        .map(|session| session.username.clone());
    match signed_in {
        Some(username) => granted(state, user_pool_id, &requested, &username, now),
        // Nobody is signed in here yet: the browser goes to this pool's own sign-in page,
        // carrying the request's parameters so the page completes the request the client made.
        None => redirect(&format!(
            "{base}/{LOGIN_SEGMENT}?{}",
            authorization_query(&requested)
        )),
    }
}

/// The sign-in page, and the sign-in its form submits.
fn login(
    state: &mut State,
    base: &str,
    user_pool_id: &str,
    parameters: &Stated,
    fields: &Stated,
    now: ::std::time::SystemTime,
) -> RtResponse {
    let requested = match judged(state, base, user_pool_id, parameters) {
        Ok(requested) => requested,
        Err(refused) => return *refused,
    };
    // A submission carries the form's own fields, whether or not a field is filled in: a
    // credential that states an empty password is a credential that was presented, and it is
    // judged rather than silently re-rendered. A `GET` of the page carries none of them.
    let credential = super::oauth2::stated_field(fields, USERNAME_FIELD).map(|username| {
        (
            username.to_string(),
            super::oauth2::stated_field(fields, PASSWORD_FIELD)
                .unwrap_or_default()
                .to_string(),
        )
    });
    // A `GET` of the page, and a submission that carries no credential at all, are both the
    // page itself: the form is rendered for the request to be completed with.
    let Some((username, password)) = credential else {
        return sign_in_page(base, &requested, None);
    };
    match state.hosted_password_sign_in(user_pool_id, &username, &password, now) {
        crate::state::HostedSignIn::Complete(stored_username) => {
            // The sign-in establishes the browser's session, which is what a later visit to
            // the authorization endpoint is signed in by and what `/logout` ends.
            let session = state.start_hosted_session(crate::state::HostedSession {
                user_pool_id: user_pool_id.to_string(),
                username: stored_username.clone(),
                started_at: now,
                expires_at: now + crate::state::HOSTED_SESSION_LIFETIME,
            });
            let mut answered = granted(state, user_pool_id, &requested, &stored_username, now);
            set_session_cookie(&mut answered, &session);
            answered
        }
        crate::state::HostedSignIn::IncorrectCredentials => {
            sign_in_page(base, &requested, Some(INCORRECT_CREDENTIALS_NOTICE))
        }
        crate::state::HostedSignIn::FurtherChallenge => {
            sign_in_page(base, &requested, Some(FURTHER_CHALLENGE_NOTICE))
        }
    }
}

/// The grant an authorized request is answered with, redirected to the app client's callback:
/// a single-use `code` the token endpoint exchanges (RFC 6749 §4.1.2), or the tokens
/// themselves in the fragment for the implicit flow (RFC 6749 §4.2.2).
fn granted(
    state: &mut State,
    user_pool_id: &str,
    requested: &Requested,
    username: &str,
    now: ::std::time::SystemTime,
) -> RtResponse {
    if requested.response_type == TOKEN_RESPONSE_TYPE {
        let Some(result) = state.issue_implicit_grant_tokens(
            user_pool_id,
            &requested.client_id,
            username,
            &requested.scopes,
            now,
        ) else {
            return to_callback(requested, &[(ERROR_PARAMETER, INVALID_REQUEST_ERROR)]);
        };
        // "The authorization server MUST NOT issue a refresh token" for this grant, and the
        // response parameters travel "in the fragment component of the redirection URI"
        // (RFC 6749 §4.2.2).
        let mut fragment = vec![
            ("access_token".to_string(), result.access_token.unwrap_or_default()),
            ("token_type".to_string(), "Bearer".to_string()),
            ("expires_in".to_string(), result.expires_in.to_string()),
        ];
        if let Some(id_token) = result.id_token {
            fragment.push(("id_token".to_string(), id_token));
        }
        if let Some(stated) = &requested.state {
            fragment.push((STATE_PARAMETER.to_string(), stated.clone()));
        }
        let pairs: Vec<(&str, &str)> = fragment
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        return redirect(&format!(
            "{}#{}",
            requested.redirect_uri,
            query_of(&pairs)
        ));
    }
    let code = state.issue_authorization_code(crate::state::AuthorizationCode {
        user_pool_id: user_pool_id.to_string(),
        client_id: requested.client_id.clone(),
        username: username.to_string(),
        redirect_uri: requested.redirect_uri.clone(),
        redirect_uri_stated: requested.redirect_uri_stated,
        scopes: requested.scopes.clone(),
        code_challenge: requested.code_challenge.clone(),
        code_challenge_method: requested.code_challenge_method.clone(),
        issued_at: now,
        expires_at: now + crate::state::AUTHORIZATION_CODE_LIFETIME,
    });
    to_callback(requested, &[(CODE_PARAMETER, &code)])
}

/// The sign-out endpoint: the browser's session is ended and it is redirected to exactly the
/// `logout_uri` the app client registered.
///
/// "Your user's browser is redirected to the `logout_uri` ... the URL must be one of the URLs
/// in your app client's allowed sign-out URLs" (Amazon Cognito Developer Guide, "Logout
/// endpoint"), so an address the client did not register is not redirected to at all: the
/// browser goes to the pool's error page, exactly as an unregistered callback does. A request
/// that names no `logout_uri` ends the session and goes to the pool's sign-in page, which is
/// where a user signs in again.
fn logout(
    state: &mut State,
    base: &str,
    user_pool_id: &str,
    parameters: &Stated,
    req: &RtRequest,
) -> RtResponse {
    let Some(client_id) = super::oauth2::field(parameters, CLIENT_ID_PARAMETER) else {
        return to_error_page(base, INVALID_REQUEST_ERROR, None);
    };
    let Some(client) = state
        .pool(user_pool_id)
        .and_then(|pool| pool.clients.get(client_id))
    else {
        return to_error_page(base, INVALID_REQUEST_ERROR, Some(client_id));
    };
    let registered: Vec<String> = client.logout_urls.clone().unwrap_or_default();
    let requested_logout_uri =
        super::oauth2::field(parameters, LOGOUT_URI_PARAMETER).map(ToString::to_string);
    if let Some(logout_uri) = &requested_logout_uri {
        if !registered.iter().any(|allowed| allowed == logout_uri) {
            return to_error_page(base, REDIRECT_MISMATCH_ERROR, Some(client_id));
        }
    }
    // The session itself, ended: the cookie the browser carries names it, and nothing of this
    // pool's sign-in pages is signed in by it afterwards.
    if let Some(id) = session_of(req) {
        state.end_hosted_session(&id);
    }
    let mut answered = match requested_logout_uri {
        // Redirected to EXACTLY the registered address, with nothing appended to it.
        Some(logout_uri) => redirect(&logout_uri),
        None => match judged(state, base, user_pool_id, parameters) {
            Ok(requested) => redirect(&format!(
                "{base}/{LOGIN_SEGMENT}?{}",
                authorization_query(&requested)
            )),
            Err(refused) => *refused,
        },
    };
    clear_session_cookie(&mut answered);
    answered
}

/// The pool's error page: the page a browser is sent to when its authorization request named
/// no callback the app client registered, naming the `error` it was sent with.
fn error_page(parameters: &Stated) -> RtResponse {
    let reported =
        super::oauth2::field(parameters, ERROR_PARAMETER).unwrap_or(INVALID_REQUEST_ERROR);
    html(
        200,
        &format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
             <title>Sign-in error</title></head>\n<body>\n<h1>Sign-in error</h1>\n\
             <p id=\"error\">{}</p>\n</body>\n</html>\n",
            escaped(reported)
        ),
    )
}

/// The notice the sign-in page carries when the credential it was submitted with names no user
/// that may sign in. It says nothing about whether the name exists, exactly as the API's own
/// answer to the same credential says nothing.
const INCORRECT_CREDENTIALS_NOTICE: &str = "Incorrect username or password.";

/// The notice the sign-in page carries when the credential is proved and the sign-in still
/// owes a challenge these pages do not serve — a new password, or a second factor — so no
/// grant is issued for it.
const FURTHER_CHALLENGE_NOTICE: &str =
    "This sign-in requires a further challenge that these pages do not serve.";

/// The pool's sign-in page: the form the credential is submitted with, carrying the
/// authorization request's own parameters so the submission completes the request the client
/// made, and `notice` where a previous submission was not completed.
fn sign_in_page(base: &str, requested: &Requested, notice: Option<&str>) -> RtResponse {
    let action = format!(
        "{base}/{LOGIN_SEGMENT}?{}",
        authorization_query(requested)
    );
    let notice = notice
        .map(|notice| format!("<p id=\"notice\">{}</p>\n", escaped(notice)))
        .unwrap_or_default();
    html(
        200,
        &format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
             <title>Sign in</title></head>\n<body>\n<h1>Sign in</h1>\n{notice}\
             <form method=\"post\" action=\"{action}\">\n\
             <label for=\"{USERNAME_FIELD}\">Username</label>\n\
             <input id=\"{USERNAME_FIELD}\" name=\"{USERNAME_FIELD}\" type=\"text\" \
             autocomplete=\"username\">\n\
             <label for=\"{PASSWORD_FIELD}\">Password</label>\n\
             <input id=\"{PASSWORD_FIELD}\" name=\"{PASSWORD_FIELD}\" type=\"password\" \
             autocomplete=\"current-password\">\n\
             <input name=\"{SUBMIT_FIELD}\" type=\"submit\" value=\"Sign in\">\n\
             </form>\n</body>\n</html>\n",
            action = escaped(&action)
        ),
    )
}

/// The authorization request `parameters` states, judged against the app client it names, or
/// the answer a request this authorization server does not serve earns.
///
/// The order is OAuth 2.0's own: the app client and the `redirect_uri` FIRST, because a
/// request whose callback the client did not register cannot be answered by redirecting to it
/// — "if the request fails due to a missing, invalid, or mismatching redirection URI ... the
/// authorization server SHOULD inform the resource owner of the error" rather than redirect
/// (RFC 6749 §4.1.2.1) — and then every other refusal of the request, which goes BACK to that
/// callback as an `error` beside the request's `state`.
fn judged(
    state: &State,
    base: &str,
    user_pool_id: &str,
    parameters: &Stated,
) -> Result<Requested, Box<RtResponse>> {
    let Some(client_id) = super::oauth2::field(parameters, CLIENT_ID_PARAMETER) else {
        return Err(Box::new(to_error_page(base, INVALID_REQUEST_ERROR, None)));
    };
    // The app client has to be one of THIS pool's: a client of another pool of the same
    // emulator names no app client of the authorization server this request addressed.
    let Some(client) = state
        .pool(user_pool_id)
        .and_then(|pool| pool.clients.get(client_id))
    else {
        return Err(Box::new(to_error_page(
            base,
            INVALID_REQUEST_ERROR,
            Some(client_id),
        )));
    };
    let registered: Vec<String> = client.callback_urls.clone().unwrap_or_default();
    // "`redirect_uri` ... must be one of the callback URLs of your app client" (Amazon Cognito
    // Developer Guide, "Authorize endpoint"). A request that states none is answered at the
    // callback the app client defaults to, and at its one registered callback where it
    // registered exactly one — a client with several and no default leaves the address
    // undecided, which is the mismatching redirection URI of RFC 6749 §4.1.2.1.
    let stated_redirect_uri = super::oauth2::field(parameters, REDIRECT_URI_PARAMETER);
    let redirect_uri = match stated_redirect_uri {
        Some(stated) => registered
            .iter()
            .find(|allowed| allowed.as_str() == stated)
            .cloned(),
        None => client
            .default_redirect_uri
            .clone()
            .filter(|default| registered.iter().any(|allowed| allowed == default))
            .or_else(|| registered.first().cloned().filter(|_| registered.len() == 1)),
    };
    let Some(redirect_uri) = redirect_uri else {
        return Err(Box::new(to_error_page(
            base,
            REDIRECT_MISMATCH_ERROR,
            Some(client_id),
        )));
    };
    let stated = super::oauth2::field(parameters, STATE_PARAMETER).map(ToString::to_string);
    let to_callback_error = |error: &str| {
        let mut pairs: Vec<(&str, &str)> = vec![(ERROR_PARAMETER, error)];
        if let Some(stated) = stated.as_deref() {
            pairs.push((STATE_PARAMETER, stated));
        }
        Err(Box::new(redirect(&format!(
            "{redirect_uri}?{}",
            query_of(&pairs)
        ))))
    };
    // The app client has to be configured for the hosted authorization server at all —
    // `AllowedOAuthFlowsUserPoolClient` is "set to `true` if the client is allowed to use
    // OAuth 2.0 features" (`CreateUserPoolClient` in this service's model) — and for the FLOW
    // the response type asks for.
    let flows: Vec<String> = client.allowed_oauth_flows.clone().unwrap_or_default();
    let permitted: Vec<String> = client.allowed_oauth_scopes.clone().unwrap_or_default();
    if !client.allowed_oauth_flows_user_pool_client {
        return to_callback_error(UNAUTHORIZED_CLIENT_ERROR);
    }
    // `response_type` is REQUIRED of an authorization request (RFC 6749 §4.1.1, §4.2.1), so a
    // request that states none states no grant to issue: it is the missing required parameter
    // of §4.1.2.1 rather than a grant this server chooses for the client.
    let Some(response_type) = super::oauth2::field(parameters, RESPONSE_TYPE_PARAMETER) else {
        return to_callback_error(INVALID_REQUEST_ERROR);
    };
    let response_type = response_type.to_string();
    let flow = match response_type.as_str() {
        CODE_RESPONSE_TYPE => CODE_FLOW,
        TOKEN_RESPONSE_TYPE => IMPLICIT_FLOW,
        _ => return to_callback_error(UNSUPPORTED_RESPONSE_TYPE_ERROR),
    };
    if !flows.iter().any(|allowed| allowed == flow) {
        return to_callback_error(UNAUTHORIZED_CLIENT_ERROR);
    }
    // The scopes the request asks for have to be ones the app client may authorize — "the
    // allowed OAuth scopes ... that you want to permit your app client to authorize access
    // with" (`CreateUserPoolClient.AllowedOAuthScopes`) — and a request that asks for none is
    // granted the ones the client holds.
    let requested_scopes: Vec<String> = super::oauth2::field(parameters, SCOPE_PARAMETER)
        .unwrap_or_default()
        .split(SCOPE_SEPARATOR)
        .filter(|scope| !scope.is_empty())
        .map(ToString::to_string)
        .collect();
    let scopes = if requested_scopes.is_empty() {
        permitted
    } else {
        if requested_scopes
            .iter()
            .any(|scope| !permitted.iter().any(|allowed| allowed == scope))
        {
            return to_callback_error(INVALID_SCOPE_ERROR);
        }
        requested_scopes
    };
    // The proof key the grant is bound to, where the request binds one: a method this
    // authorization server does not transform under binds nothing, so the request is
    // malformed (RFC 7636 §4.3 states the two).
    let code_challenge =
        super::oauth2::field(parameters, CODE_CHALLENGE_PARAMETER).map(ToString::to_string);
    let code_challenge_method = super::oauth2::field(parameters, CODE_CHALLENGE_METHOD_PARAMETER)
        .unwrap_or(crate::state::PKCE_METHOD_PLAIN)
        .to_string();
    if code_challenge.is_some()
        && code_challenge_method != crate::state::PKCE_METHOD_S256
        && code_challenge_method != crate::state::PKCE_METHOD_PLAIN
    {
        return to_callback_error(INVALID_REQUEST_ERROR);
    }
    Ok(Requested {
        client_id: client_id.to_string(),
        redirect_uri,
        redirect_uri_stated: stated_redirect_uri.is_some(),
        response_type,
        state: stated,
        scopes,
        code_challenge,
        code_challenge_method,
    })
}

/// The authorization request's parameters, as the sign-in page carries them forward: the same
/// request, stated again, so the page completes the request the client made.
fn authorization_query(requested: &Requested) -> String {
    let scope = requested.scopes.join(&SCOPE_SEPARATOR.to_string());
    let mut pairs: Vec<(&str, &str)> = vec![
        (CLIENT_ID_PARAMETER, &requested.client_id),
        (REDIRECT_URI_PARAMETER, &requested.redirect_uri),
        (RESPONSE_TYPE_PARAMETER, &requested.response_type),
    ];
    if !scope.is_empty() {
        pairs.push((SCOPE_PARAMETER, &scope));
    }
    if let Some(stated) = &requested.state {
        pairs.push((STATE_PARAMETER, stated));
    }
    if let Some(challenge) = &requested.code_challenge {
        pairs.push((CODE_CHALLENGE_PARAMETER, challenge));
        pairs.push((
            CODE_CHALLENGE_METHOD_PARAMETER,
            &requested.code_challenge_method,
        ));
    }
    query_of(&pairs)
}

/// A redirect back to the app client's callback carrying `pairs` beside the request's own
/// `state`: "the authorization server ... MUST return the `state` parameter" it was given
/// (RFC 6749 §4.1.2).
fn to_callback(requested: &Requested, pairs: &[(&str, &str)]) -> RtResponse {
    let mut all: Vec<(&str, &str)> = pairs.to_vec();
    if let Some(stated) = &requested.state {
        all.push((STATE_PARAMETER, stated));
    }
    redirect(&format!("{}?{}", requested.redirect_uri, query_of(&all)))
}

/// A redirect to the pool's own error page, carrying the `error` the request earned and the
/// app client it named where it named one.
fn to_error_page(base: &str, error: &str, client_id: Option<&str>) -> RtResponse {
    let mut pairs: Vec<(&str, &str)> = vec![(ERROR_PARAMETER, error)];
    if let Some(client_id) = client_id {
        pairs.push((CLIENT_ID_PARAMETER, client_id));
    }
    redirect(&format!(
        "{base}/{ERROR_SEGMENT}?{}",
        query_of(&pairs)
    ))
}

/// `pairs` as a query string, each name and value percent-encoded as
/// `application/x-www-form-urlencoded` states them.
fn query_of(pairs: &[(&str, &str)]) -> String {
    let mut encoded = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        encoded.append_pair(name, value);
    }
    encoded.finish()
}

/// The session id the browser's cookie carries, where it carries one.
fn session_of(req: &RtRequest) -> Option<String> {
    let header = req.headers().get("cookie")?;
    header.split(';').find_map(|cookie| {
        let (name, value) = cookie.trim().split_once('=')?;
        (name == SESSION_COOKIE && !value.is_empty()).then(|| value.to_string())
    })
}

/// Set the browser's session cookie on `response`.
///
/// `HttpOnly` keeps it out of reach of script, `Secure` keeps it off a plaintext hop, and
/// `SameSite=Lax` keeps a cross-site request from carrying it — the session of a sign-in page
/// is a credential, so it travels with the protections a credential cookie travels with.
fn set_session_cookie(response: &mut RtResponse, session: &str) {
    let seconds = crate::state::HOSTED_SESSION_LIFETIME.as_secs();
    super::oauth2::set_header(
        response,
        "set-cookie",
        &format!(
            "{SESSION_COOKIE}={session}; Path=/; Max-Age={seconds}; HttpOnly; Secure; \
             SameSite=Lax"
        ),
    );
}

/// Clear the browser's session cookie on `response`, which is what ends the session in the
/// browser beside the stored session this endpoint ended.
fn clear_session_cookie(response: &mut RtResponse) {
    super::oauth2::set_header(
        response,
        "set-cookie",
        &format!("{SESSION_COOKIE}=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Lax"),
    );
}

/// A `302` to `location`: the redirect every one of these pages answers a browser with (RFC
/// 6749 §4.1.2 uses exactly this status), carrying no body and nothing cached.
fn redirect(location: &str) -> RtResponse {
    let mut response = RtResponse::new(
        StatusCode::try_from(302).unwrap_or_else(|_| server_fault_status()),
        SdkBody::empty(),
    );
    super::oauth2::set_header(&mut response, "location", location);
    super::oauth2::set_header(&mut response, "cache-control", "no-store");
    super::oauth2::set_header(&mut response, "content-length", "0");
    response
}

/// One HTML page these endpoints serve.
fn html(status: u16, document: &str) -> RtResponse {
    let mut response = RtResponse::new(
        StatusCode::try_from(status).unwrap_or_else(|_| server_fault_status()),
        SdkBody::from(document.to_string()),
    );
    super::oauth2::set_header(&mut response, "content-type", HTML_MEDIA_TYPE);
    // A sign-in page carries the request's own parameters, so nothing in front of it may hold
    // one browser's page for another's.
    super::oauth2::set_header(&mut response, "cache-control", "no-store");
    response
}

/// The status a response whose own status could not be built carries, which the fixed statuses
/// above cannot actually provoke.
fn server_fault_status() -> StatusCode {
    StatusCode::try_from(500).expect("500 is a status")
}

/// `value` with the five characters HTML markup reserves replaced by their references, so a
/// value these pages echo into a document cannot carry markup of its own.
fn escaped(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: the path a request addresses, and the domain and page it names.
    type AddressRow<'r> = (&'r str, &'r str, Option<Option<&'r str>>, Option<Page>);

    /// The pages of a pool's hosted authorization server are addressed at their own paths and
    /// at the domain-prefixed paths beside them, and nothing else is one of them.
    #[test]
    fn only_the_published_paths_name_a_page_of_a_hosted_authorization_server() {
        let rows: [AddressRow<'_>; 11] = [
            (
                "the authorization endpoint",
                "/oauth2/authorize",
                Some(None),
                Some(Page::Authorize),
            ),
            (
                "the authorization endpoint under a domain",
                "/auth-example/oauth2/authorize",
                Some(Some("auth-example")),
                Some(Page::Authorize),
            ),
            ("the sign-in page", "/login", Some(None), Some(Page::Login)),
            (
                "the sign-in page under a domain",
                "/auth-example/login",
                Some(Some("auth-example")),
                Some(Page::Login),
            ),
            ("the sign-out endpoint", "/logout", Some(None), Some(Page::Logout)),
            (
                "the sign-out endpoint under a domain",
                "/auth-example/logout",
                Some(Some("auth-example")),
                Some(Page::Logout),
            ),
            ("the error page", "/error", Some(None), Some(Page::Error)),
            ("the root", "/", None, None),
            ("a token endpoint", "/oauth2/token", None, None),
            (
                "a path below the sign-in page",
                "/auth-example/login/more",
                None,
                None,
            ),
            (
                "a path naming no page of this server",
                "/auth-example/assets/login_logo.png",
                None,
                None,
            ),
        ];
        for (case, path, domain, page) in rows {
            let read = addressed(path);
            let read_domain = read.map(|(domain, _)| domain);
            let read_page = read.map(|(_, page)| page);
            assert_eq!(
                read_domain, domain,
                "case {case:?}: expected the domain {domain:?}, got {read_domain:?}"
            );
            assert_eq!(
                read_page, page,
                "case {case:?}: expected the page {page:?}, got {read_page:?}"
            );
        }
    }

    /// Each page answers the methods its request is made with, and no other.
    #[test]
    fn each_page_answers_the_methods_its_request_is_made_with() {
        let rows: [(&str, Page, &str, bool); 5] = [
            ("a visited authorization endpoint", Page::Authorize, "GET", true),
            ("a posted authorization endpoint", Page::Authorize, "POST", false),
            ("a rendered sign-in page", Page::Login, "GET", true),
            ("a submitted sign-in page", Page::Login, "post", true),
            ("a posted sign-out endpoint", Page::Logout, "POST", false),
        ];
        for (case, page, method, answers) in rows {
            let read = page.answers(method);
            assert_eq!(
                read, answers,
                "case {case:?}: expected answers({method:?}) to be {answers}, got {read}"
            );
        }
    }

    /// A value echoed into a page carries no markup of its own.
    #[test]
    fn a_value_echoed_into_a_page_is_escaped() {
        let escaped = escaped("a&b<script>\"'");
        assert_eq!(
            escaped, "a&amp;b&lt;script&gt;&quot;&#39;",
            "expected every reserved character to be replaced, got {escaped:?}"
        );
    }
}
