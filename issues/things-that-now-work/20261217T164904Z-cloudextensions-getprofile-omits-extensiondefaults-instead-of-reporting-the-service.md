Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudextensions.profile-lifecycle-defaults-and-listing
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions.profile-lifecycle-defaults-and-listing|run#14|KeyError|auth = got["extensionDefaults"]["interfaceDefaults"]["http"]["authentication"]
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: d46682dab242f98eddde7ec051be6f9466c66675

# GetProfile omits extensionDefaults instead of reporting the service's resolved HTTP authentication default

> _Note: this issue was identified against the code base at commit `d46682dab242f98eddde7ec051be6f9466c66675`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProfile

## Description
Cause 1 of 1: GetProfile on a profile created WITHOUT extensionDefaults returns no extensionDefaults member at all, where AWS reports the defaults in force for the profile, including the service's own default HTTP authentication.

AWS: Smithy GetProfile (GET /profiles/{identifier}, 200) declares GetProfileOutput.extensionDefaults -> ExtensionDefaults, documented "Default values used by the extensions in this profile. These can be overridden at the profile entry level." ExtensionDefaults.interfaceDefaults -> InterfaceDefaults.http -> HttpInterfaceDefaults.authentication -> the Authentication union, whose runtimeCredentials member targets RuntimeCredentials and is documented "Clients sign requests with SigV4 using the AWS credentials the Cloud Extensions Runtime gets from its environment." Recorded behavior: a profile created with no extensionDefaults is read back with extensionDefaults present and interfaceDefaults.http.authentication set to the runtimeCredentials variant carrying an empty RuntimeCredentials structure, i.e. the JSON body contains "extensionDefaults": {"interfaceDefaults": {"http": {"authentication": {"runtimeCredentials": {}}}}}. An empty modelled structure is a PRESENT member serialized as {}, not an omitted one. The shape of this value is fixed by the model (member names extensionDefaults / interfaceDefaults / http / authentication / runtimeCredentials); nothing in it is taken from the request.

Emulator: the 200 body carries no extensionDefaults key whatsoever, so the client-side lookup of extensionDefaults raises KeyError: 'extensionDefaults'. The store keeps extensionDefaults exactly as submitted (None when the create set none) and the shared profile projection copies it through verbatim, so a profile that set no defaults reports none. The service already knows this default: the per-entry projection fills the same tree in and substitutes Authentication::runtimeCredentials(RuntimeCredentials {}) where the profile named no http authentication, and it is reported on a profile ENTRY's inherited member but never on the PROFILE's own read.

Why: a client reading a profile cannot tell how clients of that profile's extension interfaces must authenticate. Every caller that navigates extensionDefaults.interfaceDefaults.http.authentication to decide whether to sign with SigV4 (runtimeCredentials), with an issued extension key, or not at all fails outright on the missing member rather than seeing the runtime-credentials default; a console or inventory tool renders the profile as having no defaults, and an edit-then-write round trip over the read value drops them.

Fix: the shared profile read projection behind GetProfile (the profile_view path in the service state's view layer, which GetProfile's handler copies into GetProfileOutput.extension_defaults) must report the RESOLVED defaults — the profile's own value for each default it set, and the service's default where it set none — the way the entry projection's inherited-defaults helper already does, rather than echoing the stored Option. The nested structures must serialize as {} when they carry no set members.

Related, but NOT the same cause: open issue 20261216T193856Z-cloudextensions-createprofile-drops-extensiondefaults-and-description-from-stored-profile.md covers extensionDefaults that WERE submitted being dropped on write/readback. This finding is about a profile that submitted none and must still be read back with the service's default; fixing persistence alone leaves it broken.

Traces: behavioral check cloudextensions.profile-lifecycle-defaults-and-listing.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check cloudextensions.profile-lifecycle-defaults-and-listing, verdict=error:

  File "check_cloudextensions_profile_lifecycle_defaults_and_listing.py", line 91, in run
    auth = got["extensionDefaults"]["interfaceDefaults"]["http"]["authentication"]
  KeyError: 'extensionDefaults'

Expected (AWS): GetProfile 200 on a profile created with only name/description/tags returns
  extensionDefaults = {"interfaceDefaults": {"http": {"authentication": {"runtimeCredentials": {}}}}}
both when resolved by id and when resolved by name.
Actual (emulator): GetProfile 200 with no extensionDefaults member in the body (the parsed response has no such key).

Smithy (services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json):
- GetProfileOutput.extensionDefaults -> ExtensionDefaults (not @required, but returned by AWS here)
- ExtensionDefaults.interfaceDefaults -> InterfaceDefaults; InterfaceDefaults.http -> HttpInterfaceDefaults; HttpInterfaceDefaults.authentication -> Authentication (union: none | runtimeCredentials | extensionKey)
- Authentication.runtimeCredentials -> RuntimeCredentials, "Clients sign requests with SigV4 using the AWS credentials the Cloud Extensions Runtime gets from its environment."

Emulator code path: services/service-com-amazonaws-cloudextensions-controlplane/src/ops/get_profile.rs:185-195 copies view.extension_defaults straight into the output; services/service-com-amazonaws-cloudextensions-controlplane/src/state/views.rs:64-75 (profile_view) sets extension_defaults = profile.extension_defaults.clone() with no defaulting, while views.rs:220-235 (inherited_defaults) does perform exactly the required filling-in for entry reads and is deliberately not applied to the profile read (see the comment at views.rs:217-219).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST /profiles with a body carrying only a name (and optionally a description and tags) and NO extensionDefaults.
3. GET /profiles/{id} and GET /profiles/{name} for that profile.
4. Observe both 200 bodies contain no extensionDefaults member. AWS returns extensionDefaults.interfaceDefaults.http.authentication = {"runtimeCredentials": {}} for a profile that set no defaults.
5. Re-replay behavioral check cloudextensions.profile-lifecycle-defaults-and-listing to confirm the fix.
