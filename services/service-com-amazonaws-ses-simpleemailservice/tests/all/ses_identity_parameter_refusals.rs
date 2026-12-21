// SPDX-License-Identifier: CC0-1.0

//! How this surface refuses a parameter it cannot act on, end to end over the wire.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, so each one is a real
//! awsQuery request: form-urlencoded body in, XML out. What is asserted is the RULE
//! Amazon SES follows for a well-formed value it cannot use, over a SET of values
//! rather than one recorded request: the refusal is the `InvalidParameterValue` sender
//! error of this query API — never the framework's own validation class — and its
//! sentence names the member and the value the request supplied.
//!
//! * `ListIdentities.MaxItems` publishes its bounds in its own documentation ("the
//!   maximum number of identities per page. Possible values are 1-1000 inclusive") and
//!   the model carries no `@range`, so a value outside them is refused here: `Value <n>
//!   for parameter MaxItems is invalid. MaxItems must be between 1 and 1000.`, with the
//!   value from the request. Each published bound itself is accepted.
//! * a `Domain` an identity would be recorded under is refused `Invalid domain name
//!   <domain>.` when it names no domain, and `Domain name not specified.` when the
//!   request states none — one reading for both operations that record a domain
//!   identity (`VerifyDomainIdentity` and `VerifyDomainDkim`), and nothing is recorded
//!   by a refused call.

use crate::harness::{call, element, elements, emulator, error_envelope, field};
use smithy_server_runtime::MultiServiceRouter;

/// The refusal a parameter Amazon SES cannot act on carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The identities this account holds, as `ListIdentities` reports them.
async fn identities(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "ListIdentities", &[]).await;
    assert_eq!(
        status, 200,
        "case ListIdentities: expected 200, got {status} with {body}"
    );
    elements(&element(&body, "Identities").unwrap_or_default(), "member")
}

#[tokio::test]
async fn a_page_size_outside_the_published_bounds_is_refused_in_the_services_own_words() {
    let router = emulator();
    // The rows differ along what the rule generalises over: each published bound, one
    // past each of them, the value zero, a negative value and a value far outside the
    // range — the recorded case (1001) is one row.
    //
    // (the MaxItems asked for, whether the page size is accepted)
    let rows: [(i32, bool); 8] = [
        (1, true),
        (2, true),
        (999, true),
        (1000, true),
        (1001, false),
        (0, false),
        (-1, false),
        (100_000, false),
    ];
    for (max_items, accepted) in rows {
        let (status, body) = call(
            &router,
            "ListIdentities",
            &[field("MaxItems", max_items.to_string())],
        )
        .await;
        if accepted {
            assert_eq!(
                status, 200,
                "case MaxItems={max_items}: expected 200, got {status} with {body}"
            );
            continue;
        }
        let (code, message) = error_envelope(&body);
        let expected = format!(
            "Value {max_items} for parameter MaxItems is invalid. MaxItems must be between 1 and \
             1000."
        );
        assert_eq!(
            (status, code.as_deref(), message.as_deref()),
            (400, Some(INVALID_PARAMETER_VALUE), Some(expected.as_str())),
            "case MaxItems={max_items}: expected {expected:?}, got {status} with {body}"
        );
    }
}

#[tokio::test]
async fn a_domain_that_names_no_domain_is_refused_and_nothing_is_recorded() {
    // The rows differ along what the rule generalises over: a value with no label
    // separator, an empty label, a character no label admits, a leading hyphen,
    // whitespace inside, an address rather than a domain, an all-numeric top-level
    // label, and a request stating no domain at all.
    //
    // (the Domain submitted, the sentence it is refused with)
    let rows: [(&str, &str); 9] = [
        ("example", "Invalid domain name example."),
        ("example..com", "Invalid domain name example..com."),
        (
            "bad_name_x!.example.com",
            "Invalid domain name bad_name_x!.example.com.",
        ),
        (
            "-leading.example.com",
            "Invalid domain name -leading.example.com.",
        ),
        ("exam ple.com", "Invalid domain name exam ple.com."),
        (
            "user@example.com",
            "Invalid domain name user@example.com.",
        ),
        ("example.123", "Invalid domain name example.123."),
        (".example.com", "Invalid domain name .example.com."),
        ("", "Domain name not specified."),
    ];
    // One reading for both operations that record a domain identity.
    for action in ["VerifyDomainIdentity", "VerifyDomainDkim"] {
        let router = emulator();
        for (domain, expected) in rows {
            let (status, body) = call(&router, action, &[field("Domain", domain)]).await;
            let (code, message) = error_envelope(&body);
            assert_eq!(
                (status, code.as_deref(), message.as_deref()),
                (400, Some(INVALID_PARAMETER_VALUE), Some(expected)),
                "case {action}({domain:?}): expected {expected:?}, got {status} with {body}"
            );
        }
        assert!(
            identities(&router).await.is_empty(),
            "case {action}: a refused call must record no identity, got {:?}",
            identities(&router).await
        );
    }
}

#[tokio::test]
async fn a_domain_that_names_one_is_recorded_under_the_name_it_states() {
    // The other side of the same rule: the forms that ARE domain names are accepted,
    // and a fully qualified name — the one carrying the root label — names the same
    // domain as the name without it.
    for action in ["VerifyDomainIdentity", "VerifyDomainDkim"] {
        let router = emulator();
        // (the Domain submitted, the identity it is recorded as)
        let rows: [(&str, &str); 5] = [
            ("example.com", "example.com"),
            ("mail.example.com", "mail.example.com"),
            ("a.b.c.example.co.uk", "a.b.c.example.co.uk"),
            ("trailing.example.com.", "trailing.example.com"),
            ("  spaced.example.com  ", "spaced.example.com"),
        ];
        for (domain, recorded) in rows {
            let (status, body) = call(&router, action, &[field("Domain", domain)]).await;
            assert_eq!(
                status, 200,
                "case {action}({domain:?}): expected 200, got {status} with {body}"
            );
            let held = identities(&router).await;
            assert!(
                held.contains(&recorded.to_string()),
                "case {action}({domain:?}): expected {recorded:?} in the identity list, got \
                 {held:?}"
            );
        }
    }
}
