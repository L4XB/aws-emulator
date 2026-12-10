Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-extend-consumption-unknown-token
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-extend-consumption-unknown-token license-manager-get-grant-unknown-arn license-manager-license-configuration-update-changes-count-and-status license-manager-license-tag-lifecycle
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|ExtendLicenseConsumption|4xx->4xx|$.Message
Issue-Key: license-manager|ExtendLicenseConsumption|4xx->4xx|$.__type
Issue-Key: license-manager|GetGrant|4xx->4xx|$.Message
Issue-Key: license-manager|GetGrant|4xx->4xx|$.__type
Issue-Key: license-manager|UpdateLicenseConfiguration|4xx->4xx|$.Message
Issue-Key: license-manager|ListTagsForResource|4xx->4xx|$.Message
Issue-Key: license-manager|TagResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 11bc737b3d99e003e8a0aa7eb543e382d49c306e

# license-manager refusals carry the wrong error class and emulator-authored message text (5 causes)

> _Note: this issue was identified against the code base at commit `11bc737b3d99e003e8a0aa7eb543e382d49c306e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExtendLicenseConsumption

## Description
Five causes, one shared fault: the emulator DOES refuse these requests with HTTP 400, but it authors its own sentences (and in two cases picks the wrong modeled error class), so the error code and/or message a client sees are not the ones AWS License Manager serves. This issue bundles FIVE causes — a fixer must close all five before submitting.

Cause 1 of 5 — ExtendLicenseConsumption with a LicenseConsumptionToken the service will not even look up (fixture license-manager-extend-consumption-unknown-token, step task#2).
AWS: Smithy: ExtendLicenseConsumption.LicenseConsumptionToken is @required (target String); the operation models `ValidationException` (400), `InvalidParameterValueException` (400) and `ResourceNotFoundException` (400). The recording shows AWS refusing with `ValidationException` and Message `Required request parameter is blank: LicenseConsumptionToken.` — fixed text `Required request parameter is blank: ` + the member name as modeled + `.`, i.e. a blank/required-parameter check that runs BEFORE any token lookup. Hypothesis: the step sends a token value the service treats as blank, so the pre-lookup required-parameter check fires rather than the not-found path.
Emulator: `ResourceNotFoundException` with Message `Invalid value of consumptionToken.` — it skips the blank check and goes straight to the consumption-token lookup, then words the failure itself.
Why: a client catching ValidationException for a malformed/blank token instead sees ResourceNotFoundException and concludes the token expired or was checked in, which drives it to re-checkout a license it still holds.
Fix: ExtendLicenseConsumption's handler validation — the blank/required check on LicenseConsumptionToken must precede the state lookup and raise ValidationException with the sentence above.
Traces: license-manager-extend-consumption-unknown-token#task#2.

Cause 2 of 5 — GetGrant for a grant ARN no grant matches (fixture license-manager-get-grant-unknown-arn, steps task#1 and task#2).
AWS: Smithy: GetGrant.GrantArn is @required, targets `Arn` (@length 0..2048, ARN @pattern); errors include `ValidationException` 400 and `InvalidParameterValueException` 400. The recording shows AWS answering `ValidationException` with Message `Invalid grant ARN <arn>.` — fixed text `Invalid grant ARN ` + the request's GrantArn verbatim + `.` — for an ARN that parses but names no grant (the same reply is served with and without the optional Version member).
Emulator: `InvalidParameterValueException` with Message `no grant exists with the ARN '<arn>'` — the opposite class from AWS here, with emulator-authored wording and quoting.
Why: the two classes mean different things to a caller (retryable/fixable input vs. parameter rejected), and License Manager deliberately uses ValidationException for the grant-ARN family while using InvalidParameterValueException for the asset-group/asset-ruleset family — the emulator has the mapping inverted, so no client can key off the code.
Fix: GetGrant's error mapping and its grant-ARN resolution in the grant state lookup.
Traces: license-manager-get-grant-unknown-arn#task#1, license-manager-get-grant-unknown-arn#task#2.

Cause 3 of 5 — UpdateLicenseConfiguration with a LicenseCount below the configuration's consumed count (fixture license-manager-license-configuration-update-changes-count-and-status, step task#4).
AWS: Smithy: UpdateLicenseConfiguration.LicenseCount targets `BoxLong`, LicenseConfigurationArn is @required, and the operation models `InvalidParameterValueException` 400 (no ValidationException). AWS's Message is `New license count value cannot be lower than already consumed (<consumed count>) licenses for license configuration <license configuration ARN>.` — fixed text `New license count value cannot be lower than already consumed (`, `) licenses for license configuration `, `.`; variable parts: the configuration's consumed-license count taken from the emulator's state and the LicenseConfigurationArn taken from the request.
Emulator: status 400 and code InvalidParameterValueException are correct, but the Message is the emulator's own `Field 'licenseCount' cannot be lesser than 0.` — it names a wire member and a bare floor instead of the consumed count and the configuration being updated.
Why: the refusal's whole value is telling the operator how many licenses are already consumed and which configuration refused the change; the emulator's sentence states neither, and tooling that matches AWS's text (or parses the parenthesised count) fails.
Fix: UpdateLicenseConfiguration's count guard — render AWS's sentence from the configuration's consumed count and the request's ARN.
Traces: license-manager-license-configuration-update-changes-count-and-status#task#4.

Cause 4 of 5 — ListTagsForResource for a resource ARN that names no existing resource (fixture license-manager-license-tag-lifecycle, step task#14).
AWS: Smithy: ListTagsForResource.ResourceArn is @required; errors include `InvalidParameterValueException` 400. AWS's Message is `Invalid resource ARN. Resource does not exist. ARN: <arn>` — three fixed parts (`Invalid resource ARN.`, `Resource does not exist.`, `ARN: `) followed by the request's ResourceArn verbatim and NO trailing period.
Emulator: status 400 and code InvalidParameterValueException are correct; the Message is the emulator's `Invalid resource ARN <arn>.` — it drops the `Resource does not exist.` sentence and the `ARN: ` label, and adds a trailing period, so the response no longer distinguishes a malformed ARN from an ARN whose resource is gone.
Why: the two distinct AWS conditions (ARN grammar wrong vs. resource absent) collapse into one sentence; a caller cannot tell whether to fix the ARN or recreate the resource.
Fix: the tag surface's resource-resolution refusal formatter (shared by the tag handlers).
Traces: license-manager-license-tag-lifecycle#task#14.

Cause 5 of 5 — TagResource for the same non-existent resource ARN (fixture license-manager-license-tag-lifecycle, step task#15).
AWS: same requirement as cause 4 — `InvalidParameterValueException`, Message `Invalid resource ARN. Resource does not exist. ARN: <arn>` (fixed text as above, ARN from the request, no trailing period).
Emulator: `Invalid resource ARN <arn>.` on the TagResource path too.
Why: as cause 4, on the write path; a tagging workflow retrying on 'resource does not exist' never matches.
Fix: same formatter as cause 4 — but it is reached from TagResource as well, so the step must be re-replayed separately.
Traces: license-manager-license-tag-lifecycle#task#15.

## Evidence
Cause 1 — ExtendLicenseConsumption (license-manager-extend-consumption-unknown-token#task#2), status 400 both sides:
  expected $.__type = 'ValidationException', $.Message = 'Required request parameter is blank: LicenseConsumptionToken.'
  actual   $.__type = 'ResourceNotFoundException', $.Message = 'Invalid value of consumptionToken.'

Cause 2 — GetGrant (license-manager-get-grant-unknown-arn#task#1 and #task#2), status 400 both sides:
  expected $.__type = 'ValidationException', $.Message = 'Invalid grant ARN <the request's grant ARN>.'
  actual   $.__type = 'InvalidParameterValueException', $.Message = "no grant exists with the ARN '<the request's grant ARN>'"

Cause 3 — UpdateLicenseConfiguration (license-manager-license-configuration-update-changes-count-and-status#task#4), status 400 and code InvalidParameterValueException both sides:
  expected $.Message = 'New license count value cannot be lower than already consumed (<consumed count>) licenses for license configuration <license configuration ARN>.'
  actual   $.Message = "Field 'licenseCount' cannot be lesser than 0."

Cause 4 — ListTagsForResource (license-manager-license-tag-lifecycle#task#14), status 400 and code InvalidParameterValueException both sides:
  expected $.Message = 'Invalid resource ARN. Resource does not exist. ARN: <the request's resource ARN>'  (no trailing period)
  actual   $.Message = 'Invalid resource ARN <the request's resource ARN>.'

Cause 5 — TagResource (license-manager-license-tag-lifecycle#task#15): identical expected/actual pair to cause 4 on the write path.

In every one of the five the recorded ARNs/tokens/counts are that run's values; the requirement is the fixed text plus the variable parts taken from the request and the emulator's own state.

## Steps to Reproduce
1. Boot the emulator and point a license-manager client at it.
2. Cause 1: call ExtendLicenseConsumption with a LicenseConsumptionToken the service holds no consumption for (as the fixture's step does). Emulator: 400 ResourceNotFoundException 'Invalid value of consumptionToken.'; AWS: 400 ValidationException 'Required request parameter is blank: LicenseConsumptionToken.'.
3. Cause 2: call GetGrant with GrantArn='arn:aws:license-manager::<account>:grant:g-<32 hex>' for a grant that was never created, with and without Version. Emulator: InvalidParameterValueException "no grant exists with the ARN '...'"; AWS: ValidationException 'Invalid grant ARN <arn>.'.
4. Cause 3: CreateLicenseConfiguration, then UpdateLicenseConfiguration on it with a LicenseCount below the consumed count (0 consumed -> any negative count). Compare the Message with AWS's 'New license count value cannot be lower than already consumed (0) licenses for license configuration <arn>.'.
5. Causes 4 and 5: call ListTagsForResource and then TagResource with a license ARN that names no license. Compare each Message with AWS's 'Invalid resource ARN. Resource does not exist. ARN: <arn>'.
6. Re-replay license-manager-extend-consumption-unknown-token (task#2), license-manager-get-grant-unknown-arn (task#1), license-manager-license-configuration-update-changes-count-and-status (task#4) and license-manager-license-tag-lifecycle (task#14, task#15).
