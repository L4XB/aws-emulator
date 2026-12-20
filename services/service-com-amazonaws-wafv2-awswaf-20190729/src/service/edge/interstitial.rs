// SPDX-License-Identifier: CC0-1.0

//! The response a `Captcha` or `Challenge` action serves a request it intercepted.
//!
//! Both actions document the whole envelope. `CaptchaAction`: "if the request doesn't
//! include a valid, unexpired token, WAF discontinues the web ACL evaluation of the request
//! and blocks it from going to its intended destination. WAF generates a response that it
//! sends back to the client, which includes the following: the header `x-amzn-waf-action`
//! with a value of `captcha`; the HTTP status code `405 Method Not Allowed`; if the request
//! contains an `Accept` header with a value of `text/html`, the response includes a
//! `CAPTCHA` JavaScript page interstitial." `ChallengeAction` states the same for its own
//! token, status `202` and "a JavaScript page interstitial with a challenge script".
//!
//! So the body is decided by CONTENT NEGOTIATION, and it is the content type that decides
//! whether the client can do anything with it: a browser handed the interstitial as a JSON
//! document renders a raw page and can never acquire the token, which is the whole
//! difference between `Captcha` and `Block`. The interstitial served here is a real page: it
//! loads this account's own client application integration — the CAPTCHA API's entry point
//! for a CAPTCHA interception and the challenge API's for a challenge one
//! (`crate::state::integration_path`), served by
//! [`crate::service::captcha_integration`] at the same authority the request arrived at —
//! so a client that follows it reaches a script this emulator really answers with.

use super::*;

/// The media type the interstitial is served as, which is what decides whether a browser
/// runs it at all.
const HTML_MEDIA_TYPE: &str = "text/html; charset=utf-8";

/// The media range a client asks the interstitial for ("an `Accept` header with a value of
/// `text/html`").
const HTML_MEDIA_RANGE: &str = "text/html";

/// The media ranges that cover [`HTML_MEDIA_RANGE`]: the range itself, the XHTML type a
/// browser asks for beside it, and the two wildcards that accept any type of text and any
/// type at all (RFC 9110: "`*/*` indicates all media types and `type/*` indicates all
/// subtypes of that type").
const HTML_ACCEPTING_RANGES: &[&str] = &[HTML_MEDIA_RANGE, "application/xhtml+xml", "text/*", "*/*"];

/// The entry point of this account's integration a CAPTCHA interstitial loads: the CAPTCHA
/// JavaScript API.
const CAPTCHA_ENTRY_POINT: &str = "jsapi.js";

/// The entry point a challenge interstitial loads: the challenge JavaScript API.
const CHALLENGE_ENTRY_POINT: &str = "challenge.js";

/// Whether `request` asks for HTML, which is what decides whether the interstitial is
/// served to it.
///
/// A request stating no `Accept` header at all asks for nothing, so it is served the
/// envelope without the page: the page is served to a client that said it can render one.
pub(super) fn wants_html(request: &InspectedRequest) -> bool {
    let Some(accept) = request.header("accept") else {
        return false;
    };
    accept.split(',').any(|entry| {
        // A media range carries its own parameters after `;` (`;q=0.9`), which name the
        // client's preference rather than the type.
        let range = entry.split(';').next().unwrap_or(entry).trim();
        HTML_ACCEPTING_RANGES
            .iter()
            .any(|accepting| range.eq_ignore_ascii_case(accepting))
    })
}

/// The response WAF serves for a request `action` intercepted, or `None` for an action that
/// serves no response of its own — and for a client that asked for no HTML, which WAF has no
/// page to hand: such a request is answered out of the action's envelope alone (the status
/// and the [`ACTION_HEADER`]), which the protected resource's own service renders as it
/// words its other refusals.
pub(super) fn served(action: EdgeAction, request: &InspectedRequest) -> Option<EdgeResponse> {
    let status = action.served_status()?;
    let entry_point = match action {
        EdgeAction::Captcha => CAPTCHA_ENTRY_POINT,
        EdgeAction::Challenge => CHALLENGE_ENTRY_POINT,
        EdgeAction::Allow | EdgeAction::Block => return None,
    };
    if !wants_html(request) {
        return None;
    }
    Some(EdgeResponse {
        status,
        content_type: Some(HTML_MEDIA_TYPE.to_string()),
        body: page(entry_point).into_bytes(),
        headers: Vec::new(),
    })
}

/// The interstitial page itself: a document whose script element loads `entry_point` of
/// this account's client application integration.
fn page(entry_point: &str) -> String {
    let script = format!("{}{entry_point}", crate::state::integration_path());
    format!(
        "<!DOCTYPE html>\n\
         <html lang=\"en\">\n\
         <head><meta charset=\"utf-8\"><title>WAF</title>\n\
         <script defer src=\"{script}\"></script>\n\
         </head>\n\
         <body><noscript>JavaScript is required.</noscript></body>\n\
         </html>\n"
    )
}
