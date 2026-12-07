// SPDX-License-Identifier: CC0-1.0

//! The address a load balancer PUBLISHED, read and dialled again AFTER the client changed the
//! load balancer's configuration.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer" —
//! the ONE address a client is handed and sends its traffic to — so it names the address this
//! emulator serves that load balancer at, and a call that changes the load balancer's
//! CONFIGURATION does not move it: every later read reports the same value, that value is still
//! an address a client out of this process dials, and the load balancer's own listener still
//! answers there. A change to one load balancer moves no other load balancer's address
//! either.**
//!
//! The grounds. Each operation below states what it changes, and the name a load balancer is
//! reached at is not among them: `SetSecurityGroups` "associates the specified security groups
//! with the specified Application Load Balancer or Network Load Balancer. The specified security
//! groups override the previously associated security groups"; `SetSubnets` "enables the
//! Availability Zones for the specified public subnets … The specified subnets replace the
//! previously enabled subnets"; `SetIpAddressType` "sets the type of IP addresses used by the
//! subnets of the specified load balancer"; `ModifyLoadBalancerAttributes` "modifies the
//! specified attributes of the specified Application Load Balancer … Any existing attributes
//! that you do not modify retain their current values"; and `AddTags` adds tags
//! (`smithy_query(query="doc",shape="SetSecurityGroups")` and its siblings). A client that
//! re-reads the load balancer after any of them is therefore handed the same address it was
//! handed before — which only holds of an address this emulator SERVES, since a value the
//! emulator could not answer at would be unreachable whether it changed or not.
//!
//! Why it is pinned here. `load_balancer_dns_name_form` spans the FORM every family and scheme
//! publishes at create time and `published_address_by_family_and_scheme` that the created value
//! is served and metered; `node_interface_public_address` carries one `SetSubnets` row, judged
//! on a connection being accepted. What no row holds is the published value across the
//! operations that CHANGE a load balancer — the second half of the lifecycle a client drives,
//! where the stored address and the socket behind it have to stay one thing.
//!
//! The rows differ along exactly that: WHICH change the client makes between the two reads —
//! none at all, the groups replaced, a subnet added, the address type set, an attribute
//! modified, and a tag added. Every row is judged the same way, on the same two reads and the
//! same request over a REAL connection to the published value, and a WITNESS load balancer
//! created beside them is re-read after every row so a change cannot move another load
//! balancer's address. The wire harness (`provisioning_loop`), the clock-owed move to `active`
//! (`alb_data_plane::settle`), the dial (`alb_desync_mitigation_and_forwarded_for::raw_exchange`)
//! and the reading of a published value (`load_balancer_dns_name_form`) are the crate's own;
//! nothing here restates them.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::settle;
use crate::alb_desync_mitigation_and_forwarded_for::raw_exchange;
use crate::load_balancer_dns_name_form::{is_reachable_authority, published_port};
use crate::provisioning_loop::{action, call, emulator, p};

/// The path every request below asks for: no rule matches it, so what answers is the listener's
/// own default action — the load balancer's own stored configuration and nothing else.
const ASKED_FOR: &str = "/held/ok";

/// The status a `fixed-response` listener of these rows answers with.
const SERVED: u16 = 200;

/// The group a row's load balancer is created with, and the two that replace it — synthetic
/// ids, because no row turns on a group EC2 holds: what is under test is the published address.
const CREATED_GROUP: &str = "sg-01010101";
const REPLACEMENT_GROUPS: [&str; 2] = ["sg-02020202", "sg-03030303"];

/// The subnets a row's load balancer is placed in, and the one a row adds — synthetic for the
/// same reason.
const PLACED_IN: [&str; 2] = ["subnet-11111111", "subnet-22222222"];
const ADDED_SUBNET: &str = "subnet-33333333";

/// The attribute one row modifies, from `LoadBalancerAttribute$Key`'s own catalog, and the
/// value it writes.
const MODIFIED_ATTRIBUTE: &str = "idle_timeout.timeout_seconds";
const MODIFIED_VALUE: &str = "120";

/// The tag one row adds.
const TAG_KEY: &str = "owner";
const TAG_VALUE: &str = "published-address-suite";

/// One row: the case, the load balancer's `Name`, and the change the client makes to it between
/// the two reads — `None` for the row that changes nothing at all.
struct Row {
    case: &'static str,
    name: &'static str,
    change: Option<Change>,
}

/// WHICH change a row makes. One variant per operation, so a row names the operation it drives
/// rather than carrying a form of its own.
#[derive(Clone, Copy)]
enum Change {
    /// `SetSecurityGroups` with [`REPLACEMENT_GROUPS`].
    SecurityGroups,
    /// `SetSubnets` adding [`ADDED_SUBNET`] to the placement.
    Subnets,
    /// `SetIpAddressType` to `ipv4`, the type an Application Load Balancer's subnets carry.
    IpAddressType,
    /// `ModifyLoadBalancerAttributes` writing [`MODIFIED_ATTRIBUTE`].
    Attribute,
    /// `AddTags` adding one tag.
    Tag,
}

impl Change {
    /// The operation this change drives and the whole form it carries — including the member
    /// that NAMES the load balancer, which is the operation's own: the four that change one
    /// load balancer take `LoadBalancerArn`, while `AddTags` takes the `ResourceArns` list it
    /// tags.
    fn request(self, arn: &str) -> (&'static str, Vec<(String, String)>) {
        match self {
            Self::SecurityGroups => (
                "SetSecurityGroups",
                [p("LoadBalancerArn", arn)]
                    .into_iter()
                    .chain(REPLACEMENT_GROUPS.iter().enumerate().map(|(index, group)| {
                        p(&format!("SecurityGroups.member.{}", index + 1), group)
                    }))
                    .collect(),
            ),
            Self::Subnets => (
                "SetSubnets",
                [p("LoadBalancerArn", arn)]
                    .into_iter()
                    .chain(
                        PLACED_IN
                            .iter()
                            .chain([&ADDED_SUBNET])
                            .enumerate()
                            .map(|(index, subnet)| {
                                p(&format!("Subnets.member.{}", index + 1), subnet)
                            }),
                    )
                    .collect(),
            ),
            Self::IpAddressType => (
                "SetIpAddressType",
                vec![p("LoadBalancerArn", arn), p("IpAddressType", "ipv4")],
            ),
            Self::Attribute => (
                "ModifyLoadBalancerAttributes",
                vec![
                    p("LoadBalancerArn", arn),
                    p("Attributes.member.1.Key", MODIFIED_ATTRIBUTE),
                    p("Attributes.member.1.Value", MODIFIED_VALUE),
                ],
            ),
            Self::Tag => (
                "AddTags",
                vec![
                    p("ResourceArns.member.1", arn),
                    p("Tags.member.1.Key", TAG_KEY),
                    p("Tags.member.1.Value", TAG_VALUE),
                ],
            ),
        }
    }
}

/// Every change a client can make to a load balancer's configuration through this service,
/// plus the row that makes none — which is what tells "the address did not move" from "the
/// address never moves because nothing happened".
const ROWS: &[Row] = &[
    Row {
        case: "no change at all",
        name: "held-addr-unchanged",
        change: None,
    },
    Row {
        case: "the security groups replaced",
        name: "held-addr-groups",
        change: Some(Change::SecurityGroups),
    },
    Row {
        case: "a subnet added to the placement",
        name: "held-addr-subnets",
        change: Some(Change::Subnets),
    },
    Row {
        case: "the address type set",
        name: "held-addr-iptype",
        change: Some(Change::IpAddressType),
    },
    Row {
        case: "an attribute modified",
        name: "held-addr-attribute",
        change: Some(Change::Attribute),
    },
    Row {
        case: "a tag added",
        name: "held-addr-tag",
        change: Some(Change::Tag),
    },
];

/// The load balancer created beside the rows and never changed: re-read after every row, so a
/// change to one load balancer cannot be seen to move another's address.
const WITNESS: &str = "held-addr-witness";

/// The body ONE load balancer's listener answers with, which is its own: an answer carrying it
/// is an answer from the load balancer whose address was dialled and from no other.
fn body_of(name: &str) -> String {
    format!("answered-by-{name}")
}

/// One load balancer as it was published: the ARN it was minted with and the address it reports
/// as its `DNSName`.
struct Published {
    arn: String,
    address: String,
}

/// Create the load balancer `name`, give it an HTTP listener whose default action answers that
/// load balancer's own body, and place the move to `active` the clock owes it.
async fn deploy(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
) -> Published {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", "application"));
    form.push(p("Scheme", "internet-facing"));
    form.push(p("SecurityGroups.member.1", CREATED_GROUP));
    for (index, subnet) in PLACED_IN.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    let created = call(router, &form).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected the create to be served, got {} body {}",
        created.status, created.body
    );
    let arn = created
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", created.body));
    let address = created
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", created.body));

    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", &arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("DefaultActions.member.1.Type", "fixed-response"));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.StatusCode",
        &SERVED.to_string(),
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.MessageBody",
        &body_of(name),
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.ContentType",
        "text/plain",
    ));
    let listener = call(router, &form).await;
    assert_eq!(
        listener.status, 200,
        "case {case:?}: expected CreateListener to be served, got {} body {}",
        listener.status, listener.body
    );

    // The move to `active` the clock owes the load balancer, PLACED rather than slept for.
    settle(engine, &arn, SystemTime::now() - Duration::from_secs(1));

    Published { arn, address }
}

/// What `DescribeLoadBalancers` reports as the `DNSName` of `arn`.
async fn described_address(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call(router, &form).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected the read to be served, got {} body {}",
        read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body))
}

/// Assert that `published` is still the one address this emulator serves `name` at: the read
/// reports the very value the create answered, that value is one a client out of this process
/// dials, and a request over a real connection to it is answered by THAT load balancer's own
/// listener.
async fn still_serves(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    published: &Published,
) {
    let reported = described_address(router, case, &published.arn).await;
    assert_eq!(
        reported, published.address,
        "case {case:?}: expected the load balancer to report the address it published, got \
         {reported:?}"
    );
    assert!(
        is_reachable_authority(&reported),
        "case {case:?}: expected an address of this emulator a client can dial, got {reported:?}"
    );
    let port = published_port(&reported);
    assert_ne!(
        port, 0,
        "case {case:?}: expected the port the socket answers on, got {reported:?}"
    );
    let request =
        format!("GET {ASKED_FOR} HTTP/1.1\r\nHost: {reported}\r\nConnection: close\r\n\r\n");
    let (status, raw) = raw_exchange(case, &reported, &request).await;
    assert_eq!(
        status, SERVED,
        "case {case:?}: expected the published address to answer the listener's own action, got \
         {status} in {raw:?}"
    );
    let answered = raw
        .split_once("\r\n\r\n")
        .map(|(_head, body)| body.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: no head and body in {raw:?}"));
    assert_eq!(
        answered,
        body_of(name),
        "case {case:?}: expected the body this load balancer's own listener holds, got \
         {answered:?}"
    );
}

/// Drive `change` against `arn` and assert the service served it: a refused change would leave
/// the row asserting nothing.
async fn apply(router: &MultiServiceRouter, case: &str, arn: &str, change: Change) {
    let (operation, fields) = change.request(arn);
    let mut form = action(operation);
    form.extend(fields);
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected {operation} to be served, got {} body {}",
        reply.status, reply.body
    );
}

/// RULE: the address a load balancer publishes as its `DNSName` is the one address this emulator
/// serves it at, and no change a client makes to that load balancer's configuration moves it —
/// every later read reports the same value, it stays an address a client dials, that load
/// balancer's own listener still answers there, and no other load balancer's address moves.
#[tokio::test]
async fn a_configuration_change_leaves_the_published_address_served() {
    let (router, engine) = emulator();

    let witness = deploy(&router, &engine, WITNESS, WITNESS).await;
    still_serves(&router, WITNESS, WITNESS, &witness).await;

    for row in ROWS {
        let published = deploy(&router, &engine, row.case, row.name).await;
        // Before the change, so what the row measures is the change and not the create.
        still_serves(&router, row.case, row.name, &published).await;

        if let Some(change) = row.change {
            apply(&router, row.case, &published.arn, change).await;
        }

        still_serves(&router, row.case, row.name, &published).await;
        // And the load balancer nobody touched is where it was: a change moves ONE load
        // balancer's configuration and no other's address.
        still_serves(&router, row.case, WITNESS, &witness).await;
    }
}
