Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-workload-trusted-advisor-check-listings
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-workload-trusted-advisor-check-listings wellarchitected-profile-workload-association-lifecycle
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpdateWorkload|2xx->2xx|$.Workload.DiscoveryConfig.WorkloadResourceDefinition
Issue-Key: wellarchitected|UpdateWorkload|2xx->2xx|$.Workload.UpdatedAt
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.DiscoveryConfig.WorkloadResourceDefinition
Issue-Related: 20261209T084836Z-wellarchitected-workload-profile-association-drops-profile-metadata-prioritizedriskcounts-and.md
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# Workload timestamps carry sub-second precision and UpdateWorkload loses WorkloadResourceDefinition

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateWorkload

## Description
Three causes, one shared fault in the workload serializer/state: Timestamp members are emitted with sub-second precision, and the workload's DiscoveryConfig does not keep the WorkloadResourceDefinition the request set.

Cause 1 of 3: UpdateWorkload drops DiscoveryConfig.WorkloadResourceDefinition and returns a fractional UpdatedAt.
AWS: Smithy Workload.DiscoveryConfig targets WorkloadDiscoveryConfig {TrustedAdvisorIntegrationStatus, WorkloadResourceDefinition: list<WorkloadResourceDefinition>} and the docs state the mode may be WORKLOAD_METADATA, APP_REGISTRY or both; the recorded 200 echoes back the WorkloadResourceDefinition list the request set. Workload.UpdatedAt targets Timestamp, and the recorded AWS responses for this service carry Timestamp members as whole epoch seconds (e.g. a lens CreatedAt of 1719497854).
Emulator: DiscoveryConfig comes back without WorkloadResourceDefinition, and UpdatedAt is a fractional epoch value, which fails the timestamp shape assertion.
Why: a client that sets the discovery mode cannot read it back, so it re-sends the update forever; and a client parsing timestamps as integral epoch seconds (or diffing them for equality) mis-handles the fractional form.
Fix: UpdateWorkload's handler/state for DiscoveryConfig, plus the shared Timestamp serializer.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#4.

Cause 2 of 3: GetWorkload reads back the same missing WorkloadResourceDefinition and fractional UpdatedAt.
AWS: DiscoveryConfig.WorkloadResourceDefinition present with the mode previously set; UpdatedAt whole epoch seconds.
Emulator: WorkloadResourceDefinition absent, UpdatedAt fractional.
Fix: as Cause 1, on the read path.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#5.

Cause 3 of 3: GetWorkload returns a fractional UpdatedAt on an unrelated workload read.
AWS: Workload.UpdatedAt as whole epoch seconds.
Emulator: a fractional epoch value — the same serializer defect, reached through a different fixture, which is why it is listed as its own cause.
Fix: the shared Timestamp serializer.
Traces: wellarchitected-profile-workload-association-lifecycle#task#14.

## Evidence
Cause 1: expected $.Workload.DiscoveryConfig.WorkloadResourceDefinition ['WORKLOAD_METADATA'] (the value the request set); actual missing. $.Workload.UpdatedAt failed the timestamp shape assertion — actual 1796805692.5450926, a fractional epoch value, where recorded AWS timestamps are whole epoch seconds.
Cause 2: same two divergences on the GetWorkload read-back.
Cause 3: $.Workload.UpdatedAt actual 1796805672.4853988 — fractional epoch value.

## Steps to Reproduce
Replay the wellarchitected wire fixtures and inspect wellarchitected-workload-trusted-advisor-check-listings#task#4 (UpdateWorkload setting DiscoveryConfig with WorkloadResourceDefinition) and #task#5 (GetWorkload read-back), and wellarchitected-profile-workload-association-lifecycle#task#14 (GetWorkload). Compare DiscoveryConfig.WorkloadResourceDefinition against the request and the precision of every Timestamp member against the recorded responses.
