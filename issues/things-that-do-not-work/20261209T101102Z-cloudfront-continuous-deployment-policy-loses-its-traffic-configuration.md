Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-traffic-policy-weight-to-header-round-trip
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-traffic-policy-weight-to-header-round-trip
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateContinuousDeploymentPolicy|2xx->2xx|$.ContinuousDeploymentPolicy.ContinuousDeploymentPolicyConfig.SingleWeightPolicyConfig
Issue-Key: cloudfront|CreateContinuousDeploymentPolicy|2xx->2xx|$.ContinuousDeploymentPolicy.ContinuousDeploymentPolicyConfig.Type
Issue-Key: cloudfront|GetDistribution|2xx->2xx|$.Distribution.DistributionConfig.ContinuousDeploymentPolicyId
Issue-Key: cloudfront|GetContinuousDeploymentPolicy|2xx->2xx|$.ContinuousDeploymentPolicy.ContinuousDeploymentPolicyConfig.SingleWeightPolicyConfig
Issue-Key: cloudfront|GetContinuousDeploymentPolicy|2xx->2xx|$.ContinuousDeploymentPolicy.ContinuousDeploymentPolicyConfig.Type
Issue-Key: cloudfront|GetContinuousDeploymentPolicyConfig|2xx->2xx|$.ContinuousDeploymentPolicyConfig.SingleWeightPolicyConfig
Issue-Key: cloudfront|GetContinuousDeploymentPolicyConfig|2xx->2xx|$.ContinuousDeploymentPolicyConfig.Type
Issue-Key: cloudfront|UpdateContinuousDeploymentPolicy|2xx->2xx|$.ContinuousDeploymentPolicy.ContinuousDeploymentPolicyConfig.SingleHeaderPolicyConfig
Issue-Key: cloudfront|UpdateContinuousDeploymentPolicy|2xx->2xx|$.ContinuousDeploymentPolicy.ContinuousDeploymentPolicyConfig.Type
Issue-Key: cloudfront|GetContinuousDeploymentPolicyConfig|2xx->2xx|$.ContinuousDeploymentPolicyConfig.SingleHeaderPolicyConfig
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront continuous deployment policy loses its traffic configuration and its distribution association

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContinuousDeploymentPolicy

## Description
A continuous-deployment policy's traffic configuration never round-trips: the emulator accepts the config on create and update but serializes a `ContinuousDeploymentPolicyConfig` with no traffic-configuration content at all, and the policy id the client attaches to a distribution is not persisted either. Every read of the policy and of the distribution therefore reports a policy that routes no traffic. 6 net-new causes along one fixture's round trip.

AWS (shared by causes 1-5): a continuous-deployment policy's config carries its traffic configuration — the configuration type plus the type's parameters. Smithy: `ContinuousDeploymentPolicyConfig` = {StagingDistributionDnsNames (required), Enabled (required), TrafficConfig}; `TrafficConfig` = {Type (required, enum `ContinuousDeploymentPolicyType`), SingleWeightConfig, SingleHeaderConfig}; `ContinuousDeploymentSingleWeightConfig` = {Weight (required, float 0..0.15), SessionStickinessConfig}; the single-header form carries a Header and a Value. The recording serializes these under `ContinuousDeploymentPolicyConfig` as `Type` plus `SingleWeightPolicyConfig` / `SingleHeaderPolicyConfig`. The requirement is that whatever traffic configuration the request supplied is echoed on create, readable on get, and replaced on update — the element names and the configured Weight/IdleTTL/MaximumTTL/Header/Value are the request's values, not constants.

Cause 1 of 6: CreateContinuousDeploymentPolicy drops the traffic configuration from its response.
AWS: 201 with `ContinuousDeploymentPolicy.ContinuousDeploymentPolicyConfig` carrying the configuration type (single-weight) and that type's parameters (the requested Weight and SessionStickinessConfig IdleTTL/MaximumTTL).
Emulator: 201, but both the type element and the single-weight config element are absent from the payload.
Why: a client that reads the create response to confirm how traffic will be split sees a policy with no routing rule, and cannot tell a weight policy from a header policy.
Fix: CreateContinuousDeploymentPolicy's serializer and the state it stores for the policy — the traffic configuration must be retained and emitted.
Traces: cloudfront-traffic-policy-weight-to-header-round-trip#task#4.

Cause 2 of 6: the distribution's ContinuousDeploymentPolicyId is not persisted.
AWS: 200 and `Distribution.DistributionConfig.ContinuousDeploymentPolicyId` equal to the id of the policy the client associated with the distribution.
Emulator: 200 with `ContinuousDeploymentPolicyId` an empty string — the association was accepted but never stored.
Why: the distribution reports no continuous-deployment policy, so a client cannot verify (or later detach) the association; the staging rollout silently has no policy.
Fix: the distribution's state/update handler — persist and serialize `ContinuousDeploymentPolicyId`.
Traces: cloudfront-traffic-policy-weight-to-header-round-trip#task#5 (also #task#9).

Cause 3 of 6: GetContinuousDeploymentPolicy omits the traffic configuration.
AWS: 200 with the type and the single-weight parameters as created.
Emulator: 200 with both absent.
Fix: as Cause 1 (the stored policy carries nothing to emit).
Traces: cloudfront-traffic-policy-weight-to-header-round-trip#task#6.

Cause 4 of 6: GetContinuousDeploymentPolicyConfig omits the traffic configuration.
AWS: 200 with the type and the single-weight parameters.
Emulator: 200 with both absent.
Fix: as Cause 1.
Traces: cloudfront-traffic-policy-weight-to-header-round-trip#task#7.

Cause 5 of 6: UpdateContinuousDeploymentPolicy does not echo the replacement traffic configuration.
AWS: 200 with the config switched to the single-header form — the type plus the requested Header and Value.
Emulator: 200 with the type and the single-header config both absent.
Why: a client switching a rollout from weight-based to header-based cannot confirm the switch happened.
Fix: UpdateContinuousDeploymentPolicy's handler/serializer (shared with Cause 1).
Traces: cloudfront-traffic-policy-weight-to-header-round-trip#task#8.

Cause 6 of 6: GetContinuousDeploymentPolicyConfig after the update still omits the single-header configuration.
AWS: 200 with the type and the Header/Value of the updated policy.
Emulator: 200 with both absent.
Fix: as Cause 1 / Cause 5.
Traces: cloudfront-traffic-policy-weight-to-header-round-trip#task#10.

## Evidence
Replay of simparity-wire-aws-v1, fixture cloudfront-traffic-policy-weight-to-header-round-trip (expected -> actual, all statuses matching):
- task#4 CreateContinuousDeploymentPolicy: $.ContinuousDeploymentPolicy.ContinuousDeploymentPolicyConfig.SingleWeightPolicyConfig {'Weight':'0.1','SessionStickinessConfig':{'IdleTTL':'300','MaximumTTL':'600'}} -> None; .Type 'SingleWeight' -> None.
- task#5 GetDistribution: $.Distribution.DistributionConfig.ContinuousDeploymentPolicyId <policy id> -> '' (also task#9).
- task#6 GetContinuousDeploymentPolicy: SingleWeightPolicyConfig and Type -> None.
- task#7 GetContinuousDeploymentPolicyConfig: SingleWeightPolicyConfig and Type -> None.
- task#8 UpdateContinuousDeploymentPolicy: SingleHeaderPolicyConfig {'Header':'aws-cf-cd-variant','Value':'candidate'} and Type 'SingleHeader' -> None.
- task#10 GetContinuousDeploymentPolicyConfig: SingleHeaderPolicyConfig and Type -> None.
Smithy: ContinuousDeploymentPolicyConfig.TrafficConfig {Type required, SingleWeightConfig, SingleHeaderConfig}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /2020-05-31/continuous-deployment-policy with a single-weight traffic config (Weight 0.1, session stickiness 300/600): the 201 payload carries no type and no weight config.
3. Associate that policy id with a distribution, then GET /2020-05-31/distribution/{Id}: ContinuousDeploymentPolicyId comes back empty.
4. GET the policy and its /config: both omit the traffic configuration.
5. PUT the policy with a single-header config and GET /config again: still omitted.
6. Re-replay the fixture steps under Traces.
