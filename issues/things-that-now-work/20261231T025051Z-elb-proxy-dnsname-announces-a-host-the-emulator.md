Issue-Source: trace-sweep-divergence
Issue-Trace: elb-proxy-internal-proxy-attribute-configuration-network-updates
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elb-proxy-internal-proxy-attribute-configuration-network-updates elb-proxy-internal-proxy-cbor-lifecycle elb-proxy-internal-proxy-tag-round-trip
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy|CreateProxy|2xx->2xx|$.dnsName
Issue-Key: elb-proxy|GetProxy|2xx->2xx|$.dnsName
Issue-Key: elb-proxy|UpdateProxyNetworkConfiguration|2xx->2xx|$.dnsName
Issue-Key: elb-proxy|ListProxies|2xx->2xx|$.items[*].dnsName
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 88b00d76dbd6cff8fa20d969a0cd6fff5448e959

# elb-proxy dnsName announces a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `88b00d76dbd6cff8fa20d969a0cd6fff5448e959`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProxy

## Description
Four causes, one shared fault: every elb-proxy reply that carries a proxy's published `dnsName` publishes a host the emulator is NOT reached on. The value is minted once by the create and frozen onto the stored proxy, so all four operations render the same bad host; the replay harness rejects each of them with verdict `host_not_own`. The four causes are the four operations that publish the member, each with its own fixture and step. ALL FOUR must be closed.

Cause 1 of 4: CreateProxy$dnsName (fixture elb-proxy-internal-proxy-attribute-configuration-network-updates, step task#8).
AWS: Smithy: CreateProxy -> CreateProxyResponse$dnsName (String, no pattern/length constraint), documented as "The DNS name of the proxy" (smithy_query doc, shape CreateProxyResponse, member dnsName). The model constrains the value's spelling in no way, so the requirement is recorded behavior only: AWS answers HTTP 200 and returns a resolvable DNS name of the proxy that leads to the proxy's own data plane. The recorded corpus shows the name's shape as `internal-<proxy-name>-<id>.elb-proxy.<region>.on.aws` for an internal proxy — the fixed text is the `internal-` scheme prefix, the `elb-proxy` service label and the `on.aws` suffix; the variable parts are the proxy's own `name`, the id its ARN carries and the Region, all taken from the request and the service's state. No status or error code diverges here: both sides answer 200.
Emulator: answers 200 but publishes `internal-<proxy-name>-<id>.<region>.elb.localhost` — a name under the RFC 6761 loopback zone. The replay harness reports `$.dnsName: host_not_own (expected '<shaped-not-asserted>', got 'internal-sim2real-probe-envoy-<id>.us-west-2.elb.localhost')`: the fixture does not assert the exact string, it asserts that the announced host is one this emulator actually answers on, and the loopback-zone name is not. The zone comes from `announced_zone(ctx)`, which falls back to the loopback zone whenever the served endpoint authority is absent or an IP literal, which is the normal case for this deployment (the data listener is reached on a bare address, not under a name of its own).
Why: `dnsName` is the one value a client takes, hands to its OWN resolver and then dials. A name in the loopback zone resolves, where it resolves at all, to the loopback interface of the machine the CLIENT runs on — not to the address this emulator is reached on — so a client that follows the published endpoint never reaches the emulated proxy and gets a connection failure or, worse, some unrelated local process. A client that parses the endpoint for its service and Region labels also reads them from the wrong positions, because the emulator's label order (`<region>.elb.<zone>`) transposes AWS's (`elb-proxy.<region>.on.aws`).
Fix: the published-name minting for this service's proxies — the helper that builds the host and the zone it is written under — and the register that answers the published name with the address this emulator is served at. The host must be derived from the authority the emulator is actually reached on, and must keep AWS's label order so the service and Region labels sit where a client reads them.
Traces: fixture elb-proxy-internal-proxy-attribute-configuration-network-updates step task#8; also affected: elb-proxy-internal-proxy-cbor-lifecycle#task#8, elb-proxy-internal-proxy-tag-round-trip#task#9. Code: services/service-com-amazonaws-elbproxy-elbproxy/src/state/published_dns_name.rs lines 82-113 (`announced_zone`, `proxy_dns_name`), services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs lines 378-396 (the mint and the `published_host` it is stored under), services/service-com-amazonaws-elbproxy-elbproxy/src/state/published_names.rs lines 74-92 (what the name resolves to).

Cause 2 of 4: GetProxy$dnsName (fixture elb-proxy-internal-proxy-attribute-configuration-network-updates, step task#9).
AWS: Smithy: GetProxy -> GetProxyResponse$dnsName (String), "The DNS name of the proxy"; a read reports the name the create published. Recorded behavior only for the spelling, as in Cause 1. HTTP 200, no error.
Emulator: answers 200 and renders the same loopback-zone host off the stored record: `$.dnsName: host_not_own (got 'internal-sim2real-probe-envoy-<id>.us-west-2.elb.localhost')`.
Why: the same client-facing failure as Cause 1, on the read path a client uses to re-discover the endpoint of a proxy it did not create itself.
Fix: GetProxy renders the stored `published_host`, so it is fixed by correcting the minted value and re-deriving it for records already stored; no separate serializer change.
Traces: fixture elb-proxy-internal-proxy-attribute-configuration-network-updates step task#9; also affected: elb-proxy-internal-proxy-attribute-configuration-network-updates#task#19, elb-proxy-internal-proxy-cbor-lifecycle#task#9, elb-proxy-internal-proxy-tag-round-trip#task#10.

Cause 3 of 4: UpdateProxyNetworkConfiguration$dnsName (fixture elb-proxy-internal-proxy-attribute-configuration-network-updates, step task#18).
AWS: Smithy: UpdateProxyNetworkConfiguration -> UpdateProxyNetworkConfigurationResponse$dnsName (String), "The DNS name of the proxy". A network update replaces subnets and security groups and carries no addressability, so AWS reports the same published name the create did. Recorded behavior only for the spelling. HTTP 200, no error.
Emulator: answers 200 with the loopback-zone host: `$.dnsName: host_not_own (got 'internal-sim2real-probe-envoy-<id>.us-west-2.elb.localhost')`.
Why: a client that re-reads the endpoint after moving the proxy's network is handed an unreachable host, exactly as in Cause 1.
Fix: as Cause 2 — rendered from the stored record.
Traces: fixture elb-proxy-internal-proxy-attribute-configuration-network-updates step task#18.

Cause 4 of 4: ListProxies items[].dnsName (fixture elb-proxy-internal-proxy-cbor-lifecycle, step task#10).
AWS: Smithy: ListProxies -> ListProxiesResponse$items (ProxySummaryList, @required), whose summaries carry `dnsName`. The recorded response lists the proxy with `internal-sim2real-probe-px-<id>.elb-proxy.us-west-2.on.aws` — the same name shape as Cause 1, with the proxy name and id from state. HTTP 200, no error.
Emulator: answers 200 and lists `internal-sim2real-probe-px-<id>.us-west-2.elb.localhost`: `$.items[0].dnsName: host_not_own`. This is the one step where the corpus asserts the recorded host directly, so it shows both halves of the fault — the announced host is not one the emulator serves, and its label order differs from AWS's.
Why: a client enumerating proxies and dialling each published endpoint reaches none of them; a client reading the Region or service family off a listed endpoint reads the wrong label.
Fix: as Cause 2 — the list summary renders the stored `published_host`.
Traces: fixture elb-proxy-internal-proxy-cbor-lifecycle step task#10.

Not filed here (already owned): the UpdateProxyAttributes 400-vs-200 divergence on this same fixture (step task#13) is owned by the open issue 20261229T074251Z-elb-proxy-updateproxyattributes-accepts-a-non-updatable-attribute.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, :34543 data listener accepting; 79 steps, 68 passed, 11 mismatched, score 86.1%).

Cause 1 — CreateProxy, fixture elb-proxy-internal-proxy-attribute-configuration-network-updates step task#8, verdict mismatch, expected status 200 / actual 200:
  $.dnsName: host_not_own (expected '<shaped-not-asserted>', got 'internal-sim2real-probe-envoy-1880f498-1c3bc8e77255d91b.us-west-2.elb.localhost')
  affected: elb-proxy-internal-proxy-attribute-configuration-network-updates#task#8, elb-proxy-internal-proxy-cbor-lifecycle#task#8, elb-proxy-internal-proxy-tag-round-trip#task#9 (3)

Cause 2 — GetProxy, fixture elb-proxy-internal-proxy-attribute-configuration-network-updates step task#9, verdict mismatch, 200/200:
  $.dnsName: host_not_own (expected '<shaped-not-asserted>', got 'internal-sim2real-probe-envoy-1880f498-1c3bc8e77255d91b.us-west-2.elb.localhost')
  affected: ...#task#9, ...#task#19, elb-proxy-internal-proxy-cbor-lifecycle#task#9, elb-proxy-internal-proxy-tag-round-trip#task#10 (4)

Cause 3 — UpdateProxyNetworkConfiguration, fixture elb-proxy-internal-proxy-attribute-configuration-network-updates step task#18, verdict mismatch, 200/200:
  $.dnsName: host_not_own (expected '<shaped-not-asserted>', got 'internal-sim2real-probe-envoy-1880f498-1c3bc8e77255d91b.us-west-2.elb.localhost')

Cause 4 — ListProxies, fixture elb-proxy-internal-proxy-cbor-lifecycle step task#10, verdict mismatch, 200/200:
  $.items[0].dnsName: host_not_own (expected 'internal-sim2real-probe-px-b2fdd605-b896ee69da7146f2.elb-proxy.us-west-2.on.aws', got 'internal-sim2real-probe-px-b2fdd605-b896ee69da7146f2.us-west-2.elb.localhost')

Expected (AWS, recorded): HTTP 200 with dnsName shaped `[internal-]<name>-<id>.elb-proxy.<region>.on.aws` — a name that resolves to the proxy's data plane. The ids, proxy names and the `us-west-2` Region above are values from these recordings, not part of the requirement; the fixed text is the `internal-` prefix, the service label and the zone suffix, and the structure `[scheme-prefix]<name>-<id>` as the first label with the service family and Region as their own labels.
Actual (emulator): HTTP 200 with dnsName shaped `[internal-]<name>-<id>.<region>.elb.localhost` — the loopback zone, which is not a host this emulator is reached on, and with the service/Region labels transposed relative to AWS's name.

Model evidence: smithy_query(query="operation", operation="CreateProxy,GetProxy,ListProxies,UpdateProxyNetworkConfiguration", model_path="services/service-com-amazonaws-elbproxy-elbproxy/smithy-model/com-amazonaws-elbproxy-elbproxy.json") — dnsName is an unconstrained String on all three response shapes and on ProxySummary; smithy_query(query="doc", shape="CreateProxyResponse", member="dnsName") — "The DNS name of the proxy." The model imposes no pattern, so the host requirement is the recorded one plus the rule that an announced host must be one the emulator answers on.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay trace set simparity-wire-aws-v1.
3. Fixture elb-proxy-internal-proxy-attribute-configuration-network-updates: at step task#8 CreateProxy creates an internal envoy proxy; read $.dnsName of the 200 response. It is published under the `localhost` loopback zone (`<first-label>.<region>.elb.localhost`) rather than a host the emulator is reached on -> verdict host_not_own.
4. Same fixture step task#9 (GetProxy) and step task#18 (UpdateProxyNetworkConfiguration): the same stored host is rendered again -> host_not_own.
5. Fixture elb-proxy-internal-proxy-cbor-lifecycle step task#10 (ListProxies): $.items[0].dnsName carries the same host, where the corpus asserts the recorded AWS name `...elb-proxy.us-west-2.on.aws` -> host_not_own.
6. Take any published dnsName, resolve it from a client that is not inside the emulator's own loopback namespace, and dial it: nothing of the emulator answers there.
