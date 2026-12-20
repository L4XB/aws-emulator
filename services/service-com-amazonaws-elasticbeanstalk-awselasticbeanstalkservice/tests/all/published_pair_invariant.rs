// SPDX-License-Identifier: CC0-1.0

//! The INVARIANT behind the pair `DescribeEnvironments` publishes for REACHING an
//! environment, held over GENERATED launches rather than named rows.
//!
//! RULE under test: each address member an environment publishes —
//! `EnvironmentDescription$CNAME`, "the URL to the CNAME for this environment",
//! and the `EndpointURL` beside it, "for load-balanced, autoscaling environments,
//! the URL to the LoadBalancer. For single-instance environments, the IP address
//! of the instance" (`smithy_query(query="operation",
//! operation="DescribeEnvironments")`) — is a value THIS EMULATOR answers that
//! traffic for, in the form that member publishes and nothing else
//! (the shared reading of those forms, [`assert_published_address`]), and answered
//! FOR THAT ENVIRONMENT. A client reads the value, opens a connection for it and
//! asks the application for a path under it, so a scheme or a path inside it makes
//! that use invalid, and a value this emulator does not answer for reaches no
//! environment at all even when the control-plane read succeeded.
//!
//! The rule is held here as the invariants that follow from it, over DRAWN
//! launches — prefixes spanning the modelled `DNSCnamePrefix` length bound over
//! the host-label alphabet, a spread of Region labels, and both forms of the
//! inventory the `EndpointURL` names (behind the documented default load
//! balancer, and a single instance with none):
//!
//! * FORM: every published value takes the form its member publishes
//!   ([`assert_published_address`]).
//! * IDENTITY: it reads back, through the very resolution a request arriving with
//!   that value is served by, as the environment that published it; the two
//!   members of one environment are two values, and no two of the drawn launches
//!   publish one value — otherwise a client holding a published address would be
//!   served somebody else's application.
//! * INDEPENDENCE of the socket the whole environment plane is served on: neither
//!   member carries the authority of that socket, its port, or the plane address a
//!   client holding only this emulator's own authority reaches the environment by —
//!   the `CNAME` is the address of the socket opened for the NAME the environment
//!   carries, and the `EndpointURL` the host of what answers the environment's own
//!   traffic. The second test holds that by publishing ONE
//!   launch on TWO emulators: each publishes a value of its own, answered by its
//!   own store for the environment that published it, and neither folds in the
//!   other emulator's addressing or its own plane socket.
//!
//! What this suite does NOT repeat: the form and the dial over a table of named
//! rows (`published_addresses_name_own_hosts.rs`), the reach of the deployed
//! application behind a published value (`published_endpoint_is_dialable.rs`), and
//! the pair's behaviour across the calls that change an environment
//! (`published_pair_across_mutations.rs`). What it adds is the same rule over
//! drawn inputs, and the independence of the answering emulator that a table of
//! one emulator's answers cannot state.
//!
//! The generator is the one `reserved_cname_name_invariant.rs` owns and the HTTP
//! harness the one `lifecycle.rs` owns, both in this same test binary, so this
//! suite keeps no second copy of either.

use std::collections::BTreeMap;

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};
use crate::published_environment_name::ok_in;
use crate::reserved_cname_name_invariant::drawn_prefixes_in_regions;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every drawn launch is made under, in its own Region.
const APPLICATION: &str = "pair-invariant-app";

/// How many launches the invariant below draws. Bounded, because every one of
/// them is a real launch this suite then waits on.
const CASES: usize = 12;

/// The generator's seed, fixed and stated here so a failing case is reproducible;
/// every assertion message below prints it.
const SEED: &str = "elasticbeanstalk-published-pair0";

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// What this emulator answers a request it SERVES for an environment that runs no
/// application: the status a proxy answers for a request it has no upstream for
/// (`src/service/environment_plane.rs`) — an answer FOR an environment of this
/// store, as against the 404 a host no environment of it answers at is given.
const NO_APPLICATION_STATUS: u16 = 502;

/// One drawn launch, and the environment it stands up.
struct Launch {
    case: String,
    /// The Region the launch is signed for.
    region: &'static str,
    environment_name: String,
    /// The `CNAMEPrefix` the launch supplies, which is the name the environment
    /// then carries.
    cname_prefix: String,
    /// Whether the launch sets `EnvironmentType` to `SingleInstance` — which is
    /// what decides which of the `EndpointURL`'s two documented forms is
    /// published, so both are drawn.
    single_instance: bool,
}

/// The drawn launches: a prefix and a Region per case, with the inventory
/// alternating so both forms of the `EndpointURL` are published.
fn drawn_launches() -> Vec<Launch> {
    drawn_prefixes_in_regions(SEED, CASES)
        .into_iter()
        .enumerate()
        .map(|(ordinal, (cname_prefix, region))| Launch {
            case: format!(
                "seed {SEED:?} case {ordinal} (prefix {cname_prefix:?}, region {region:?})"
            ),
            region,
            environment_name: format!("pair-invariant-{ordinal:02}"),
            cname_prefix,
            single_instance: ordinal % 2 == 1,
        })
        .collect()
}

/// Launch the environment `launch` describes.
async fn launch_environment(emulator: &Emulator, launch: &Launch) {
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", launch.environment_name.as_str()),
        ("CNAMEPrefix", launch.cname_prefix.as_str()),
        ("SolutionStackName", SOLUTION_STACK.as_str()),
    ];
    if launch.single_instance {
        params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
        params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
        params.push((
            "OptionSettings.member.1.Value",
            eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE,
        ));
    }
    ok_in(
        emulator,
        &launch.case,
        launch.region,
        "CreateEnvironment",
        &params,
    )
    .await;
}

/// The description `DescribeEnvironments` reports for `environment_name` in
/// `region`.
async fn described(
    emulator: &Emulator,
    case: &str,
    region: &str,
    environment_name: &str,
) -> Answer {
    ok_in(
        emulator,
        case,
        region,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await
}

/// Look again until the environment `environment_name` of `region` reports
/// "Ready: Environment is available to have an action performed on it" — the
/// CONDITION this suite waits on, never a fixed time — or until the shared,
/// generous [`STATUS_DEADLINE`] has passed.
///
/// The shared poll signs for [`TEST_REGION`] alone, and a drawn launch is signed
/// for whichever Region it drew.
async fn wait_until_ready(emulator: &Emulator, launch: &Launch) {
    if launch.region == TEST_REGION {
        wait_for_status(
            emulator,
            &launch.case,
            &launch.environment_name,
            eb::state::STATUS_READY,
        )
        .await;
        return;
    }
    let started = std::time::Instant::now();
    loop {
        let answer = emulator
            .call_in_region(
                launch.region,
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", launch.environment_name.as_str())],
            )
            .await;
        if answer.value("Environments/member/Status") == Some(eb::state::STATUS_READY) {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {}: {} never reached {} in {}, last body {}",
            launch.case,
            launch.environment_name,
            eb::state::STATUS_READY,
            launch.region,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `EnvironmentId` of the environment this emulator answers the published
/// address `address` for, asked through the very resolution a request arriving
/// there is served by.
///
/// A launch opens a socket of this emulator's own for the NAME the environment
/// carries and one for the environment ITSELF
/// (`src/state/environment_plane_endpoint.rs`), and each of those sockets serves
/// every request it accepts under the plane path of what it was opened for — so
/// the registry the launch recorded the socket in is what says which environment
/// answers there: the one CARRYING that name, which a `SwapEnvironmentCNAMEs`
/// changes, and the one the own address belongs to, which no swap moves. Where
/// this engine vends no listener at all, the published value is the address this
/// emulator answers the name, the load balancer or the instance at by composition
/// (`src/service/environment_plane.rs` resolves a request stating one), so those
/// readings are asked after.
///
/// `None` where no environment of the store answers that address at all.
fn environment_answering(emulator: &Emulator, address: &str) -> Option<String> {
    let state = emulator.store();
    let store = state.lock();
    let carrying_the_name = store
        .cname_addresses
        .iter()
        .find(|(_, endpoint)| endpoint.authority() == address)
        .and_then(|((region, cname_prefix), _)| {
            eb::state::environment_serving_cname_prefix(&store, region, cname_prefix)
        });
    let at_its_own_address = || {
        store
            .environment_addresses
            .iter()
            .find(|(_, endpoint)| endpoint.authority() == address)
            .and_then(|(environment_id, _)| store.environments.get(environment_id))
            .filter(|environment| !environment.is_terminated())
    };
    // And the reading a request STATING a published host is served by: the ONE
    // reading this service asks of a host (`state::environment_answering_published_host`)
    // — what the host NAMES, which for a load-balanced environment's `EndpointURL`
    // is the load balancer in front of it.
    let host_it_states = || eb::state::environment_answering_published_host(&store, address);
    carrying_the_name
        .or_else(at_its_own_address)
        .or_else(host_it_states)
        .or_else(|| eb::state::environment_serving_published_cname(&store, address))
        .or_else(|| eb::state::environment_at_load_balancer_address(&store, address))
        .or_else(|| eb::state::environment_at_instance_address(&store, address))
        .map(|environment| environment.environment_id.clone())
}

/// The PORT of the authority `authority` — the component of an address of this one
/// machine that says WHICH socket of it answers there, so a published value and the
/// socket the whole environment plane is served on are told apart on the thing that
/// distinguishes them (every one of them names the same loopback host).
fn port_of(case: &str, what: &str, authority: &str) -> String {
    authority
        .rsplit_once(':')
        .map(|(_host, port)| port.to_string())
        .unwrap_or_else(|| {
            panic!("case {case}: expected {what} to carry a port, got {authority:?}")
        })
}

/// INVARIANT: whatever prefix a launch takes, in whatever Region, and whatever
/// the environment is made of, each member it publishes is a value this emulator
/// answers for exactly that environment, and no two of them are one value.
#[tokio::test]
async fn every_drawn_launch_publishes_hosts_that_name_it_alone() {
    let launches = drawn_launches();
    // Two launches contending for one prefix in one Region would be refused the
    // name rather than publishing one, which is a different rule's subject.
    let names: std::collections::BTreeSet<(&str, String)> = launches
        .iter()
        .map(|launch| (launch.region, launch.cname_prefix.to_ascii_lowercase()))
        .collect();
    assert_eq!(
        names.len(),
        launches.len(),
        "seed {SEED:?}: the drawn launches must take one prefix each, got {names:?}"
    );

    let emulator = Emulator::new();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    // Every environment is launched first and waited on afterwards, so the
    // transitions the clock owes them run alongside each other.
    for launch in &launches {
        launch_environment(&emulator, launch).await;
    }

    // Every host published by any of the launches, against the case and member it
    // came from: one host names one environment, so a value reported twice would
    // hand two clients one address.
    let mut published: BTreeMap<String, String> = BTreeMap::new();
    for launch in &launches {
        wait_until_ready(&emulator, launch).await;
        let case = launch.case.as_str();
        let description = described(
            &emulator,
            case,
            launch.region,
            launch.environment_name.as_str(),
        )
        .await;
        let environment_id = description
            .expect("Environments/member/EnvironmentId", case)
            .to_string();
        let cname = description
            .expect("Environments/member/CNAME", case)
            .to_string();
        let endpoint = description
            .expect("Environments/member/EndpointURL", case)
            .to_string();

        // The plane address a client holding only this emulator's own authority
        // dials, which is NOT what either member publishes: it carries the socket
        // the plane answers on and a path naming the environment.
        let plane_address = emulator.environment_address(launch.region, &launch.cname_prefix);
        let own_plane_address = emulator.environment_own_address(launch.region, &environment_id);
        let authority = emulator.plane_authority();
        assert!(
            !authority.is_empty(),
            "case {case}: the launch must have opened the socket the environment plane is served \
             on"
        );
        let plane_port = port_of(case, "the environment plane's socket", &authority);

        for (member, value) in [("CNAME", &cname), ("EndpointURL", &endpoint)] {
            // FORM: the form that member publishes, which a client appends nothing
            // to.
            assert_published_address(case, member, value);
            // INDEPENDENCE of the socket the WHOLE environment plane is served on:
            // the `CNAME` is answered on a socket opened for the name it carries,
            // so its port is not the plane's, and the `EndpointURL` carries no port
            // at all — and neither is the plane address a client holding only this
            // emulator's own authority reaches the environment by, which carries
            // that socket and a path naming the Region and the prefix, or the
            // environment.
            if !member.ends_with(crate::lifecycle::ENDPOINT_MEMBER) {
                assert_ne!(
                    port_of(case, member, value),
                    plane_port,
                    "case {case}: the published {member} {value:?} is answered on the socket \
                     opened for what it names, not on the port the whole environment plane is \
                     served on ({authority:?})"
                );
            }
            for (what, address) in [
                ("the plane address of its name", &plane_address),
                ("its own plane address", &own_plane_address),
            ] {
                assert_ne!(
                    value, address,
                    "case {case}: the published {member} is an address of this emulator's own, \
                     not {what}"
                );
            }
            // IDENTITY: this emulator answers that address, and answers it for
            // the environment that published it.
            assert_eq!(
                environment_answering(&emulator, value).as_deref(),
                Some(environment_id.as_str()),
                "case {case}: the published {member} {value:?} must be answered for the \
                 environment that published it"
            );
            // And it is REACHED as published: a real connection, to the socket the
            // value names where it carries one and to the one this emulator serves
            // the plane on for a host a client resolved here, is answered by this
            // emulator — which for an environment that deploys no application is
            // the plane's own answer for a request it has no upstream for. The dial
            // is the one `dialled_published_address.rs` owns.
            let (status, body) = emulator.dialled_published(case, member, value, "/").await;
            assert_eq!(
                status, NO_APPLICATION_STATUS,
                "case {case}: a request stating the published {member} {value:?} must be answered \
                 for the environment that published it, got {status} and body {body}"
            );
            if let Some(reported) = published.insert(value.clone(), format!("{case}, {member}")) {
                panic!(
                    "case {case}: the published {member} {value:?} is already the host published \
                     by {reported}"
                );
            }
        }
        // The two members are about two things: the address the NAME the
        // environment carries is answered at, and the address of what answers
        // behind the environment itself.
        assert_ne!(
            cname, endpoint,
            "case {case}: the address of the name and the address of what answers behind the \
             environment are two values"
        );
    }
}

/// The launch both emulators below make, identically: one Region, one prefix, one
/// environment name, so the only thing that differs is which emulator answers.
const SHARED_ENVIRONMENT: &str = "pair-invariant-shared";
/// See [`SHARED_ENVIRONMENT`].
const SHARED_PREFIX: &str = "pair-invariant-shared-site";

/// The other half of the invariant: what an environment publishes belongs to the
/// emulator SERVING it — the socket opened for the name it carries, and the host
/// of what answers its own traffic — so two emulators that each make
/// the same launch publish each their own values, each answered by their own
/// store for the environment that published it, and neither folds in the socket
/// the whole environment plane is served on or anything of the other emulator's
/// addressing.
#[tokio::test]
async fn each_emulator_publishes_the_socket_it_answers_the_launch_on() {
    let case = "two emulators";
    let first = Emulator::new();
    let second = Emulator::new();

    // Per emulator: the published `CNAME`, the published `EndpointURL`, and the
    // `EnvironmentId` of the launch that published them.
    let mut published: Vec<(String, String, String)> = Vec::new();
    for emulator in [&first, &second] {
        ok_in(
            emulator,
            case,
            TEST_REGION,
            "CreateApplication",
            &[("ApplicationName", APPLICATION)],
        )
        .await;
        ok_in(
            emulator,
            case,
            TEST_REGION,
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", SHARED_ENVIRONMENT),
                ("CNAMEPrefix", SHARED_PREFIX),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
        wait_for_status(emulator, case, SHARED_ENVIRONMENT, eb::state::STATUS_READY).await;
        let description = described(emulator, case, TEST_REGION, SHARED_ENVIRONMENT).await;
        published.push((
            description
                .expect("Environments/member/CNAME", case)
                .to_string(),
            description
                .expect("Environments/member/EndpointURL", case)
                .to_string(),
            description
                .expect("Environments/member/EnvironmentId", case)
                .to_string(),
        ));
    }

    // The premise: the two emulators answer an environment's traffic on two
    // different sockets, so a value carrying the plane's socket would carry a
    // different one on each.
    let authorities = [first.plane_authority(), second.plane_authority()];
    assert_ne!(
        authorities[0], authorities[1],
        "case {case:?}: the two emulators must serve the environment plane on two sockets, got \
         {authorities:?}"
    );

    let emulators = [&first, &second];
    for (ordinal, (cname, endpoint, environment_id)) in published.iter().enumerate() {
        let authority = authorities[ordinal].as_str();
        let port = port_of(case, "the environment plane's socket", authority);
        // The OTHER emulator's addressing: nothing of it may appear in a value this
        // one publishes, since a client is handed the address of the emulator it
        // asked.
        let other = published[1 - ordinal].clone();
        for (member, value) in [("CNAME", cname), ("EndpointURL", endpoint)] {
            assert_published_address(case, member, value);
            // INDEPENDENCE of the socket the WHOLE environment plane is served on:
            // the `CNAME` is answered on the socket opened for the name it names,
            // so its port is not the plane's; the `EndpointURL` carries no port.
            if !member.ends_with(crate::lifecycle::ENDPOINT_MEMBER) {
                assert_ne!(
                    port_of(case, member, value),
                    port,
                    "case {case:?}: emulator {ordinal}'s published {member} {value:?} is answered \
                     on the socket opened for what it names, not on the port its whole environment \
                     plane is served on ({authority:?})"
                );
            }
            // Answered by the emulator that published it, for the environment that
            // published it …
            assert_eq!(
                environment_answering(emulators[ordinal], value).as_deref(),
                Some(environment_id.as_str()),
                "case {case:?}: emulator {ordinal}'s published {member} {value:?} must be answered \
                 by that emulator for the environment that published it"
            );
            // … and it is that emulator's own address, not the other's.
            for (what, address) in [("CNAME", &other.0), ("EndpointURL", &other.1)] {
                assert_ne!(
                    value, address,
                    "case {case:?}: emulator {ordinal}'s published {member} must be an address of \
                     its own, not the {what} the other emulator published"
                );
            }
        }
    }
}
