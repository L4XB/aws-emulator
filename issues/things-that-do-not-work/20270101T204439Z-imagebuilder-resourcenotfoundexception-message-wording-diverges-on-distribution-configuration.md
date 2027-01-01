Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs
Issue-Step: teardown#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs imagebuilder-create-distribution-configuration-rejects-an-unknown-region imagebuilder-distribution-configuration-accepts-an-empty-distribution-list imagebuilder-ibp-traj-cleanup-in-dependency-order imagebuilder-ibp-traj-distribution-config-mistakes
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|GetDistributionConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 115c7e79d0365cec4a91bbe6b0d018fd7d515ff3

# ImageBuilder ResourceNotFoundException message wording diverges on distribution-configuration lookups

> _Note: this issue was identified against the code base at commit `115c7e79d0365cec4a91bbe6b0d018fd7d515ff3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfiguration

## Description
Cause 1 of 1: GetDistributionConfiguration returns the wrong ResourceNotFoundException message text when the requested distribution-configuration ARN is not held by the Region.

AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json): GetDistributionConfiguration input member distributionConfigurationArn is @required @httpQuery with pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$; the service models ResourceNotFoundException (errorKind client, httpError 404, doc "At least one of the resources referenced by your request does not exist.") although this operation's own errors list omits it. The model does not fix the message string, so the message is recorded behavior only: for a distribution-configuration ARN that does not resolve, AWS answers HTTP 404 ResourceNotFoundException whose message is the fixed sentence "The resource ARN '<arn>' was not found." — the only variable part being <arn>, the distributionConfigurationArn value taken verbatim from the request. Nothing else in the sentence varies: it does not name the resource KIND, and it is phrased as a resource-ARN lookup miss, not as a missing required dependency.

Emulator: for the same request the emulator answers HTTP 404 (status matches) but with message "The following required resource 'DistributionConfiguration' cannot be found: '<arn>'." — i.e. the shared required-dependency sentence produced by crate::state::required_resource_not_found_message, which injects the resource kind ('DistributionConfiguration') and re-frames the miss as a missing required resource. Replay diff: $.message value_mismatch, expected "The resource ARN '<arn>' was not found.", got "The following required resource 'DistributionConfiguration' cannot be found: '<arn>'.".

Why: the HTTP status and error code are right, so a client sees a 404 ResourceNotFoundException, but the message body is a different sentence. Callers and test suites that assert on the not-found message (cleanup/idempotent-delete loops that confirm a configuration is gone by matching "was not found", log scrapers, and user-facing surfacing of the message) do not match it, so a correctly-deleted resource looks like an unexpected dependency failure. The divergence is systematic, not per-run: it reproduces on every teardown path that reads a deleted distribution configuration (6 clustered steps across 5 fixtures).

Fix: the not-found path of the GetDistributionConfiguration handler — it must emit the resource-ARN lookup sentence for a distribution-configuration ARN that this Region holds nothing under, instead of reusing the shared required-dependency message helper. Since the handler's doc comment says the same helper is used by update, delete, tagging writes and cross-resource references, check whether those routes are each supposed to carry the dependency sentence or the lookup sentence, and split the helper if the read path needs its own.

Traces: services/service-com-amazonaws-imagebuilder-imagebuilder/src/ops/get_distribution_configuration.rs lines 189-205 (the ResourceNotFoundException construction, message built by crate::state::required_resource_not_found_message). Failing fixtures/steps: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs#teardown#6 (representative), plus the cluster members imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs#teardown#7, imagebuilder-create-distribution-configuration-rejects-an-unknown-region#teardown#5, imagebuilder-distribution-configuration-accepts-an-empty-distribution-list#teardown#4, imagebuilder-ibp-traj-cleanup-in-dependency-order#task#19, imagebuilder-ibp-traj-distribution-config-mistakes#teardown#9.

## Evidence
Replay divergence key service=imagebuilder|GetDistributionConfiguration|status=404->404|keys=$.message; verdict mismatch; affected_count 6.
Expected status 404, actual status 404 (status agrees).
Expected body $.message: "The resource ARN 'arn:aws:imagebuilder:us-west-2:000000000000:distribution-configuration/sim2real-probe-ib-dist-license-8be3f215' was not found."
Actual body $.message:   "The following required resource 'DistributionConfiguration' cannot be found: 'arn:aws:imagebuilder:us-west-2:000000000000:distribution-configuration/sim2real-probe-ib-dist-license-8be3f215'."
Fixed text required: "The resource ARN '" + <arn> + "' was not found." — the account id, Region and configuration name inside the ARN above are values of this one recording, taken from the request's distributionConfigurationArn, not part of the required text. The emulator additionally injects the literal resource kind 'DistributionConfiguration', which AWS's sentence for this error does not contain.

## Steps to Reproduce
1. Replay fixture imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs against the emulator.
2. At step teardown#6 the fixture calls GET /GetDistributionConfiguration?distributionConfigurationArn=<arn of a distribution configuration that was deleted / never created in that Region>.
3. Observe HTTP 404 ResourceNotFoundException whose $.message is "The following required resource 'DistributionConfiguration' cannot be found: '<arn>'." instead of "The resource ARN '<arn>' was not found.".
4. The same divergence reproduces at imagebuilder-create-distribution-configuration-rejects-an-unknown-region#teardown#5, imagebuilder-distribution-configuration-accepts-an-empty-distribution-list#teardown#4, imagebuilder-ibp-traj-cleanup-in-dependency-order#task#19 and imagebuilder-ibp-traj-distribution-config-mistakes#teardown#9.
