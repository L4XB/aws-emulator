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
Issue-Commit: f4f8dad1fe807d66c4d27b7cc0ae2e99f33295ef

# es instance-type catalog diverges: ListInstanceTypeDetails rows and the DescribeInstanceTypeLimits enum refusal both name types AWS does not publish

> _Note: this issue was identified against the code base at commit `f4f8dad1fe807d66c4d27b7cc0ae2e99f33295ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
On the es surface the search instance-type catalog is generated instead of reproducing the service's, and the same generated set is what the DescribeInstanceTypeLimits validation refusal enumerates. 3 causes.

Cause 1 of 3: ListInstanceTypeDetails serves a different instance-type set, in a different order, with different node roles.
  AWS: Smithy: ListInstanceTypeDetails GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, code 200, output InstanceTypeDetails (InstanceType, EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole, AvailabilityZones). Recorded behavior only for contents: for an engine version AWS returns a fixed catalog of '<family>.<size>.search' types in a fixed order, each with the InstanceRole list that type supports.
  Emulator: a different type occupies each position (expected i4g.16xlarge.search at [8], got om2.2xlarge.search; expected r8gd.2xlarge.search at [14], got i2.2xlarge.search), and where a type does line up its InstanceRole differs (r6gd.16xlarge.search: expected ['data','master'], got ['data','master','coordinator']). 57 indices of the page are flagged.
  Why: a client enumerating supported types for a version to size or validate a domain offers unsupported types, omits supported ones, and mis-reports which roles a type can fill, so the CreateDomain/UpdateDomainConfig it builds from the list is refused.
  Fix: the instance-type catalog data behind the es ListInstanceTypeDetails handler (membership, order and role attribution).
  Traces: es-engine-version-and-instance-catalog#task#3.

Cause 2 of 3: the same divergence on the domain/version capacity read of the catalog.
  AWS: same operation, same fixed catalog for the engine version under test.
  Emulator: again substituted rows (expected i4g.16xlarge.search at [6], got c8g.8xlarge.search; expected r8gd.2xlarge.search at [12], got i2.2xlarge.search) plus the same extra 'coordinator' role on r6gd.16xlarge.search — 57 indices flagged.
  Why: as cause 1; this is the path a capacity/upgrade planning client takes.
  Fix: same catalog table.
  Traces: opensearch-domain-version-capacity-and-software-update-management#task#5.

Cause 3 of 3: the DescribeInstanceTypeLimits refusal for an out-of-enum instanceType enumerates the wrong value set.
  AWS: Smithy: DescribeInstanceTypeLimits GET /2021-01-01/opensearch/instanceTypeLimits/{EngineVersion}/{InstanceType}, InstanceType @httpLabel @required targeting the OpenSearchPartitionInstanceType enum; an off-enum label is refused HTTP 400 with the framework constraint message 'N validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<the service's enum values>]'. The fixed text and the member name come from the request; the bracketed list is the service's enum set.
  Emulator: the status (400) and the sentence form are right, but the bracketed enum value set it renders is not the service's — it lists types AWS does not publish for the member and orders/omits others, so $.message diverges for every off-enum instanceType.
  Why: a client (or a human) that reads the refusal to discover the legal values is handed a value list the service will not accept, and any test asserting the refusal text fails.
  Fix: render the modeled OpenSearchPartitionInstanceType enum set in the es DescribeInstanceTypeLimits validation refusal, instead of the emulator's generated instance-type catalog.
  Traces: es-engine-version-and-instance-catalog#task#5.

Related open issue that does NOT cover these clusters: 20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md (or1/om2/or2/oi2 offered on every OpenSearch release).

## Evidence
Replay of trace set simparity-wire-aws-v1:
- es-engine-version-and-instance-catalog#task#3 — ListInstanceTypeDetails 200/200; '$.InstanceTypeDetails[8]: missing (expected InstanceType i4g.16xlarge.search, InstanceRole [data,master]; got om2.2xlarge.search, InstanceRole [data])'; '[12] expected r6gd.16xlarge.search InstanceRole [data,master], got r6gd.16xlarge.search InstanceRole [data,master,coordinator]'; '[14] expected r8gd.2xlarge.search, got i2.2xlarge.search'; '[16] expected i4g.2xlarge.search, got m8g.xlarge.search'. 57 indices in divergence_key.
- opensearch-domain-version-capacity-and-software-update-management#task#5 — ListInstanceTypeDetails 200/200 (service=es); '[6] expected i4g.16xlarge.search, got c8g.8xlarge.search'; '[10] r6gd.16xlarge.search InstanceRole [data,master] vs [data,master,coordinator]'; '[12] expected r8gd.2xlarge.search, got i2.2xlarge.search'. 57 indices flagged.
- es-engine-version-and-instance-catalog#task#5 — DescribeInstanceTypeLimits 400/400, '$.message: value_mismatch' — expected "1 validation error detected: Value 't9.nonexistent.search' at 'instanceType' failed to satisfy constraint: Member must satisfy enum value set: [m6g.xlarge.search, im4gn.8xlarge.search, m3.xlarge.search, ...]"; the emulator answers the same sentence with a different bracketed value set. Status 400 and error class match; only the enumerated set diverges.
(The individual type names above are the recording's values filling the shape; the requirement is the catalog set/order/roles and the enum set rendered in the message.)

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Replay fixture es-engine-version-and-instance-catalog step task#3 (GET /2021-01-01/opensearch/instanceTypeDetails/<EngineVersion>) and diff InstanceTypeDetails positionally against the recorded page.
3. Replay fixture opensearch-domain-version-capacity-and-software-update-management step task#5 — same divergence on the capacity-planning read.
4. Replay es-engine-version-and-instance-catalog step task#5: GET /2021-01-01/opensearch/instanceTypeLimits/<EngineVersion>/t9.nonexistent.search and compare the bracketed enum value set in $.message with the recorded refusal.

## Resolution and residual divergence

Fixed in the es/opensearch instance-type catalog (`services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/instance_types.rs`): the catalog now publishes the Graviton storage-optimized family of the fourth NVMe generation and publishes no Graviton4 compute-optimized family, the table holding it is filled family by family BY NAME rather than by a generation grouping (so a previous generation sharing a bucket with a current one is listed first), and `InstanceRole` is the set the service publishes for each family rather than one derived from the family's instance class. Every row this report quotes now carries the recorded value — the OpenSearch page's [8], [12], [14] and [16] and the Elasticsearch page's [6], [10] and [12] — and the accepted-value set the DescribeInstanceTypeLimits refusal enumerates is the published catalog, whose recorded opening it reproduces. Held by `tests/all/instance_type_role_and_fill_order.rs` and the sibling catalog suites.

RESIDUAL, still tracked here rather than closed silently: the replay keys `es|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]` and `es|DescribeInstanceTypeLimits|4xx->4xx|$.message` still report divergences at further indices of the same pages. The replay withholds the recorded pages (it reports index numbers only), so the remaining rows — per-family role sets and size ladders of families this report does not quote — cannot be derived from anything readable in this repository. A later report with the recorded contents disclosed, or a new recording, is what those rows need.
