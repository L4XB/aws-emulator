// SPDX-License-Identifier: CC0-1.0

//! The address a load balancer publishes, held to belonging to the LOAD BALANCER rather than to
//! its name — driven over a delete and a create of the same `Name`.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer",
//! the one address a client is handed, and what a client does with it is OPEN A CONNECTION and
//! send its request there — so the value is an authority naming the interface this emulator's
//! listeners are bound on, on the port of the socket opened for THAT load balancer, and it is
//! minted WITH the load balancer rather than derived from its name: a load balancer created under
//! a name a deleted one held is reached at an address that answers the NEW load balancer's own
//! configuration, and the configuration of the deleted one is answered nowhere.**
//!
//! The grounds. `LoadBalancer$DNSName` is documented "the public DNS name of the load balancer"
//! and `LoadBalancer$Scheme` describes that name as what "is publicly resolvable to the … IP
//! addresses of the nodes" (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`), so a consumer that
//! reads the member — a client, or a content distribution naming the load balancer as its custom
//! origin — connects to it; a value that resolves nowhere, or that a resolver of this emulator's
//! own is the only thing to answer, leads every one of them nowhere.
//!
//! What this suite adds beside its siblings. `published_dns_name_is_dialled_as_it_stands` and
//! `published_dns_name_is_a_host_name` hold ONE incarnation of a load balancer to being dialable
//! and served, and `load_balancer_dns_name_form` tables the host name kept beside the address per
//! family, scheme and Region. None of them separates the two things a published value could
//! follow — the load balancer, or the NAME the caller chose for it — because that only shows when
//! one name carries two load balancers in turn: a value composed out of the name alone is the
//! SAME string across the pair, while the address of a socket opened for a load balancer is that
//! load balancer's own and dies with it.
//!
//! The rows differ along what the rule generalises over: the `Scheme` (`internal`,
//! `internet-facing`), the shape of the caller's `Name`, how many subnets the load balancer is
//! placed across, and the `Port` each incarnation's listener declares — which the published value
//! does not carry, so the two incarnations of a row declare different ones. No row asserts a
//! literal host or a literal port: the core binds the interface and assigns the port.
//!
//! The family dimension is `published_address_by_family_and_scheme`'s, which drives both families
//! whose listeners carry a client's traffic; the rows here are Application Load Balancers because
//! what each incarnation is identified BY is the body its own listener answers.
//!
//! The wire harness (`emulator`, `action`, `call`, `p`) is `provisioning_loop`'s, the dial is the
//! crate's one exchange (`alb_desync_mitigation_and_forwarded_for::raw_exchange`), the probe that
//! asks whether a withdrawn address still answers is `alb_data_plane::still_answers`, the move to
//! `active` the clock owes a load balancer is placed by `alb_data_plane::settle` rather than slept
//! for, and the reading of an address a client outside this process reaches is the tree's own
//! (`service_common::data_plane_addressing::authority_names_a_bound_socket`); nothing here
//! restates them.
//!
//! Every wait is a look-again loop on the CONDITION with a generous deadline: a row asserts that
//! a withdrawn address stops answering, not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{settle, still_answers};
use crate::alb_desync_mitigation_and_forwarded_for::raw_exchange;
use crate::load_balancer_dns_name_form::{dialable_address, published_port};
use crate::provisioning_loop::{action, call, emulator, p};
use service_common::data_plane_addressing::authority_names_a_bound_socket;

/// The status every incarnation's listener answers with, which is its own `fixed-response`
/// action's.
const OK: u16 = 200;

/// How long a withdrawn address is given to stop answering, and how often it is looked at again.
/// Generous on purpose: the deadline is here only so a failure is a failure rather than a hang.
const WITHDRAWAL_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The path every dial asks for, which no rule matches: the listener's own default action is what
/// answers it, so the answer is that load balancer's own configuration and nothing else.
const ASKED_FOR: &str = "/published/probe";

/// One row: the case, the `Name` both incarnations are created under, the `Scheme` they carry, how
/// many subnets they are placed across, and the `Port` each incarnation's listener declares.
struct Row {
    case: &'static str,
    name: &'static str,
    scheme: &'static str,
    subnets: usize,
    first_port: &'static str,
    second_port: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing load balancer whose name is taken again",
        name: "rebuilt-public",
        scheme: "internet-facing",
        subnets: 2,
        first_port: "80",
        second_port: "8080",
    },
    Row {
        case: "an internal load balancer whose name is taken again",
        name: "rebuilt-private",
        scheme: "internal",
        subnets: 2,
        first_port: "443",
        second_port: "80",
    },
    Row {
        case: "a load balancer with digits in its name, across three subnets",
        name: "rebuilt-7-edge-02",
        scheme: "internet-facing",
        subnets: 3,
        first_port: "8080",
        second_port: "80",
    },
];

/// Which incarnation of a row's name a value belongs to, which is what each listener's own body
/// states: a dial of one published address must be answered by the incarnation that published it.
#[derive(Clone, Copy, Debug)]
enum Incarnation {
    /// The load balancer created first, and then deleted.
    First,
    /// The load balancer created under the same name afterwards.
    Second,
}

impl Incarnation {
    /// The body this incarnation's listener answers with.
    fn body(self, row: &Row) -> String {
        match self {
            Self::First => format!("answered-by-first-{}", row.name),
            Self::Second => format!("answered-by-second-{}", row.name),
        }
    }

    /// The `Port` this incarnation's listener declares.
    fn listener_port(self, row: &Row) -> &'static str {
        match self {
            Self::First => row.first_port,
            Self::Second => row.second_port,
        }
    }
}

/// Create the load balancer `row` describes with a listener whose default action answers
/// `incarnation`'s own body, place the move to `active` the clock owes it, and answer the ARN it
/// was minted with beside the address it published.
async fn deploy(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
    incarnation: Incarnation,
) -> (String, String) {
    let case = row.case;
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", "application"));
    form.push(p("Scheme", row.scheme));
    for index in 1..=row.subnets {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let created = call(router, &form).await;
    assert_eq!(
        created.status, OK,
        "case {case:?} {incarnation:?}: expected the create to be served, got {} body {}",
        created.status, created.body
    );
    let arn = created.text("LoadBalancerArn").unwrap_or_else(|| {
        panic!(
            "case {case:?} {incarnation:?}: no LoadBalancerArn in {}",
            created.body
        )
    });
    let published = created.text("DNSName").unwrap_or_else(|| {
        panic!(
            "case {case:?} {incarnation:?}: no DNSName in {}",
            created.body
        )
    });

    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", &arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", incarnation.listener_port(row)));
    form.push(p("DefaultActions.member.1.Type", "fixed-response"));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.StatusCode",
        "200",
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.MessageBody",
        &incarnation.body(row),
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.ContentType",
        "text/plain",
    ));
    let listener = call(router, &form).await;
    assert_eq!(
        listener.status, OK,
        "case {case:?} {incarnation:?}: expected CreateListener to be served, got {} body {}",
        listener.status, listener.body
    );

    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(engine, &arn, SystemTime::now() - Duration::from_secs(1));
    (arn, published)
}

/// What `DescribeLoadBalancers` reports as the `DNSName` of `arn`.
async fn described(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call(router, &form).await;
    assert_eq!(
        read.status, OK,
        "case {case:?}: expected the read to be served, got {} body {}",
        read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body))
}

/// Hold `published` to being an address the client that was handed it opens a connection to AS IT
/// STANDS: a host naming the interface this emulator's listeners are BOUND on — not a name only
/// this emulator's own resolvers answer, which leads a client outside this process nowhere — on
/// the port of the socket opened for the load balancer that published it.
fn assert_dialable(case: &str, incarnation: Incarnation, published: &str) {
    assert!(
        authority_names_a_bound_socket(published),
        "case {case:?} {incarnation:?}: expected an authority a client outside this process \
         reaches as it stands, got {published:?}"
    );
    assert_ne!(
        published_port(published),
        0,
        "case {case:?} {incarnation:?}: expected the port the socket answers on, got \
         {published:?}"
    );
}

/// Dial `address` — the address this emulator serves the load balancer at — stating the value
/// it PUBLISHED as the request's `Host`, exactly as a client that read `DNSName` writes it, and
/// answer the status and the whole answer off the connection.
async fn dial(case: &str, address: &str, published: &str) -> (u16, String) {
    let request =
        format!("GET {ASKED_FOR} HTTP/1.1\r\nHost: {published}\r\nConnection: close\r\n\r\n");
    raw_exchange(case, address, &request).await
}

/// Look again until `published` stops answering at all, which is what the delete owes: dropping
/// the load balancer drops the socket it was served on. The condition is polled, never slept for.
async fn wait_until_withdrawn(case: &str, published: &str) {
    let deadline = Instant::now() + WITHDRAWAL_DEADLINE;
    while still_answers(published).await {
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the address {published:?} of the deleted load balancer to \
             stop answering"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

// ---------------------------------------------------------------------------
// RULE: the published address belongs to the load balancer, not to its name — see the module
// docs.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_name_taken_again_is_served_at_the_new_load_balancers_own_published_address() {
    let (router, engine) = emulator();

    for row in ROWS {
        let case = row.case;

        // The first incarnation: an address a client dials as it stands, answering its own body.
        let (first_arn, first) = deploy(&router, &engine, row, Incarnation::First).await;
        let first_address = dialable_address(&engine, &first);
        assert_dialable(case, Incarnation::First, &first_address);
        assert_eq!(
            described(&router, case, &first_arn).await,
            first,
            "case {case:?}: a read must report the address the create published"
        );
        let (status, raw) = dial(case, &first_address, &first).await;
        assert_eq!(
            status, OK,
            "case {case:?}: expected HTTP {OK} from {first}, got {status} in {raw:?}"
        );
        assert!(
            raw.contains(&Incarnation::First.body(row)),
            "case {case:?}: expected {first} to answer {:?}, got {raw:?}",
            Incarnation::First.body(row)
        );

        // The delete withdraws that address: the socket was the load balancer's own.
        let mut form = action("DeleteLoadBalancer");
        form.push(p("LoadBalancerArn", &first_arn));
        let deleted = call(&router, &form).await;
        assert_eq!(
            deleted.status, OK,
            "case {case:?}: expected DeleteLoadBalancer to be served, got {} body {}",
            deleted.status, deleted.body
        );
        wait_until_withdrawn(case, &first_address).await;

        // The name is taken again, by a load balancer of its own with a listener of its own.
        let (second_arn, second) = deploy(&router, &engine, row, Incarnation::Second).await;
        assert_ne!(
            second_arn, first_arn,
            "case {case:?}: expected the name to carry a load balancer of its own"
        );
        assert_dialable(case, Incarnation::Second, &dialable_address(&engine, &second));
        assert_eq!(
            described(&router, case, &second_arn).await,
            second,
            "case {case:?}: a read must report the address the second create published"
        );

        // And the address it published answers the SECOND incarnation's own configuration: a
        // value composed out of the caller's name alone would have been the first incarnation's
        // string, published for a socket that is closed.
        let (status, raw) = dial(case, &dialable_address(&engine, &second), &second).await;
        assert_eq!(
            status, OK,
            "case {case:?}: expected HTTP {OK} from {second}, got {status} in {raw:?}"
        );
        assert!(
            raw.contains(&Incarnation::Second.body(row)),
            "case {case:?}: expected {second} to answer {:?}, got {raw:?}",
            Incarnation::Second.body(row)
        );
        assert!(
            !raw.contains(&Incarnation::First.body(row)),
            "case {case:?}: expected the deleted load balancer's body {:?} to be answered \
             nowhere, got {raw:?}",
            Incarnation::First.body(row)
        );
    }
}
