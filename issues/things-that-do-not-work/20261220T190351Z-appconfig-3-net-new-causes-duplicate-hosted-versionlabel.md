Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.duplicate-hosted-version-label-rejected appconfig.kms-key-on-a-non-hosted-profile-rejected appconfig.start-experiment-run-before-any-deployment-rejected appconfig.start-experiment-run-deployed-only-to-sibling-environment-rejected
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig.duplicate-hosted-version-label-rejected|run#13|AssertionError|assert got == expected, f"reusing a held label gave {got!r}"
Issue-Key: appconfig.kms-key-on-a-non-hosted-profile-rejected|run#9|AssertionError|assert got == (
Issue-Key: appconfig.start-experiment-run-before-any-deployment-rejected|run#15|AssertionError|assert (code, message) == (
Issue-Key: appconfig.start-experiment-run-deployed-only-to-sibling-environment-rejected|run#21|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: 9ca29f6104939f5633615e907881353d723672c2

# appconfig: 3 net-new causes — duplicate hosted VersionLabel and un-deployed StartExperimentRun are refused as ConflictException/409 instead of BadRequestException/400, and the KmsKeyIdentifier-on-a-non-hosted-profile refusal is worded as a generic input-validation error

> _Note: this issue was identified against the code base at commit `9ca29f6104939f5633615e907881353d723672c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExperimentRun

## Description
Three net-new root causes in how AppConfig classifies and words semantic (state/compatibility) refusals on the control plane. In two of them the emulator picks the wrong modelled error shape and HTTP status (ConflictException/409 where AWS answers BadRequestException/400), so a client's `except BadRequestException` arm is never entered; in the third the status and code agree with AWS but the Message is the emulator's generic '1 validation error detected ...' input-validation template rather than the sentence AWS words for this rule. Related but distinct: 20261217T004948Z-appconfig-constraint-messages-substitute-a-count-for-the.md covers @length-rendering inside that same validation template; none of the three causes below is a collection-length rendering, and no open issue carries these replay keys.

Cause 1 of 3: CreateHostedConfigurationVersion refuses a VersionLabel already held by another hosted version with the wrong error class and message.
AWS: Smithy (services/service-com-amazonaws-appconfig-amazonappconfig) CreateHostedConfigurationVersion$VersionLabel targets VersionLabel (@length 1..64, @pattern [^0-9]); the operation models BadRequestException (httpError 400) and ConflictException (httpError 409). For a label already assigned to a hosted version of the same configuration profile, AWS refuses with 400 BadRequestException and the Message "The version label '<label>' has already been assigned to hosted configuration version <N>. Please provide a different version label to create your hosted configuration version." Fixed text: "The version label '", "' has already been assigned to hosted configuration version ", ". Please provide a different version label to create your hosted configuration version."; variable parts: <label> is the VersionLabel from the request (single-quoted) and <N> is the VersionNumber of the existing hosted version in the emulator's state that holds it.
Emulator: answers 409 ConflictException with the Message "Version label <label> is already used by hosted configuration version <N>" — the label is not quoted, the sentence is the emulator's own, and the error shape/status are the conflict pair instead of the bad-request pair.
Why: a client that catches BadRequestException (the class AWS documents for this rule) sees an uncaught ConflictException, and a 409 is commonly treated as retryable/idempotency-contention while AWS states the request is simply invalid until a different label is chosen; any client pinned to AWS's message text also fails.
Fix: the CreateHostedConfigurationVersion handler's version-label uniqueness check (and the error it constructs) — classify as BadRequestException/400 and emit AWS's sentence.
Traces: appconfig.duplicate-hosted-version-label-rejected.

Cause 2 of 3: CreateConfigurationProfile's refusal of KmsKeyIdentifier on a non-hosted LocationUri is worded as a generic input-validation error.
AWS: Smithy CreateConfigurationProfile$KmsKeyIdentifier targets KmsKeyIdentifier (@length 1..2048) with no modelled relation to LocationUri; the operation models BadRequestException (httpError 400). When LocationUri names a non-hosted source (e.g. a codepipeline:// URI) and KmsKeyIdentifier is supplied, AWS refuses with 400 BadRequestException and the Message "KmsKeyIdentifier applies only to AppConfig hosted configuration data. For non-hosted configuration sources, configure encryption in the corresponding service." That message is entirely fixed text — it carries no value from the request or from state.
Emulator: returns the right status and code (400 BadRequestException) but the Message "1 validation error detected: Value '<kmsKeyIdentifier>' at 'kmsKeyIdentifier' failed to satisfy constraint: Member must be null if the request has the following uri: <locationUri>" — i.e. it routes a cross-member semantic rule through the shared @-constraint formatter and interpolates the submitted key identifier and LocationUri into a sentence AWS never emits.
Why: a client that matches on AWS's documented sentence (or that parses the '1 validation error detected ... at <member>' form only for real input-shape violations) misclassifies the refusal; the emulator also echoes the caller's KMS key identifier into the message where AWS does not.
Fix: the CreateConfigurationProfile handler's source-compatibility validation — raise a dedicated BadRequestException carrying AWS's fixed sentence instead of delegating to the input-constraint message formatter.
Traces: appconfig.kms-key-on-a-non-hosted-profile-rejected.

Cause 3 of 3: StartExperimentRun refuses a definition whose configuration profile has no deployment in the definition's environment with the wrong error class, status and message.
AWS: Smithy StartExperimentRun models BadRequestException (httpError 400), ConflictException (httpError 409), ResourceNotFoundException (404). When the definition's configuration profile has never been deployed to the definition's environment — whether nothing was ever deployed, or the profile was deployed only to a sibling environment of the same application — AWS refuses with 400 BadRequestException and the Message "There must be an existing deployment for configuration profile null in environment <environmentId> in order to create an experiment run." Fixed text: "There must be an existing deployment for configuration profile null in environment " and " in order to create an experiment run."; the only variable part is <environmentId>, the EnvironmentId the experiment definition targets. Note AWS words the profile slot as the literal token "null" rather than the profile id; the recorded behaviour shows this for both the never-deployed and the sibling-only-deployed case.
Emulator: answers 409 ConflictException with the Message "Configuration profile <profileId> has not been deployed to environment <environmentId>. The configuration must be deployed to the environment before an experiment run can be started." — the conflict pair instead of the bad-request pair, and a bespoke two-sentence message that fills the profile slot with the profile id.
Why: as Cause 1, a client catching BadRequestException never handles the refusal, and a 409 reads as transient contention (invite a retry loop) where AWS says a deployment must first exist. The gating logic itself is correct in both arrangements — only the classification and wording diverge.
Fix: the StartExperimentRun handler's deployment-precondition check — classify as BadRequestException/400 and emit AWS's single sentence, with the profile slot as AWS words it.
Traces: appconfig.start-experiment-run-before-any-deployment-rejected, appconfig.start-experiment-run-deployed-only-to-sibling-environment-rejected.

## Evidence
Cause 1 — appconfig.duplicate-hosted-version-label-rejected: after storing version 1 under label 'release-north', re-creating a hosted version with the same label.
  Expected (AWS): ('BadRequestException', "The version label 'release-north' has already been assigned to hosted configuration version 1. Please provide a different version label to create your hosted configuration version.", 400)
  Actual (emulator): ('ConflictException', 'Version label release-north is already used by hosted configuration version 1', 409)
  (label 'release-north' and version 1 are the check's values filling the template; the fixed text is the surrounding sentence.)

Cause 2 — appconfig.kms-key-on-a-non-hosted-profile-rejected: CreateConfigurationProfile with LocationUri 'codepipeline://<name>' plus KmsKeyIdentifier 'alias/<key>'.
  Expected (AWS): ('BadRequestException', 'KmsKeyIdentifier applies only to AppConfig hosted configuration data. For non-hosted configuration sources, configure encryption in the corresponding service.') at 400
  Actual (emulator): ('BadRequestException', "1 validation error detected: Value 'alias/<key>' at 'kmsKeyIdentifier' failed to satisfy constraint: Member must be null if the request has the following uri: codepipeline://<name>")
  Status and code match; the whole Message diverges, and AWS's message contains no request-derived values at all.

Cause 3 — appconfig.start-experiment-run-before-any-deployment-rejected and appconfig.start-experiment-run-deployed-only-to-sibling-environment-rejected: StartExperimentRun on an IDLE definition whose profile has no deployment in the targeted environment.
  Expected (AWS): ('BadRequestException', 'There must be an existing deployment for configuration profile null in environment <envId> in order to create an experiment run.') at 400
  Actual (emulator, never-deployed case): ('ConflictException', 'Configuration profile <profileId> has not been deployed to environment <envId>. The configuration must be deployed to the environment before an experiment run can be started.')
  Actual (emulator, sibling-only-deployed case): the same ConflictException and the same bespoke sentence, with <profileId>/<envId> of that run.
  Only <envId> is a request/state value in AWS's template; the profile slot is the literal 'null'.

Smithy consulted: services/service-com-amazonaws-appconfig-amazonappconfig/smithy-model/com-amazonaws-appconfig-amazonappconfig.json — CreateHostedConfigurationVersion errors [BadRequestException 400, ConflictException 409, ResourceNotFoundException 404, PayloadTooLargeException 413, ServiceQuotaExceededException 402]; CreateConfigurationProfile errors [BadRequestException 400, ResourceNotFoundException 404, ServiceQuotaExceededException 402] (no ConflictException modelled); StartExperimentRun errors [BadRequestException 400, ConflictException 409, ResourceNotFoundException 404].

## Steps to Reproduce
Cause 1:
1. CreateApplication, then CreateConfigurationProfile with LocationUri='hosted'.
2. CreateHostedConfigurationVersion with VersionLabel='release-north' — it is stored as version 1.
3. CreateHostedConfigurationVersion again on the same profile with VersionLabel='release-north'. Observe 409 ConflictException instead of 400 BadRequestException with AWS's "The version label '...' has already been assigned to hosted configuration version N. ..." sentence. (The refused create correctly stores nothing, and a fresh label is still accepted as version 2.)

Cause 2:
1. CreateApplication.
2. CreateConfigurationProfile with LocationUri='codepipeline://<any-name>' and KmsKeyIdentifier='alias/<any-key>'. Observe 400 BadRequestException whose Message is the '1 validation error detected: ... Member must be null if the request has the following uri: ...' template instead of AWS's 'KmsKeyIdentifier applies only to AppConfig hosted configuration data. For non-hosted configuration sources, configure encryption in the corresponding service.'

Cause 3:
1. CreateApplication; CreateEnvironment (call it the target); CreateConfigurationProfile with LocationUri='hosted' and Type='AWS.AppConfig.FeatureFlags'; CreateHostedConfigurationVersion with a flags document.
2. CreateExperimentDefinition against that profile and the target environment with a flag key, 50/50 Control/Treatments and AudienceRule='true'.
3. StartExperimentRun with no deployment anywhere (first check), or after StartDeployment of that profile into a SIBLING environment of the same application only (second check).
4. Observe 409 ConflictException with the 'Configuration profile <id> has not been deployed to environment <id>. ...' wording instead of 400 BadRequestException with 'There must be an existing deployment for configuration profile null in environment <envId> in order to create an experiment run.'
5. Replay: appconfig.duplicate-hosted-version-label-rejected, appconfig.kms-key-on-a-non-hosted-profile-rejected, appconfig.start-experiment-run-before-any-deployment-rejected, appconfig.start-experiment-run-deployed-only-to-sibling-environment-rejected.
