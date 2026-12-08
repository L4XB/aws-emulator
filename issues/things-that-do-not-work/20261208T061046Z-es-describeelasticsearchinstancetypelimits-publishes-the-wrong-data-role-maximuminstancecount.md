Issue-Source: trace-sweep-divergence
Issue-Trace: elasticsearch-service-domain-validation-and-instance-type-limits-errors
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticsearch-service-domain-validation-and-instance-type-limits-errors
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|DescribeElasticsearchInstanceTypeLimits|2xx->2xx|$.LimitsByRole.data.InstanceLimits.InstanceCountLimits.MaximumInstanceCount
Issue-Commit: ef6bf96a01fe35771eb80f05494e48005ab83e55

# es DescribeElasticsearchInstanceTypeLimits publishes the wrong data-role MaximumInstanceCount for a burstable instance type

> _Note: this issue was identified against the code base at commit `ef6bf96a01fe35771eb80f05494e48005ab83e55`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeElasticsearchInstanceTypeLimits

## Description
This issue carries ONE cause.

=== Cause 1 of 1: the data role's published MaximumInstanceCount is twice the service's quota for a burstable instance type ===

AWS: Smithy (com.amazonaws.elasticsearchservice): DescribeElasticsearchInstanceTypeLimits, GET /2015-01-01/es/instanceTypeLimits/{ElasticsearchVersion}/{InstanceType}, success 200 DescribeElasticsearchInstanceTypeLimitsResponse.LimitsByRole, a map of InstanceRole -> Limits. LimitsByRole's own documentation names the roles it is keyed by ("data: If the given InstanceType is used as data node, master: ... , ultra_warm: ..."). Limits.InstanceLimits.InstanceCountLimits carries MinimumInstanceCount and MaximumInstanceCount (both integer, default 0). Modelled errors: BaseException 400 (defaulted), ValidationException 400, InvalidTypeException 409, LimitExceededException 409, ResourceNotFoundException 409, InternalException 500. The model states the SHAPE of the answer but not the published FIGURES, so recorded behavior only for the value: the recording shows that for the burstable instance type this step asks about, the data role publishes MaximumInstanceCount 10 — i.e. the service caps the burstable class at ten data nodes per domain, not at the eighty it publishes for the non-burstable classes. The requirement is the published ceiling for the hardware CLASS the request names, read from the service's quota for that class; it is not this one recording's integer for its own sake.

Emulator: answers 200 with the right shape and the right role keys, but the data role's ceiling is doubled: replay reports "$.LimitsByRole.data.InstanceLimits.InstanceCountLimits.MaximumInstanceCount: value_mismatch (expected 10, got 20)" (expected_status 200, actual_status 200, verdict mismatch). Every other member of the answer agrees, so this is a catalog VALUE defect and not a shape or status one. The source of the 20 is explicit in the shared catalog: `MAXIMUM_BURSTABLE_DATA_NODE_COUNT: i32 = 20`, selected by `maximum_data_node_count()` whenever the type's family is in `BURSTABLE_FAMILIES`, with its doc comment asserting "the documented quota states twenty data nodes for that class where it states eighty for every other". The recorded wire says that class's figure is ten.

Why: this operation is the published statement a client sizes a cluster from — the console and sizing tooling read MaximumInstanceCount here before choosing an InstanceCount. A client told the ceiling is 20 for a burstable type will offer, and will attempt, cluster sizes above the ten the real service permits, and its own pre-flight check against the published ceiling passes where AWS would refuse the create. Because the same constant is the ONE reading of the ceiling in this emulator (its doc comment says so: "the figure the catalog publishes and the figure any gate holds a cluster to cannot drift apart"), the emulator also ACCEPTS burstable data-node counts of 11..=20 on domain configuration, so neither the published limit nor the enforcement of it matches AWS.

Fix: the shared instance-type limit catalog, not the handler or the serializer. The ceiling for the burstable class must be the service's published burstable data-node quota for the data role; the non-burstable ceiling is unaffected. The es 2015-01-01 surface only restates the shared catalog's answer in its own shapes, so the correction belongs in the catalog both surfaces read, and fixing it there also corrects the OpenSearch 2021-01-01 surface's DescribeInstanceTypeLimits and the configuration gate that holds a cluster to the same figure.

Traces: elasticsearch-service-domain-validation-and-instance-type-limits-errors#task#1 (affected_count 1).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 10 fixtures replayed, 159 steps (26 passed, 133 mismatched, 0 errored, 0 blocked), score 16.4%, divergence_count=3. The other two clusters (DescribePackages, GetPackageVersionHistory) carry owned_by=["20261207T025200Z-es-published-package-catalog-diverges-describepackages-serves-emulator.md"] and are NOT part of this issue. This cluster carries service="es", stub_path="", stub_service="", owned_by=[].

Cluster: fixture elasticsearch-service-domain-validation-and-instance-type-limits-errors, step task#1, operation DescribeElasticsearchInstanceTypeLimits, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1 (affected: elasticsearch-service-domain-validation-and-instance-type-limits-errors#task#1).
  divergence_key: service=es|DescribeElasticsearchInstanceTypeLimits|status=200->200|keys=$.LimitsByRole.data.InstanceLimits.InstanceCountLimits.MaximumInstanceCount
  detail: "$.LimitsByRole.data.InstanceLimits.InstanceCountLimits.MaximumInstanceCount: value_mismatch (expected 10, got 20)"

Model (smithy_query, services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json):
  DescribeElasticsearchInstanceTypeLimits — GET /2015-01-01/es/instanceTypeLimits/{ElasticsearchVersion}/{InstanceType}, code 200; input InstanceType (ESPartitionInstanceType enum, @httpLabel, required), ElasticsearchVersion (@httpLabel, required, pattern ^[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$|^OS_[0-9]{1,2}\.[0-9]{1,2}$), DomainName (@httpQuery domainName, @length 3..28); output LimitsByRole: map<InstanceRole, Limits>.
  Limits { StorageTypes: StorageTypeList, InstanceLimits: InstanceLimits, AdditionalLimits: AdditionalLimitList }; InstanceLimits { InstanceCountLimits }; InstanceCountLimits { MinimumInstanceCount: integer (default 0), MaximumInstanceCount: integer (default 0) }.

Code path that produces the 20:
  services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/ops/describe_elasticsearch_instance_type_limits.rs:239 — the success answer is `limits_by_role: Some(crate::state::instance_type_limits(&input.instance_type))`.
  services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/state/instance_type_limits.rs:128-133 — `instance_type_limits()` renames the type into the `.search` spelling and delegates to `opensearch::instance_type_limits`, restating each role's Limits in this model's shapes (no figures of its own).
  services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/instance_types.rs:1343 — `pub const MAXIMUM_BURSTABLE_DATA_NODE_COUNT: i32 = 20;` (doc: "the documented quota states twenty data nodes for that class where it states eighty for every other").
  services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/instance_types.rs:1350-1357 — `maximum_data_node_count()` returns MAXIMUM_BURSTABLE_DATA_NODE_COUNT when `instance_family(instance_type)` is in BURSTABLE_FAMILIES, else MAXIMUM_DATA_NODE_COUNT (80); its doc states it is "the ONE reading of that ceiling".
  services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/instance_types.rs:1636-1653 — that value is placed into InstanceCountLimits.maximum_instance_count for the data role, beside MINIMUM_DATA_NODE_COUNT (1), which the recording agrees with.

Per-run values: the expected 10 quoted above is the recorded published ceiling for the burstable class on the data role; it is cited as the figure the catalog must publish for that class of hardware, and no host, id or timestamp is part of this finding.

## Steps to Reproduce
1. git clone the repository and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus); filter the output with pattern '"operation": "DescribeElasticsearchInstanceTypeLimits"'. The cluster reproduces deterministically.
3. Re-replay elasticsearch-service-domain-validation-and-instance-type-limits-errors#task#1: GET /2015-01-01/es/instanceTypeLimits/{ElasticsearchVersion}/{InstanceType} for the burstable instance type the step names. The answer is 200 with LimitsByRole.data present.
4. Read $.LimitsByRole.data.InstanceLimits.InstanceCountLimits. MinimumInstanceCount agrees (1); MaximumInstanceCount is 20 where the recording is 10.
5. Confirm the class scope of the defect: ask the same operation for another size of the same burstable family and for a non-burstable type. Every burstable size reports the same (wrong) ceiling, while the non-burstable types report 80 — so the correction is to the burstable class's figure alone, on every release that offers the family.
6. Confirm the enforcement side moves with it: the same constant is the only reading of the ceiling, so after the fix a domain configuration asking for more burstable data nodes than the published ceiling must be refused rather than accepted.
7. The fix is confirmed when that fixture step replays clean and the non-burstable ceilings are unchanged.
