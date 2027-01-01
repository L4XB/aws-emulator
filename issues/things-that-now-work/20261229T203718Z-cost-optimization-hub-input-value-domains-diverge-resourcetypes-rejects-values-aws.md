Issue-Source: trace-sweep-divergence
Issue-Trace: cost-optimization-hub-recommendation-summaries-filter-bound-errors
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-optimization-hub-recommendation-summaries-filter-bound-errors cost-optimization-hub-recommendation-summaries-filter-validation-errors cost-optimization-hub-efficiency-metrics-max-results-bounds
Issue-Shape-Id: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Key: cost-optimization-hub|ListRecommendationSummaries|4xx->4xx|$.fields[*].message
Issue-Related: 20261229T203718Z-cost-optimization-hub-validationexception-field-entries-render-enum-value-sets-and.md
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Trace-Services: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: 1c1c9d0721c2b0b1e1629cb76d20c6683c756531

# Input value domains diverge: resourceTypes rejects values AWS accepts and the maxResults bound never reports

> _Note: this issue was identified against the code base at commit `1c1c9d0721c2b0b1e1629cb76d20c6683c756531`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecommendationSummaries

## Description
Two causes, one shared fault: the set of values the emulator ACCEPTS for an input member is not the set AWS accepts. In one direction it refuses values AWS serves; in the other it serves a value AWS refuses. Both show up in the `fields` list of the 400 `ValidationException`.

Cause 1 of 2: the accepted value set for `filter.resourceTypes` is missing seven resource types AWS accepts (fixture cost-optimization-hub-recommendation-summaries-filter-bound-errors, step task#10; the same cluster also covers cost-optimization-hub-recommendation-summaries-filter-validation-errors#task#1).
  AWS: Smithy: Filter.resourceTypes targets ResourceTypeList (@length 1..100) of the ResourceType enum; the on-disk model declares 25 values. The RECORDED AWS refusal advertises 32 — the 25 plus ApplicationELB, DatabaseSavingsPlans, EMRCluster, MSKCluster, NetworkELB, OpenSearchDomain and RedshiftCluster — so the wire value set is WIDER than the published enum, and the recording is the authority here (recorded behavior only for the seven extra values). Recorded response: 400, fields[0].message = "Member must satisfy constraint: [Member must satisfy enum value set: [EcsService, DocumentDBCluster, ElastiCacheReservedInstances, Ec2ReservedInstances, NatGateway, OpenSearchReservedInstances, RedshiftReservedInstances, ElastiCacheCluster, DynamoDBTable, RdsDbInstanceStorage, ComputeSavingsPlans, RedshiftCluster, SageMakerSavingsPlans, Ec2Instance, DynamoDbReservedCapacity, ApplicationELB, DatabaseSavingsPlans, SageMakerEndpoint, NetworkELB, EMRCluster, EbsVolume, RdsDbInstance, MSKCluster, RdsReservedInstances, OpenSearchDomain, MemoryDbReservedInstances, Ec2InstanceSavingsPlans, MemoryDBCluster, Ec2AutoScalingGroup, WorkSpaces, AuroraDbClusterStorage, LambdaFunction]]". Fixed text: `Member must satisfy constraint: [Member must satisfy enum value set: [<set>]]`; variable part: the accepted set for the member.
  Emulator: 400 with the same fieldName and wrapper but a 25-value set — exactly the published enum, in model declaration order. Because the set is also what the member is JUDGED against, the emulator refuses any request filtering by one of the seven missing types.
  Why: this is not only a message defect. A client that filters recommendations by resourceTypes=["EMRCluster"], ["MSKCluster"], ["ApplicationELB"], ["NetworkELB"], ["OpenSearchDomain"], ["RedshiftCluster"] or ["DatabaseSavingsPlans"] gets a 200 with results from AWS and a 400 ValidationException from the emulator, so working code fails against the emulator. And a client that reads the advertised set to drive a picker offers seven fewer choices than AWS has.
  Fix: the accepted value set for this member, in the service's input validation. This service already has the seam for exactly this case — src/service.rs:99-107 documents that "the value set an enum member is judged against is the set the SERVICE accepts on the wire, which can be wider than the published enum", to be kept off the schema with `skip_validation` and checked by the handler's `not_in_enum` (src/service.rs:499-520), as is already done for UpdateEnrollmentStatus.status. `filter.resourceTypes` is still being judged by the schema's constraint walk against the narrow published enum instead.
  Traces: cost-optimization-hub-recommendation-summaries-filter-bound-errors#task#10, cost-optimization-hub-recommendation-summaries-filter-validation-errors#task#1.

Cause 2 of 2: `ListEfficiencyMetrics` never reports an out-of-range `maxResults` when another member is also invalid (fixture cost-optimization-hub-efficiency-metrics-max-results-bounds, step task#5).
  AWS: Smithy: ListEfficiencyMetrics.maxResults carries its own @range min 0 max 1000, overriding the MaxResults shape's 0..100; error ValidationException @httpError 400. AWS accumulates EVERY invalid member into one field list: the recorded response is 400 with fields = [{"fieldName": "maxResults", "message": "Member must have value less than or equal to 1000"}, {"fieldName": "granularity", "message": "Member must satisfy enum value set: [Monthly, Daily]"}]. Fixed text of the first entry: `Member must have value less than or equal to <max>`, with the bound (1000) taken from the member's declared @range.
  Emulator: 400 with a single entry, {"fieldName": "granularity", "message": "Member must satisfy enum value set: [Daily, Monthly]"} — the maxResults violation is absent entirely.
  Why: the request violates two rules and the emulator reports one, so a client that fixes every member the refusal names and retries is refused again for a member it was never told about. Worse, the omission is structural, not cosmetic: the page-size bound is enforced in a layer that is skipped whenever any model-declared constraint already failed, so for this class of request the 0..1000 bound is effectively unenforced.
  Fix: the split between the pre-dispatch constraint walk and the handler's own checks. `InModelledEnvelope::run` (src/service.rs:257-273) answers the walk's violations and returns BEFORE the handler runs, while the member's own @range is checked only inside the handler (src/ops/list_efficiency_metrics.rs:234-242, `crate::service::out_of_range`). The member-level bound has to be collected alongside the walk's violations so one response carries both, with maxResults ordered ahead of granularity as AWS orders it. Note the open issue "The maxResults case comment points at rejection_fidelity for the 0..1000 page-size bound…" concerns the ListEnrollmentStatuses comment, not this ListEfficiencyMetrics reporting gap, and does not cover it.
  Traces: cost-optimization-hub-efficiency-metrics-max-results-bounds#task#5.

(The enum-value ORDERING visible in both causes' messages is filed separately as the declaration-order bundle; closing that one does not close either cause here.)

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 80 steps, 71 passed, 9 mismatched). Both clusters are verdict=mismatch, expected_status 400, actual_status 400.

1) cost-optimization-hub-recommendation-summaries-filter-bound-errors#task#10 (also affects cost-optimization-hub-recommendation-summaries-filter-validation-errors#task#1), ListRecommendationSummaries — $.fields[0].message value_mismatch:
   expected 'Member must satisfy constraint: [Member must satisfy enum value set: [EcsService, DocumentDBCluster, ElastiCacheReservedInstances, Ec2ReservedInstances, NatGateway, OpenSearchReservedInstances, RedshiftReservedInstances, ElastiCacheCluster, DynamoDBTable, RdsDbInstanceStorage, ComputeSavingsPlans, RedshiftCluster, SageMakerSavingsPlans, Ec2Instance, DynamoDbReservedCapacity, ApplicationELB, DatabaseSavingsPlans, SageMakerEndpoint, NetworkELB, EMRCluster, EbsVolume, RdsDbInstance, MSKCluster, RdsReservedInstances, OpenSearchDomain, MemoryDbReservedInstances, Ec2InstanceSavingsPlans, MemoryDBCluster, Ec2AutoScalingGroup, WorkSpaces, AuroraDbClusterStorage, LambdaFunction]]' (32 values)
   got 'Member must satisfy constraint: [Member must satisfy enum value set: [Ec2Instance, LambdaFunction, EbsVolume, EcsService, Ec2AutoScalingGroup, Ec2InstanceSavingsPlans, ComputeSavingsPlans, SageMakerSavingsPlans, Ec2ReservedInstances, RdsReservedInstances, OpenSearchReservedInstances, RedshiftReservedInstances, ElastiCacheReservedInstances, RdsDbInstanceStorage, RdsDbInstance, AuroraDbClusterStorage, DynamoDbReservedCapacity, MemoryDbReservedInstances, NatGateway, DynamoDBTable, ElastiCacheCluster, MemoryDBCluster, DocumentDBCluster, WorkSpaces, SageMakerEndpoint]]' (25 values)
   Set difference (expected minus actual): ApplicationELB, DatabaseSavingsPlans, EMRCluster, MSKCluster, NetworkELB, OpenSearchDomain, RedshiftCluster. The actual 25 are exactly the model's ResourceType values in declaration order (smithy_query query=shape shape=ResourceType).

2) cost-optimization-hub-efficiency-metrics-max-results-bounds#task#5, ListEfficiencyMetrics:
   $.fields[0]: missing — expected {'fieldName': 'maxResults', 'message': 'Member must have value less than or equal to 1000'}, got {'fieldName': 'granularity', 'message': 'Member must satisfy enum value set: [Daily, Monthly]'}
   $.fields[1]: missing — expected {'fieldName': 'granularity', 'message': 'Member must satisfy enum value set: [Monthly, Daily]'}, got None
   i.e. AWS returned two field entries (maxResults then granularity) and the emulator returned one (granularity only).
   Model: smithy_query query=operation operation=ListEfficiencyMetrics reports maxResults with range {min 0, max 1000} (the MaxResults shape itself is 0..100), which is the 1000 in AWS's message.

Code sites: services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/src/service.rs:257-273 (`InModelledEnvelope::run` returns the walk's refusal before the handler runs); src/service.rs:291-307 (`refused_by`, the walk); src/service.rs:465-487 (`out_of_range`); src/service.rs:499-520 (`not_in_enum`, the wire-value-set seam) and src/service.rs:99-107 (its documented purpose); src/ops/list_efficiency_metrics.rs:234-242 and :380-383 (MAX_RESULTS_MAX = 1000, checked only inside `handle`).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Call ListRecommendationSummaries with groupBy set and filter.resourceTypes = ["EMRCluster"] (or MSKCluster, ApplicationELB, NetworkELB, OpenSearchDomain, RedshiftCluster, DatabaseSavingsPlans). AWS serves the filtered summaries; the emulator answers 400 ValidationException with fields[0].fieldName = "resourceTypes".
3. Call ListRecommendationSummaries with groupBy set and filter.resourceTypes containing a genuinely unknown value, and compare the advertised set in fields[0].message against AWS's 32-value set — seven values are missing.
4. Call ListEfficiencyMetrics with maxResults = 1001 AND granularity set to a value outside the enum. AWS answers 400 with two fields entries, maxResults ("Member must have value less than or equal to 1000") first and granularity second; the emulator answers 400 with the granularity entry only.
5. Or re-run replay_wire_corpus() and inspect fixtures cost-optimization-hub-recommendation-summaries-filter-bound-errors (task#10), cost-optimization-hub-recommendation-summaries-filter-validation-errors (task#1) and cost-optimization-hub-efficiency-metrics-max-results-bounds (task#5).
