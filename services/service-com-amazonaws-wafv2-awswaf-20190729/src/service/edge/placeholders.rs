// SPDX-License-Identifier: CC0-1.0

//! The placeholders a custom header value carries, and what WAF substitutes for them when
//! it serves the response.
//!
//! `CustomHTTPHeader$Value` is the value of a header WAF adds to a request it allows
//! (`CustomRequestHandling`) or to the response it serves for one it refused
//! (`CustomResponse`). A value may name something about the REQUEST rather than state a
//! constant, written as `${awswaf:…}`, and what the client receives is the substituted
//! value — never the template text. Three things can be named:
//!
//! * a LABEL NAMESPACE, written as the fully qualified namespace of a label the web ACL's
//!   rules add (`awswaf:<account id>:webacl:<web ACL name>:<namespace>:`), which resolves to
//!   the terminal value of the label the request carries under it: the label
//!   `…:app:tier:gold` seen through the namespace `…:app:tier:` is the value `gold`. This is
//!   how a rule's decision reaches the application — a label-driven router behind the edge
//!   reads the tier out of the header rather than re-deriving it;
//! * the address the request came from;
//! * the id WAF gave the request.
//!
//! A placeholder naming something this request carries nothing for resolves to the empty
//! value, and text that is no placeholder at all travels unchanged.

/// The prefix every placeholder WAF substitutes carries, which is what tells one from text
/// a caller wrote: WAF's own namespace.
const PLACEHOLDER_NAMESPACE: &str = "awswaf:";

/// The placeholder naming the address the request came from, under
/// [`PLACEHOLDER_NAMESPACE`].
const CLIENT_IP_PLACEHOLDERS: &[&str] = &["clientip", "client-ip", "client_ip", "ip"];

/// The placeholder naming the id WAF gave the request, under [`PLACEHOLDER_NAMESPACE`].
const REQUEST_ID_PLACEHOLDERS: &[&str] = &["requestid", "request-id", "request_id"];

/// What the placeholders of ONE request's custom headers resolve against.
#[derive(Debug, Clone, Copy)]
pub(super) struct Resolution<'a> {
    /// The fully qualified labels the request carries, which a label-namespace
    /// placeholder reads its terminal value out of.
    pub labels: &'a [String],
    /// The address the request came from.
    pub client_ip: &'a str,
    /// The id WAF gave the request.
    pub request_id: &'a str,
}

impl Resolution<'_> {
    /// `value` with every placeholder in it substituted.
    pub(super) fn substituted(&self, value: &str) -> String {
        // Nothing to scan for in a value carrying no placeholder, which is almost every
        // configured header.
        if !value.contains("${") {
            return value.to_string();
        }
        let mut out = String::with_capacity(value.len());
        let mut rest = value;
        while let Some(start) = rest.find("${") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else {
                // An unterminated placeholder is not one: the rest is text.
                out.push_str(&rest[start..]);
                return out;
            };
            let named = &after[..end];
            match self.resolved(named) {
                Some(value) => out.push_str(&value),
                // Text WAF names nothing by is text: a value a caller wrote with its own
                // braces is served as written.
                None => out.push_str(&rest[start..start + 2 + end + 1]),
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }

    /// What the placeholder `named` resolves to, or `None` when it names nothing WAF
    /// substitutes.
    fn resolved(&self, named: &str) -> Option<String> {
        let named = named.trim();
        let within = named.strip_prefix(PLACEHOLDER_NAMESPACE)?;
        let token = within.trim_end_matches(':').to_ascii_lowercase();
        if CLIENT_IP_PLACEHOLDERS.contains(&token.as_str()) {
            return Some(self.client_ip.to_string());
        }
        if REQUEST_ID_PLACEHOLDERS.contains(&token.as_str()) {
            return Some(self.request_id.to_string());
        }
        // Everything else names a label NAMESPACE, fully qualified as the labels
        // themselves are, and resolves to the terminal value of the label carried under
        // it — the empty value for a request carrying none, because the placeholder named
        // a namespace this request has no label in.
        let namespace = format!("{}:", named.trim_end_matches(':'));
        Some(
            self.labels
                .iter()
                .find_map(|carried| carried.strip_prefix(&namespace))
                .unwrap_or_default()
                .to_string(),
        )
    }
}
