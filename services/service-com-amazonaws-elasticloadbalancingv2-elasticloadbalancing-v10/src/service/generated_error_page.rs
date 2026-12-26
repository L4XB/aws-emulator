// SPDX-License-Identifier: CC0-1.0

//! The error page a load balancer GENERATES ITSELF for a request it answered instead of
//! passing the answer of a target on.
//!
//! A load balancer answers a 4xx or a 5xx of its OWN whenever the request reached no target
//! that could answer it — the target groups it would have forwarded to hold no registered
//! target, the target refused the connection or never answered it, the request's framing was
//! refused, the action guarding the one that would have answered did not let it through. Every
//! such answer carries the load balancer's own error page: an HTML document whose title and
//! whose heading are the STATUS and the phrase the load balancer words that status with, sent
//! as `text/html`.
//!
//! That page is what tells a client WHICH END produced a 5xx. An answer carrying it came from
//! the load balancer, and is counted into the `HTTPCode_ELB_5XX_Count` family
//! ([`super::request_metrics`]); an answer carrying a target's own document came from the
//! target, and is counted into `HTTPCode_Target_5XX_Count`. A client — or an operator reading
//! an alarm on those series — attributes the failure by reading the body, so an answer with no
//! body at all leaves the two ends indistinguishable.
//!
//! The page is FIXED text apart from one thing: the status, which appears twice. The phrase
//! beside it is the registered reason phrase of that status, except for the statuses the load
//! balancer's own page words differently ([`OWN_REASON_PHRASES`]).
//!
//! Only the load balancer's OWN answers come from here. An answer a `fixed-response` action
//! renders, one a web ACL returns at the edge and one a target produced carry their own bodies,
//! which are the caller's, WAF's and the target's rather than the load balancer's.

/// The media type the generated page is announced under: the body is an HTML document, which
/// is also what tells a client that the load balancer and not a target answered.
pub(super) const GENERATED_PAGE_MEDIA_TYPE: &str = "text/html";

/// The lowest status that is an ERROR, from HTTP's own classes: 4xx and 5xx are the classes a
/// load balancer generates a page for, and nothing below them is an answer it generates at all.
const FIRST_ERROR_STATUS: u16 = 400;

/// The statuses whose phrase the load balancer's own page words differently from the reason
/// phrase registered for them, which is every other status's phrase here.
///
/// `503` is the status a request that reached no registered target is answered with, and the
/// page naming it `Service Temporarily Unavailable` is what a client attributing a 5xx to the
/// load balancer reads; `504`, the status a connection the load balancer could not establish
/// before its timeout expired earns, is worded by the same page family.
const OWN_REASON_PHRASES: &[(u16, &str)] = &[
    (503, "Service Temporarily Unavailable"),
    (504, "Gateway Time-out"),
];

/// The load balancer's own error page for `status` — `None` for a status that is no error, for
/// which the load balancer generates no page.
#[must_use]
pub(super) fn generated_page(status: u16) -> Option<String> {
    if status < FIRST_ERROR_STATUS {
        return None;
    }
    let headline = match reason_phrase(status) {
        Some(reason) => format!("{status} {reason}"),
        // A status with no phrase at all is headed by its number alone rather than by a phrase
        // invented for it.
        None => status.to_string(),
    };
    Some(format!(
        "<html>\n\
         <head><title>{headline}</title></head>\n\
         <body>\n\
         <center><h1>{headline}</h1></center>\n\
         </body>\n\
         </html>\n"
    ))
}

/// The phrase the load balancer's own page words `status` with: the one it words itself
/// ([`OWN_REASON_PHRASES`]), else the reason phrase registered for that status, and `None` for
/// a status neither names.
fn reason_phrase(status: u16) -> Option<&'static str> {
    if let Some((_, worded)) = OWN_REASON_PHRASES
        .iter()
        .find(|(worded_status, _)| *worded_status == status)
    {
        return Some(worded);
    }
    ::http::StatusCode::from_u16(status)
        .ok()
        .and_then(|status| status.canonical_reason())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every error status the load balancer generates is answered with its own page,
    /// which states that status and the phrase the load balancer words it with twice — in the
    /// title and in the heading — and a status that is no error has no such page.
    ///
    /// The rows differ along what the rule generalises over: the class of the status (4xx and
    /// 5xx), whether the load balancer words it itself or takes the registered phrase, and a
    /// status outside the error classes altogether. The two statuses the page is pinned on by
    /// what a client reads to attribute a 5xx — `503` and `502` — are rows here, and so is a
    /// status no caller of this module answers with (`403`), because the rule is the page and
    /// not the list of callers.
    #[test]
    fn the_generated_page_states_the_status_and_its_phrase() {
        for (case, status, headline) in [
            (
                "a request that reached no registered target",
                503_u16,
                Some("503 Service Temporarily Unavailable"),
            ),
            ("a target that refused the connection", 502, Some("502 Bad Gateway")),
            ("a connection that timed out on the way", 504, Some("504 Gateway Time-out")),
            ("a framing the load balancer refuses", 400, Some("400 Bad Request")),
            ("an action it could not perform", 500, Some("500 Internal Server Error")),
            ("a request it did not authenticate", 401, Some("401 Unauthorized")),
            ("a status of the same class no caller here answers", 403, Some("403 Forbidden")),
            ("a request answered from an action", 200, None),
            ("a redirect to another address", 301, None),
        ] {
            let page = generated_page(status);
            let Some(headline) = headline else {
                assert!(
                    page.is_none(),
                    "case {case:?}: expected no page of the load balancer's own, got {page:?}"
                );
                continue;
            };
            let page =
                page.unwrap_or_else(|| panic!("case {case:?}: expected the page for {status}"));
            assert!(
                page.contains(&format!("<head><title>{headline}</title></head>")),
                "case {case:?}: expected the title to state {headline:?}, got {page:?}"
            );
            assert!(
                page.contains(&format!("<center><h1>{headline}</h1></center>")),
                "case {case:?}: expected the heading to state {headline:?}, got {page:?}"
            );
            assert!(
                page.starts_with("<html>\n") && page.ends_with("</html>\n"),
                "case {case:?}: expected a whole HTML document, got {page:?}"
            );
        }
    }
}
