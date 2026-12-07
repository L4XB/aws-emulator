Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header
Issue-Key: acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header|_poll_https#31|TimeoutError|raise TimeoutError(f"{description}: the run budget ended first; not graded")
Issue-Commit: d4448f13c7c648e4f45018a1ab07bf74288a9ed8

# REOPENS: an active ALB's HTTPS listener still answers nothing at the address it publishes, so the fixed-response default action, the header-gated rule and the served ACM certificate stay unreachable

> _Note: this issue was identified against the code base at commit `d4448f13c7c648e4f45018a1ab07bf74288a9ed8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateListener

## Description
REOPENS 20261206T101223Z-acm-ec2-elbv2-iam-lambda-route53-an-active.md: its fix left the call refused. That issue carries this exact check at this exact frame (Issue-Key ...|_poll_https#31|TimeoutError) and is recorded as fixed, yet the replay reaches the same frame with the same message, so the ALB HTTPS data plane is still not served at the published address. This is not described as a new defect.

One root cause, grounded in the single failing behavioral check of this service group that the suite marks neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: an internet-facing application load balancer that elbv2 reports State.Code == "active", carrying an HTTPS:443 listener whose DefaultActions is a fixed-response plus a priority-10 rule with an http-header condition, terminates no TLS and serves no HTTP answer at the name aliased to it — nothing is listening at the address the load balancer publishes, so the data plane behind CreateListener/CreateRule is unreachable. ===

Failing check ids for this cause: acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header

AWS: Smithy (services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10, sdk elasticloadbalancing-v10) CreateListener takes required LoadBalancerArn and DefaultActions (Actions), plus Protocol (ProtocolEnum), Port (@range 1..65535) and Certificates (CertificateList); CreateRule takes required ListenerArn, Conditions (RuleConditionList), Priority (@range 1..50000) and Actions. A fixed-response action is FixedResponseActionConfig{StatusCode (required, pattern ^(2|4|5)\d\d$), MessageBody, ContentType}; an http-header condition is HttpHeaderConditionConfig{HttpHeaderName, Values}, compared case-insensitively. The load balancer's own wire behavior is not modeled — recorded behavior only: once DescribeLoadBalancers reports State.Code == 'active' and a name is aliased to the load balancer, a TLS connection to the published DNSName on the listener's port with SNI set to the aliased name (a) completes the handshake presenting the certificate named in the listener's Certificates, with subjectAltName DNS entries exactly [<aliased name>] and subject commonName exactly <aliased name>; (b) answers a request matching no rule condition with the listener's DefaultActions fixed-response — HTTP status exactly the configured StatusCode and body exactly the configured MessageBody bytes, with the configured ContentType; (c) answers a request whose header matches the rule's HttpHeaderConditionConfig value with that rule's fixed-response status and body instead. Status, body and content type are wholly the operator's configured values — there is no per-run text in these answers. ACM then lists the load balancer in DescribeCertificate(...).Certificate.InUseBy.

Emulator: the entire control plane is accepted again — the ACM certificate for the name reaches ISSUED via its published DNS validation record, ec2 CreateSecurityGroup/AuthorizeSecurityGroupIngress(tcp 443) succeed, elbv2 CreateLoadBalancer(Type=application, Scheme=internet-facing, IpAddressType=ipv4) returns LoadBalancerArn/DNSName/CanonicalHostedZoneId, CreateListener(HTTPS:443, Certificates=[cert], DefaultActions=[fixed-response 403 'sim2real fixed refusal']) and CreateRule(Priority=10, http-header condition, fixed-response 200) are accepted, the Route 53 A alias reaches INSYNC and IS now answered authoritatively by every delegated name server with an address the load-balancer name resolves to, and DescribeLoadBalancers reports State.Code == 'active'. Unlike the previous run the published DNSName is no longer refused by the harness (so the sibling open issue 20261206T194302Z-acm-ec2-elbv2-iam-lambda-route53-createloadbalancer-publishes.md, filed at the earlier _https_get/PublishedUrlRejected frame, no longer describes what happens). Then nothing answers: the bounded poll opens TLS to the published host with SNI/Host set to the aliased name, retries every transport/TLS/HTTP failure for its whole window, never observes the listener's 403, and raises verbatim `TimeoutError: the listener answering its fixed refusal on the custom name: the run budget ended first; not graded` (check line 554 -> _poll_https line 217).

Why: this is the standard way an HTTPS endpoint is published on AWS — ACM certificate, ALB HTTPS listener, Route 53 alias. Against the emulator a client gets an 'active' load balancer and a name that resolves, but every viewer request fails at the transport, so listener semantics are unobservable: the default action's refusal, rule selection by HTTP header (including a wrong header value falling through to the default), the certificate the listener claims to present for the custom name, and acm DescribeCertificate InUseBy naming the load balancer. A correctly configured listener is indistinguishable from a broken one, the reported 'active' state is untruthful, and the composition fails by budget exhaustion rather than fast.

Fix: the elbv2 application-load-balancer data plane — the TLS/HTTP front door that must be listening at the host/port published in LoadBalancer.DNSName, its SNI/Host-based listener selection, its presentation of the certificate named in the listener's Certificates, and its rule evaluation (http-header conditions, priority order, fall-through to DefaultActions) into fixed-response answers carrying the configured StatusCode/ContentType/MessageBody. The control-plane state path that reports State.Code == 'active' belongs with it: it must not report 'active' for a load balancer whose listeners cannot be reached. ACM's InUseBy join for an elbv2 user sits on the same path and is still unverified because the check never gets past the listener.

Related open issues that do NOT cover this failure: 20261121T065912Z-acm-ec2-elbv2-iam-lambda-route53-acm-ec2-elbv2-route53-an-a-alias-to.md carries this check at the EARLIER DNS frame, a step this replay now reaches and passes; 20261206T194302Z-acm-ec2-elbv2-iam-lambda-route53-createloadbalancer-publishes.md carries it at the PublishedUrlRejected frame, which this replay no longer hits; same-family elbv2 data-plane issues (e.g. 20261116T083232Z-elbv2-2-net-new-causes-the-alb-data.md, 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md) carry neither this group's check nor its certificate/custom-name assertions.

Traces: acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header (verdict: error).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 285/295 passed. Service group acm__ec2__elbv2__iam__lambda__route53: 0/1 checks passed (1 failed, verdict `error`). This is the only failing check in the whole run that the report marks neither 'ALREADY FILED' nor 'OWNED by' (the other 9 failures are owned).

Failing check: acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header

  File "check_acm__ec2__elbv2__iam__lambda__route53_alb_https_listener_on_an_issued_certificate_gates_a_fixed_200_on_a_secret_header.py", line 554, in run
      status, body, peer = _poll_https(
  File "...", line 217, in _poll_https
      raise TimeoutError(f"{description}: the run budget ended first; not graded")
  TimeoutError: the listener answering its fixed refusal on the custom name: the run budget ended first; not graded

What SUCCEEDED against the emulator before that poll (so the gap is the listener's data plane, not setup, and not the DNS step owned by the earlier-frame issue):
  - acm RequestCertificate(DomainName=<label>.<apex>, ValidationMethod=DNS) -> DomainValidationOptions ResourceRecord published into the zone -> DescribeCertificate Status == ISSUED
  - ec2 CreateSecurityGroup + AuthorizeSecurityGroupIngress(tcp 443 from the client CIDRs)
  - elbv2 CreateLoadBalancer(Type=application, Scheme=internet-facing, IpAddressType=ipv4, 2 subnets) -> LoadBalancerArn, DNSName, CanonicalHostedZoneId (the published DNSName is now ACCEPTED as a connect target — the previous PublishedUrlRejected refusal no longer occurs)
  - elbv2 CreateListener(Protocol=HTTPS, Port=443, Certificates=[{CertificateArn}], DefaultActions=[{Type=fixed-response, FixedResponseConfig={StatusCode='403', ContentType='text/plain', MessageBody='sim2real fixed refusal'}}]) -> ListenerArn
  - elbv2 CreateRule(Priority=10, Conditions=[{Field='http-header', HttpHeaderConfig={HttpHeaderName='X-Sim2real-Origin-Token', Values=[<secret>]}}], Actions=[{Type=fixed-response, FixedResponseConfig={StatusCode='200', ContentType='text/plain', MessageBody=<marker>}}])
  - route53 ChangeResourceRecordSets CREATE {Name=<label>.<apex>, Type=A, AliasTarget={HostedZoneId=<CanonicalHostedZoneId>, DNSName=<lb DNSName>, EvaluateTargetHealth=false}} -> GetChange INSYNC
  - elbv2 DescribeLoadBalancers -> State.Code == 'active'
  - every host in the zone's DelegationSet.NameServers answered <label>.<apex>/A authoritatively (rcode 0, AA set) as A records under the aliased name, sharing an address with <lb DNSName>

Expected (recorded AWS behavior), then:
  TLS connect to <published lb host>:443 with SNI = <label>.<apex>; GET / HTTP/1.1 with Host: <label>.<apex>
    -> handshake presents the listener's ACM certificate: peer subjectAltName DNS == [<label>.<apex>], subject commonName == <label>.<apex>
    -> HTTP 403, body exactly the configured MessageBody bytes ('sim2real fixed refusal'), ContentType text/plain [the listener's DefaultActions fixed-response: status, body and content type are the configured values; nothing in the answer is per-run]
  GET / with X-Sim2real-Origin-Token: <a different random value>  -> the same default 403 with the same body (no rule matches)
  GET / with X-Sim2real-Origin-Token: <secret>                   -> HTTP 200, body exactly the rule's configured MessageBody
  acm DescribeCertificate(<cert arn>).Certificate.InUseBy == [<load balancer ARN>]

Actual (emulator): no HTTPS answer is ever obtained at the published address. _poll_https retries transport/TLS/HTTP failures for its whole bounded window (cap 300 s, clamped to the remaining run budget) and never observes status 403 with that body; the window ends with the TimeoutError quoted above. Consequently the certificate SAN/CN assertion, the wrong-header 403, the secret-header 200 and ACM InUseBy were never exercised and remain unverified.

Fixed text of the requirement: the listener must answer at the address the load balancer publishes, with the configured status and body ('sim2real fixed refusal' / the rule's marker are the values the request itself configured; the generated label, apex, load-balancer name, host, port, the random secret and the certificate's per-run identity are environment values, not part of the requirement).

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header.
2. route53: pick/create a public hosted zone; read its apex and DelegationSet.NameServers from GetHostedZone.
3. acm: RequestCertificate for <label>.<apex> with ValidationMethod=DNS, UPSERT the DomainValidationOptions ResourceRecord into the zone, poll DescribeCertificate until Status == ISSUED.
4. ec2: CreateSecurityGroup in the VPC and AuthorizeSecurityGroupIngress for TCP 443 from the client's CIDR.
5. elbv2: CreateLoadBalancer(Name=<n>, Subnets=[two subnets], SecurityGroups=[sg], Scheme='internet-facing', Type='application', IpAddressType='ipv4'); note LoadBalancerArn, DNSName, CanonicalHostedZoneId.
6. elbv2: CreateListener(LoadBalancerArn, Protocol='HTTPS', Port=443, Certificates=[{CertificateArn:<cert>}], DefaultActions=[{Type:'fixed-response', FixedResponseConfig:{StatusCode:'403', ContentType:'text/plain', MessageBody:'sim2real fixed refusal'}}]); then CreateRule(ListenerArn, Priority=10, Conditions=[{Field:'http-header', HttpHeaderConfig:{HttpHeaderName:'X-Sim2real-Origin-Token', Values:[<secret>]}}], Actions=[{Type:'fixed-response', FixedResponseConfig:{StatusCode:'200', ContentType:'text/plain', MessageBody:<marker>}}]).
7. route53: ChangeResourceRecordSets CREATE an A alias for <label>.<apex> targeting {HostedZoneId:<CanonicalHostedZoneId>, DNSName:<lb DNSName>}; poll GetChange until INSYNC. Poll DescribeLoadBalancers until State.Code == 'active'.
8. Open a TCP connection to the published load-balancer host on port 443, wrap it in TLS with server_hostname = <label>.<apex>, and send `GET / HTTP/1.1` with `Host: <label>.<apex>`.
9. Observe: no answer is ever obtained — connect/handshake/read keeps failing and the bounded poll ends with `TimeoutError: the listener answering its fixed refusal on the custom name: the run budget ended first; not graded`. Expected: a TLS handshake presenting the certificate whose SAN and CN are exactly <label>.<apex>, then HTTP 403 with body 'sim2real fixed refusal'; the same 403 for a wrong X-Sim2real-Origin-Token value; HTTP 200 with the rule's MessageBody for the correct value; and acm DescribeCertificate(...).InUseBy == [<load balancer ARN>].
