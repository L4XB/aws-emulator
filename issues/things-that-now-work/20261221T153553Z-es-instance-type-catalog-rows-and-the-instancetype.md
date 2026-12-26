Issue-Source: trace-sweep-divergence
Issue-Trace: es-engine-version-and-instance-catalog
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-engine-version-and-instance-catalog opensearch-domain-version-capacity-and-software-update-management
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Key: es|DescribeInstanceTypeLimits|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: b8af42d06eddb65000cc9abe46a86669b6204f5f

# es instance-type catalog rows and the instanceType enum refusal diverge from AWS's published catalog

> _Note: this issue was identified against the code base at commit `b8af42d06eddb65000cc9abe46a86669b6204f5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
The instance-type catalog the `es` surface publishes is generated rather than reproducing the catalog AWS serves. Both the rows ListInstanceTypeDetails returns and the enum value set DescribeInstanceTypeLimits names when it refuses an unknown instanceType come out of that same generated table, so the membership, the per-row capability attributes, the per-row InstanceRole attribution and the ordering all diverge from AWS. 3 causes.

Cause 1 of 3: ListInstanceTypeDetails for an engine version lists different instance types, with different capability flags and roles, at every position.
  AWS: Smithy (com.amazonaws.opensearch, served on the `es` endpoint prefix): ListInstanceTypeDetails GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, code 200, output member InstanceTypeDetails -> InstanceTypeDetailsList of InstanceTypeDetails{InstanceType (enum OpenSearchPartitionInstanceType), EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole (InstanceRoleList), AvailabilityZones}; paginated MaxResults/NextToken, MaxResults @range max 100. The model fixes the row SHAPE only; the catalog CONTENTS are recorded behavior only: for a given EngineVersion AWS returns a fixed set of '<family>.<size>.search' types in a fixed order, each row carrying the capability flags and the InstanceRole list that that type actually supports (e.g. ['data'], ['data','master'], ['data','master','coordinator']).
  Emulator: at the same list positions it serves entirely different instance types, and for a type it does serve it reports different capabilities/roles. The emulator substitutes current-generation types with older or OpenSearch-optimized families, and mis-attributes roles and UltraWarm support: where AWS's row is c8g.12xlarge.search with InstanceRole ['data','master','coordinator'] the emulator serves r5.24xlarge.search; where AWS's row is c8g.8xlarge.search with ['data','master','coordinator'] it serves om2.2xlarge.search with InstanceRole ['data']; where AWS's row is c5.4xlarge.search with WarmEnabled true and ['data','master','coordinator'] it serves t4g.small.search with WarmEnabled false and ['data','master']. 57 row indices of the page (from [2] out to [223]) are flagged in the cluster key.
  Why: a client that enumerates the supported instance types for an engine version — to validate a sizing choice or to populate a chooser — offers types the service does not support for that version, omits the ones it does, and mis-reports which node roles a type can fill and whether UltraWarm/fine-grained access control is available on it. A CreateDomain or UpdateDomainConfig built from that list is then refused by the service.
  Fix: the `es` instance-type catalog data behind the ListInstanceTypeDetails handler (the per-engine-version table, its capability flags and its role attribution), not the response serializer.
  Traces: es-engine-version-and-instance-catalog#task#3.

Cause 2 of 3: the same catalog divergence on the read a domain-management flow performs, so the divergence is in the table and not in one entry path.
  AWS: same operation and same recorded catalog for the requested engine version/domain.
  Emulator: again a generated row set — AWS's c8g.12xlarge.search comes back r5.24xlarge.search, c8g.8xlarge.search comes back r7i.12xlarge.search, c5.4xlarge.search comes back t4g.small.search with WarmEnabled false, c7i.2xlarge.search comes back t3.small.search. 56 row indices (from [2] out to [194]) are flagged.
  Why: as cause 1, for the read a client makes while sizing or upgrading an existing domain.
  Fix: the same catalog table behind ListInstanceTypeDetails.
  Traces: opensearch-domain-version-capacity-and-software-update-management#task#5.

Cause 3 of 3: the DescribeInstanceTypeLimits refusal for an instanceType outside the enum names a different value set than AWS's.
  AWS: Smithy: DescribeInstanceTypeLimits GET /2021-01-01/opensearch/instanceTypeLimits/{EngineVersion}/{InstanceType}, InstanceType is an @httpLabel @required member targeting the enum OpenSearchPartitionInstanceType, errors include ValidationException (client, HTTP 400). A label value outside that enum is refused 400 with the standard constraint sentence, and the recorded response words it: "1 validation error detected: Value '<instanceType>' at 'instanceType' failed to satisfy constraint: Member must satisfy enum value set: [<the OpenSearchPartitionInstanceType values, in the model's declaration order>]". Fixed text: "1 validation error detected: Value '", "' at 'instanceType' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable parts: the rejected value, taken verbatim from the request label, and the bracketed enum value set, which is the modeled enum's membership and order — not a list the emulator composes.
  Emulator: the status (400) and the fixed text match, but the bracketed value set differs from the modeled enum, because it is rendered from the same generated instance-type table as causes 1 and 2 rather than from OpenSearchPartitionInstanceType. Replay reports the step as a $.message value_mismatch on an otherwise matching 400.
  Why: the enum value set in this message is the only machine-readable statement of which instance types the API accepts; a caller or SDK that parses it to retry with a supported type picks a type the service rejects, or discards a type the service does in fact accept.
  Fix: the DescribeInstanceTypeLimits input validation for the instanceType label — it must render the refusal's value set from the modeled OpenSearchPartitionInstanceType enum, in the model's order, rather than from the emulator's instance-type catalog.
  Traces: es-engine-version-and-instance-catalog#task#5.

Related open issues that do NOT cover these clusters: 20261220T042237Z-opensearch-listinstancetypedetails-and-describereservedinstanceofferings-serve-synthesized-catalog-rows.md (the same fault reported on the `opensearch` service token and its fixtures — it does not carry these `es` fixture steps), 20261220T110909Z-es-engine-version-catalog-diverges-phantom-opensearch-3.md (the phantom OpenSearch_3.9 engine version) and 20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md (the or1/om2/or2/oi2 families being offered on every release).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up, 811 steps, 674 passed):

- es-engine-version-and-instance-catalog#task#3 — ListInstanceTypeDetails, expected 200 / actual 200, verdict mismatch. '$.InstanceTypeDetails[2]: missing (expected {InstanceType c8g.12xlarge.search, InstanceRole [data,master,coordinator], WarmEnabled true, ...}, got {InstanceType r5.24xlarge.search, InstanceRole [data,master,coordinator], ...})'; '[6]: expected c8g.8xlarge.search InstanceRole [data,master,coordinator], got om2.2xlarge.search InstanceRole [data]'; '[28]: expected c5.4xlarge.search WarmEnabled true InstanceRole [data,master,coordinator], got t4g.small.search WarmEnabled false InstanceRole [data,master]'; '[34]: expected c7i.2xlarge.search, got m8g.8xlarge.search'. Cluster key service=es|ListInstanceTypeDetails|status=200->200 with 57 flagged $.InstanceTypeDetails[*] indices out to [223]. affected_count 1.

- opensearch-domain-version-capacity-and-software-update-management#task#5 — ListInstanceTypeDetails, expected 200 / actual 200, verdict mismatch. '$.InstanceTypeDetails[2]: expected c8g.12xlarge.search, got r5.24xlarge.search'; '[4]: expected c8g.8xlarge.search, got r7i.12xlarge.search'; '[25]: expected c5.4xlarge.search WarmEnabled true, got t4g.small.search WarmEnabled false'; '[30]: expected c7i.2xlarge.search, got t3.small.search'. Cluster key service=es|ListInstanceTypeDetails|status=200->200 with 56 flagged indices out to [194]. affected_count 1.

- es-engine-version-and-instance-catalog#task#5 — DescribeInstanceTypeLimits, expected 400 / actual 400, verdict mismatch on '$.message' alone. Expected message: "1 validation error detected: Value 't9.nonexistent.search' at 'instanceType' failed to satisfy constraint: Member must satisfy enum value set: [m6g.xlarge.search, im4gn.8xlarge.search, m3.xlarge.search, r4.16xlarge.search, c6g.4xlarge.search, m5.xlarge.search, ... c8g.16xlarge.search, ...]" (the recorded enum value set, in the modeled order). The emulator answers the same status and the same fixed sentence with a divergent bracketed value set. Cluster key service=es|DescribeInstanceTypeLimits|status=400->400|keys=$.message. affected_count 1.

(The instance type names, role lists and the rejected label above are the recording's values; the requirement is the catalog's membership, per-row attributes and order, and that the refusal's value set is the modeled OpenSearchPartitionInstanceType enum — not any one literal. The replay report truncates each cluster's `detail` field, so the emulator's full enum list is not reproduced here; diff it against the recorded response when confirming the fix.)

None of these three clusters carries a `stub_path` or an `owned_by` entry in the replay report.

## Steps to Reproduce
1. Boot the emulator built from this checkout (the data listener answers and /__admin/health returns 200).
2. Replay fixture `es-engine-version-and-instance-catalog`, step `task#3`: GET /2021-01-01/opensearch/instanceTypeDetails/<EngineVersion> on the `es` endpoint and diff the InstanceTypeDetails list row-by-row against the recorded page — the InstanceType at each index, its InstanceRole list, and WarmEnabled/AdvancedSecurityEnabled diverge from index [2] onwards.
3. Replay fixture `opensearch-domain-version-capacity-and-software-update-management`, step `task#5`: the same GET performed during the domain version/capacity flow, and diff InstanceTypeDetails the same way — the same substitutions appear.
4. Replay fixture `es-engine-version-and-instance-catalog`, step `task#5`: GET /2021-01-01/opensearch/instanceTypeLimits/<EngineVersion>/t9.nonexistent.search. The response is 400 as recorded, but compare `$.message` to the recorded one: the bracketed enum value set after "Member must satisfy enum value set: " is not the OpenSearchPartitionInstanceType enum's membership/order.

## Resolution

Fixed in the `es`/`opensearch` instance-type catalog
(`services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/instance_types.rs`), which both
reads project:

1. The catalog publishes the compute-optimized half of its newest Graviton generation (`c8g`,
   `large` .. `24xlarge`) beside the general-purpose and memory-optimized halves it already
   published, so a generation is published whole. The recorded pages name `c8g.12xlarge.search`
   and `c8g.8xlarge.search`, and the recorded accepted-value set names `c8g.16xlarge.search`.
2. The dedicated-coordinator role is published for the compute-optimized line as well, and per
   instance TYPE rather than per family alone: a coordinator-capable family publishes it on the
   sizes up to `12xlarge` and reports the two other hot-tier roles alone above that. That is the
   one rule fitting every recorded role row available — `c5.large`, `c5.4xlarge`, `c7i.2xlarge`,
   `c8g.8xlarge`, `c8g.12xlarge`, `m7i.2xlarge` and `r7i.12xlarge` carry the role, while
   `c7i.16xlarge`, whose own family publishes it on every smaller size, does not.
3. The table holding the catalog is filled family by family in the order the service ADDED the
   families (a family's generation dates it) rather than by family name, so a bucket holding an
   older family beside a newer one lists the older one first. Required by the recorded pages:
   `r4.2xlarge.search` precedes `c8g.12xlarge.search` in the bucket they share and
   `om2.2xlarge.search` precedes `c8g.8xlarge.search` in theirs, while the previously recorded
   pairing of `r4.xlarge.search` ahead of `r6gd.16xlarge.search` holds under either order.

NOT closed by this change, so a later fixer can decide deliberately rather than re-discover. The
catalog's ORDER rule is confirmed and is not the open part: the table is 512 buckets wide, keyed on
the legacy `<family>.<size>.elasticsearch` spelling for the listing and on the hardware name
`<family>.<size>` for the accepted-value set, with a bucket's chain read oldest family first — the
recorded `c8g.12xlarge.search` hashes to the bucket `r4.2xlarge.search` sits in and
`c8g.8xlarge.search` to the one `om2.2xlarge.search` sits in, exactly where the recorded pages carry
them. What is open is MEMBERSHIP: the recorded pages place `c5.4xlarge.search` two rows and
`c7i.2xlarge.search` six rows EARLIER than this catalog does, so AWS publishes a few instance types
fewer than this catalog does in the buckets ahead of those rows (and accordingly in the refusal's
value set). Index arithmetic over the recorded anchors points at the bucket holding
`r4.2xlarge.search`, `r5.24xlarge.search` and `ultrawarm1.xlarge.search` — the recorded pages appear
to carry only two entries where this catalog publishes three, and the recorded row at [3] is the
entry of the NEXT bucket — but no recorded row names either of those two sizes, and both are values
the modelled `OpenSearchPartitionInstanceType` set declares, so nothing here establishes that the
service has stopped publishing them; a recording of one full page would settle both that and the
rest of the surplus.

Held by `tests/all/instance_type_size_scope.rs` (the generation's publication and the coordinator
ceiling) and the sibling catalog suites.
