Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-create-license-validity-end-length
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-create-license-validity-end-length license-manager-license-configuration-create-read-delete license-manager-license-tag-lifecycle
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|CreateLicense|4xx->2xx|$.Message
Issue-Key: license-manager|CreateLicense|4xx->2xx|$.__type
Issue-Key: license-manager|CreateLicense|4xx->2xx|status
Issue-Key: license-manager|ListLicenseConfigurations|4xx->2xx|$.Message
Issue-Key: license-manager|ListLicenseConfigurations|4xx->2xx|$.__type
Issue-Key: license-manager|ListLicenseConfigurations|4xx->2xx|status
Issue-Key: license-manager|TagResource|4xx->2xx|$
Issue-Key: license-manager|TagResource|4xx->2xx|status
Issue-Key: license-manager|ListTagsForResource|2xx->2xx|$.Tags[Key="aws:reserved"]
Issue-Key: license-manager|DeleteLicenseConfiguration|2xx->4xx|$
Issue-Key: license-manager|DeleteLicenseConfiguration|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 11bc737b3d99e003e8a0aa7eb543e382d49c306e

# license-manager mutation gates diverge: three refusals AWS makes are never made and one valid delete is refused (5 causes)

> _Note: this issue was identified against the code base at commit `11bc737b3d99e003e8a0aa7eb543e382d49c306e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLicense

## Description
Five causes, one shared fault family: this service's request gates do not agree with AWS's — three requests AWS refuses with 400 InvalidParameterValueException are accepted with 200 (and one of them leaves state AWS would never hold), and one request AWS accepts with 200 is refused 400. This issue bundles FIVE causes — a fixer must close all five before submitting.

Cause 1 of 5 — CreateLicense accepts an ISO8601DateTime whose fractional-second part AWS rejects (fixture license-manager-create-license-validity-end-length, step task#2).
AWS: Smithy: CreateLicense.Validity targets `DatetimeRange`, whose members target `ISO8601DateTime` (@length 0..50, the ISO8601 @pattern that permits an unbounded `(\.[0-9]+)?` fraction); CreateLicense models `InvalidParameterValueException` 400. A value with a 29-digit fraction satisfies BOTH modeled constraints (it is exactly 50 characters and matches the pattern), yet the recording shows AWS refusing it with `InvalidParameterValueException` and Message `Invalid value for ISO8601DateTime: <the offending value>.` — fixed text `Invalid value for ISO8601DateTime: ` + the request's value verbatim + `.`. This value check beyond the model is recorded behavior only.
Emulator: HTTP 200 — it mints a license and returns LicenseArn/Status/Version.
Why: the emulator stores a license whose validity range AWS would never have accepted, so a client's negative test passes against AWS and fails here, and every later read of that license reports a timestamp AWS cannot represent.
Fix: CreateLicense's validation — an ISO8601DateTime value check (applied to Validity.Begin, Validity.End and every ISO8601DateTime input member) that refuses out-of-range precision with the sentence above, in addition to the modeled length/pattern checks.
Traces: license-manager-create-license-validity-end-length#task#2.

Cause 2 of 5 — ListLicenseConfigurations accepts an invalid ARN inside LicenseConfigurationArns (fixture license-manager-license-configuration-create-read-delete, step task#7).
AWS: Smithy: ListLicenseConfigurations.LicenseConfigurationArns targets `StringList`; the operation models `InvalidParameterValueException` 400 (it models no ValidationException at all). When any element is not a license-configuration ARN, AWS refuses the whole call with `InvalidParameterValueException` and the fixed Message `LicenseConfigurationArns contains an invalid ARN.` — a member-naming sentence with no value interpolation.
Emulator: HTTP 200 with a (filtered) result list, as if the bad element were simply unmatched.
Why: a caller that passes a typo'd or foreign ARN gets a silently short list instead of a refusal, so a configuration it believes it queried is reported as absent.
Fix: ListLicenseConfigurations' input validation — validate every element of LicenseConfigurationArns before selection and refuse with the fixed sentence.
Traces: license-manager-license-configuration-create-read-delete#task#7.

Cause 3 of 5 — TagResource accepts a reserved `aws:`-prefixed (system) tag key (fixture license-manager-license-tag-lifecycle, step task#12).
AWS: Smithy: TagResource.ResourceArn and .Tags are @required; the operation models `InvalidParameterValueException` 400. AWS refuses an end-user attempt to write a system tag with `InvalidParameterValueException` and the fixed Message `Caller is an end user and not allowed to mutate system tags` — fixed text only, no interpolated values and no trailing period.
Emulator: HTTP 200 with an empty body; the reserved tag is written.
Why: the `aws:` namespace is reserved for AWS-managed tags; accepting a write into it lets a client build state (and tag-based policies/billing views) that real AWS rejects outright, and hides a refusal the client must handle.
Fix: TagResource's tag-key validation — the reserved-prefix guard, before any tag is stored.
Traces: license-manager-license-tag-lifecycle#task#12.

Cause 4 of 5 — the reserved tag accepted by cause 3 is then reported by ListTagsForResource (fixture license-manager-license-tag-lifecycle, steps task#13 and task#18).
AWS: ListTagsForResource returns `Tags` (TagList) for the resource; because the system-tag write is refused, no `aws:`-prefixed entry the caller tried to write is ever present in the response.
Emulator: the response's Tags list carries the entry `{'Key': 'aws:reserved', 'Value': 'x'}` (that key/value is the fixture's; the requirement is that NO caller-written `aws:`-prefixed key is ever listed), and it persists across the fixture's later read at task#18.
Why: a client enumerating tags sees a system tag it appears to own and may try to untag it, and any tag-set comparison against AWS diverges for the whole lifetime of the resource.
Fix: closing cause 3's guard removes the stored tag; the read path must additionally never project caller-written reserved keys. This cause has its own replay step and must be re-replayed separately.
Traces: license-manager-license-tag-lifecycle#task#13, license-manager-license-tag-lifecycle#task#18.

Cause 5 of 5 — DeleteLicenseConfiguration refuses an ARN this emulator itself minted and served (fixture license-manager-license-configuration-create-read-delete, step task#5).
AWS: Smithy: DeleteLicenseConfiguration.LicenseConfigurationArn is @required (target String), the output shape is empty, and the operation models `InvalidParameterValueException` 400. The recording shows AWS answering HTTP 200 with an empty body `{}` for this step, i.e. the delete of that license-configuration ARN succeeds (recorded behavior; the model states no precondition).
Emulator: HTTP 400 `InvalidParameterValueException` with Message `Invalid license configuration ARN <arn>.` for the same `arn:<partition>:license-manager:<region>:<account>:license-configuration:lic-<id>` it created earlier in the fixture and happily returned from GetLicenseConfiguration and ListLicenseConfigurations.
Why: the delete leg of the configuration lifecycle is unreachable — a client that creates, reads and then deletes a license configuration is refused on its own identifier, and the message blames the ARN's grammar for something the service accepted on every other path.
Fix: DeleteLicenseConfiguration's handler — its ARN parsing/lookup must accept the same license-configuration ARN form the mint and read paths use, and a delete of a configuration that is already gone must still answer 200 with an empty body rather than being reported as an invalid ARN. Hypothesis: either the delete path re-parses the ARN under a stricter grammar than the minting path, or an already-absent record is mapped onto the invalid-ARN refusal instead of the recorded success.
Traces: license-manager-license-configuration-create-read-delete#task#5.

## Evidence
Cause 1 — CreateLicense (license-manager-create-license-validity-end-length#task#2):
  expected status 400, $.__type = 'InvalidParameterValueException', $.Message = 'Invalid value for ISO8601DateTime: <the offending Validity value>.'
  actual   status 200, no __type, no Message (a license is created).

Cause 2 — ListLicenseConfigurations (license-manager-license-configuration-create-read-delete#task#7):
  expected status 400, $.__type = 'InvalidParameterValueException', $.Message = 'LicenseConfigurationArns contains an invalid ARN.'
  actual   status 200, no __type, no Message.

Cause 3 — TagResource (license-manager-license-tag-lifecycle#task#12):
  expected status 400, body {'__type': 'InvalidParameterValueException', 'Message': 'Caller is an end user and not allowed to mutate system tags'}
  actual   status 200, empty body {} (the reserved tag is stored).

Cause 4 — ListTagsForResource (license-manager-license-tag-lifecycle#task#13, again at #task#18), status 200 both sides:
  expected: no caller-written aws:-prefixed entry in $.Tags
  actual:   $.Tags contains an extra entry {'Key': 'aws:reserved', 'Value': 'x'} (that run's key/value).

Cause 5 — DeleteLicenseConfiguration (license-manager-license-configuration-create-read-delete#task#5):
  expected status 200, body {}
  actual   status 400, body {'__type': 'InvalidParameterValueException', 'Message': 'Invalid license configuration ARN <the configuration ARN the emulator minted earlier in the same fixture>.'}

## Steps to Reproduce
1. Boot the emulator and point a license-manager client at it.
2. Cause 1: call CreateLicense with all required members and Validity={'Begin': '2026-01-01T00:00:00Z', 'End': '2099-12-31T00:00:00.00000000000000000000000000000Z'} (29 fractional digits, total length 50). The emulator answers 200 and mints a license; AWS answers 400 InvalidParameterValueException 'Invalid value for ISO8601DateTime: <value>.'.
3. Cause 2: call ListLicenseConfigurations with LicenseConfigurationArns=['<a string that is not a license-configuration ARN>']. The emulator answers 200; AWS answers 400 InvalidParameterValueException 'LicenseConfigurationArns contains an invalid ARN.'.
4. Cause 3: CreateLicense, then TagResource on its ARN with Tags=[{'Key': 'aws:reserved', 'Value': 'x'}]. The emulator answers 200; AWS answers 400 InvalidParameterValueException 'Caller is an end user and not allowed to mutate system tags'.
5. Cause 4: call ListTagsForResource on that license ARN. The emulator lists the aws:-prefixed entry; AWS lists no such tag (the write never landed). Repeat the read later in the lifecycle — it is still there.
6. Cause 5: CreateLicenseConfiguration, GetLicenseConfiguration and ListLicenseConfigurations on the returned ARN (all succeed), then DeleteLicenseConfiguration on that same ARN as the fixture does. The emulator answers 400 InvalidParameterValueException 'Invalid license configuration ARN <arn>.'; AWS answers 200 with an empty body.
7. Re-replay license-manager-create-license-validity-end-length (task#2), license-manager-license-configuration-create-read-delete (task#7, task#5) and license-manager-license-tag-lifecycle (task#12, task#13).
