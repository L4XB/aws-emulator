Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-delete-environment-id-length-edge
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-delete-environment-id-length-edge
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|DeleteEnvironment|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: 53d9e38e4cacd6cefbc99a1cae7350cf928477c3

# AppConfig DeleteEnvironment not-found Message omits the Environment Id

> _Note: this issue was identified against the code base at commit `53d9e38e4cacd6cefbc99a1cae7350cf928477c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteEnvironment

## Description
One net-new root cause. DeleteEnvironment addressed at an application that does not exist refuses with the right status and error code but the wrong Message: it names the parent application instead of the environment that was actually addressed.

Cause 1 of 1: DeleteEnvironment nested-resource not-found Message.
AWS: Smithy (services/service-com-amazonaws-appconfig-amazonappconfig) models DeleteEnvironment as DELETE /applications/{ApplicationId}/environments/{EnvironmentId} (success code 204) with errors {BadRequestException 400, ConflictException 409, ResourceNotFoundException 404, InternalServerException 500}; both ApplicationId and EnvironmentId are required @httpLabel members of Name with @length min 1 / max 64. The model does not fix the refusal text, so the Message requirement is recorded behavior only: AWS reports the MISSING LEAF resource and names every id on the path -- fixed text verbatim, bracketed parts substituted from the request and from the account the emulator serves under:
  "Environment with Application Id <applicationId> and Environment Id <environmentId> could not be found for account <accountId>."
The fixed text is "Environment with Application Id ", " and Environment Id ", " could not be found for account " and the trailing period; <applicationId> and <environmentId> come from the two path labels of the request and <accountId> from the serving account. Status 404 and error code ResourceNotFoundException are part of the requirement and both already agree.
Emulator: returns 404 / ResourceNotFoundException with "Application with Id <applicationId> could not be found for account <accountId>." -- it short-circuits on the first parent lookup that misses and formats the refusal for the application, dropping the environment id entirely.
Why: a client cannot tell a missing application from a missing environment. Create-if-absent and retry logic keyed on the refusal text reads the refusal as "the application is gone" and recreates or abandons the wrong resource; teardown code that treats a missing environment as success will instead treat a missing application as success and leave real environments behind.
Fix: DeleteEnvironment's handler/state lookup -- the not-found refusal must be raised for the leaf being addressed (the environment) and formatted with all path ids, rather than raised at the first parent miss.
Traces: appconfig-delete-environment-id-length-edge#task#4.

Related: the open issue 20261217T004948Z-appconfig-nested-resource-404-names-the-parent-application.md describes the same family of defects across GetEnvironment, UpdateEnvironment, GetDeployment, StopDeployment, ListDeployments, ListHostedConfigurationVersions and ValidateConfiguration. It does NOT carry DeleteEnvironment's replay key (its Issue-Key lines cover the other seven operations only), so the replay sweep reports this operation as unowned and a fix verified against that issue alone would not exercise the DELETE path. This issue exists to carry that key; it can be closed together with the related issue once DeleteEnvironment emits the Environment-form Message.

## Evidence
Fixture appconfig-delete-environment-id-length-edge, step task#4 (operation DeleteEnvironment, service appconfig).
expected_status 404, actual_status 404 -- status matches.
Error code ResourceNotFoundException -- matches (no $headers.x-amzn-errortype divergence reported).
Only diverging key: $.Message.
  expected: 'Environment with Application Id <applicationId> and Environment Id <environmentId> could not be found for account <accountId>.'
  actual:   'Application with Id <applicationId> could not be found for account <accountId>.'
In the recording those placeholders were filled with a 64-character ApplicationId, EnvironmentId 'zq9w4x7' and account 000000000000; those are request- and state-derived values filling the template, not literal requirements -- the requirement is the fixed text plus substitution of the request's path labels and the serving account id.
Cluster affected_count 1 (appconfig-delete-environment-id-length-edge#task#4). divergence_key service=appconfig|DeleteEnvironment|status=404->404|keys=$.Message.

## Steps to Reproduce
1. Boot the emulator and ensure the AppConfig application id used below does NOT exist.
2. Call DeleteEnvironment with that non-existent ApplicationId (64 characters, within the modeled @length max 64) and any well-formed EnvironmentId, i.e. DELETE /applications/<missingAppId>/environments/<envId>.
3. Observe 404 ResourceNotFoundException whose Message reads 'Application with Id <appId> could not be found for account <accountId>.' instead of 'Environment with Application Id <appId> and Environment Id <envId> could not be found for account <accountId>.'
4. Replay fixture appconfig-delete-environment-id-length-edge, step task#4, to confirm.
