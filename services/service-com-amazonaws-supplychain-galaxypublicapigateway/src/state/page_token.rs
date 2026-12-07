// SPDX-License-Identifier: CC0-1.0

//! The ONE envelope every paginated read of this service issues a `nextToken` in, and reads
//! one back through.
//!
//! RULE: a continuation token of this service carries, inside itself, the LIST it is a
//! boundary for, the QUERY it was cut from and the position in that query's order to resume
//! at — nothing else and nothing of the store a caller could address — so a value presented
//! back is honoured only when it carries this listing's stamp, this request's query identity
//! and a resume key of the form the listing pages on. Any other value is refused
//! ([`crate::state::UNISSUED_PAGE_TOKEN_MESSAGE`]) rather than read as a boundary.
//!
//! Each listing differs only in three things: the stamp, the identity fields of its query,
//! and what its resume key is a value of. Those are the arguments below, so the ENVELOPE —
//! the rendering, the stamp check, the field split, the field count and the identity
//! comparison — is computed once here instead of once per listing.
//!
//! The rendering is the stamped payload hex-encoded: one value for a client to hand back,
//! far inside the `@length` every `NextToken` shape of this service declares, carrying no
//! store key a client could address the store with. It is a reversible envelope and not an
//! authenticator: what a presented value has to pass is [`PageTokenEnvelope::resume_key`],
//! where the stamp and the query identity are what let a value this listing did not issue —
//! or one issued for another query — be refused instead of honoured here.

/// What separates the fields of a token's payload.
///
/// Every field any listing of this service puts in a payload is a value whose own modelled
/// form admits no `:` — a hyphenated hex UUID, a resource name of `^[a-z0-9_]+$` or
/// `^[A-Za-z0-9-]+$`, a dotted-lowercase enum value, a decimal position — so the split is
/// exact and a value carrying one more field than the listing wrote is refused rather than
/// read as a shorter payload.
const FIELD_SEPARATOR: char = ':';

/// One listing's page-token envelope: the stamp its tokens carry, and the rendering and the
/// reading of a payload under it.
///
/// The stamp names this service, the token format version and the list the token is a
/// boundary for, so a token stamped for another of this service's listings — or for an
/// earlier format version of this one — names no boundary here.
#[derive(Debug, Clone, Copy)]
pub struct PageTokenEnvelope {
    /// The stamp every payload of this listing begins with.
    stamp: &'static str,
}

impl PageTokenEnvelope {
    /// The envelope of the listing whose tokens carry `stamp`.
    #[must_use]
    pub const fn stamped(stamp: &'static str) -> Self {
        Self { stamp }
    }

    /// The `nextToken` this listing hands back to resume at `resume_key`, for the query
    /// `identity` names: the stamp, then each identity field, then the resume key, hex-encoded.
    ///
    /// `identity` is what makes the token a boundary for THIS query and no other — the values
    /// the caller addressed the listing with (the instance, the parent resource, the filter in
    /// force) — and `resume_key` is the position in the query's own order, which is a value the
    /// caller has already read in a page of it. A listing whose order needs no identity passes
    /// an empty `identity`.
    #[must_use]
    pub fn issue(&self, identity: &[&str], resume_key: &str) -> String {
        let mut payload = String::from(self.stamp);
        for field in identity {
            payload.push_str(field);
            payload.push(FIELD_SEPARATOR);
        }
        payload.push_str(resume_key);
        ::hex::encode(payload.as_bytes())
    }

    /// The resume key `token` names for the query `identity` names, or `None` when `token` is
    /// not one this listing issued for that query — which the caller is told as a
    /// `ValidationException`, never as a silently truncated or restarted page.
    ///
    /// `key_is_modelled` is the form the listing's resume key is a value of: every boundary a
    /// listing pages on is a value of one shape (a resource name, an id, a position), so a
    /// payload carrying anything else is a boundary this service could not have issued for it.
    #[must_use]
    pub fn resume_key(
        &self,
        token: &str,
        identity: &[&str],
        key_is_modelled: impl FnOnce(&str) -> bool,
    ) -> Option<String> {
        self.resume_boundary(token, identity, |key| {
            key_is_modelled(key).then(|| key.to_string())
        })
    }

    /// The boundary `token` names for the query `identity` names, read from the payload's last
    /// field by `boundary_of`, or `None` when `token` is not one this listing issued for that
    /// query: a value that is not the rendering, one carrying another listing's stamp or none,
    /// one whose identity fields are not this query's, one with a field too few or too many,
    /// and one whose last field is no boundary of this listing.
    ///
    /// [`Self::resume_key`] is this with the boundary spelled as the key itself; a listing
    /// whose boundary is a POSITION reads it as the number it is.
    #[must_use]
    pub fn resume_boundary<Boundary>(
        &self,
        token: &str,
        identity: &[&str],
        boundary_of: impl FnOnce(&str) -> Option<Boundary>,
    ) -> Option<Boundary> {
        let decoded = String::from_utf8(::hex::decode(token).ok()?).ok()?;
        let mut fields = decoded.strip_prefix(self.stamp)?.split(FIELD_SEPARATOR);
        for expected in identity {
            if fields.next()? != *expected {
                return None;
            }
        }
        let boundary = fields.next()?;
        if fields.next().is_some() {
            return None;
        }
        boundary_of(boundary)
    }
}
