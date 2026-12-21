// SPDX-License-Identifier: CC0-1.0

//! The PAGINATION slice: the ONE `NextToken` format every paginated listing of this service
//! mints and reads, the sentence an unusable one is refused with, and the ONE walk that cuts
//! a page out of an ordered result set.
//!
//! Every listing here pages the same way — a boundary named by the item the page stopped at,
//! a page size the request may ask for and the service's own ceiling caps, and a token
//! emitted only where a further page exists — so the walk is stated once rather than once per
//! listing. A listing whose result set is a list of NAMES (a version, an id, a resource name)
//! pages through [`name_page`]; a listing that holds records pages them the same way, reading
//! the boundary through [`encode_page_token`] and [`decode_page_token`].
//!
//! Re-exported by [`super`], so a handler names each of these as `crate::state::…` like every
//! other slice.

/// A page boundary as an opaque `NextToken`: the hex of the resource name the page
/// stopped at.
///
/// The token names the item the page stopped at rather than an offset, so resuming lands
/// exactly after it even though the token is opaque to the caller. Stated once here so
/// every paginated listing in this service mints and reads one token format.
pub fn encode_page_token(resource_name: &str) -> String {
    hex::encode(resource_name.as_bytes())
}

/// The resource name a `NextToken` names, or `None` when the token was not minted by
/// [`encode_page_token`].
pub fn decode_page_token(token: &str) -> Option<String> {
    String::from_utf8(hex::decode(token).ok()?).ok()
}

/// What a listing refuses a pagination token it cannot resolve against the current
/// result set with — one this service never issued, and one it issued for a boundary the
/// set no longer holds, are the same refusal and carry the same wording.
///
/// Stated once, beside the token vocabulary above, so every paginated listing of this
/// service refuses in the words SageMaker itself refuses an unusable `NextToken` with,
/// rather than each one describing the token in its own terms.
pub const STALE_PAGE_TOKEN: &str = "Invalid or expired next token";

/// One page of `names` — an ordered result set of names, versions or ids — and the token
/// that resumes after it, `None` for the last page so a paginating client stops.
///
/// The whole result is `None` where `next_token` names no boundary of `names`: a token this
/// service never issued and one issued for a boundary the set no longer holds are the same
/// unusable token, which every paginated listing of this service refuses alike
/// ([`STALE_PAGE_TOKEN`]).
///
/// The page carries `max_results` entries where the request names one and
/// `default_page_size` where it does not — each listing's own documented default, which is
/// why it is a parameter rather than a constant here — bounded in both cases by the service's
/// own ceiling ([`super::MAX_PAGE_SIZE`]), so one call can never serialise a whole result set.
/// Walking the token from the first page therefore reports every entry exactly once, whatever
/// page size the caller asked for.
#[must_use]
pub fn name_page(
    names: &[&str],
    max_results: Option<i32>,
    next_token: Option<&str>,
    default_page_size: i32,
) -> Option<(Vec<String>, Option<String>)> {
    let start = match next_token {
        None => 0,
        Some(token) => {
            let resumed_after = decode_page_token(token)
                .and_then(|named| names.iter().position(|held| *held == named))?;
            resumed_after + 1
        }
    };
    let page_size = max_results
        .unwrap_or(default_page_size)
        .clamp(1, super::MAX_PAGE_SIZE)
        .unsigned_abs() as usize;
    let end = start.saturating_add(page_size).min(names.len());
    let page: Vec<String> = names[start..end]
        .iter()
        .map(|name| (*name).to_string())
        .collect();
    let next_token = match page.last() {
        // A token only where a further page exists, so a paginating client stops.
        Some(last) if end < names.len() => Some(encode_page_token(last)),
        _ => None,
    };
    Some((page, next_token))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The entries one walk pages through, enough of them to exceed the page sizes below.
    const NAMES: [&str; 5] = ["e", "d", "c", "b", "a"];

    /// RULE: a token names the entry the page stopped at and resumes exactly after it, so
    /// walking from the first page reports every entry once and in order, whatever page size
    /// the caller asked for — and the page size is the request's where it names one and the
    /// listing's own default where it does not.
    #[test]
    fn walking_the_token_reports_every_entry_once() {
        // Rows differ along the page size asked for and the default the listing applies: the
        // two defaults this service's listings document (5 and 100, the latter capped by the
        // shared ceiling), with and without a `MaxResults`.
        let cases = [
            ("no MaxResults, a default under the ceiling", None, 2, 2),
            ("no MaxResults, a default over the ceiling", None, 100, NAMES.len()),
            ("MaxResults of one", Some(1), 5, 1),
            ("MaxResults over the ceiling", Some(100), 5, NAMES.len()),
            ("MaxResults under the default", Some(2), 5, 2),
        ];
        for (case, max_results, default_page_size, expected_first_page) in cases {
            let mut seen: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut first_page = None;
            loop {
                let (page, next) = name_page(&NAMES, max_results, token.as_deref(), default_page_size)
                    .unwrap_or_else(|| panic!("case {case:?}: expected a page, got none"));
                first_page.get_or_insert(page.len());
                seen.extend(page);
                match next {
                    None => break,
                    Some(next) => token = Some(next),
                }
            }
            assert_eq!(
                first_page,
                Some(expected_first_page),
                "case {case:?}: expected {expected_first_page} entries on the first page, \
                 got {first_page:?}"
            );
            assert_eq!(
                seen,
                NAMES.map(str::to_string).to_vec(),
                "case {case:?}: expected the whole set in order, got {seen:?}"
            );
        }
    }

    /// RULE: a token that names no boundary of the result set resolves to nothing, so the
    /// listing refuses it rather than answering from an arbitrary position.
    #[test]
    fn a_token_naming_no_boundary_resolves_to_nothing() {
        // Rows differ along the form an unusable token arrives in.
        for (case, token) in [
            ("not hex at all", "not-a-token".to_string()),
            ("hex of an entry the set does not hold", encode_page_token("z")),
            ("hex of an empty name", encode_page_token("")),
        ] {
            assert!(
                name_page(&NAMES, None, Some(&token), 5).is_none(),
                "case {case:?}: expected no page for {token:?}"
            );
        }
        // The last entry IS a boundary: resuming after it is an empty final page, not a
        // refusal.
        let (page, next) = name_page(&NAMES, None, Some(&encode_page_token("a")), 5)
            .expect("the last entry is a boundary of the set");
        assert_eq!(
            (page.as_slice(), next.as_deref()),
            ([].as_slice(), None),
            "case \"resuming after the last entry\": expected an empty final page"
        );
    }
}
