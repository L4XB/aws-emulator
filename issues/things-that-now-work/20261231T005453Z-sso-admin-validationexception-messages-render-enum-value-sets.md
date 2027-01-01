Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-create-application-portal-visibility-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-create-application-portal-visibility-rejected sso-admin-provision-permission-set-target-type-rejected sso-admin-tagging-error-paths-r2 sso-admin-update-instance-exclude-application-arn-over-length-refused
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|CreateApplication|4xx->4xx|$.Message
Issue-Key: sso-admin|ProvisionPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|ListTagsForResource|4xx->4xx|$.Message
Issue-Key: sso-admin|UpdateInstance|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 2f0242f5815b0d786c1aa4381814d2a5c17e7b1b

# sso-admin ValidationException messages render enum value sets and multi-member clauses in sorted order instead of AWS's order (4 causes)

> _Note: this issue was identified against the code base at commit `2f0242f5815b0d786c1aa4381814d2a5c17e7b1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Four net-new wire divergences, all on sso-admin request-validation refusals. In every one the HTTP status (400) and the error code (ValidationException) are correct and the fixed text of the message is correct; what diverges is the ORDER in which the message's variable parts are rendered. The emulator emits them in ascending lexicographic order (an enum's permitted values sorted alphabetically, and a multi-clause message's per-member clauses sorted alphabetically by wire member name), where AWS emits them in the order the source dictates — the model's declaration order for an enum's value set, and the order the members appear in the request for a multi-clause message. The emulator's own ordering is the alphabetical artifact of iterating a sorted collection (BTreeMap/BTreeSet or a `.sort()`ed Vec) when building the message. All four are therefore one root cause in the service's ValidationException message builder, reproduced in four places.

Cause 1 of 4: CreateApplication — portalOptions.visibility enum value set is alphabetised.
AWS: Smithy (services/service-com-amazonaws-ssoadmin-swbexternalservice/smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json) declares com.amazonaws.ssoadmin#ApplicationVisibility as an enum whose values, in declaration order, are ENABLED then DISABLED; PortalOptions.Visibility targets it and CreateApplication models ValidationException (httpError 400). A value outside that set is refused 400 / ValidationException with the message "Value of input '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]". Fixed text: "Value of input '" ... "' failed to satisfy constraint: Member must satisfy enum value set: [" ... "]". Variable parts: the wire member path taken from the request (here the lowercase, dotted 'portalOptions.visibility') and the enum's permitted values, which AWS lists in model declaration order — [ENABLED, DISABLED].
Emulator: answers 400 ValidationException with "Value of input 'portalOptions.visibility' failed to satisfy constraint: Member must satisfy enum value set: [DISABLED, ENABLED]" — the two values sorted alphabetically.
Why: a client or recorded-response diff that asserts on the documented refusal message sees a permitted-value list AWS never emits, so a correct refusal reads as a mismatch; because the defect is in the shared message builder it is latent for every multi-value enum in the service.
Fix: the sso-admin CreateApplication input validation / the crate's enum-constraint message builder — render the permitted values from the model-ordered enum variant slice rather than a sorted collection.
Traces: sso-admin-create-application-portal-visibility-rejected#task#1.

Cause 2 of 4: ProvisionPermissionSet — targetType enum value set is alphabetised.
AWS: Smithy declares com.amazonaws.ssoadmin#ProvisionTargetType with values, in declaration order, AWS_ACCOUNT then ALL_PROVISIONED_ACCOUNTS; ProvisionPermissionSetRequest.TargetType is required and targets it; the operation models ValidationException (400). An off-enum value is refused 400 / ValidationException with "Value of input 'targetType' failed to satisfy constraint: Member must satisfy enum value set: [AWS_ACCOUNT, ALL_PROVISIONED_ACCOUNTS]" — same fixed text as cause 1, with the member name from the request and the values in declaration order.
Emulator: answers 400 ValidationException with "... enum value set: [ALL_PROVISIONED_ACCOUNTS, AWS_ACCOUNT]" — alphabetically sorted.
Why: same as cause 1 — the refusal is right in status and code but its message text is one AWS never sends.
Fix: ProvisionPermissionSet's input validation, through the same enum-constraint message builder as cause 1.
Traces: sso-admin-provision-permission-set-target-type-rejected#task#5 is NOT this one; the binding is sso-admin-provision-permission-set-target-type-rejected#task#1.

Cause 3 of 4: ListTagsForResource — the two per-member clauses of one ValidationException are emitted in the wrong order.
AWS: Smithy gives ListTagsForResourceRequest.ResourceArn (required, @length 10..2048, @pattern for instance/permissionSet/application/trustedTokenIssuer ARNs) and .InstanceArn (@length 10..1224, @pattern for the instance ARN); the operation models ValidationException (400). When more than one member fails, AWS reports 400 / ValidationException with one clause per failing member, joined by "; ", each clause reading "Value of input '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Recorded behavior: the resourceArn clause precedes the instanceArn clause — which is neither alphabetical nor the model's member order (the model declares InstanceArn first). Hypothesis: AWS walks the members in the order they appear in the request document. The fixed text is the clause template and the "; " join; the variable parts are the wire member names and the modelled patterns quoted verbatim from the Smithy @pattern traits — no part of the message comes from the particular request's ARN values.
Emulator: same status, same code, same two clauses with the same pattern text, but joined instanceArn-first: "Value of input 'instanceArn' failed to satisfy constraint: ... ; Value of input 'resourceArn' failed to satisfy constraint: ..." — i.e. sorted alphabetically by member name.
Why: a client asserting on the whole refusal message, or diffing it against a recorded AWS response, sees a different string for an otherwise correct refusal; consumers that parse the first clause to decide which input to correct are pointed at the wrong member.
Fix: the sso-admin tag-surface request validation / the crate's multi-clause ValidationException assembler — accumulate clauses in request-member order and emit them in that order instead of collecting them into a sorted map/set.
Traces: sso-admin-tagging-error-paths-r2#task#5.

Cause 4 of 4: UpdateInstance — same clause inversion on a collection-constraint plus pattern refusal.
AWS: Smithy gives UpdateInstanceRequest.InstanceArn (required, @pattern for the instance ARN) and .NetworkConfiguration -> NetworkConfigurationInfo, whose excludeApplicationArns elements carry @length 10..1224 and an ARN @pattern; the operation models ValidationException (400). With both members invalid the refusal is 400 / ValidationException carrying the collection clause "Value of input 'networkConfiguration.excludeApplicationArns' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1224, Member must have length greater than or equal to 10, Member must satisfy regular expression pattern: <pattern>]" followed by the instanceArn pattern clause — again the collection member first, not model order and not alphabetical (Hypothesis: request-document order).
Emulator: emits the identical clauses with identical fixed text, but inverted — instanceArn first, networkConfiguration.excludeApplicationArns second — the alphabetical order.
Why: as cause 3; the message is the requirement, and an inverted clause list is a message AWS never sends.
Fix: UpdateInstance's input validation, through the same multi-clause assembler as cause 3.
Traces: sso-admin-update-instance-exclude-application-arn-over-length-refused#task#3.

Related open issues on this service, none of which covers these four steps: 20261230T121829Z-sso-admin-createapplication-enum-rejection-message-lists-applicationstatus.md names only CreateApplication's Status/ApplicationStatus enum (a behavioral check, a different member from cause 1's portalOptions.visibility); 20261229T130929Z-sso-admin-updateinstance-createpermissionset-createapplicationassignment-refusals-diverge-unresolved.md and 20261230T104544Z-sso-admin-updateinstance-refuses-an-unresolvable-instancearn-as.md concern UpdateInstance's error CLASS for an unresolvable instance, not clause ordering. A fixer must close all four causes above before submitting.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 297 steps, 265 passed). All four clusters are verdict=mismatch with expected_status 400 == actual_status 400, diverging only on $.Message.

Cause 1 — fixture sso-admin-create-application-portal-visibility-rejected, step task#1, CreateApplication:
  expected $.Message: "Value of input 'portalOptions.visibility' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]"
  actual   $.Message: "Value of input 'portalOptions.visibility' failed to satisfy constraint: Member must satisfy enum value set: [DISABLED, ENABLED]"
  Smithy: com.amazonaws.ssoadmin#ApplicationVisibility enum values = ["ENABLED", "DISABLED"] (declaration order), default ENABLED.

Cause 2 — fixture sso-admin-provision-permission-set-target-type-rejected, step task#1, ProvisionPermissionSet:
  expected $.Message: "Value of input 'targetType' failed to satisfy constraint: Member must satisfy enum value set: [AWS_ACCOUNT, ALL_PROVISIONED_ACCOUNTS]"
  actual   $.Message: "Value of input 'targetType' failed to satisfy constraint: Member must satisfy enum value set: [ALL_PROVISIONED_ACCOUNTS, AWS_ACCOUNT]"
  Smithy: com.amazonaws.ssoadmin#ProvisionTargetType enum values = ["AWS_ACCOUNT", "ALL_PROVISIONED_ACCOUNTS"] (declaration order); ProvisionPermissionSetRequest.TargetType required.

Cause 3 — fixture sso-admin-tagging-error-paths-r2, step task#5, ListTagsForResource:
  expected $.Message: resourceArn pattern clause, then "; ", then the instanceArn pattern clause.
  actual   $.Message: instanceArn pattern clause, then "; ", then the resourceArn pattern clause.
  Both clauses carry identical fixed text and identical modelled patterns; only the join order differs.
  Smithy: ListTagsForResourceRequest members in model order are InstanceArn, ResourceArn (required), NextToken — so the expected order is neither alphabetical nor model order, while the emulator's is alphabetical.

Cause 4 — fixture sso-admin-update-instance-exclude-application-arn-over-length-refused, step task#3, UpdateInstance:
  expected $.Message: "Value of input 'networkConfiguration.excludeApplicationArns' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1224, Member must have length greater than or equal to 10, Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:[a-z0-9-]+:[a-z0-9-*]*:[0-9]{12}:[-a-zA-Z0-9./:_*]+]; Value of input 'instanceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}"
  actual   $.Message: the same two clauses with the instanceArn clause first and the networkConfiguration.excludeApplicationArns clause second.
  Smithy: UpdateInstanceRequest members in model order are Name, InstanceArn (required), EncryptionConfiguration, PermissionSetsEnabled, NetworkConfiguration.

In every cause the status, the error code and all fixed text match; the sole difference is ordering, and in all four the emulator's ordering is ascending lexicographic.

## Steps to Reproduce
Cause 1: Replay fixture sso-admin-create-application-portal-visibility-rejected, step task#1 — call CreateApplication against a usable Identity Center instance with PortalOptions.Visibility set to a value outside the ApplicationVisibility enum. Read $.Message of the 400 ValidationException: the emulator lists [DISABLED, ENABLED]; AWS lists the model's declaration order [ENABLED, DISABLED].

Cause 2: Replay fixture sso-admin-provision-permission-set-target-type-rejected, step task#1 — call ProvisionPermissionSet with TargetType set to a value outside ProvisionTargetType. The emulator's message lists [ALL_PROVISIONED_ACCOUNTS, AWS_ACCOUNT]; AWS lists [AWS_ACCOUNT, ALL_PROVISIONED_ACCOUNTS].

Cause 3: Replay fixture sso-admin-tagging-error-paths-r2, step task#5 — call ListTagsForResource with BOTH ResourceArn and InstanceArn violating their modelled @pattern. The emulator joins the per-member clauses instanceArn-first; AWS emits the resourceArn clause first.

Cause 4: Replay fixture sso-admin-update-instance-exclude-application-arn-over-length-refused, step task#3 — call UpdateInstance with an InstanceArn that violates the instance-ARN @pattern and a NetworkConfiguration.excludeApplicationArns element that violates its @length/@pattern constraints. The emulator emits the instanceArn clause first; AWS emits the networkConfiguration.excludeApplicationArns collection clause first.

In each case compare the full $.Message against the fixture's recorded response: status 400 and code ValidationException already agree, so the assertion to re-run is the message string itself.
