Issue-Source: trace-sweep-divergence
Issue-Trace: cluster-trust-bundle-rotation-and-kro-capability-lifecycle
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cluster-trust-bundle-rotation-and-kro-capability-lifecycle eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|CreateCapability|2xx->4xx|$.capability
Issue-Key: eks|CreateCapability|2xx->4xx|status
Issue-Key: eks|DescribeCapability|2xx->4xx|$
Issue-Key: eks|DescribeCapability|2xx->4xx|$.capability
Issue-Key: eks|DescribeCapability|2xx->4xx|$.capability.status
Issue-Key: eks|DescribeCapability|2xx->4xx|status
Issue-Key: eks|ListCapabilities|2xx->2xx|$.capabilities[*]
Issue-Key: eks|UpdateCapability|2xx->4xx|$.update
Issue-Key: eks|UpdateCapability|2xx->4xx|status
Issue-Key: eks|DeleteCapability|2xx->4xx|$.capability
Issue-Key: eks|DeleteCapability|2xx->4xx|status
Issue-Key: eks|CreateCapability|2xx->2xx|$.capability.arn
Issue-Key: eks|CreateCapability|2xx->2xx|$.capability.configuration
Issue-Key: eks|DescribeCapability|2xx->2xx|$.capability.configuration
Issue-Key: eks|DescribeCapability|2xx->2xx|$.capability.version
Issue-Key: eks|CreateCapability|4xx->4xx|$.clusterName
Issue-Key: eks|CreateCapability|4xx->4xx|$.message
Issue-Key: eks|CreateCapability|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: eks|CreateCapability|4xx->4xx|status
Issue-Key: eks|ListCapabilities|2xx->2xx|$.capabilities[*].version
Issue-Key: eks|DeleteCapability|2xx->2xx|$.capability.configuration
Issue-Key: eks|DeleteCapability|2xx->2xx|$.capability.version
Issue-Commit: 8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7

# eks capability lifecycle diverges: create refused, reads omit configuration and version, wrong limit error

> _Note: this issue was identified against the code base at commit `8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCapability

## Description
Ten net-new wire divergences in the EKS managed-capability API (CreateCapability / DescribeCapability / ListCapabilities / UpdateCapability / DeleteCapability). All ten are mismatches reported by the wire replay against the eks service; none is marked owned by an open issue. The nearest open issues are 20261117T115837Z-eks-5-net-new-root-causes-request-shape.md (CreateCapability deletePropagationPolicy enum validated after the cluster lookup — a behavioral finding, a different cause) and 20261209T124555Z-cloudformation-eks-eks-cloudformation-aws-eks-capability-and-aws-eks.md (AWS::EKS::Capability unregistered in CloudFormation); neither covers any cause below.

Cause 1 of 10: CreateCapability on a cluster that is carrying a rotated/trust-bundle configuration is refused 400 instead of creating the capability.
AWS: Smithy — CreateCapability POST /clusters/{clusterName}/capabilities, http code 200, output {capability: Capability}; modeled client errors are AccessDeniedException (403), InvalidParameterException (400), InvalidRequestException (400), ResourceInUseException (409), ResourceLimitExceededException (400). Recorded behavior: a well-formed create (capabilityName, type=KRO, roleArn, deletePropagationPolicy=RETAIN, tags) answers 200 with capability.status 'CREATING', capability.arn, capability.clusterName, capability.type, capability.roleArn, capability.configuration present (its per-type members null when unset), capability.health.issues [], capability.tags echoed, createdAt/modifiedAt and deletePropagationPolicy 'RETAIN'.
Emulator: the same create is answered HTTP 400 with no capability member at all.
Why: the client cannot create a capability on that cluster, so every subsequent step of the capability lifecycle (describe, list, update, delete) is unreachable — the whole feature is unusable rather than partly wrong.
Fix: the CreateCapability handler and its validation in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_capability.rs) — accept the modeled input on a cluster in this state and persist the capability.
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#15.

Cause 2 of 10: DescribeCapability answers 404 ResourceNotFoundException for a capability the client just created, and it never reaches ACTIVE.
AWS: Smithy — DescribeCapability GET /clusters/{clusterName}/capabilities/{capabilityName}, code 200, output {capability: Capability}; ResourceNotFoundException (404) is reserved for a capability that does not exist. Capability.status documents CREATING -> ACTIVE as the normal settle path. Recorded behavior: polling describe after a create returns 200 and the status transitions to 'ACTIVE' with version populated, configuration present and health.issues [].
Emulator: describe is answered 404 with body {"__type": "ResourceNotFoundException", "message": "The requested resource does not exist."}, and the poll for status ACTIVE is capped at 180s after 13 attempts with no capability ever returned.
Why: a client waiting for a capability to settle spends its whole budget and then mis-classifies a created resource as deleted/never-created; a 404 is a terminal signal for most SDK retry policies.
Fix: DescribeCapability's state lookup in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_capability.rs) plus the capability state machine that must advance CREATING -> ACTIVE.
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#16 (and task#20 in the same fixture).

Cause 3 of 10: ListCapabilities returns an empty list for a cluster that has a capability.
AWS: Smithy — ListCapabilities GET /clusters/{clusterName}/capabilities, output {capabilities: CapabilitySummaryList, nextToken}; CapabilitySummary carries capabilityName, arn, type, status, version, createdAt, modifiedAt. Recorded behavior: the created capability appears as one summary with status 'ACTIVE' and a populated version.
Emulator: capabilities[0] is absent — the list is served with no entry for the existing capability.
Why: a client enumerating a cluster's capabilities concludes none is installed and re-creates it (or skips cleanup), so list-driven reconciliation loops never converge.
Fix: ListCapabilities' projection over capability state in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/list_capabilities.rs).
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#17.

Cause 4 of 10: UpdateCapability answers 404 instead of returning an Update.
AWS: Smithy — UpdateCapability POST /clusters/{clusterName}/capabilities/{capabilityName}, code 200, output {update: Update}; ResourceNotFoundException (404) only when the capability does not exist. Recorded behavior: changing roleArn answers 200 with update.status 'InProgress', update.type 'CapabilityUpdate', update.params [{type: 'RoleArn', value: <the roleArn from the request>}], update.createdAt, update.errors [] and update.cancellation null.
Emulator: the call is answered 404 with no update member.
Why: the capability's role can never be rotated, and the client sees a resource it is holding a handle to reported as missing.
Fix: the UpdateCapability handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/update_capability.rs) — resolve the capability and emit the CapabilityUpdate Update record.
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#18.

Cause 5 of 10: DeleteCapability answers 404 instead of returning the capability in DELETING.
AWS: Smithy — DeleteCapability DELETE /clusters/{clusterName}/capabilities/{capabilityName}, code 200, output {capability: Capability}. Recorded behavior: the delete answers 200 and echoes the capability with status 'DELETING', its roleArn (the updated one), version, configuration, tags, health.issues [] and deletePropagationPolicy 'RETAIN'.
Emulator: the delete is answered 404 with no capability member.
Why: the client cannot drive or observe teardown; a 404 on delete is indistinguishable from an already-deleted resource, so cleanup assertions and idempotent-delete logic both break.
Fix: the DeleteCapability handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/delete_capability.rs).
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#21.

Cause 6 of 10: the capability ARN is built in the wrong format and CreateCapability omits capability.configuration.
AWS: Smithy — Capability.arn is 'The Amazon Resource Name (ARN) of the capability'; Capability.configuration targets CapabilityConfigurationResponse. Recorded behavior: the ARN has the form arn:aws:eks:<region>:<account>:capability/<clusterName>/<lowercased capability type>/<capabilityName>/<uuid>, i.e. four path segments after 'capability/', and the create response carries a configuration object whose per-type members (argoCd, ack, sageMakerHyperPod) are present and null when unset.
Emulator: the ARN is arn:aws:eks:<region>:<account>:capability/<clusterName>/<capabilityName> — the type segment and the resource uuid are missing — and capability.configuration is absent from the response.
Why: the ARN is the capability's identity in IAM policy, tagging and cross-service references; a two-segment ARN never matches a resource pattern written for the real format, and a client that reads configuration.<type> off the create response gets a null-pointer/KeyError instead of a present-but-empty object.
Fix: capability ARN construction and the Capability serializer in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_capability.rs and the shared Capability rendering).
Traces: eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#10.

Cause 7 of 10: DescribeCapability omits capability.version and capability.configuration.
AWS: Smithy — Capability.version is 'The version of the capability software that is currently running'; Capability.configuration is the per-type configuration object. Recorded behavior: describe on an active capability returns a populated version string and a configuration object with its per-type members present (null when unset).
Emulator: both members are absent from the 200 response.
Whey: suppressed. Why: a client that pins or compares the running capability version, or that round-trips configuration into UpdateCapability, has nothing to read and either crashes or re-submits an empty configuration.
Fix: the Capability serializer used by DescribeCapability in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_capability.rs) — populate version from capability state and always emit configuration.
Traces: eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#26.

Cause 8 of 10: a second capability of an already-installed type is refused with the wrong error class, status and message.
AWS: Smithy — CreateCapability models both ResourceInUseException (409) and ResourceLimitExceededException (400); ResourceLimitExceededException is documented 'You have encountered a service limit on the specified resource' and carries clusterName, nodegroupName, subscriptionId, message. Recorded behavior: creating a second KRO capability on a cluster that already has one is refused HTTP 400 with x-amzn-errortype 'ResourceLimitExceededException' and the message 'Capability of type KRO exceeded limit for cluster' — fixed text 'Capability of type ' + <the capability type from the request> + ' exceeded limit for cluster' — and the body does NOT set clusterName.
Emulator: HTTP 409 with x-amzn-errortype 'ResourceInUseException', clusterName set to the cluster from the request, and the message 'Cluster <clusterName> already has a capability of type <type>: <existing capabilityName>'.
Why: the two errors mean different things to a client — ResourceInUseException/409 reads as a transient conflict worth retrying, ResourceLimitExceededException/400 reads as a quota that must be raised or a resource that must be removed. The emulator sends a retryable-looking conflict for a quota condition, so clients loop instead of failing fast, and error-code branches take the wrong arm.
Fix: the duplicate-type check in the CreateCapability handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_capability.rs) — raise ResourceLimitExceededException (400) with EKS's sentence and without the clusterName member.
Traces: eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#27.

Cause 9 of 10: ListCapabilities omits version on the summaries it does return.
AWS: Smithy — CapabilitySummary.version, 'The version of the capability software that is currently running'. Recorded behavior: each returned summary carries a version string.
Emulator: capabilities[0].version is absent from the 200 response.
Why: a client that enumerates capabilities to report or to decide on an upgrade has no version to compare and treats every capability as unversioned.
Fix: the CapabilitySummary projection in ListCapabilities in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/list_capabilities.rs).
Traces: eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#28.

Cause 10 of 10: DeleteCapability omits capability.version and capability.configuration from its echo.
AWS: Smithy — DeleteCapability output {capability: Capability}, which includes version and configuration. Recorded behavior: the 200 delete response echoes the capability with a populated version and a configuration object with its per-type members present.
Emulator: both members are absent from the 200 delete response.
Why: a client that records what it tore down (for audit or for re-create) loses the version and configuration of the deleted capability.
Fix: the Capability serializer used by DeleteCapability in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/delete_capability.rs).
Traces: eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#29.

## Evidence
Cause 1 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#15 CreateCapability: status expected 200, got 400; $.capability missing (expected the full Capability with status 'CREATING', got None).
Cause 2 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#16 DescribeCapability: status expected 200, got 404; body got {'__type': 'ResourceNotFoundException', 'message': 'The requested resource does not exist.'}; $.capability.status poll not in ['ACTIVE'] after 13 attempt(s), capped at 180s (expected 'ACTIVE', got None). Same cluster: task#20.
Cause 3 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#17 ListCapabilities: $.capabilities[0] missing (expected the summary with status 'ACTIVE' and a version, got None).
Cause 4 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#18 UpdateCapability: status expected 200, got 404; $.update missing (expected {status 'InProgress', type 'CapabilityUpdate', params [{type 'RoleArn', value <roleArn>}], errors [], cancellation None}).
Cause 5 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#21 DeleteCapability: status expected 200, got 404; $.capability missing (expected status 'DELETING').
Cause 6 — eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#10 CreateCapability: $.capability.arn value_mismatch — expected '.../capability/<cluster>/kro/<capabilityName>/<uuid>', got '.../capability/<cluster>/<capabilityName>'; $.capability.configuration missing (expected {'argoCd': None, 'ack': None, 'sageMakerHyperPod': None}, got None).
Cause 7 — eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#26 DescribeCapability: $.capability.version missing; $.capability.configuration missing (expected {'argoCd': None, 'ack': None}).
Cause 8 — eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#27 CreateCapability: status expected 400, got 409; $headers.x-amzn-errortype expected 'ResourceLimitExceededException', got 'ResourceInUseException'; $.message expected 'Capability of type KRO exceeded limit for cluster', got 'Cluster <clusterName> already has a capability of type KRO: <capabilityName>'; $.clusterName expected absent, got the cluster name.
Cause 9 — eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#28 ListCapabilities: $.capabilities[0].version missing.
Cause 10 — eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#29 DeleteCapability: $.capability.version missing; $.capability.configuration missing.

## Steps to Reproduce
1. Replay fixture cluster-trust-bundle-rotation-and-kro-capability-lifecycle and inspect steps task#15 (CreateCapability), task#16 and task#20 (DescribeCapability), task#17 (ListCapabilities), task#18 (UpdateCapability), task#21 (DeleteCapability).
2. Replay fixture eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle and inspect steps task#10 (CreateCapability ARN/configuration), task#26 (DescribeCapability), task#27 (duplicate-type CreateCapability), task#28 (ListCapabilities), task#29 (DeleteCapability).
3. By hand: create an EKS cluster and wait for ACTIVE; eks.create_capability(clusterName=<cluster>, capabilityName=<name>, type='KRO', roleArn=<role>, deletePropagationPolicy='RETAIN', tags={'purpose':'probe'}) — expect 200 with capability.status 'CREATING', a four-segment capability ARN and a present configuration object.
4. Poll eks.describe_capability(clusterName=<cluster>, capabilityName=<name>) until status 'ACTIVE' — expect 200 with version and configuration populated.
5. eks.list_capabilities(clusterName=<cluster>) — expect one summary carrying version.
6. eks.update_capability(clusterName=<cluster>, capabilityName=<name>, roleArn=<other role>) — expect 200 with update.type 'CapabilityUpdate' and params [{type:'RoleArn'}].
7. eks.create_capability(... type='KRO' ...) a second time on the same cluster — expect 400 ResourceLimitExceededException 'Capability of type KRO exceeded limit for cluster' with no clusterName member.
8. eks.delete_capability(clusterName=<cluster>, capabilityName=<name>) — expect 200 with capability.status 'DELETING' and version/configuration present.
