Issue-Source: trace-sweep-divergence
Issue-Trace: vpc-lattice-service-network-timestamps-iso8601-utc
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: vpc-lattice-service-network-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Key: vpc-lattice|ListServiceNetworks|2xx->2xx|$.items[arn="arn:aws:vpc-lattice:us-west-2:000000000000:servicenetwork/sn-01dcf2d7bd61a96d7"].createdAt
Issue-Key: vpc-lattice|ListServiceNetworks|2xx->2xx|$.items[arn="arn:aws:vpc-lattice:us-west-2:000000000000:servicenetwork/sn-01dcf2d7bd61a96d7"].lastUpdatedAt
Issue-Key: vpc-lattice|ListServiceNetworks|2xx->2xx|$.items[arn="arn:aws:vpc-lattice:us-west-2:000000000000:servicenetwork/sn-01dcf2d7bd61a96d7"].managed
Issue-Finder-Service: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Trace-Services: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Commit: 71a53f18bbe524e8a6283f4d2bccf61f11f41db0

# vpc-lattice ListServiceNetworks summaries diverge in timestamp precision and omit managed

> _Note: this issue was identified against the code base at commit `71a53f18bbe524e8a6283f4d2bccf61f11f41db0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListServiceNetworks

## Description
Two causes, both on the ListServiceNetworks summary projection of the vpc-lattice service-network slice, both replayed from fixture vpc-lattice-service-network-timestamps-iso8601-utc step task#3. The response carries the correct HTTP 200 and the correct resource identity (id/name/arn); what diverges is the serialized shape of two summary members.

Note on an adjacent open issue: 20261210T181938Z-vpc-lattice-service-network-reads-diverge-in-timestamp.md describes the same class of fault, but its recorded replay keys for ListServiceNetworks are bound to a per-run service-network ARN (sn-0216293f49aeea465) that no longer matches, so the replay reports this cluster as owned_by: [] — it is unowned and must be filed to be gated. A fixer closing that issue should treat this one as covering the ListServiceNetworks side.

Cause 1 of 2: service-network summary timestamps are serialized with sub-millisecond (microsecond) fractional seconds, so they are not in the ISO-8601 UTC form AWS emits.
  AWS: Smithy: ServiceNetworkSummary.createdAt and .lastUpdatedAt both target com.amazonaws.vpclattice#Timestamp with @timestampFormat date-time; the member docs read "The date and time that the service network was created, in ISO-8601 format." / "...last updated, in ISO-8601 format." ListServiceNetworks is GET /servicenetworks with http code 200 and a required `items` member. The recorded AWS response serializes that date-time as an RFC 3339 / ISO-8601 UTC instant with a 3-digit (millisecond) fractional part and a trailing Z — the fixed template YYYY-MM-DDTHH:MM:SS.sssZ. The date, the time and the digits of the fractional part are values taken from the service clock at create/update time and are never themselves a requirement; the fixture asserts the shape, not a literal instant (expected '<shaped-not-asserted>').
  Emulator: emits 6 fractional digits for both members of every item. The replay observed '2026-12-11T03:51:14.432572Z' for $.items[*].createdAt and $.items[*].lastUpdatedAt. The microsecond tail is the divergence; the particular instant is not.
  Why: a client that compares, hashes, caches or string-matches control-plane ISO-8601 timestamps — including re-sending a timestamp it read back — sees a form AWS never emits, and any consumer whose date-time parser is bound to millisecond precision rejects the response outright.
  Fix: the shared timestamp projection the service-network reads serialize through (the helper that turns a stored instant into the modeled date-time) must truncate the fractional part to milliseconds before serialization rather than carrying full clock resolution into the ListServiceNetworks serializer.
  Traces: vpc-lattice-service-network-timestamps-iso8601-utc#task#3.

Cause 2 of 2: ListServiceNetworks omits the `managed` member from every service-network summary.
  AWS: recorded behavior only — this repo's model snapshot of com.amazonaws.vpclattice#ServiceNetworkSummary declares only id, name, arn, createdAt, lastUpdatedAt, numberOfAssociatedVPCs, numberOfAssociatedServices and numberOfAssociatedResourceConfigurations, with no `managed` member, so the model says nothing about it. The recording shows AWS returning `managed` on each entry of $.items, with the value false for a service network the caller created itself through CreateServiceNetwork (i.e. one the service does not manage on the customer's behalf). The boolean and its presence on every item are the requirement; the ARN in the assertion path is only the item this run happened to match and is a per-run generated id.
  Emulator: the member is absent from the serialized summary — replay reports $.items[arn=...].managed missing (expected False, got None) — because the summary type the listing builds has no such field to populate.
  Why: a client that reads `managed` to distinguish a customer-created service network from a service-managed one gets no value at all, so it either faults on the missing key or silently treats every network as unknown/managed, which changes whether it will attempt updates and deletes against it.
  Fix: the ListServiceNetworks summary projection plus the service's model snapshot the summary type is generated from — ServiceNetworkSummary needs the `managed` boolean member and the listing must emit it for every item, false for networks created through CreateServiceNetwork.
  Traces: vpc-lattice-service-network-timestamps-iso8601-utc#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, 112/116 steps passed, 4 mismatched, 2 divergence clusters).

ListServiceNetworks — fixture vpc-lattice-service-network-timestamps-iso8601-utc, step task#3, verdict mismatch, expected status 200, actual status 200, owned_by: [], stub_path: "":
  $.items[arn="arn:aws:vpc-lattice:us-west-2:000000000000:servicenetwork/sn-01dcf2d7bd61a96d7"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-11T03:51:14.432572Z')
  $.items[arn="...servicenetwork/sn-01dcf2d7bd61a96d7"].lastUpdatedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-11T03:51:14.432572Z')
  $.items[arn="...servicenetwork/sn-01dcf2d7bd61a96d7"].managed: missing (expected False, got None)

Expected serialized form for the two timestamps: ISO-8601 / RFC 3339 UTC with millisecond fractional seconds (YYYY-MM-DDTHH:MM:SS.sssZ) — fixed text is the 'T' separator, the '.' and the trailing 'Z'; the date, time and fractional digits are state values. Actual: six fractional digits. Expected for `managed`: present on every item, false for a network created by the caller.

Model evidence (services/service-com-amazonaws-vpclattice-mercurycontrolplane/smithy-model/com-amazonaws-vpclattice-mercurycontrolplane.json), via smithy_query:
  ListServiceNetworks: GET /servicenetworks, http code 200, output items (required) -> ServiceNetworkList, nextToken; errors AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400.
  ServiceNetworkSummary.createdAt / .lastUpdatedAt -> com.amazonaws.vpclattice#Timestamp, timestampFormat date-time, docs "...in ISO-8601 format".
  ServiceNetworkSummary members: id, name, arn, createdAt, lastUpdatedAt, numberOfAssociatedVPCs, numberOfAssociatedServices, numberOfAssociatedResourceConfigurations — no `managed`.

The companion GetServiceNetwork cluster of the same fixture (step task#2) reports owned_by 20261210T181938Z-vpc-lattice-service-network-reads-diverge-in-timestamp.md and is therefore not re-filed here; this ListServiceNetworks cluster reports no owner.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture vpc-lattice-service-network-timestamps-iso8601-utc from trace set simparity-wire-aws-v1.
3. Step task#1 creates a service network via CreateServiceNetwork (succeeds).
4. Step task#3 calls ListServiceNetworks (GET /servicenetworks). Inspect the 200 body: each $.items[] entry serializes createdAt/lastUpdatedAt with six fractional digits instead of AWS's millisecond-precision ISO-8601 UTC form, and carries no `managed` member where AWS returns managed=false for a customer-created network.
5. Equivalent by hand: POST /servicenetworks with a valid name (3-63 chars, ^(?![-])(?!.*[-]$)(?!.*[-]{2})[a-z0-9-]+$), then GET /servicenetworks and inspect items[].createdAt, items[].lastUpdatedAt and items[].managed.
