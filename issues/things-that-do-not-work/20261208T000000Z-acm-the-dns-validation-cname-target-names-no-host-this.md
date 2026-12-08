Issue-Source: trace-sweep-divergence
Issue-Trace: acm-certificate-dns-explicit-key-algorithm-and-logging-pending-validation-tags-and-not-found
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-certificate-dns-explicit-key-algorithm-and-logging-pending-validation-tags-and-not-found
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|DescribeCertificate|2xx->2xx|$.Certificate.DomainValidationOptions[*].ResourceRecord.Value
Issue-Commit: 58ea5a7b5d60f4956872cdfd62a3a00faaf48247

# acm: the DNS-validation CNAME target names no host this environment answers for, and no value of that member can, because nothing here speaks the DNS wire

> _Split out of
> `issues/things-that-now-work/20261205T223112Z-acm-wire-replay-the-dns-validation-cname-target.md`,
> whose other cause (the `ImportCertificate` admission gate) is fixed. This report carries the
> replay key that does NOT pass, re-filed here so it is not recorded as working._

## Operation
DescribeCertificate

## Description
The CNAME target `DescribeCertificate` hands out for a DNS-validated name is not a host the
serving side answers for.

AWS: Smithy `com.amazonaws.acm#DescribeCertificate` ->
`CertificateDetail.DomainValidationOptions[*].ResourceRecord{Name, Type (CNAME), Value}`;
`com.amazonaws.acm#ResourceRecord$Value` documents only "The value of the CNAME record to add
to your DNS database. This is supplied by ACM." The model says nothing about how the host is
composed, so for the host itself this is recorded behaviour: ACM hands out a target in its OWN
validation zone, a name its validation surface really answers for from the public root down,
which is why a client can publish the CNAME and then see the delegation resolve. The recorded
text is not asserted (the per-run token and per-validation label are generated values); the
SHAPE and the host-ownership of the value are.

Emulator: HTTP 200 (the status matches) with a value of the form
`_<32 hex>.<10 char label>.acm-validations.aws.`, and the step diverges on that one member
with the host-ownership verdict — the name belongs to no responder this environment owns.

## Why it is BLOCKED, and on what
The member is a DNS NAME, and this emulator answers no DNS at all, so no value it can compose
satisfies the rule. That was measured rather than argued: four distinct values were built,
booted and replayed against this step, and every one of them answered the same divergence on
the same key.

1. `_<32 hex>.<label>.acm-validations.aws.` — the zone `ResourceRecord$Value`'s own doc writes
   out, which is what the service publishes today.
2. `_<32 hex>.<label>.acm-validations.localhost.` — the validation label under the zone this
   emulator may announce a name of its own in, read through the workspace's one reading of
   that question (`service_common::data_plane_addressing::announced_zone_of_authority`) off
   the endpoint the minting request reached.
3. `localhost.` and `localhost` — this emulator's OWN endpoint host, exactly, with and without
   the root dot.
4. `127.0.0.1` — a loopback address.

So what the rule wants is a name that is ANSWERED, not a name of a particular shape: a client
that follows ACM's instruction — publish the CNAME, then resolve the target — must reach a
responder of this emulator. A service crate may not open a socket of its own ("The service
never binds a socket, chooses a port, or configures TLS itself", `vendor/engine/src/lib.rs`
module docs), and the core listener API it must use offers no datagram socket and no way to be
served on a protocol's well-known port: `vendor/server/src/listeners.rs` exposes only
`Listeners::tcp`, `tcp_with_idle`, `tcp_plaintext` and `http` — all stream sockets — each
bound on an ephemeral port or one from the operator's port range. A validation target is
resolved by DATAGRAM on port 53 and carries no port at all, so neither half of the requirement
is reachable from a service crate today.

The required core change, stated so a maintainer can make it: a datagram entry point on
`emulator_server::Listeners` (a `udp(handler)` beside `tcp`, handing each received datagram to
a handler and answering from the same socket), plus a way for such a listener to take the
protocol's well-known port and a name the control plane can publish that resolves to it in the
environment the replay queries from. With that in place the responder is largely modelled
in-process already and needs wiring to the published target:
`services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/test_dns_answer.rs` answers one
simulated query from a zone's persisted record sets, `services/common/src/authoritative_dns.rs`
is the register a carrier of a query reads a reply out of, and
`services/common/src/public_dns_standard.rs` holds the reserved-name readings every resolver
here shares. The ONE function to wire it into is
`services/service-com-amazonaws-acm-certificatemanager/src/state/validation_zone.rs`
(`acm_validations_cname_target`), which is where the zone and the target are decided for both
the certificate path and the ACME prevalidation path.

This is the same missing capability as
`issues/things-that-now-work/20261127T110935Z-acm-route53-the-published-delegation-set-resolves-nowhere.md`
(a hosted zone's published `DelegationSet.NameServers` resolve nowhere) and the route53 filings
it names.

## What is ruled out, so it is not retried
* Values 2, 3 and 4 above: none of them passes, and 2 is exactly the value a previously
  accepted fix withdrew
  (`issues/things-that-now-work/20261123T064357Z-acm-dns-validation-challenge-diverges-loopback-cname-target.md`),
  so publishing it again trades one failing reading for another.
* Values 3 and 4 additionally destroy what the member exists to carry — the per-validation
  challenge token and the validation's own label — which the behavioural corpus asserts the
  shape of (`_<32 hex>.<label>.acm-validations.<domain>.`, one record per validated name) and
  which the service's own DNS-validation resolution compares against the zone's published
  record.

## Evidence
Replay of this issue's unit, after the sibling cause was fixed:

    DescribeCertificate (acm-certificate-dns-explicit-key-algorithm-and-logging-pending-validation-tags-and-not-found#task#2)
    expected HTTP 200; actual HTTP 200, differs at
    $.Certificate.DomainValidationOptions[0].ResourceRecord.Value

with `other_causes` empty, and identically for each of the four values above. The generated
32-hex token and the short middle label are per-run values and are NOT the requirement.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from it, and replay fixture
   `acm-certificate-dns-explicit-key-algorithm-and-logging-pending-validation-tags-and-not-found`,
   step `task#2` (the cluster also covers `task#11`).
2. Equivalently: `acm.request_certificate(DomainName=<a publicly delegated name>,
   ValidationMethod='DNS')`, then `acm.describe_certificate(CertificateArn=<arn>)` and read
   `$.Certificate.DomainValidationOptions[0].ResourceRecord.Value`.
3. Publish that CNAME in the emulated public DNS for the certificate's domain and resolve the
   target from the environment: nothing answers it, where the recorded ACM target is a name the
   issuing service's validation surface resolves.
4. Re-replay `#task#2` (plus `#task#11`) to confirm a fix once the core offers a DNS responder.
