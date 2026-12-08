Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-distribution-config-multi-region
Issue-Step: teardown#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-distribution-config-multi-region imagebuilder-ibp-traj-infra-config-before-instance-profile
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|GetDistributionConfiguration|4xx->4xx|$.message
Issue-Key: imagebuilder|CreateInfrastructureConfiguration|4xx->4xx|$.message
Issue-Commit: 9f403a1b3ffce73a5b84a967f030440f2ed62080

# imagebuilder refusal messages do not use AWS's wording: not-found and invalid-parameter templates both diverge

> _Note: this issue was identified against the code base at commit `9f403a1b3ffce73a5b84a967f030440f2ed62080`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfiguration

## Description
This issue carries TWO net-new root causes (Cause 1 of 2, Cause 2 of 2) found on the wire corpus simparity-wire-aws-v1, both on service `imagebuilder`. Neither cluster was marked blocked by an unimplemented scaffold stub and neither was marked OWNED by an open issue, so nothing already filed carries their replay keys. They share one fault: the emulator refuses with the correct HTTP status and the correct error code but formats the error MESSAGE with its own wording instead of the template AWS uses for that error class, so the fix belongs in the imagebuilder crate's error-message formatting, once per call site.

RELATED OPEN ISSUES, named up front so the fixer reconciles rather than flipping a shared formatter again. Open issue 20261202T193036Z-ec2-iam-imagebuilder-getdistributionconfiguration-on-a-directly-deleted.md (open) requires the OPPOSITE template from Cause 1 below — it requires the bare-ARN text for a direct own read of a distribution configuration this account created and deleted standalone — and it carries only a behavioral check id, not the wire replay key below, so it does not cover this. Open issue 20261201T123631Z-ec2-iam-imagebuilder-distribution-configuration-not-found-refusal.md (open) requires the resource-labelled template (as Cause 1 does) but from a behavioral check about a pipeline's referenced resources, and likewise carries no wire replay key. The global wording has already been flipped more than once (resolved 20261118T174922Z -> labelled, resolved 20261125T084656Z -> bare-ARN, and the emulator currently serves bare-ARN on this wire path). Do NOT flip the one shared formatter a further time: the recordings require BOTH templates for distribution configurations, so the template has to be selected per call site.

=== Cause 1 of 2: GetDistributionConfiguration not-found refusal uses the bare-ARN message where this recording requires AWS's resource-labelled template ===
Fixture: imagebuilder-distribution-config-multi-region, step teardown#6.

AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json): GetDistributionConfiguration is GET /GetDistributionConfiguration, success 200, with one required httpQuery member distributionConfigurationArn (pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$). Its modeled errors are CallRateLimitExceededException (429), ClientException (400), ForbiddenException (403), InvalidRequestException (400), ServiceException (500) and ServiceUnavailableException (503) — ResourceNotFoundException is NOT bound to this operation, so the model says nothing about this refusal and the requirement is recorded behavior only. The recorded response is HTTP 404 with the resource-labelled template: "The following required resource '<ResourceType>' cannot be found: '<arn>'." Its FIXED text is "The following required resource '", "' cannot be found: '" and "'."; its VARIABLE parts are the resource label for the resource being resolved (DistributionConfiguration here) and the ARN echoed from the request's distributionConfigurationArn. The partition, region, 12-digit account id and generated configuration name inside the recorded ARN are per-run values filling that template and are not part of the requirement.

Emulator: same status (404) and same error code, but the message is the bare-ARN template "The resource ARN '<arn>' was not found." (fixed text "The resource ARN '" and "' was not found.", the request's ARN the only variable part). So on this call site the emulator serves the un-labelled wording and drops the resource label entirely.

Why: an HTTP status, an error code and an error message are all requirements. A client, deployment tool or operator that matches AWS's fixed not-found text — or that tells a missing REQUIRED REFERENCE apart from a plain read miss by exactly that wording — sees a mismatch on an otherwise correct refusal, and text captured against the emulator is not portable back to real AWS.

Fix: the not-found branch of the GetDistributionConfiguration handler in the imagebuilder service crate and the shared not-found message formatter it calls. Make the template a property of the CALL SITE (resolution of a required reference vs. a direct own read of a deleted configuration) rather than one global entry per resource type, so this requirement and the contradicting one in 20261202T193036Z can both hold. File and line citations belong under Traces, never a patch.

Traces: imagebuilder-distribution-config-multi-region#teardown#6.

=== Cause 2 of 2: CreateInfrastructureConfiguration's invalid-instance-profile refusal uses an emulator-specific "Invalid parameter value for <member>: ..." prefix instead of AWS's "The value supplied for parameter '<member>' is not valid. ..." template ===
Fixture: imagebuilder-ibp-traj-infra-config-before-instance-profile, step task#1.

AWS: Smithy (same model): CreateInfrastructureConfiguration is PUT /CreateInfrastructureConfiguration, success 200; instanceProfileName is REQUIRED (target InstanceProfileNameType, @length min 1 max 256, pattern ^[\w+=,.@-]+$), as is clientToken. Its modeled errors are CallRateLimitExceededException (429), ClientException (400), DryRunOperationException (412), ForbiddenException (403), IdempotentParameterMismatchException (400), InvalidRequestException (400), ResourceAlreadyExistsException (400), ResourceInUseException (400), ServiceException (500), ServiceQuotaExceededException (402) and ServiceUnavailableException (503). The model does not state the message for a syntactically valid instanceProfileName that names no existing instance profile, so that refusal's wording is recorded behavior only. The recorded response is HTTP 400 with message "The value supplied for parameter '<memberName>' is not valid. The provided instance profile does not exist. Please specify a different instance profile and try again." Its FIXED text is the prefix "The value supplied for parameter '" + "' is not valid. " and the fixed explanatory sentence "The provided instance profile does not exist. Please specify a different instance profile and try again."; its only VARIABLE part is the offending member name taken from the request (instanceProfileName here). The instance-profile name the request carried is not echoed into the recorded message at all, so no per-run value appears in this template.

Emulator: same status (400) and same error code, but the message is "Invalid parameter value for <memberName>: The provided instance profile does not exist. Please specify a different instance profile and try again." — i.e. the emulator keeps the correct fixed explanatory sentence but replaces AWS's "The value supplied for parameter '<member>' is not valid." sentence with its own generic "Invalid parameter value for <member>:" prefix. The divergence is therefore in the shared invalid-parameter prefix, not in the instance-profile-specific text.

Why: a client that matches, logs or branches on AWS's invalid-parameter wording — and any automation that parses the member name out of the "The value supplied for parameter '<member>' is not valid." sentence — gets a different string from the emulator for the same correct 400, so an error path developed or tested against the emulator does not behave the same way against AWS. Because the step is task#1, the refusal is the very first thing this fixture exercises.

Fix: the validation/refusal path of the CreateInfrastructureConfiguration handler in the imagebuilder service crate and the shared invalid-parameter message formatter it calls — emit AWS's two-sentence template ("The value supplied for parameter '<member>' is not valid. " followed by the class-specific sentence) with the member name taken from the request, instead of the emulator's "Invalid parameter value for <member>: " prefix. Any other imagebuilder operation sharing that formatter should be re-checked after the change. File and line citations belong under Traces, never a patch.

Traces: imagebuilder-ibp-traj-infra-config-before-instance-profile#task#1.

## Evidence
One replay of the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout: trace_set_id simparity-wire-aws-v1, emulator_up true ("/__admin/health answered 200 and the :43865 data listener accepts"), bootstrap_signal false, 53 fixtures replayed, 479 steps total — 440 passed, 34 mismatched, 0 errored, 5 blocked, score 91.9%, divergence_count 3. imagebuilder is bootstrapped (get_bootstrap_status reports no pending services), so these are fidelity divergences, not bootstrap gaps. Of the 3 divergence clusters, 1 (logs DeleteLogGroup) is marked OWNED by open issue 20261103T165236Z-logs-cloudwatch-logs-deleteloggroup-refuses-an-existing-log-group.md and is not part of this issue; the 2 below are the unowned remainder, both on imagebuilder.

Cause 1 — [mismatch] fixture imagebuilder-distribution-config-multi-region, step teardown#6, operation GetDistributionConfiguration (divergence_key service=imagebuilder|GetDistributionConfiguration|status=404->404|keys=$.message, affected_count 1)
  HTTP status: expected 404, got 404 (matches). Error code: matches.
  $.message: value_mismatch
    expected: "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'."
    actual:   "The resource ARN '<distributionConfigurationArn>' was not found."
  Fixed text of the required template: "The following required resource '", "' cannot be found: '", "'." — variable parts: the resource label and the ARN echoed from the request. The ARN printed in the raw replay output (arn:aws:imagebuilder:us-west-2:000000000000:distribution-configuration/sim2real-probe-imagebuilder-ib-dist-multi-ecca2561) is generated per run: its region, account id and generated name fill the template and are not part of the requirement.

Cause 2 — [mismatch] fixture imagebuilder-ibp-traj-infra-config-before-instance-profile, step task#1, operation CreateInfrastructureConfiguration (divergence_key service=imagebuilder|CreateInfrastructureConfiguration|status=400->400|keys=$.message, affected_count 1)
  HTTP status: expected 400, got 400 (matches). Error code: matches.
  $.message: value_mismatch
    expected: "The value supplied for parameter 'instanceProfileName' is not valid. The provided instance profile does not exist. Please specify a different instance profile and try again."
    actual:   "Invalid parameter value for instanceProfileName: The provided instance profile does not exist. Please specify a different instance profile and try again."
  Fixed text of the required template: "The value supplied for parameter '" + "' is not valid. " + "The provided instance profile does not exist. Please specify a different instance profile and try again." — the only variable part is the member name instanceProfileName, taken from the request. The emulator preserves the second sentence verbatim and diverges only on the first.

In both causes the status and the error code are already correct and only the message text diverges; a message is a requirement, so each is a defect in its own right.

## Steps to Reproduce
Cause 1 (GetDistributionConfiguration not-found wording) — replay key imagebuilder-distribution-config-multi-region#teardown#6:
1. Build the emulator from this checkout and boot it; confirm /__admin/health answers 200.
2. imagebuilder CreateDistributionConfiguration(name=<tok>, distributions=[{region: <region-a>, amiDistributionConfiguration: {...}}, {region: <region-b>, amiDistributionConfiguration: {...}}]) and keep the returned distributionConfigurationArn.
3. DeleteDistributionConfiguration on that ARN.
4. GET /GetDistributionConfiguration?distributionConfigurationArn=<that arn>.
   Expected (this recording): HTTP 404, code ResourceNotFoundException, message "The following required resource 'DistributionConfiguration' cannot be found: '<that arn>'."
   Observed: HTTP 404 and the correct code, but message "The resource ARN '<that arn>' was not found."
5. Before changing the formatter, reconcile with open issues 20261202T193036Z (requires the BARE-ARN wording for a directly deleted configuration read by its own Get*) and 20261201T123631Z (requires the labelled wording for a pipeline's referenced resource): select the template per call site instead of flipping the single shared formatter again.
6. Re-replay the wire corpus and confirm imagebuilder-distribution-config-multi-region#teardown#6 passes, and that the behavioral checks named in those issues are not re-broken.

Cause 2 (CreateInfrastructureConfiguration invalid-parameter wording) — replay key imagebuilder-ibp-traj-infra-config-before-instance-profile#task#1:
1. Build the emulator from this checkout and boot it.
2. Without creating any IAM instance profile first, call PUT /CreateInfrastructureConfiguration with name=<tok>, clientToken=<tok>, instanceProfileName=<a name that matches ^[\w+=,.@-]+$ and is 1..256 chars but names no existing instance profile>, plus the usual instanceTypes/subnetId/securityGroupIds.
   Expected (this recording): HTTP 400 with message "The value supplied for parameter 'instanceProfileName' is not valid. The provided instance profile does not exist. Please specify a different instance profile and try again."
   Observed: HTTP 400 with the same error code but message "Invalid parameter value for instanceProfileName: The provided instance profile does not exist. Please specify a different instance profile and try again."
3. Fix the shared invalid-parameter message formatter so the member name from the request is rendered into AWS's "The value supplied for parameter '<member>' is not valid. " sentence, keeping the class-specific sentence unchanged.
4. Re-replay the wire corpus and confirm imagebuilder-ibp-traj-infra-config-before-instance-profile#task#1 passes and no other imagebuilder step regressed on the shared prefix.
