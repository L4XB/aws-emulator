// SPDX-License-Identifier: CC0-1.0

//! Which domain SPECIFICATIONS a DNS Firewall domain list takes, over every
//! write path that stores one.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! shared [`super::harness`], so what is asserted is the HTTP behaviour and not
//! a handler called directly.
//!
//! The rule under test, as `UpdateFirewallDomains$Domains` states it
//! (`smithy_query(query="doc",shape="UpdateFirewallDomainsRequest",member="Domains")`):
//! "It can optionally start with `*` (asterisk). With the exception of the
//! optional starting asterisk, it must only contain the following characters:
//! `A-Z`, `a-z`, `0-9`, `-` (hyphen). It must be from 1-255 characters in
//! length." The asterisk is therefore a PREFIX over a possibly-empty remainder:
//! a specification consisting of nothing but that optional starting asterisk is
//! itself a specification — the whole-namespace wildcard a domain list expresses
//! "every domain" with — and is stored like any other, while a name that is
//! neither the asterisk nor a non-empty DNS name of the documented characters is
//! refused. The modelled length (`FirewallDomainName`, @length 1..255, no
//! @pattern) is the only bound on how long one may be.

use serde_json::json;
use service_com_amazonaws_route53resolver_route53resolver::state::firewall_domain_canonical;
use smithy_server_runtime::MultiServiceRouter;

use super::firewall_domain_imports::{
    emulator_with_object_storage, hold_object, list_domains, read_list, seed_list, settle, BUCKET,
};
use super::harness::{call, emulator, error_type, ok, string_member, REGION};

/// One row: how the request writes the specification, and whether it is one at
/// all.
struct DomainCase {
    case: &'static str,
    domain: String,
    /// Whether the write path must STORE the domain (`true`) or refuse the
    /// request as invalid (`false`).
    stored: bool,
}

fn row(case: &'static str, domain: impl Into<String>, stored: bool) -> DomainCase {
    DomainCase {
        case,
        domain: domain.into(),
        stored,
    }
}

/// A DNS label at the 63 octets RFC 1035 §2.3.4 allows, which `FirewallDomainName`'s
/// own length leaves room for several of.
fn label(octets: usize) -> String {
    "a".repeat(octets)
}

/// A name of exactly `characters` characters, written as dot-separated labels of
/// at most 63 octets each.
fn name_of(characters: usize) -> String {
    let mut name = String::new();
    while name.len() < characters {
        if !name.is_empty() {
            name.push('.');
        }
        let remaining = characters - name.len();
        name.push_str(&label(remaining.min(63)));
    }
    name
}

/// Every way a domain specification can be written, spanning what the rule
/// generalises over: whether the optional asterisk is there, what (if anything)
/// follows it, which characters the remainder carries, how long a label and a
/// whole name are — at each bound the model publishes and one past it — and
/// where in the name a character that is not a documented one sits.
fn domain_cases() -> Vec<DomainCase> {
    vec![
        // The asterisk ALONE, bare and rooted: nothing but the optional
        // starting asterisk, one character of the 1..255 the model admits.
        row("the bare asterisk", "*", true),
        row("the asterisk rooted", "*.", true),
        // The asterisk over a remainder, in each spelling of the remainder.
        row("the asterisk over one label", "*.example", true),
        row("the asterisk over a name", "*.ads.example.test", true),
        row("the asterisk over a rooted name", "*.ads.example.test.", true),
        // No asterisk at all: a plain name of the documented characters.
        row("one label", "localhost", true),
        row("letters, digits and a hyphen", "a-9.example-1.test", true),
        // The underscore of an underscored service name (RFC 8552 §1), which
        // this service's own domain-file suite also writes.
        row("an underscored label", "_dmarc.example.test", true),
        // The length bounds the model publishes (@length 1..255) and one past
        // the upper one, which no specification may cross — and, inside that
        // length, the longest name a list can hold: every entry is stored
        // ROOTED, so a 255-character specification names no domain once the root
        // label is added to it.
        row("a name at the shortest length", "a", true),
        row("a label at 63 octets", label(63), true),
        row("the longest name a rooted entry leaves room for", name_of(254), true),
        row("a name at the modelled length", name_of(255), false),
        row(
            "a name one past the modelled length",
            format!("{}.{}", name_of(251), label(4)),
            false,
        ),
        row("a label one octet past 63", format!("{}.test", label(64)), false),
        // Not a specification: no asterisk and no label either, an asterisk
        // somewhere other than the start, an empty label, and characters the
        // doc's set does not carry.
        row("the root label alone", ".", false),
        row("the empty remainder of no asterisk", "", false),
        row("an asterisk inside a label", "exam*ple.test", false),
        row("an asterisk at the end", "example.test*", false),
        row("two asterisks", "**.example.test", false),
        row("an empty label", "example..test", false),
        row("a space", "exam ple.test", false),
        row("a character outside the set", "exam!ple.test", false),
    ]
}

/// `UpdateFirewallDomains` stores exactly the specifications the rule admits,
/// each read back through `ListFirewallDomains` and counted through
/// `GetFirewallDomainList`, and refuses the ones it does not with
/// `ValidationException`.
#[tokio::test]
async fn one_update_takes_every_domain_specification_the_rule_admits() {
    let router = emulator();
    for (index, DomainCase { case, domain, stored }) in domain_cases().into_iter().enumerate() {
        let id = seed_list(&router, &format!("spec-{index}")).await;
        let (status, body) = call(
            &router,
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": id,
                "Operation": "ADD",
                "Domains": [domain],
            }),
        )
        .await;

        if !stored {
            assert_eq!(
                status, 400,
                "case {case:?}: {domain:?} is no domain specification, so the update must answer \
                 HTTP 400, got {status} with {body}"
            );
            assert!(
                error_type(&body).contains("ValidationException"),
                "case {case:?}: {domain:?} must be refused with ValidationException, got {body}"
            );
            // A refused update stores nothing: the list is left as the create
            // made it.
            let domains = list_domains(&router, &id).await;
            assert!(
                domains.is_empty(),
                "case {case:?}: a refused update must store nothing, got {domains:?}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: {domain:?} satisfies every stated requirement, so the update must \
             answer HTTP 200, got {status} with {body}"
        );
        let expected = firewall_domain_canonical(&domain);
        let domains = list_domains(&router, &id).await;
        assert_eq!(
            domains,
            vec![expected.clone()],
            "case {case:?}: the list must hold {expected:?}, got {domains:?}"
        );
        let read = read_list(&router, &id).await;
        assert_eq!(
            read.get("DomainCount"),
            Some(&json!(1)),
            "case {case:?}: DomainCount counts the stored domain, got {read}"
        );
    }
}

/// The wildcard is a domain of a list like any other: it is added beside named
/// domains, removed by name, and replaced away, and the list holds it once
/// however many spellings of it one request carries.
#[tokio::test]
async fn the_wildcard_is_one_domain_of_the_set_like_any_other() {
    let router = emulator();
    let id = seed_list(&router, "wildcard-set").await;

    let case = "ADD the wildcard twice over, beside a named domain";
    assert_update(&router, &id, "ADD", &["*", "*.", "blocked.example.test"], case).await;
    let expected = vec![
        firewall_domain_canonical("*"),
        firewall_domain_canonical("blocked.example.test"),
    ];
    let domains = list_domains(&router, &id).await;
    assert_eq!(
        domains, expected,
        "case {case:?}: two spellings of the wildcard are one domain, got {domains:?}"
    );

    let case = "REMOVE the wildcard in the other spelling";
    assert_update(&router, &id, "REMOVE", &["*."], case).await;
    let domains = list_domains(&router, &id).await;
    assert_eq!(
        domains,
        vec![firewall_domain_canonical("blocked.example.test")],
        "case {case:?}: the wildcard is removed by either spelling, got {domains:?}"
    );

    let case = "REPLACE with the wildcard";
    assert_update(&router, &id, "REPLACE", &["*"], case).await;
    let domains = list_domains(&router, &id).await;
    assert_eq!(
        domains,
        vec![firewall_domain_canonical("*")],
        "case {case:?}: the list is exactly the requested wildcard, got {domains:?}"
    );
}

/// Apply one set operation that must be served.
async fn assert_update(
    router: &MultiServiceRouter,
    id: &str,
    operation: &str,
    domains: &[&str],
    case: &str,
) {
    let (status, body) = call(
        router,
        "UpdateFirewallDomains",
        json!({
            "FirewallDomainListId": id,
            "Operation": operation,
            "Domains": domains,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} of {domains:?} must answer HTTP 200, got {status} with {body}"
    );
}

/// The import path reads the same specifications: a domain file whose lines
/// carry the wildcard is a file of domains, and the list it is imported into
/// holds them.
#[tokio::test]
async fn an_imported_file_takes_the_wildcard_too() {
    let (router, engine) = emulator_with_object_storage();
    let key = "wildcard.txt";
    hold_object(
        &engine,
        key,
        b"*\n*.ads.example.test\nblocked.example.test\n".to_vec(),
    );
    let id = seed_list(&router, "imported-wildcard").await;

    let answered = ok(
        &router,
        "ImportFirewallDomains",
        json!({
            "FirewallDomainListId": id,
            "Operation": "REPLACE",
            "DomainFileUrl": format!("s3://{BUCKET}/{key}"),
        }),
    )
    .await;
    assert_eq!(
        string_member(&answered, "Id"),
        id,
        "the import must report the list it is importing into, got {answered}"
    );
    settle(&router, &id, "a file carrying the wildcard").await;

    let domains = list_domains(&router, &id).await;
    let expected: Vec<String> = ["*", "*.ads.example.test", "blocked.example.test"]
        .iter()
        .map(|domain| firewall_domain_canonical(domain))
        .collect();
    assert_eq!(
        domains, expected,
        "a file carrying the wildcard imports every line, got {domains:?} (bucket in {REGION})"
    );
    let read = read_list(&router, &id).await;
    assert_eq!(
        read.get("DomainCount"),
        Some(&json!(expected.len())),
        "DomainCount counts every imported domain, got {read}"
    );
}
