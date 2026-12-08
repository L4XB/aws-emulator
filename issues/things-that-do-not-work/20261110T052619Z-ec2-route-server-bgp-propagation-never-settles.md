Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.e2e-route-server-bgp-propagation-flow
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.e2e-route-server-bgp-propagation-flow|_poll_until#37|Timeout|time.sleep(interval_s)
Issue-Commit: 563433aa8ea88fa1a8e8ad3e10fc27d869dea4a3

# ec2: route-server BGP propagation never settles — nothing serves the BGP wire at the route server endpoint, and the core's listener API cannot bind the protocol's well-known port

> _Split out of `issues/things-that-now-work/20261110T052618Z-ec2-4-net-new-causes-where-multi-step.md`, whose other three causes are fixed. This report carries the one replay key that does NOT pass, re-filed here so a scan does not read it as working. Everything below is what that fix established about it; a later fixer starts from here rather than from scratch._

## Operation
CreateRouteServerEndpoint

## Description
AWS: a route server, its endpoint and its peer each advance to an available/established terminal
state, and a prefix a peered device announces over eBGP appears in the route server's routing
database and propagates to the route tables propagation is enabled for, within the normal settling
window. Every wait in the flow terminates.

Emulator: the control plane already converges — the route server, its endpoint, its peer, its VPC
association and its route-table propagation each reach their terminal state on the clock
(`services/service-com-amazonaws-ec2-amazonec2/src/state/instances_and_filters.rs`,
`.../src/state/route_server_propagations.rs`). What never settles is the SESSION: nothing in this
emulator serves the BGP wire, so every stored peer's `bgpStatus` is reported `down` and the routing
database holds nothing
(`.../src/ops/get_route_server_routing_database.rs::learned_routes`,
`.../src/state/store_image_tasks_and_route_servers.rs::insert_route_server_peer`, which both record
exactly that). The end-to-end flow therefore spends its whole budget in a poll loop and is reported
`Check timed out after 60.0s` with no verdict.

Rule to implement: a prefix a peered device announces over an ESTABLISHED eBGP session to a route
server endpoint enters that route server's RIB and is installed into the route tables propagation is
enabled for, and the peer reports its session `up` for as long as it is established.

## Why it is BLOCKED, and on what
Served faithfully this is the in-process native data plane the project calls for: a core-owned
loopback listener speaking the server half of BGP-4, with the prefixes a real session carried
entering the stored routing database. The recorded client is a BGP speaker that dials the address
the control plane reports for the endpoint (`RouteServerEndpoint$EniAddress`) on BGP's well-known
port. BGP fixes its port at 179, and the Smithy model gives `RouteServerEndpoint` no port member at
all (`smithy_query(query="shape",shape="RouteServerEndpoint")`), so there is nowhere to report any
other port.

The core's listener API cannot bind that port. `Listeners::tcp_plaintext`
(`vendor/server/src/listeners.rs:230`) and `Listeners::tcp` (`:204`) take only a handler, and the
bind helpers they call (`bind_tokio`, `vendor/server/src/listeners.rs:88`, and `bind_std`, `:67`)
choose either an OS-assigned ephemeral port or the operator's `EMULATOR_LISTENER_PORT_RANGE` —
neither of which a service crate may request, and neither of which it could announce. A listener on
an ephemeral port is an endpoint the client cannot reach, which this project forbids reporting, and
a service crate may not bind a socket of its own.

Required core change: a `Listeners` entry point that takes the protocol's well-known port for a wire
whose port the protocol fixes — e.g. `tcp_plaintext_on(port, handler)` beside the existing
`tcp_plaintext` — so a route-server endpoint can serve BGP where a stock speaker dials it. Until
then no change under `services/` can make this flow converge.

What was checked and ruled out: marking the peer's session `up`, or minting the announced prefix
into the routing database, without a session anything established. That is routing data this
emulator never learned, and it would be reported for every stored peer whether or not any device
ever spoke to it.

## Evidence
`ec2.e2e-route-server-bgp-propagation-flow` [mismatch]
  Error: Check timed out after 60.0s
  expected: the announced prefix appears in the routing database and the propagated route table
  actual:   the peer's BGP session is always `down` and the database is always empty, so the poll
            never converges and the check is cut off at its budget

## Steps to Reproduce
1. Boot the emulator and replay `ec2.e2e-route-server-bgp-propagation-flow`.
2. CreateRouteServer / CreateRouteServerEndpoint / CreateRouteServerPeer, associate the route server
   with the VPC and enable propagation into its route table: every one of these reaches its terminal
   state.
3. Run an eBGP speaker that announces 192.0.2.0/24 to the endpoint's `EniAddress` on TCP 179, then
   poll `DescribeRouteServerPeers` for `bgpStatus` `up` and `GetRouteServerRoutingDatabase` for the
   prefix. Expect both; observe the session `down` and the database empty for ever.
