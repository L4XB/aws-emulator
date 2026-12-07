Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mailmanager.authenticated-ingress-point-archives-the-delivered-message mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager.authenticated-ingress-point-archives-the-delivered-message|_deliver#17|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as smtp:
Issue-Key: mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient|_rcpt#15|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as smtp:
Issue-Key: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients|_recipient_reply#21|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as session:
Issue-Commit: 813bb428f8a20b46a5023781363f3d69fd5e36ae

# mailmanager publishes an ingress endpoint ARecord that is not an address the emulator can be reached at, so the SMTP ingress data plane is undialable

> _Note: this issue was identified against the code base at commit `813bb428f8a20b46a5023781363f3d69fd5e36ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngressPoint

## Description
Cause 1 of 1: the `ARecord` that `CreateIngressPoint`/`GetIngressPoint` publish for an AUTH ingress endpoint is the emulator host's own private EC2 hostname (observed: `ip-10-0-182-77.us-west-2.compute.internal`), not the address the caller reached the emulator at and not an address the endpoint's SMTP socket can be dialled at by the client. Every check that has to submit mail to an ingress endpoint dies on that value before it can exercise any delivery behaviour.
Failing check ids for this cause: mailmanager.authenticated-ingress-point-archives-the-delivered-message, mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient, mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients.

AWS: Smithy: GetIngressPointResponse$ARecord (target IngressPointARecord) is documented as "The DNS A Record that identifies your ingress endpoint. Configure your DNS Mail Exchange (MX) record with this value to route emails to Mail Manager." Its entire contract is that the value is RESOLVABLE and DIALLABLE once Status is ACTIVE: a sender points an MX record at it and opens an SMTP submission session to it. GetIngressPoint models only ResourceNotFoundException (404) and ValidationException (400); there is no error class for "published but unreachable", because on AWS a published A record always resolves to an address that answers SMTP for that endpoint. The emulator's own crate documentation states the same requirement in services/service-com-amazonaws-mailmanager-mailmanagersvc/src/state/ingress_plane.rs: "an address a service PUBLISHES for a wire protocol is an address this emulator ANSWERS that protocol on, reachable by a client that runs outside this process".

Emulator: GetIngressPoint reports Status=ACTIVE and an ARecord whose host is the emulator machine's private hostname. The endpoint under test is 127.0.0.1, so a client that does exactly what the field documents — take the ARecord and dial it — leaves the emulator entirely. The replay refuses the dial with `CapabilityNotOffered: the target serves no address for ip-10-0-182-77.us-west-2.compute.internal` / `simparity.egress.EgressRefused: egress refused: 'ip-10-0-182-77.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1)`. The announced host is the emulator's: it came straight out of a GetIngressPoint response. This is announcement of an address other than the one the emulator is reached on, not a harness-network problem — the control-plane calls in the very same checks (CreateArchive, CreateRuleSet, CreateTrafficPolicy, CreateIngressPoint, GetIngressPoint) all succeed against 127.0.0.1.

Why: a client relying on AWS behaviour cannot deliver mail to any emulated ingress endpoint. Every data-plane behaviour behind that address is unobservable and therefore unverified: rule-set Archive routing and GetArchiveMessageContent round-tripping of the delivered body, traffic-policy DENY answering RCPT TO with SMTP 550 and the documented text `5.7.1 Delivery not authorized, message refused`, default-ALLOW answering 250, and IsInAddressList/RECIPIENT gating admitting a registered member while refusing an unlisted recipient with the same 550 / 5.7.1 refusal. An MX-configuration or ingress-delivery integration written against the emulator fails at connect time with a DNS/route error instead of exercising the service.

Fix: the ingress endpoint's address publication — `crate::state::ingress_plane::ensure_ingress_plane`, which composes the published value, and the shared addressing reading it calls (`service_common::data_plane_addressing::published_listener_authority` / `listener_authority`). The published authority must be an address the dialling caller can route to: the address the provisioning request reached this emulator at (its `Host`/`X-Forwarded-Host`), or loopback when the plane's socket bound every address — never the machine's own private hostname, which the caller resolves to something that is not this emulator. The port must stay the ingress socket's own. An endpoint for which no dialable address can be published should report the FAILED provisioning the crate already documents rather than ACTIVE with an unreachable ARecord.

Traces: the three failing checks named above. Code: services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/create_ingress_point.rs lines 213-234 (ensure_ingress_plane call, whose result becomes the stored a_record), services/service-com-amazonaws-mailmanager-mailmanagersvc/src/state/ingress_plane.rs lines 141-144 (published_listener_authority), services/common/src/data_plane_addressing.rs lines 297-335 (published_listener_authority / published_authority_of).

## Evidence
Expected (AWS): GetIngressPoint on an ACTIVE AUTH ingress endpoint returns an ARecord that resolves and accepts an SMTP submission session on port 587; STARTTLS + AUTH then succeed, RCPT TO for an allowed recipient is answered `250`, and RCPT TO for a recipient a DENY statement matches (or one absent from an IsInAddressList address list under a default-DENY policy) is answered `550 5.7.1 Delivery not authorized, message refused` (fixed text; the recipient address is the request-supplied variable part that selects the verdict, not part of the message).

Actual (emulator): GetIngressPoint returns Status=ACTIVE with ARecord host `ip-10-0-182-77.us-west-2.compute.internal` — the emulator machine's private hostname, not the endpoint under test (127.0.0.1). The host and port here are environment values; the requirement being broken is that the published host must be an address the caller can dial back to this emulator, whatever that address is. Dialling the published value is refused before any SMTP byte is exchanged:

  CapabilityNotOffered: the target serves no address for ip-10-0-182-77.us-west-2.compute.internal
  File "egress.py", line 367, in _hook / refuse(host, endpoint_host)
  simparity.egress.EgressRefused: egress refused: 'ip-10-0-182-77.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Same error, same announced host, in all three checks. Control-plane operations in the same checks (CreateArchive, CreateRuleSet, CreateTrafficPolicy, CreateAddressList, RegisterMemberToAddressList, CreateIngressPoint, GetIngressPoint) all answer correctly over 127.0.0.1, so the emulator is serving — only the address it announces for its own ingress data plane diverges.

## Steps to Reproduce
1. Call CreateRuleSet with Rules=[{"Actions":[{"Archive":{"TargetArchive":<archive id>}}]}] (or [{"Drop":{}}]) and CreateTrafficPolicy with DefaultAction=ALLOW.
2. Call CreateIngressPoint with Type=AUTH, the rule set and traffic policy above, IngressPointConfiguration={"SmtpPassword": "<password>"}, TlsPolicy=FIPS.
3. Poll GetIngressPoint until Status == "ACTIVE" and read ARecord.
4. Observe that ARecord's host is the emulator machine's own private hostname (e.g. `ip-10-0-182-77.us-west-2.compute.internal`) rather than the host the control-plane request was addressed to (127.0.0.1).
5. Do what the field documents: resolve ARecord and open an SMTP session to it on port 587 (EHLO, STARTTLS, EHLO, AUTH with IngressPointId / the SmtpPassword). The dial never reaches the emulator — it resolves/routes off the endpoint under test and is refused, so no RCPT TO verdict, no archived message and no traffic-policy decision can be observed.
