Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb.proxy-protocol-backend-policy-prefixes-the-client-address-line elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards
Issue-Shape-Id: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Key: elb.proxy-protocol-backend-policy-prefixes-the-client-address-line|run#18|AssertionError|assert re.fullmatch(rf"{re.escape(name)}-[0-9]+", labels[0]) and labels[1:3] == [
Issue-Key: elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie|run#31|EndpointRefused|timed_cookies = _first_ok(ctx.endpoint_url(f"http://{dns_name}:8080/"))
Issue-Key: elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards|_wait_for#13|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: 669d4c5bd84e19e3ab9f93624a01c89a48068c9d

# elb: 2 net-new causes — a Classic load balancer's DNSName is published as a bare "<host>:<port>" authority instead of a regional ELB host name, and the strictest/monitor desync-mitigation differential reaches no verdict

> _Note: this issue was identified against the code base at commit `669d4c5bd84e19e3ab9f93624a01c89a48068c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Resolution

Cause 2 is SERVED and is now pinned end to end. Cause 1 is closed without a code change, for the
reason stated under it: it needs a change to the read-only core.

Cause 1 of 2 — NOT FIXED, blocked on the core. `DNSName` can be a host the client that was handed
it can reach (the `host:port` of the socket this emulator opened for that load balancer, which is
what it publishes today) or a bare regional Elastic Load Balancing host name, and not both. The
name Elastic Load Balancing's own form gives the load balancer is already minted and stored beside
the address (`src/state/load_balancer_endpoint.rs`, `published_dns_name` /
`LoadBalancer::published_host`), every resolver of this emulator answers it with the load
balancer's nodes, and the data plane already serves a request carrying it as its `Host`
(`src/service/data_plane.rs`). What cannot be done from inside the emulator is make that NAME
reachable for a client outside this process: the core assigns the port of every socket it opens
and offers no way to ask for the port a listener declares
(`vendor/server/src/listeners.rs`, `Listeners::tcp_plaintext` and the `serve_native` bind beneath
it, which binds `bind_ip_from_env()` on `listener_port_range_from_env()`), and it owns no name
front door that maps a service-published host name onto the resource listener behind it. Publishing
the bare name again was driven through this issue's own recorded checks: the label assertion then
passes, and all three checks fail on the address itself instead — `its host is not one of the
emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>`
— two of them EARLIER than they do today. That is the fault already filed as
20261220T064436Z-elb-reopens-the-classic-load-balancer-s-published--r3.md and, for the
Application/Network surface, closed for this same reason in
20261227T120000Z-elbv2-dnsname-bare-host-nlb-source-ip-and-cfn-rule-update.md (Cause 1).

  Required core change: a core listener that can be opened on a REQUESTED port, so a load balancer
  can be served at the port its listener declares and `<DNSName>:<LoadBalancerPort>` reaches it, or
  a core-owned name front door that resolves a service-published host name to the resource listener
  behind it.

Cause 2 of 2 — SERVED. `DescribeLoadBalancerAttributes` reports the documented default
`elb.http.desyncmitigationmode` = `defensive` for a new load balancer
(`src/state.rs`, `DEFAULT_DESYNC_MITIGATION_MODE`), the HTTP front end answers a request whose
framing the stored mode refuses ITSELF with 400 and forwards every request it tolerates
(`src/service/desync_mitigation.rs`, read per request in `src/service/data_plane.rs`), and a
registered instance whose own guest answers the configured health check reports `InService`
(`src/state/instance_checks.rs`). The half that was not pinned — that a refused request carries
NONE of the registered backend's bytes while a tolerated one is answered with that backend's own
status and document — is now
`tests/all/desync_mitigation_over_a_registered_backend.rs`, which drives the whole recorded
sequence (EC2 backend, create, default mode read back, health check, registration, `InService`,
then each mode against each framing) through the two services' own APIs and the published address.
The 60 s replay cut-off the check reports names no divergence this emulator's own driving of that
sequence reproduces: it settles in under a second.

## Description
2 net-new causes in the ELB Classic (elasticloadbalancing) emulator. None of the three failing checks below is marked ALREADY FILED or OWNED in this replay report, so none is gated by an existing issue; open issues that report a related fault from other recorded keys are named per cause.

Cause 1 of 2: CreateLoadBalancer publishes DNSName as a bare "<host>:<port>" authority rather than a regional ELB host name, so neither the name-derived label nor a per-listener URL can be formed from it. Failing checks: elb.proxy-protocol-backend-policy-prefixes-the-client-address-line, elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie.
AWS: Smithy (com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7): CreateLoadBalancer input CreateAccessPointInput {LoadBalancerName required (AccessPointName), Listeners required, AvailabilityZones/Subnets/SecurityGroups/Scheme/Tags}, output CreateAccessPointOutput {DNSName}; DescribeLoadBalancers (DescribeAccessPointsOutput.LoadBalancerDescriptions[].DNSName) projects the same value, and DNSName is the ONLY address a Classic client is given. Its contract is that it is a resolvable DNS HOST name with no embedded port, of the form <LoadBalancerName>-<id>.<region>.elb.amazonaws.com for an internet-facing balancer (the <id> digits and the host's addresses are per-run values; the SHAPE — a name-derived first label followed by the region label and the 'elb' label, and no ':port' anywhere in it — is the requirement). A client resolves that host and connects on each listener's LoadBalancerPort, so a second listener is reached as http://<DNSName>:<LoadBalancerPort>/.
Emulator: CreateLoadBalancer returns DNSName as a host:port authority of the emulator's own serving socket. elb.proxy-protocol-backend-policy-prefixes-the-client-address-line fails on the published value itself with "AssertionError: CreateLoadBalancer returned DNS name '127.0.0.1:36069'" — the value has one label, no region label, no 'elb' label and a port glued to it. elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie creates a balancer with listeners on LoadBalancerPort 80 and 8080 and then addresses the second listener as http://<DNSName>:8080/; because DNSName already carries a port, the resulting URL is 'http://127.0.0.1:35113:8080/' and the harness refuses it with "simparity.target.EndpointRefused: endpoint 'http://127.0.0.1:35113:8080/' is not a http/https/ws/wss/rtmp/rtmps URL with a host" (the host and port digits are per-run values; publishing an authority with a port instead of a host is the defect).
Why: every client that uses DNSName as AWS documents it breaks on the string. A Host header, a Route 53 alias target, a CNAME record, a browser cookie domain or any <DNSName>:<LoadBalancerPort> URL for a non-80 listener are all unusable, and a client cannot tell which load balancer a published name belongs to because the name no longer contains it. The AWSELB stickiness contract on a second listener is unreachable for this reason alone.
Fix: the published-address construction in the CreateLoadBalancer handler and the identical projection in DescribeLoadBalancers / the stored load-balancer endpoint — DNSName must be a resolvable host name (name-derived first label, region label, 'elb' label) with no embedded port, served at the endpoint the emulator is reached on and routed by Host header plus the listener's LoadBalancerPort, so appending ':<LoadBalancerPort>' to it yields a valid URL.
Traces: checks elb.proxy-protocol-backend-policy-prefixes-the-client-address-line (assertion on the published labels), elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie (invalid URL built from DNSName + ':8080'). Code: services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/src/ops/create_load_balancer.rs, src/ops/describe_load_balancers.rs, src/state/load_balancer_endpoint.rs, src/service/listener_socket.rs. Open issue describing the same published-address fault from DIFFERENT recorded keys (its six checks are OWNED by it; these two are not): 20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md (Cause 2); the ELBv2 twins are 20261226T211341Z-ec2-elbv2-a-load-balancer-s-dnsname-is.md and 20261227T120000Z-elbv2-dnsname-bare-host-nlb-source-ip-and-cfn-rule-update.md.

Cause 2 of 2: the Classic HTTP desync-mitigation-mode differential (strictest answers 400 itself, monitor forwards the same request) reaches no verdict at all. Failing check: elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards.
AWS: Smithy: ModifyLoadBalancerAttributes input {LoadBalancerName required, LoadBalancerAttributes required} / output {LoadBalancerName, LoadBalancerAttributes}, DescribeLoadBalancerAttributes output {LoadBalancerAttributes}; the mode lives in LoadBalancerAttributes.AdditionalAttributes as Key 'elb.http.desyncmitigationmode' with Value 'defensive' (the AWS default for a new Classic load balancer), 'strictest' or 'monitor'. Recorded behavior: a new load balancer reads back 'defensive'; with 'strictest' stored, a GET carrying a Content-Length header (RFC 7230 non-compliant for a GET) is answered by the load balancer ITSELF with HTTP 400 and none of the backend's bytes, while a compliant GET is still forwarded and returns the backend's 200 body; with 'monitor' stored, the same Content-Length GET is forwarded and returns the backend's 200 body.
Emulator: the check produces no graded value whatsoever — '[mismatch] ... Error: Check timed out after 60.0s'. Its first legs (build a public VPC estate, boot one HTTP backend, CreateLoadBalancer, assert the published URL, read back 'defensive', ConfigureHealthCheck + RegisterInstancesWithLoadBalancer, then poll DescribeInstanceHealth for State='InService') never complete inside the replay cap, and the check's own bounded waits (600 s provisioning budget) far exceed it. So neither the stored default mode, the stored mode after each ModifyLoadBalancerAttributes, the 400 in strictest mode nor the forwarding in monitor mode is ever observed. Hypothesis: the blocking leg is the same unreachable-backend health plane the elb data-plane checks hit (a registered instance never reaches InService), compounded by Cause 1 above, which makes the published URL unusable even once health settles.
Why: a client cannot configure or verify Classic desync mitigation at all. Nothing distinguishes 'defensive', 'strictest' and 'monitor', so a request AWS would refuse with 400 at the load balancer is indistinguishable from one it forwards, and a security posture a user sets through ModifyLoadBalancerAttributes has no observable effect.
Fix: the HTTP front end of the Classic data plane must honour the stored 'elb.http.desyncmitigationmode' attribute (answer 400 itself for ambiguously framed requests in 'strictest', forward them in 'monitor'), DescribeLoadBalancerAttributes must report 'defensive' for a new load balancer, and the instance-health plane that gates the whole scenario must be able to report a registered backend InService.
Traces: check elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards. Code: services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/src/service/data_plane.rs, src/ops/modify_load_balancer_attributes.rs, src/ops/describe_load_balancer_attributes.rs, src/state.rs (instance health settling). Open issue covering the ELBv2 analogue (routing.http.desync_mitigation_mode), which does NOT cover this Classic check: 20261227T174754Z-elbv2-routing-http-desync-mitigation-mode-strictest-is.md.

## Evidence
Per-service pass rate this replay: elb 19/28 (68%), 9 failed; six of the nine are marked OWNED by 20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md and are skipped here. The three remaining failures, quoted verbatim from the report:

  #### [mismatch] elb.proxy-protocol-backend-policy-prefixes-the-client-address-line
  File "check_elb_proxy_protocol_backend_policy_prefixes_the_client_address_line.py", line 218, in run
    assert re.fullmatch(rf"{re.escape(name)}-[0-9]+", labels[0]) and labels[1:3] == [ctx.region, "elb"], f"CreateLoadBalancer returned DNS name {dns!r}"
  AssertionError: CreateLoadBalancer returned DNS name '127.0.0.1:36069'

  #### [error] elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie
  File "target.py", line 194, in validate_endpoint
    raise EndpointRefused(f"endpoint {endpoint!r} is not a {'/'.join(schemes)} URL with a host")
  simparity.target.EndpointRefused: endpoint 'http://127.0.0.1:35113:8080/' is not a http/https/ws/wss/rtmp/rtmps URL with a host
  (the check built that URL as f"http://{dns_name}:8080/" for the balancer's second listener, LoadBalancerPort=8080)

  #### [mismatch] elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards
  Error: Check timed out after 60.0s   (no assertion value produced — no leg of the scenario was graded)

Cause 1 expected (AWS): CreateLoadBalancer(LoadBalancerName=<name>, Scheme=internet-facing, Listeners=[HTTP:80->HTTP:80, HTTP:8080->HTTP:80]) returns DNSName whose first label is <name>-<digits>, whose next two labels are the region and 'elb', and which carries NO port; DescribeLoadBalancers reports the identical value; http://<DNSName>/ and http://<DNSName>:8080/ are both valid URLs reaching the respective listeners.
Cause 1 actual (emulator): DNSName is a single host:port authority ('127.0.0.1:36069', '127.0.0.1:35113' in this run — the digits are per-run); appending ':8080' yields 'http://127.0.0.1:35113:8080/', which is not a URL with a host.

Cause 2 expected (AWS): DescribeLoadBalancerAttributes on a new Classic load balancer reports AdditionalAttributes entry {Key: 'elb.http.desyncmitigationmode', Value: 'defensive'}; after ModifyLoadBalancerAttributes sets 'strictest' the load balancer answers 400 itself to a GET carrying Content-Length (no backend bytes in the body) while a plain GET still returns the backend's 200 body; after setting 'monitor' the same Content-Length GET returns the backend's 200 body.
Cause 2 actual (emulator): nothing is observed — the check is killed at the 60 s replay cap before the stored default mode, either mode change or any data-plane response is graded.
Model evidence: CreateLoadBalancer -> CreateAccessPointOutput {DNSName}; DescribeLoadBalancers -> DescribeAccessPointsOutput {LoadBalancerDescriptions, NextMarker}; ModifyLoadBalancerAttributes {LoadBalancerName required, LoadBalancerAttributes required} with errors LoadBalancerNotFound 400 / InvalidConfigurationRequest 409 / LoadBalancerAttributeNotFound 400; DescribeLoadBalancerAttributes {LoadBalancerName required} -> {LoadBalancerAttributes}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), elb checks.
2. Cause 1: call CreateLoadBalancer(LoadBalancerName=<name>, Subnets=[<subnet>], SecurityGroups=[<sg>], Listeners=[{Protocol: HTTP, LoadBalancerPort: 80, InstanceProtocol: HTTP, InstancePort: 80}, {Protocol: HTTP, LoadBalancerPort: 8080, InstanceProtocol: HTTP, InstancePort: 80}]) and read DNSName; read it again from DescribeLoadBalancers(LoadBalancerNames=[<name>]). Observe a bare '<host>:<port>' authority: its first label is not <name>-<digits>, it has no region label and no 'elb' label, and it carries a port.
3. Build the per-listener URL the way a client must — f"http://{DNSName}:8080/" — and observe it is not a valid URL ('http://<host>:<port>:8080/').
4. Expected after a fix: DNSName is <name>-<digits>.<region>.elb.amazonaws.com-shaped (name-derived first label, region label, 'elb' label, no embedded port), identical from CreateLoadBalancer and DescribeLoadBalancers, resolvable and served at the endpoint under test, so http://<DNSName>/ and http://<DNSName>:8080/ both reach their listeners.
5. Cause 2: replay elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards. It builds a public VPC, boots one HTTP backend, creates an HTTP:80->HTTP:80 load balancer, reads DescribeLoadBalancerAttributes expecting AdditionalAttributes 'elb.http.desyncmitigationmode' = 'defensive', configures a health check, registers the instance, waits for InService, then sets 'strictest' and 'monitor' via ModifyLoadBalancerAttributes and samples GETs with and without a Content-Length header.
6. Observe the check is killed at its 60 s budget with no graded value: the stored default mode, each stored mode change and both data-plane verdicts are never reached.
7. Expected after a fix: a new load balancer reads 'defensive'; with 'strictest' stored, four GETs carrying Content-Length each answer HTTP 400 with none of the backend's marker in the body while four plain GETs each answer 200 with the marker; with 'monitor' stored, the Content-Length GETs answer 200 with the marker.
