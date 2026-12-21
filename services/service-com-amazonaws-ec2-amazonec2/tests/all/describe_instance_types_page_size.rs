// SPDX-License-Identifier: CC0-1.0

//! How `DescribeInstanceTypes` PAGES, driven over the wire the service actually speaks —
//! `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! RULE: a paginated operation whose `MaxResults` carries a modelled range answers at most that
//! range's MAXIMUM in one page, and a request that names no page size is answered the service's
//! default page rather than every remaining item — so a client paginating with no explicit page
//! size reads pages it can size buffers for, and the modelled range means something. The token
//! chain itself is unchanged: a `NextToken` comes back exactly while another item follows the
//! page, and following it reads the rest of the catalogue without repeating or skipping a type.
//!
//! The rows below span that class rather than one recorded request: the page size is the
//! modelled minimum, a middling value, the maximum, and absent, and the MaxResults-less request
//! is made both at the start of the chain and as a continuation of it.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::wire::param;

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The largest page the model permits: `DITMaxResults` carries `range 5..100`
/// (`smithy_query(query="shape",shape="DITMaxResults")`), and the service's default page is
/// that maximum.
const MAX_PAGE: usize = 100;

/// The smallest page the model permits, from the same range.
const MIN_PAGE: usize = 5;

/// One page of instance types: `(the types it reported, the token that follows it)`.
async fn page(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
) -> (Vec<String>, Option<String>) {
    let (status, body) = call(router, REGION, "DescribeInstanceTypes", params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceTypes must be served, got {status}: {body}"
    );
    (elements(&body, "instanceType"), element(&body, "nextToken"))
}

/// RULE: no page exceeds the modelled maximum, and a request naming no page size is answered
/// the default page — at the start of the chain and as a continuation of it.
#[tokio::test]
async fn a_page_never_exceeds_the_modelled_maximum_and_defaults_to_it() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the page size the request names)
    let sizes: [(&str, Option<usize>); 4] = [
        ("the modelled minimum", Some(MIN_PAGE)),
        ("a middling page size", Some(37)),
        ("the modelled maximum", Some(MAX_PAGE)),
        ("no page size at all", None),
    ];

    for (case, size) in sizes {
        let params: Vec<(String, String)> = size
            .map(|size| vec![param("MaxResults", &size.to_string())])
            .unwrap_or_default();
        let (types, token) = page(&router, case, &params).await;
        let wanted = size.unwrap_or(MAX_PAGE);
        assert_eq!(
            types.len(),
            wanted,
            "case {case:?}: expected a page of {wanted}, got {} items",
            types.len()
        );
        assert!(
            types.len() <= MAX_PAGE,
            "case {case:?}: a page must never exceed the modelled maximum of {MAX_PAGE}, got {}",
            types.len()
        );
        assert!(
            token.is_some_and(|token| !token.is_empty()),
            "case {case:?}: a page the catalogue continues past must carry a token"
        );
    }

    // A continuation that names NO page size is answered the default page too — the case a
    // client paginating without an explicit size makes on every call after the first.
    let case = "a continuation naming no page size";
    let (first, token) = page(
        &router,
        case,
        &[param("MaxResults", &MIN_PAGE.to_string())],
    )
    .await;
    let mut walked: BTreeSet<String> = first.iter().cloned().collect();
    let mut token = token.unwrap_or_else(|| panic!("case {case:?}: the first page must continue"));
    // Three more MaxResults-bounded pages, so the continuation below starts well inside the
    // catalogue rather than at its first type.
    for step in 0..3 {
        let (types, next) = page(
            &router,
            case,
            &[
                param("MaxResults", &MIN_PAGE.to_string()),
                param("NextToken", &token),
            ],
        )
        .await;
        assert_eq!(
            types.len(),
            MIN_PAGE,
            "case {case:?}: step {step} must answer a page of {MIN_PAGE}, got {}",
            types.len()
        );
        for instance_type in &types {
            assert!(
                walked.insert(instance_type.clone()),
                "case {case:?}: step {step} repeated the type {instance_type}"
            );
        }
        token = next.unwrap_or_else(|| panic!("case {case:?}: step {step} must continue"));
    }
    let (continued, _next) = page(&router, case, &[param("NextToken", &token)]).await;
    assert_eq!(
        continued.len(),
        MAX_PAGE,
        "case {case:?}: expected the MaxResults-less continuation to return the default page of \
         {MAX_PAGE}, got {}",
        continued.len()
    );
    for instance_type in &continued {
        assert!(
            walked.insert(instance_type.clone()),
            "case {case:?}: the continuation repeated the type {instance_type}"
        );
    }
}

/// RULE: the token chain still covers the catalogue exactly once — following it to the end
/// reads every type the default page itself starts with, in one order, with nothing repeated.
#[tokio::test]
async fn following_the_token_chain_reads_the_catalogue_once() {
    let case = "the whole chain at the default page size";
    let (router, _engine) = super::ec2_query::emulator();

    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // A bound on the walk: the published catalogue is finite, and a chain that does not end
    // inside it is a defect rather than something to loop on forever.
    for step in 0..200 {
        let params: Vec<(String, String)> = token
            .as_deref()
            .map(|token| vec![param("NextToken", token)])
            .unwrap_or_default();
        let (types, next) = page(&router, case, &params).await;
        assert!(
            types.len() <= MAX_PAGE,
            "case {case:?}: step {step} answered {} items, above the modelled maximum of \
             {MAX_PAGE}",
            types.len()
        );
        seen.extend(types);
        match next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    assert!(
        token.is_some(),
        "case {case:?}: the chain must have been walked"
    );
    let unique: BTreeSet<String> = seen.iter().cloned().collect();
    assert_eq!(
        unique.len(),
        seen.len(),
        "case {case:?}: the chain must report each type once, {} of {} were distinct",
        unique.len(),
        seen.len()
    );
    let mut sorted = seen.clone();
    sorted.sort();
    assert_eq!(
        sorted, seen,
        "case {case:?}: the chain must report the catalogue in one stable order"
    );
    assert!(
        seen.len() > MAX_PAGE,
        "case {case:?}: the catalogue must be larger than one page for this rule to mean \
         anything, got {} types",
        seen.len()
    );
}
