Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudextensions.list-profile-entries-pages-join-to-unpaged-listing
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|CreateProfileEntry|ValidationException
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: 76afd05ba45e85f3b59c1644d85e8a1185d3b9ef

# CreateProfileEntry refuses a valid binding to aws:secretsmanager: the seeded catalog declares the wrong capability path and no security.ssrfToken setting

> _Note: this issue was identified against the code base at commit `76afd05ba45e85f3b59c1644d85e8a1185d3b9ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileEntry

## Description
A CreateProfileEntry that binds the published extension `aws:secretsmanager`, approving the capability that extension requires and submitting the settings it declares, is refused by the emulator with HTTP 400 ValidationException instead of being created. The cause is the seeded extension catalog record for `aws:secretsmanager` (`secretsmanager_configuration()` in src/state/catalog.rs): its declared configuration schema is not the published one, so `CreateProfileEntry`'s own schema checks (`unknown_setting`, then the `approve` -> `release.capability_at(path)` lookup) reject values a deployer is entitled to send. Because the refusal aborts the third of three creates, the whole ListProfileEntries pagination check never reaches the listing it is about.

Note: the open issue `20261220T144314Z-cloudextensions-extension-catalog-serves-an-emulator-authored-aws.md` ('cloudextensions extension catalog serves an emulator-authored aws:parameterstore release instead of the published one') covers the seeded record for aws:parameterstore ONLY — the parameterstore binding in this check succeeds. Neither it nor the other open cloudextensions issues (`...createprofileentry-required-capabilities-are-not-enforced-and-an.md`, which owns the required-capability-enforcement and duplicate-name-conflict clusters, `...profile-entry-projection-serves-catalog-defaults-instead-of.md`, `...profile-entry-refusals-omit-reason-errors-and-conflict.md`, or the two scaffold-stub issues) covers the aws:secretsmanager record or the refusal below. 2 causes, both in that one seeded catalog record.

Cause 1 of 2: `settings.security` (and its `ssrfToken` member) is not declared, so a valid settings document is refused as UNKNOWN_SETTING.
AWS: recorded behavior only for the catalog content — the Smithy model constrains the envelope, not what a release declares (CreateProfileEntry.settings is `Settings`, free-form JSON: "Keys are the extension's setting ids and the values are validated against the extension's settings definitions"; errors ValidationException (HTTP 400), ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402); success status 201). The recorded behavior shows the published `aws:secretsmanager` release declares a `security` group setting holding an `ssrfToken` member, and that `CreateProfileEntry` with `settings = {"security": {"ssrfToken": <token>}}` is created (HTTP 201) and lists back.
Emulator: the seeded release declares exactly three settings — `secretId`, `cacheTtlSeconds`, `refreshOnStart` — and no `security` group at all, so `crate::state::unknown_setting` fires and the call is refused HTTP 400 `ValidationException`. Fixed text of the message: `Invalid request` (the service's constant ValidationException summary); variable detail: `reason = FIELD_VALIDATION_FAILED` and one `errors[0].semanticError` whose `problem` is `UNKNOWN_SETTING` and whose `item` is the dotted path of the member from the request (here `settings.security`). The replay surfaces it as `botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateProfileEntry operation: Invalid request`.
Why: a client that reads the catalog in AWS, or that was written against the published extension, sends the setting the extension actually declares and is told the request is malformed. Every downstream read of that entry — its effectiveSettings, the runtime's behaviour under that setting — is unreachable, and no entry exists at all.
Fix: the seeded catalog data for `aws:secretsmanager` — the setting list `secretsmanager_configuration()` builds — must declare the published settings, including the `security` group and its `ssrfToken` member, so the ingress `unknown_setting` check accepts what the published release accepts. The handler's validation order is correct; only the data it validates against is wrong.
Traces: cloudextensions.list-profile-entries-pages-join-to-unpaged-listing.

Cause 2 of 2: the required capability of `aws:secretsmanager` is declared under the id `awsAccess` instead of the published path, so `approve: ["secretsmanager"]` is refused as UNKNOWN_CAPABILITY.
AWS: recorded behavior only for the catalog content; the model states the rule — CreateProfileEntry.approve is a `CapabilityPathList` (len ..100), "A list of capability paths to approve. Each path must correspond to a capability instance declared by the extension", and the modeled refusal class is ValidationException (HTTP 400) with `SemanticError$problem` documented as an uppercase code "such as UNKNOWN_CAPABILITY". The recorded behavior shows the published `aws:secretsmanager` release declares the capability a deployer must approve at the path `secretsmanager`, and that `approve = ["secretsmanager"]` is accepted (HTTP 201).
Emulator: `secretsmanager_configuration()` declares a single capability with `id: "awsAccess"` (its AWS action list is keyed by the service name `secretsmanager`, which is a different field). `capability_at("secretsmanager")` therefore resolves nothing and the call is refused HTTP 400 `ValidationException`, message `Invalid request` (fixed text), `reason = FIELD_VALIDATION_FAILED`, `errors[0].semanticError.problem = UNKNOWN_CAPABILITY`, `item = approve`, `value` = the path from the request. This fires for every caller approving the published path, independent of Cause 1 — fixing only the settings leaves the create refused here.
Why: the one capability this extension requires cannot be approved at all under its published path, so no usable `aws:secretsmanager` entry can be created; a deployer following AWS's catalog is refused, and the only path that works is an emulator-invented id no real client sends.
Fix: the seeded catalog data for `aws:secretsmanager` in the same record — the capability id the release declares must be the published capability path, so `ExtensionVersion::capability_at` resolves it and `GetExtension`/`ListExtensions` report it to a deployer. This is catalog data, not handler logic.
Traces: cloudextensions.list-profile-entries-pages-join-to-unpaged-listing.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check `cloudextensions.list-profile-entries-pages-join-to-unpaged-listing` (verdict: error), grouped under service heading `### cloudextensions`.

Replay output:
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateProfileEntry operation: Invalid request

Expected: all three creates return HTTP 201 and the profile then lists three entries.
Actual: the first two creates succeed and the third is refused HTTP 400 ValidationException.

The check creates one entry per published extension, each approving the capability that extension requires (`_bindings()`):
  1. {extensionIdentifier: "aws:parameterstore", approve: ["parameterStoreRead"]}  -> accepted (catalog declares capability id "parameterStoreRead")
  2. {extensionIdentifier: "aws:appconfig",      approve: ["appconfigdata"]}       -> accepted (catalog declares capability id "appconfigdata")
  3. {extensionIdentifier: "aws:secretsmanager", approve: ["secretsmanager"],
      settings: {"security": {"ssrfToken": <hex>}}}                               -> refused 400 ValidationException

Source of the refusal, in this checkout:
- services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs, `secretsmanager_configuration()` (lines 590-655): settings are exactly `secretId` (line 595), `cacheTtlSeconds` (line 611), `refreshOnStart` (line 624) — there is no `security` group and no `ssrfToken`; the sole capability is declared `id: "awsAccess"` (line 636), with `"secretsmanager"` appearing only as the key of the AWS action map (line 641), which `capability_at` does not consult.
- services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs, `ExtensionVersion::capability_at` (lines 133-155): the last path segment is matched against capability ids only.
- services/service-com-amazonaws-cloudextensions-controlplane/src/ops/create_profile_entry.rs: the unknown-setting refusal (lines 409-411, `crate::state::unknown_setting`) runs BEFORE the unknown-capability refusal (lines 416-431), so `settings.security` is reported first; with settings omitted the `approve` path refusal fires instead.
- services/service-com-amazonaws-cloudextensions-controlplane/src/state/refusals.rs: `VALIDATION_MESSAGE = "Invalid request"` (line 33), `REASON_FIELD_VALIDATION_FAILED = "FIELD_VALIDATION_FAILED"` (line 62), `PROBLEM_UNKNOWN_SETTING` (line 195), `PROBLEM_UNKNOWN_CAPABILITY` (line 189).

No per-run value is part of the requirement here: the ssrfToken is a fresh uuid4 hex per run, the profile name and entry ids are generated, and the account/region/host differ per environment. The requirement is that a binding to aws:secretsmanager approving its published capability path and setting its published `security.ssrfToken` setting is created with HTTP 201.

## Steps to Reproduce
1. Boot the cloudextensions emulator from this checkout.
2. CreateProfile with any valid name; take its `id` as <pid>.
3. POST CreateProfileEntry with profileIdentifier=<pid>, extensionIdentifier="aws:parameterstore", approve=["parameterStoreRead"] — observe HTTP 201.
4. POST CreateProfileEntry with profileIdentifier=<pid>, extensionIdentifier="aws:appconfig", approve=["appconfigdata"] — observe HTTP 201.
5. POST CreateProfileEntry with profileIdentifier=<pid>, extensionIdentifier="aws:secretsmanager", approve=["secretsmanager"], settings={"security": {"ssrfToken": "<any 32-hex token>"}} — observe HTTP 400 ValidationException, message "Invalid request", reason FIELD_VALIDATION_FAILED, errors[0].semanticError.problem = UNKNOWN_SETTING, item = "settings.security". Expected: HTTP 201 with the created entry.
6. Repeat step 5 with `settings` omitted entirely — observe the same 400 with errors[0].semanticError.problem = UNKNOWN_CAPABILITY, item = "approve", value = "secretsmanager". This is the second, independent cause.
7. GET /extensions/aws:secretsmanager and observe the served configuration declares capability id "awsAccess" and no `security` setting group, which is the data both refusals come from.
8. Re-run the behavioral check cloudextensions.list-profile-entries-pages-join-to-unpaged-listing to confirm both causes are closed: it must get past all three creates and then assert that ListProfileEntries paged at maxResults=1 joins to the same three ids one maxResults=100 call returns, with no nextToken on the last page.
