// SPDX-License-Identifier: CC0-1.0

//! The FORM of `CheckDNSAvailability$FullyQualifiedCNAME`, over the service's
//! awsQuery HTTP surface.
//!
//! The rule under test: the member reports the ONE value this service publishes
//! as the fully qualified CNAME of a prefix — "the fully qualified CNAME to
//! reserve when CreateEnvironment is called with the provided prefix"
//! (`smithy_query(operation="CheckDNSAvailability")`) — which is the address this
//! emulator answers that prefix's traffic at, and so the very string the
//! environment that takes the prefix then publishes as its own `CNAME`. A client
//! reads the value, writes it into a configuration and DIALS it, so one prefix in
//! one Region has one such value: it carries that prefix in that Region, it is an
//! address of this emulator's own, it is within the member's modelled length
//! (`DNSCname` @length 1..255), and it does not change between calls. That the
//! environment taking the prefix publishes the same value is
//! `published_cname_agreement.rs`.
//!
//! `dns_availability.rs` holds the `Available` rule; this suite holds the value's
//! own form across the inputs it generalises over. The member states the value a
//! prefix WOULD reserve, so it is reported exactly for a prefix that can be had:
//! a prefix another environment holds, or one no host name label can carry,
//! reserves nothing and reports no value — the rows below cover both.
//!
//! The HTTP harness is the shared one, so this suite adds no second copy of it.

use crate::lifecycle::{assert_published_cname, Emulator, SOLUTION_STACK, TEST_REGION};

/// The modelled length bounds of the `DNSCname` shape the member targets, from
/// `smithy_query(operation="CheckDNSAvailability")` -> output
/// `{FullyQualifiedCNAME: DNSCname @length 1..255}`.
const DNS_CNAME_LENGTH: std::ops::RangeInclusive<usize> = 1..=255;

/// One `CheckDNSAvailability` call whose answer must carry the form.
struct FormCase<'a> {
    name: &'static str,
    /// The `CNAMEPrefix` sent, which the reported value must carry.
    prefix: &'a str,
    /// The Region the call is signed for, which it must carry too.
    region: &'static str,
}

/// The authority half of a published value: everything before the plane path it
/// carries, which is the `host:port` this emulator answers on.
fn authority_of(value: &str, case: &str) -> String {
    let at = value.find('/').unwrap_or_else(|| {
        panic!("case {case:?}: expected an address carrying a plane path, got {value:?}")
    });
    value[..at].to_string()
}

#[tokio::test]
async fn fully_qualified_cname_is_the_address_published_for_the_prefix() {
    let emulator = Emulator::new();

    // One live environment, so the rows below can ask about a prefix that is
    // HELD as well as free ones.
    let setup = emulator
        .call("CreateApplication", &[("ApplicationName", "cname-form")])
        .await;
    assert_eq!(
        setup.status, 200,
        "case \"setup\": expected 200 from CreateApplication, got {} and body {}",
        setup.status, setup.body
    );
    let held = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", "cname-form"),
                ("EnvironmentName", "form-env"),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
                ("CNAMEPrefix", "form-held"),
            ],
        )
        .await;
    assert_eq!(
        held.status, 200,
        "case \"setup\": expected 200 from CreateEnvironment, got {} and body {}",
        held.status, held.body
    );

    // A prefix exactly at the length trait's maximum (63), bound here so the
    // table below stays literal.
    let max_length_prefix = "z".repeat(63);
    // Rows differ along everything the rule generalises over: the length of the
    // prefix (both published bounds of `DNSCnamePrefix` @length 4..63), its
    // character classes and case, and the Region asked about.
    let cases = [
        FormCase {
            name: "free prefix",
            prefix: "form-free",
            region: TEST_REGION,
        },
        FormCase {
            name: "shortest legal prefix",
            prefix: "abcd",
            region: TEST_REGION,
        },
        FormCase {
            name: "longest legal prefix",
            prefix: max_length_prefix.as_str(),
            region: TEST_REGION,
        },
        FormCase {
            name: "digits only",
            prefix: "12345",
            region: TEST_REGION,
        },
        FormCase {
            name: "mixed case is folded into one label",
            prefix: "Form-Mixed",
            region: TEST_REGION,
        },
        FormCase {
            name: "another region",
            prefix: "form-free",
            region: "eu-central-1",
        },
        FormCase {
            name: "a region whose name has three parts",
            prefix: "form-free",
            region: "ap-southeast-2",
        },
    ];

    let mut authorities: Vec<(&str, String)> = Vec::new();
    for case in &cases {
        let answer = emulator
            .call_in_region(
                case.region,
                "CheckDNSAvailability",
                &[("CNAMEPrefix", case.prefix)],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
            case.name, answer.status, answer.body
        );
        let value = answer.expect("FullyQualifiedCNAME", case.name).to_string();
        assert!(
            DNS_CNAME_LENGTH.contains(&value.len()),
            "case {:?}: expected a length within the modelled {DNS_CNAME_LENGTH:?}, got {} in \
             {value:?}",
            case.name,
            value.len()
        );
        // The ONE value this service publishes for this prefix in this Region:
        // the address it answers that prefix's traffic at, which reads back as
        // exactly that prefix and that Region.
        assert_published_cname(case.name, &value, case.region, case.prefix);
        authorities.push((case.name, authority_of(&value, case.name)));
    }

    // Every row's value is answered at the SAME address: the socket this
    // emulator serves the environment plane on, which is neither per-request nor
    // per-prefix.
    let (first_name, first_authority) = &authorities[0];
    for (name, authority) in &authorities[1..] {
        assert_eq!(
            authority, first_authority,
            "case {name:?}: expected the same address as case {first_name:?} \
             ({first_authority:?}), got {authority:?}"
        );
    }

    // The other side of the rule: a prefix that cannot be had reserves nothing,
    // so no value is reported — one another environment holds, and one no host
    // name label can carry.
    for (name, prefix) in [
        ("prefix held by a live environment", "form-held"),
        ("a prefix no environment could hold", "form_bad"),
    ] {
        let answer = emulator
            .call("CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
            .await;
        assert_eq!(
            answer.expect("Available", name),
            "false",
            "case {name:?}: expected the prefix to report unavailable, got {}",
            answer.body
        );
        assert!(
            answer.value("FullyQualifiedCNAME").is_none(),
            "case {name:?}: a prefix that is not available reserves no name, got {}",
            answer.body
        );
    }
}

#[tokio::test]
async fn the_reported_name_does_not_change_between_calls() {
    let emulator = Emulator::new();
    let case = "stability";
    let prefix = "form-stable";

    // The value a prefix reserves is a function of the prefix, the Region and the
    // address this emulator answers that traffic at, so two reads answer the same
    // string — in particular a launch in between does not move it.
    let first = emulator
        .call("CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
        .await;
    let first_value = first.expect("FullyQualifiedCNAME", case).to_string();
    assert_published_cname(case, &first_value, TEST_REGION, prefix);

    let setup = emulator
        .call("CreateApplication", &[("ApplicationName", "cname-form")])
        .await;
    assert_eq!(
        setup.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        setup.status, setup.body
    );
    let created = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", "cname-form"),
                ("EnvironmentName", "stable-env"),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
                // ANOTHER prefix, so what the second read below reports is the
                // value of a prefix that is still free: the launch in between is
                // what could have changed it.
                ("CNAMEPrefix", "form-other"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        created.status, created.body
    );

    let second = emulator
        .call("CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
        .await;
    assert_eq!(
        second.expect("Available", case),
        "true",
        "case {case:?}: no environment holds this prefix, got {}",
        second.body
    );
    let second_value = second.expect("FullyQualifiedCNAME", case).to_string();
    assert_eq!(
        second_value, first_value,
        "case {case:?}: the value a prefix reserves must not change, got {}",
        second.body
    );
    // The prefix the launch DID take reserves nothing for this caller any more,
    // so no value comes back for it.
    let taken = emulator
        .call("CheckDNSAvailability", &[("CNAMEPrefix", "form-other")])
        .await;
    assert_eq!(
        taken.expect("Available", case),
        "false",
        "case {case:?}: the created environment holds the name it took, got {}",
        taken.body
    );
    assert!(
        taken.value("FullyQualifiedCNAME").is_none(),
        "case {case:?}: a prefix that is not available reserves no name, got {}",
        taken.body
    );
    // Held to the form on its own as well, so a regression that made BOTH reads
    // equally wrong fails here rather than passing the equality above.
    assert_published_cname(case, &second_value, TEST_REGION, prefix);
}
