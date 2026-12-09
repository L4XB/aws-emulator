Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients mailmanager.authenticated-ingress-point-archives-the-delivered-message mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients|_recipient_reply#21|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as session:
Issue-Key: mailmanager.authenticated-ingress-point-archives-the-delivered-message|_deliver#17|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as smtp:
Issue-Key: mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient|_rcpt#15|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as smtp:
Issue-Commit: 59d0b042416feaa64750bdb699eec95cae22deba

# mailmanager: an ingress endpoint's published ARecord names the host machine's internal hostname, not the served endpoint, so no sender can dial it and the whole SMTP data plane is unobservable

> _Note: this issue was identified against the code base at commit `59d0b042416feaa64750bdb699eec95cae22deba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngressPoint

## Description
Cause 1 of 1: the address `GetIngressPoint` publishes as `ARecord` for an ACTIVE ingress endpoint is not an address this emulator answers on, so every sender that follows the documented contract (read `ARecord`, resolve it, dial it) is refused before a single SMTP byte is sent.

AWS: Smithy (services/service-com-amazonaws-mailmanager-mailmanagersvc/smithy-model/com-amazonaws-mailmanager-mailmanagersvc.json) models `GetIngressPointResponse$ARecord` (target `IngressPointARecord`) and documents it as "The DNS A Record that identifies your ingress endpoint. Configure your DNS Mail Exchange (MX) record with this value to route emails to Mail Manager." `GetIngressPointResponse$Status` (`IngressPointStatus`: ACTIVE | ASSOCIATED_VPC_ENDPOINT_DOES_NOT_EXIST | CLOSED | DEPROVISIONING | FAILED | PROVISIONING | UPDATING) reaches `ACTIVE` exactly when the endpoint receives mail. The value's whole purpose is to be resolved and dialled: once the endpoint is ACTIVE, a sender submits to it over SMTP (port 587 with STARTTLS + AUTH for a `Type=AUTH` endpoint) and the endpoint's traffic policy and rule set then decide the delivery. The emulator's own rule, stated in its source (state/ingress_plane.rs, module docs lines 6-26: "an address a service PUBLISHES for a wire protocol is an address this emulator ANSWERS that protocol on, reachable by a client that runs outside this process"), is the same requirement.

Emulator: the control plane is healthy — CreateAddressList/GetAddressList/RegisterMemberToAddressList, CreateRuleSet, CreateTrafficPolicy, CreateIngressPoint and GetIngressPoint all answer, and GetIngressPoint settles on `Status=ACTIVE` and hands back an `ARecord`. But the host in that `ARecord` is the host machine's own internal EC2 hostname rather than the address the caller reached the emulator on, so the first dial of it is refused by the runner's egress guard: `CapabilityNotOffered: the target serves no address for ip-10-0-161-42.us-west-2.compute.internal` / `simparity.egress.EgressRefused: egress refused: 'ip-10-0-161-42.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on`. (`ip-10-0-161-42.us-west-2.compute.internal` and `127.0.0.1` are per-environment values; the requirement is that the published host equal the host the emulator is served at, and the published port equal the port of the SMTP socket it opened for that endpoint.) Hypothesis: `ensure_ingress_plane` publishes `::service_common::data_plane_addressing::published_listener_authority(&listener, provisioning_request)`, and when the core bound every address of the machine that reading resolves to the machine's hostname instead of the authority the provisioning request actually arrived with.

Why: a client that does exactly what AWS documents — take `ARecord` off an ACTIVE ingress endpoint, point an MX record at it, submit mail — cannot reach Mail Manager at all against this emulator. Nothing downstream of the socket can be exercised or relied on: that an authenticated ingress point routes a submitted message through its rule set into an archive and that the archived row/body carry what was sent; that a traffic-policy DENY statement matching a RECIPIENT rejects RCPT TO with SMTP `550 5.7.1 Delivery not authorized, message refused` while a non-matching recipient is still accepted under the default ALLOW; and that a default-DENY policy whose only ALLOW statement tests `IsInAddressList` on RECIPIENT admits a registered member with 250 and refuses an unregistered recipient with the same 550 5.7.1 refusal. All three read as passing control-plane emulation with a dead data plane behind it.

Fix: the ingress endpoint's address publication in the mailmanager service — the host:port it publishes as `ARecord` must be the host:port this emulator serves the endpoint's SMTP socket at (the authority the caller reaches the emulator on, on the socket's own port), and that socket must accept the connection there. Note the equivalent defect is already open for another service in 20261115T034057Z-ec2-elbv2-reopens-the-alb-still-announces-an.md (ALB DNSName); that issue does not cover mailmanager, and this may share the `service_common` address-publication reading with it.

Traces: mailmanager.authenticated-ingress-point-archives-the-delivered-message, mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient, mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients.

## Evidence
All three failing checks fail identically, at the first dial of the host taken from `GetIngressPoint`'s `ARecord`:

`Error: CapabilityNotOffered: the target serves no address for ip-10-0-161-42.us-west-2.compute.internal`
`  File "egress.py", line 367, in _hook` / `    refuse(host, endpoint_host)`
`  File "egress.py", line 317, in refuse` / `    raise EgressRefused(`
`simparity.egress.EgressRefused: egress refused: 'ip-10-0-161-42.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on`

The refusal happens in `_wait_dns`/`_await_resolvable` (socket.gethostbyname / socket.getaddrinfo on the published host), i.e. the checks got past CreateIngressPoint and past `_wait_active`, which asserts `Status == ACTIVE` and returns `ARecord` — so the emulator reported the endpoint ready and published an address for it.

Expected (AWS): the published `ARecord` resolves and accepts a TCP connection on the submission port, SMTP EHLO/STARTTLS/AUTH succeeds with username = IngressPointId and the SmtpPassword given in `IngressPointConfiguration`, and then:
- authenticated-ingress-point-archives-the-delivered-message: the delivered message appears in the target archive via StartArchiveSearch/GetArchiveSearchResults with Subject/From/To equal to what was sent, and GetArchiveMessageContent returns `Body.MessageMalformed = false` with the sent body text.
- traffic-policy-deny-rejects-rcpt-to-a-matching-recipient: RCPT TO a recipient matching the DENY statement answers `550` with message exactly `5.7.1 Delivery not authorized, message refused` (fixed text; no variable part), and RCPT TO a non-matching recipient answers `250` under DefaultAction=ALLOW.
- address-list-gated-traffic-policy-admits-only-listed-recipients: RCPT TO the address registered in the address list answers `250`; RCPT TO an address absent from the list answers `550 5.7.1 Delivery not authorized, message refused`.

Actual: none of those is reachable; the connection is refused at the announced address.

Source context (for the fixer, not a patch): services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/get_ingress_point.rs:217-219 publishes `record.published_a_record(now)`; services/service-com-amazonaws-mailmanager-mailmanagersvc/src/state.rs:1121-1125 gates it on ACTIVE; services/service-com-amazonaws-mailmanager-mailmanagersvc/src/state/ingress_plane.rs:141-144 computes the published authority via `published_listener_authority(&listener, provisioning_request)`.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite so the emulator is serving (it answers on 127.0.0.1).
2. mailmanager: CreateArchive; CreateRuleSet with a single rule whose action archives to that archive; CreateTrafficPolicy with DefaultAction=ALLOW and no statements.
3. CreateIngressPoint with Type=AUTH, the rule set and traffic policy above, IngressPointConfiguration={"SmtpPassword": "<pw>"}, TlsPolicy=FIPS.
4. Poll GetIngressPoint until Status=ACTIVE and read ARecord. Observe the host component is the emulator host machine's internal hostname (e.g. ip-10-0-161-42.us-west-2.compute.internal), not the address the control-plane call was made to.
5. Resolve/dial that host on the submission port (587): the connection is refused — the announced address is not the served endpoint — so no SMTP submission, archiving or traffic-policy decision can be exercised.
6. Repeat with a traffic policy carrying a DENY statement on a RECIPIENT CONTAINS match, and with a default-DENY policy whose only ALLOW statement is IsInAddressList on RECIPIENT: both are blocked at the same step.
