Issue-Source: trace-sweep-divergence
Issue-Trace: vpc-lattice-service-network-timestamps-iso8601-utc
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: vpc-lattice-service-network-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Key: vpc-lattice|GetServiceNetwork|2xx->2xx|$.createdAt
Issue-Key: vpc-lattice|GetServiceNetwork|2xx->2xx|$.lastUpdatedAt
Issue-Key: vpc-lattice|ListServiceNetworks|2xx->2xx|$.items[arn="arn:aws:vpc-lattice:us-west-2:000000000000:servicenetwork/sn-0216293f49aeea465"].createdAt
Issue-Key: vpc-lattice|ListServiceNetworks|2xx->2xx|$.items[arn="arn:aws:vpc-lattice:us-west-2:000000000000:servicenetwork/sn-0216293f49aeea465"].lastUpdatedAt
Issue-Key: vpc-lattice|ListServiceNetworks|2xx->2xx|$.items[arn="arn:aws:vpc-lattice:us-west-2:000000000000:servicenetwork/sn-0216293f49aeea465"].managed
Issue-Finder-Service: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Trace-Services: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Commit: cb7349f90ca616a771ec4ab3edd54b789fdf09c6

# vpc-lattice service network reads diverge in timestamp precision and managed flag

> _Note: this issue was identified against the code base at commit `cb7349f90ca616a771ec4ab3edd54b789fdf09c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceNetwork

## Description
Two net-new causes, both on the read side of the vpc-lattice service-network slice, both replayed from fixture vpc-lattice-service-network-timestamps-iso8601-utc. Both responses carry the correct HTTP 200 and the correct resource identity; what diverges is the shape of the serialized members.

Cause 1 of 2: service-network timestamps are serialized with sub-millisecond (microsecond) fractional seconds, so they do not match the ISO-8601 UTC form AWS emits. Affects both GetServiceNetwork (fixture vpc-lattice-service-network-timestamps-iso8601-utc, step task#2, members $.createdAt and $.lastUpdatedAt) and ListServiceNetworks (same fixture, step task#3, members $.items[*].createdAt and $.items[*].lastUpdatedAt), because both read through the same shared timestamp projection.
  AWS: Smithy: GetServiceNetworkResponse.createdAt / .lastUpdatedAt and ServiceNetworkSummary.createdAt / .lastUpdatedAt both target com.amazonaws.vpclattice#Timestamp with @timestampFormat date-time; the member docs read "The date and time that the service network was created, in ISO-8601 format." The recorded AWS response serializes that date-time as an RFC 3339 / ISO-8601 UTC instant with a 3-digit (millisecond) fractional part and a trailing Z — i.e. the fixed template YYYY-MM-DDTHH:MM:SS.sssZ, whose date, time and fractional digits are values taken from the service's clock at create/update time and are never themselves a requirement. The fixture asserts that shape, not a literal instant (expected '<shaped-not-asserted>').
  Emulator: serializes 6 fractional digits, e.g. the replay observed '2026-12-10T18:17:00.118337Z' for both $.createdAt and $.lastUpdatedAt on GetServiceNetwork, and the same value for both timestamps of the listed summary on ListServiceNetworks. The microsecond tail is the divergence; the particular instant is not.
  Why: a client that compares, hashes, caches or string-matches the control plane's ISO-8601 timestamps (including re-sending a timestamp it read back, or asserting on the documented ISO-8601 field width) sees a form AWS never emits, and any consumer with a strict date-time parser bound to millisecond precision rejects the response outright.
  Fix: the shared timestamp projection used by the service-network reads — the helper that converts a stored instant into the modeled date-time must truncate the fractional part to milliseconds before serialization, rather than carrying the full clock resolution through.
  Traces: vpc-lattice-service-network-timestamps-iso8601-utc#task#2 (GetServiceNetwork), vpc-lattice-service-network-timestamps-iso8601-utc#task#3 (ListServiceNetworks).

Cause 2 of 2: ListServiceNetworks omits the `managed` member from every service-network summary.
  AWS: recorded behavior only — this repo's model snapshot of com.amazonaws.vpclattice#ServiceNetworkSummary declares only id, name, arn, createdAt, lastUpdatedAt, numberOfAssociatedVPCs, numberOfAssociatedServices and numberOfAssociatedResourceConfigurations, with no `managed` member, so the model says nothing about it. The recording shows AWS returning `managed` on each item of ListServiceNetworks' $.items, with the value false for a service network created by the caller through CreateServiceNetwork (i.e. one the service does not manage on the customer's behalf). The boolean is the requirement; the ARN in the assertion path is just the item the recording happened to match.
  Emulator: the member is absent from the serialized summary — replay reports $.items[arn=...].managed missing (expected False, got None) — because the generated ServiceNetworkSummary type has no such field to populate.
  Why: a client that reads `managed` to tell a customer-created service network from a service-managed one gets no value at all, so it either faults on the missing key or silently treats every network as unknown/managed, which changes whether it will attempt deletes and updates against it.
  Fix: the ListServiceNetworks summary projection, plus the service's model snapshot the summary type is generated from — ServiceNetworkSummary needs the `managed` boolean member and the listing must emit it, defaulting to false for networks created through CreateServiceNetwork.
  Traces: vpc-lattice-service-network-timestamps-iso8601-utc#task#3 (ListServiceNetworks).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, 112/116 steps passed, 4 mismatched):

Cause 1 — GetServiceNetwork, fixture vpc-lattice-service-network-timestamps-iso8601-utc step task#2, expected status 200, actual status 200:
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T18:17:00.118337Z')
  $.lastUpdatedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T18:17:00.118337Z')
Expected shape: ISO-8601 / RFC 3339 UTC with millisecond fractional seconds (YYYY-MM-DDTHH:MM:SS.sssZ). Actual: 6 fractional digits.

Cause 1 (cont.) and Cause 2 — ListServiceNetworks, same fixture step task#3, expected status 200, actual status 200:
  $.items[arn="arn:aws:vpc-lattice:us-west-2:000000000000:servicenetwork/sn-0216293f49aeea465"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T18:17:00.118337Z')
  $.items[...].lastUpdatedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T18:17:00.118337Z')
  $.items[...].managed: missing (expected False, got None)

Model evidence (services/service-com-amazonaws-vpclattice-mercurycontrolplane/smithy-model/com-amazonaws-vpclattice-mercurycontrolplane.json):
  GetServiceNetworkResponse.createdAt / .lastUpdatedAt -> com.amazonaws.vpclattice#Timestamp, timestampFormat date-time
  ServiceNetworkSummary.createdAt / .lastUpdatedAt -> same target, doc "...in ISO-8601 format"
  ServiceNetworkSummary members: id, name, arn, createdAt, lastUpdatedAt, numberOfAssociatedVPCs, numberOfAssociatedServices, numberOfAssociatedResourceConfigurations — no `managed`

Code evidence:
  services/service-com-amazonaws-vpclattice-mercurycontrolplane/src/state.rs:2681-2686 — timestamp(at) builds the modeled DateTime from duration_since(UNIX_EPOCH).as_secs_f64(), carrying full clock resolution (no millisecond truncation).
  services/service-com-amazonaws-vpclattice-mercurycontrolplane/src/ops/list_service_networks.rs:198-213 — the ServiceNetworkSummary built per item: created_at/last_updated_at come from state::timestamp, and no `managed` member is set or available.

No open issue carries these replay keys (the clusters report owned_by: [] and stub_path: ""), so both causes are net-new.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture vpc-lattice-service-network-timestamps-iso8601-utc from trace set simparity-wire-aws-v1.
3. Step task#1 creates a service network (CreateServiceNetwork), which succeeds.
4. Step task#2 calls GetServiceNetwork on that identifier: the 200 body's createdAt/lastUpdatedAt carry 6 fractional digits instead of AWS's millisecond-precision ISO-8601 UTC form.
5. Step task#3 calls ListServiceNetworks: each $.items[] entry shows the same microsecond timestamps and has no `managed` member, where AWS returns managed=false for a customer-created service network.
6. Equivalent by hand: POST /servicenetworks with a valid name, then GET /servicenetworks/<sn-id> and GET /servicenetworks, and inspect createdAt/lastUpdatedAt and items[].managed.
