Issue-Source: trace-sweep-divergence
Issue-Trace: servicediscovery-http-service-summary-without-dns-config
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicediscovery-http-service-summary-without-dns-config
Issue-Shape-Id: com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Key: servicediscovery|GetOperation|2xx->2xx|$.Operation.CreateDate
Issue-Key: servicediscovery|GetOperation|2xx->2xx|$.Operation.UpdateDate
Issue-Key: servicediscovery|CreateService|2xx->2xx|$.Service.CreateDate
Issue-Key: servicediscovery|CreateService|2xx->2xx|$.Service.DnsConfig.DnsRecords
Issue-Key: servicediscovery|CreateService|2xx->2xx|$.Service.InstanceCount
Issue-Key: servicediscovery|ListServices|2xx->2xx|$.Services[Arn="arn:aws:servicediscovery:us-west-2:000000000000:service/srv-urx7y63stdt40u3q"].CreateDate
Issue-Key: servicediscovery|ListServices|2xx->2xx|$.Services[Arn="arn:aws:servicediscovery:us-west-2:000000000000:service/srv-urx7y63stdt40u3q"].DnsConfig.DnsRecords
Issue-Key: servicediscovery|ListServices|2xx->2xx|$.Services[Arn="arn:aws:servicediscovery:us-west-2:000000000000:service/srv-urx7y63stdt40u3q"].InstanceCount
Issue-Finder-Service: com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Trace-Services: com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 8cadfbf86a4f4d2f17613b7fba07a6eced1c2245

# servicediscovery: 3 net-new causes — HTTP-namespace service reads invent an empty DnsConfig and a zero InstanceCount, and every timestamp carries sub-millisecond precision

> _Note: this issue was identified against the code base at commit `8cadfbf86a4f4d2f17613b7fba07a6eced1c2245`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Replaying the wire corpus against the emulator produced three net-new divergence clusters on servicediscovery (Cloud Map), all on 200 responses whose BODY carries members AWS does not carry, or carries them in a form AWS does not use. They are bundled here because they all originate in this crate's view layer (src/state.rs), which renders every stored record into the modelled Operation/Service/ServiceSummary shapes. All three must be closed before this bundle is submitted.

Cause 1 of 3 — GetOperation reports CreateDate/UpdateDate with sub-millisecond precision (fixture servicediscovery-http-service-summary-without-dns-config, step task#2).
AWS: Smithy model com.amazonaws.servicediscovery#Operation$CreateDate and Operation$UpdateDate target Timestamp and are documented as "in Unix date/time format and Coordinated Universal Time (UTC). The value of CreateDate is accurate to milliseconds. For example, the value 1516925490.087 represents Friday, January 26, 2018 12:11:30.087 AM." Cloud Map therefore serialises an epoch-seconds number with AT MOST three fractional digits (awsJson1_1 epoch-seconds timestamps); the fractional part is a millisecond quantity, never finer.
Emulator: the Operation body carries epoch-seconds values with seven fractional digits — the replay recorded $.Operation.CreateDate and $.Operation.UpdateDate as values of the form 1797808594.7479217 / 1797808594.9979217 where a millisecond-accurate timestamp is required. (The integer seconds and the particular instant are per-run values and are NOT the finding; the extra sub-millisecond digits are.)
Why: a client that formats or compares Cloud Map timestamps on the documented millisecond contract — or that round-trips the value through a millisecond-resolution type — sees a value AWS would never emit, and golden/recorded-response comparisons of a polling loop (submit → GetOperation) never match.
Fix: the timestamp rendering in this service's state/view layer, which every operation's serializer feeds from: the stored instant must be truncated to millisecond resolution before it becomes the wire timestamp.
Traces: servicediscovery-http-service-summary-without-dns-config#task#2 (GetOperation).

Cause 2 of 3 — CreateService on an HTTP namespace answers with a synthetic empty DnsConfig and an InstanceCount of 0 (fixture servicediscovery-http-service-summary-without-dns-config, step task#3).
AWS: Smithy model Service$DnsConfig targets DnsConfig, whose DnsRecords member is @required ("an array that contains one DnsRecord object for each Route 53 DNS record that you want Cloud Map to create when you register an instance"). CreateService documents that "when you create a service using a namespace that has a type of HTTP, you can't include a DnsConfig element", so an HTTP service HAS no DNS configuration and the recorded CreateService response OMITS the DnsConfig member entirely rather than returning one with an empty DnsRecords list. Service$InstanceCount ("the number of instances that are currently associated with the service") is likewise ABSENT from the recorded response for a freshly created service that has no instances — recorded behavior only for the absence rule; the model marks neither member @required nor gives it a @default.
Emulator: the CreateService 200 body carries $.Service.DnsConfig.DnsRecords as an empty list where AWS has no DnsConfig member at all, and carries $.Service.InstanceCount: 0 where AWS sends no InstanceCount member. The CreateDate on the same response also carries the sub-millisecond precision described in Cause 1.
Why: a client that branches on the PRESENCE of DnsConfig to decide whether a service is DNS-discoverable (the documented HTTP vs DNS_HTTP distinction) concludes the service has a — empty, and therefore impossible, since DnsRecords is required non-empty — DNS configuration; and a client that distinguishes "no instance-count reported" from "zero instances" is given a count the real service never sent. Deserialisers that validate the @required DnsRecords against a real record list see a structure AWS would reject.
Fix: the Service view this operation's handler serialises — it must propagate the stored optional DnsConfig as absent when the service registers no records, instead of substituting a default-constructed DnsConfig, and must leave InstanceCount unset rather than always rendering the derived count.
Traces: servicediscovery-http-service-summary-without-dns-config#task#3 (CreateService).

Cause 3 of 3 — ListServices repeats the same invented members in each ServiceSummary (fixture servicediscovery-http-service-summary-without-dns-config, step task#4).
AWS: Smithy model ServiceSummary$DnsConfig / $InstanceCount / $CreateDate mirror the Service members above; the recorded ListServices response for an HTTP-namespace service with no instances carries NEITHER DnsConfig NOR InstanceCount, and its CreateDate is millisecond-accurate.
Emulator: for the listed service the body carries $.Services[*].DnsConfig.DnsRecords as an empty list (extra member), $.Services[*].InstanceCount: 0 (member AWS omits), and a CreateDate with seven fractional digits. The emulator derives the summary from the same Service view as Cause 2, so the listing and the create agree with each other and both diverge from AWS.
Why: a client that enumerates services and filters on DnsConfig presence ("which services publish DNS records?") gets every HTTP-only service back as DNS-configured, and sees an instance count the service never reported.
Fix: the ServiceSummary view used by this operation's serializer, which must stop inheriting the substituted DnsConfig and the always-present InstanceCount from the Service view.
Traces: servicediscovery-http-service-summary-without-dns-config#task#4 (ListServices).

Not covered by any existing issue: the open servicediscovery issue "GetService omits Service.ResourceOwner and Service.CreatedByAccount" (20261105T070548Z-...) concerns MISSING members on GetService and does not carry these replay keys; the fourth divergence in this replay (GetOperation ErrorMessage for an absent VPC) is already owned by 20261127T164245Z-servicediscovery-createprivatednsnamespace-absent-vpc-failure-reports-route-53.md and is deliberately NOT filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 (212 steps, 208 passed, 4 mismatched, score 98.1%):

1) fixture servicediscovery-http-service-summary-without-dns-config, step task#2, operation GetOperation, verdict mismatch, expected status 200 / actual 200:
   $.Operation.CreateDate: value_mismatch (expected '<shaped-not-asserted>', got 1797808594.7479217)
   $.Operation.UpdateDate: value_mismatch (expected '<shaped-not-asserted>', got 1797808594.9979217)
   Expected shape: epoch-seconds timestamp accurate to milliseconds (<=3 fractional digits), per Operation$CreateDate/$UpdateDate docs ("accurate to milliseconds … 1516925490.087"). Actual: 7 fractional digits.

2) fixture servicediscovery-http-service-summary-without-dns-config, step task#3, operation CreateService, verdict mismatch, expected status 200 / actual 200:
   $.Service.CreateDate: value_mismatch (expected '<shaped-not-asserted>', got 1797808597.7905078)
   $.Service.DnsConfig.DnsRecords: extra (expected None, got [])
   $.Service.InstanceCount: unexpected_present (expected None, got 0)

3) fixture servicediscovery-http-service-summary-without-dns-config, step task#4, operation ListServices, verdict mismatch, expected status 200 / actual 200:
   $.Services[Arn="arn:aws:servicediscovery:<region>:<account>:service/<service-id>"].CreateDate: value_mismatch (expected '<shaped-not-asserted>', got 1797808597.7905078)
   $.Services[...].DnsConfig.DnsRecords: extra (expected None, got [])
   $.Services[...].InstanceCount: unexpected_present (expected None, got 0)
   (the ARN's region, account and service id are per-run values, not part of the requirement)

Source evidence in the checkout:
   services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/src/state.rs:1422-1427 — `pub fn timestamp(at: SystemTime)` returns `DateTime::from_secs_f64(since_epoch.as_secs_f64())`, i.e. the full f64 seconds with no millisecond truncation; every *_view feeds it.
   services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/src/state.rs:1534-1558 — `service_view` sets `dns_config: Some(record.dns_config.clone().unwrap_or_default())` and `instance_count: Some(record.instance_count())`, so an HTTP service with a stored `dns_config: None` is rendered with a default-constructed (empty-DnsRecords) DnsConfig and an always-present count.
   services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/src/state.rs:1564-1582 — `service_summary_view` copies `service.dns_config` / `service.instance_count` from `service_view`, propagating both to ListServices.
   services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/src/ops/create_service.rs:406-409,443-450 — CreateService stores `dns_config: input.dns_config.map(...)` (None for an HTTP namespace) and answers with `service_view`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 2/3: CreateHttpNamespace, poll GetOperation until SUCCESS, then CreateService with only Name and NamespaceId (no DnsConfig) in that HTTP namespace — fixture servicediscovery-http-service-summary-without-dns-config, step task#3. Inspect the 200 body: Service.DnsConfig is present with DnsRecords: [] and Service.InstanceCount is 0, where AWS omits both members.
3. Cause 3: call ListServices and inspect the ServiceSummary for that service — step task#4 — same two invented members.
4. Cause 1: call GetOperation for any operation id returned by a mutating call — step task#2 — and inspect Operation.CreateDate/UpdateDate: the epoch-seconds numbers carry seven fractional digits instead of the documented millisecond accuracy (<=3).
