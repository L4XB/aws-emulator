Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected appconfigcloudextension.get-configuration-identifier-length-limits-rejected appconfigcloudextension.get-configuration-serves-deployed-hosted-version appconfigcloudextension.get-flag-context-limits-rejected appconfigcloudextension.get-flag-context-size-bounds-rejected appconfigcloudextension.get-flag-for-undefined-key-rejected
Issue-Shape-Id: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Key: cloudextensions|CreateProfileEntry|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Trace-Services: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# CreateProfileEntry cannot bind aws:appconfig: the seeded extension catalog does not publish it, so every AppConfig cloud-extension workflow is unreachable

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileEntry

## Description
Cause 1 of 1: binding the AppConfig cloud extension to a Cloud Extensions profile is refused as a missing resource, so nothing downstream of that binding can ever run.

AWS: Cloud Extensions publishes an `aws:appconfig` extension in its extension catalog (the AppConfig cloud extension that serves GetConfiguration/GetFlag on the local runtime interface). Smithy (services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json): CreateProfileEntry 'Creates a profile entry that binds an extension to a profile. The extension must exist and the profile must not already have an entry for that extension.' — POST /profiles/{profileIdentifier}/entries, success code 201, errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ValidationException(400); input member `extensionIdentifier` (ExtensionId, len 6..49, pattern ^[a-z0-9]{3,16}:[a-z][a-z0-9]+([_-][a-z0-9]+)*$) is 'The id of the extension to bind, such as aws:secretsmanager'. The Extension resource binds only GetExtension/ListExtensions/ListExtensionVersions — there is no operation that publishes an extension, so the catalog is service data the emulator must seed. Recorded behavior only for the exact aws:appconfig release list: the checks bind it with versionPolicy {updateStrategy: AUTOMATIC, versionSelector: '1.x.x'} and approve ['appconfigdata'], and AWS answers 201 with the entry (id, extensionId 'aws:appconfig', resolvedVersion, effectiveSettings, approvedCapabilities, interfaces).

Emulator: CreateProfileEntry answers the modelled ResourceNotFoundException (HTTP 404, x-amzn-errortype ResourceNotFoundException) with message 'The specified resource does not exist or the caller does not have permission to access it.' — botocore surfaces it as 'An error occurred (ResourceNotFoundException) when calling the CreateProfileEntry operation: ...'. In that message the whole sentence is the emulator's FIXED generic not-found text and carries no variable part at all; the resource type and identifier it is built from (EXTENSION_RESOURCE_TYPE, the request's extensionIdentifier 'aws:appconfig') never reach the client. The refusal is unconditional for this extension id and is raised for both spellings of the owning profile identifier (the profile id and the profile name), because the profile was already resolved one step earlier. Root cause: the seeded extension catalog publishes only 'aws:secretsmanager', 'aws:parameterstore' and 'community:localcache', so store.extension("aws:appconfig") resolves nothing and the handler takes its extension-not-found branch before any settings/capability/interface validation runs.

Why: a client that follows the documented AppConfig cloud-extension setup (create a Cloud Extensions profile, add an entry for aws:appconfig, approve the appconfigdata capability, run a function with the extension layer) cannot create the entry at all. No profile ever has an appconfig entry, the runtime interface on localhost:5333/appconfig/ is never served by any profile, and every operation of that extension — GetConfiguration and GetFlag, their identifier-length and context-size validation, their 404 for an undefined flag key, their variant rule evaluation — is unreachable. All 8 behavioral checks of this service die in setup; the emulator reports the caller asked for a resource that does not exist, which a client reads as 'I typed the extension id wrong' rather than 'this service does not publish the extension'.

Fix: the seeded extension catalog of the cloudextensions control plane — add the aws:appconfig extension with its released versions (at least one 1.x release so a '1.x.x' AUTOMATIC selector resolves), its display name/description, and the configuration schema it declares, including the 'appconfigdata' capability that `approve` names and the interface the local runtime serves; the CreateProfileEntry handler's extension-resolution branch is correct once the catalog publishes the extension. Note the related open issue 20261216T193856Z-cloudextensions-createprofileentry-rejects-valid-entry-creation-so-entries-never.md — that one is CreateProfileEntry answering 400 ValidationException for aws:parameterstore entries AWS accepts (settings/capability validation against the seeded catalog); this one is a different refusal (404, extension absent from the catalog entirely) and is not closed by it.

Traces: the six failing behavioral checks listed under trace_ids, all of which error at the same cx.create_profile_entry(extensionIdentifier='aws:appconfig') setup call. Code: services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs lines 288-402 (seeded_catalog publishes three extensions, none of them aws:appconfig); services/service-com-amazonaws-cloudextensions-controlplane/src/ops/create_profile_entry.rs lines 285-293 (the extension-not-found branch taken).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: appconfigcloudextension 0/8 passed (0%), 8 errored.

Six checks (the two others are OWNED by an open ssm GetParameter issue and were skipped) error with the identical traceback tail:
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the CreateProfileEntry operation: The specified resource does not exist or the caller does not have permission to access it.

The failing call in each check, after cloudextensions CreateProfile has just succeeded and returned an id matching [a-z0-9]{10,63}:
  cx.create_profile_entry(profileIdentifier=<profile id, or the profile name in two of the checks>,
                          extensionIdentifier="aws:appconfig",
                          versionPolicy={"updateStrategy": "AUTOMATIC", "versionSelector": "1.x.x"},
                          approve=["appconfigdata"], tags={"sim2real": <check>})
Expected: 201 with the entry (entry["id"] matching [a-z0-9]{10,63}, entry["extensionId"] == "aws:appconfig", and ListProfileEntries then reporting exactly that one aws:appconfig entry).
Actual: 404 ResourceNotFoundException, no entry created.

Failure is independent of whether the profile is addressed by id (get-configuration-identifier-length-limits-rejected, get-configuration-serves-deployed-hosted-version, get-flag-context-limits-rejected, get-flag-for-undefined-key-rejected) or by name (get-configuration-identifier-length-bounds-rejected, get-flag-context-size-bounds-rejected), confirming the refusal is on the extension lookup, not the profile lookup.

Checkout evidence: services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs seeded_catalog() returns exactly {"aws:secretsmanager", "aws:parameterstore", "community:localcache"}; services/service-com-amazonaws-cloudextensions-controlplane/src/ops/create_profile_entry.rs lines 285-293 return ResourceNotFoundException(not_found(EXTENSION_RESOURCE_TYPE, extension_identifier)) whenever store.extension(id) is None.

Smithy: CreateProfileEntry http {POST /profiles/{profileIdentifier}/entries, code 201}; errors ConflictException(409)/ResourceNotFoundException(404)/ServiceQuotaExceededException(402)/ValidationException(400).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. cloudextensions CreateProfile: POST /profiles with a name and extensionDefaults {interfaceDefaults: {http: {authentication: {none: true}}}} — succeeds, returns an id.
3. cloudextensions CreateProfileEntry: POST /profiles/{that id}/entries with extensionIdentifier 'aws:appconfig', versionPolicy {updateStrategy: 'AUTOMATIC', versionSelector: '1.x.x'} and approve ['appconfigdata'].
4. Observe 404 ResourceNotFoundException ('The specified resource does not exist or the caller does not have permission to access it.') instead of 201 with the entry; repeating step 3 with the profile NAME as profileIdentifier gives the same 404.
5. ListExtensions on the same emulator reports only aws:secretsmanager, aws:parameterstore and community:localcache — aws:appconfig is not published, so no profile can ever serve the AppConfig cloud extension at http://localhost:5333/appconfig/ and every appconfigcloudextension GetConfiguration/GetFlag check fails in setup.
