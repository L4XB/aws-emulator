// SPDX-License-Identifier: CC0-1.0

//! RULE: the `NextToken` the CIDR collection listings hand back is an OPAQUE continuation
//! value the service minted — "An opaque pagination token to indicate where the service is to
//! begin enumerating results"
//! (`smithy_query(query="doc",shape="ListCidrLocationsRequest",member="NextToken")`, and the
//! same sentence on `ListCidrBlocksRequest` and `ListCidrCollectionsRequest`) — and not a
//! datum of the collection being paged: nothing of the position is readable in it, a token
//! minted for one listing names no page of another, and a value the service did not mint
//! names no page at all.
//!
//! The other half of the rule is that it still PAGES: a token the listing hands back resumes
//! exactly where the page it came with stopped, so the pages partition the listing.
//!
//! The rows span what the rule generalises over: the three listings that page on such a token
//! (the collections of the account, the locations of one collection, the blocks of one), the
//! data each of them pages over, and the sequence a token belongs to (its own listing, and
//! another collection's listing of the same resource).
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! CIDR suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use crate::cidr_collection_blocks::{change, change_collection, create_collection, PUT};
use crate::hosted_zone_records::{call, router, Reply};

/// The one input error this service's model declares for an input it cannot use.
const INVALID_INPUT: &str = "InvalidInput";

/// The locations this suite seeds each collection with, and one block for each.
const LOCATIONS: &[&str] = &["site-a", "site-b", "site-c"];

/// Seed a collection with [`LOCATIONS`], one block per location, and answer its id.
async fn seeded(router: &MultiServiceRouter, name: &str) -> String {
    let id = create_collection(router, name).await;
    let changes: String = LOCATIONS
        .iter()
        .enumerate()
        .map(|(index, location)| change(location, PUT, &[&format!("10.{index}.0.0/24")]))
        .collect();
    let applied = change_collection(router, &id, None, &changes).await;
    assert_eq!(
        applied.status, 200,
        "seeding {name}: expected 200 from ChangeCidrCollection, got {} with body {}",
        applied.status, applied.body
    );
    id
}

/// One page of a listing: the request's URI without a token, and with one.
struct Paged {
    case: &'static str,
    /// The URI one page is asked for, already carrying `maxresults=1`.
    uri: String,
    /// The element the listing reports each row's identifying value in.
    row_element: &'static str,
}

impl Paged {
    /// The page this listing serves for `token` (`None` for its first page).
    async fn page(&self, router: &MultiServiceRouter, token: Option<&str>) -> Reply {
        let uri = match token {
            Some(token) => format!("{}&nexttoken={token}", self.uri),
            None => self.uri.clone(),
        };
        call(router, "GET", &uri, "").await
    }

    /// The rows one reply reports, in the order it reports them.
    fn rows(&self, reply: &Reply) -> Vec<String> {
        reply
            .all(self.row_element)
            .into_iter()
            .map(str::to_string)
            .collect()
    }
}

#[tokio::test]
async fn the_token_a_cidr_listing_mints_is_opaque_and_still_pages() {
    let router = router();
    let id = seeded(&router, "opaque-tokens").await;
    let other = seeded(&router, "opaque-tokens-other").await;

    let listings = [
        Paged {
            case: "the CIDR collections of the account",
            uri: "/2013-04-01/cidrcollection?maxresults=1".to_string(),
            row_element: "Id",
        },
        Paged {
            case: "the locations of one CIDR collection",
            uri: format!("/2013-04-01/cidrcollection/{id}?maxresults=1"),
            row_element: "LocationName",
        },
        Paged {
            case: "the CIDR blocks of one collection",
            uri: format!("/2013-04-01/cidrcollection/{id}/cidrblocks?maxresults=1"),
            row_element: "CidrBlock",
        },
    ];

    for listing in &listings {
        let case = listing.case;
        let first = listing.page(&router, None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            first.status, first.body
        );
        let served = listing.rows(&first);
        let token = first
            .first("NextToken")
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a bounded page must carry a NextToken; body {}",
                    first.body
                )
            })
            .to_string();

        // OPAQUE: no value of the data being paged is readable in the token, and the token
        // is spelled in characters a caller hands back verbatim.
        for row in &served {
            assert!(
                !token.contains(row.as_str()),
                "case {case:?}: the token {token:?} must not carry the {} it pages past ({row})",
                listing.row_element
            );
        }
        for row in LOCATIONS {
            assert!(
                !token.contains(row),
                "case {case:?}: the token {token:?} must not carry a location name"
            );
        }
        assert!(
            token
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "+/=".contains(character)),
            "case {case:?}: expected a token spelled in one canonical rendering, got {token:?}"
        );

        // AND IT PAGES: the token resumes exactly where the page it came with stopped, so
        // the walk covers the listing once, in order.
        let mut walked = served.clone();
        let mut next = Some(token.clone());
        let mut pages = 1;
        while let Some(resume) = next {
            let page = listing.page(&router, Some(&resume)).await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: expected 200 from a resumed page, got {} with body {}",
                page.status, page.body
            );
            walked.extend(listing.rows(&page));
            pages += 1;
            assert!(
                pages <= 16,
                "case {case:?}: paging did not terminate after {pages} pages"
            );
            next = page.first("NextToken").map(str::to_string);
        }
        // The whole listing, served in the one page a request naming no `maxresults` is
        // served: the pages must partition exactly that.
        let unpaged = call(
            &router,
            "GET",
            listing
                .uri
                .strip_suffix("&maxresults=1")
                .or_else(|| listing.uri.strip_suffix("?maxresults=1"))
                .unwrap_or(&listing.uri),
            "",
        )
        .await;
        let whole = listing.rows(&unpaged);
        assert_eq!(
            walked, whole,
            "case {case:?}: the pages must partition the listing {whole:?}"
        );
        assert!(
            walked.len() > 1,
            "case {case:?}: this listing must page over more than one row, got {walked:?}"
        );
    }

    // A token of ANOTHER collection's listing of the same resource names no page of this
    // one, and neither does a value the service never minted: each is refused by the error
    // code alone.
    let mine = format!("/2013-04-01/cidrcollection/{id}?maxresults=1");
    let theirs = format!("/2013-04-01/cidrcollection/{other}?maxresults=1");
    let foreign = call(&router, "GET", &theirs, "")
        .await
        .first("NextToken")
        .expect("the other collection's bounded page carries a token")
        .to_string();
    for (case, token) in [
        ("a token minted for another collection's listing", foreign),
        ("a value the service never minted", "not-a-token".to_string()),
    ] {
        let refused = call(&router, "GET", &format!("{mine}&nexttoken={token}"), "").await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, INVALID_INPUT),
            "case {case:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
            refused.status,
            refused.body
        );
        assert!(
            refused.first("LocationName").is_none(),
            "case {case:?}: a refused listing must report no location; body {}",
            refused.body
        );
    }
}
