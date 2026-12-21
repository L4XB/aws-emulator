Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lightsail.metadata-options-update-settles-applied-in-both-reads
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail.metadata-options-update-settles-applied-in-both-reads|_until#13|AssertionError|raise AssertionError(f"{what} never held; last read {value!r}")
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: e6215c77f8cab84632d88e2867bd00c708ab97f2

# lightsail UpdateInstanceMetadataOptions resets omitted metadata members to their defaults instead of leaving them unchanged (httpTokens falls back to optional)

> _Note: this issue was identified against the code base at commit `e6215c77f8cab84632d88e2867bd00c708ab97f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateInstanceMetadataOptions

## Description
1 cause.

Cause 1 of 1: a partial UpdateInstanceMetadataOptions clobbers the members the request did not name. Failing check: lightsail.metadata-options-update-settles-applied-in-both-reads.

AWS: Smithy (services/service-com-amazonaws-lightsail-lightsail-20161128) models UpdateInstanceMetadataOptionsRequest with only `instanceName` (@required, pattern ^\w[\w\-]*\w$) required; `httpTokens` (enum HttpTokens), `httpEndpoint` (enum HttpEndpoint), `httpPutResponseHopLimit` (integer) and `httpProtocolIpv6` (enum HttpProtocolIpv6) are all optional. A request that names a subset modifies exactly that subset: the instance's remaining metadata options keep the value they already had, and GetInstance/GetInstances continue to report them. The model's member doc for `httpTokens` ("If the parameter is not specified in the request, the default state is optional") states the default for an instance's metadata options, not a reset applied on every update; recorded behavior shows an instance whose token state is already `required` keeps `required` across an update that names only `httpPutResponseHopLimit` and `httpEndpoint`, settling with state `applied`.

Emulator: after UpdateInstanceMetadataOptions(instanceName=<name>, httpPutResponseHopLimit=1, httpEndpoint="disabled") on a running instance whose metadataOptions read {state: applied, httpTokens: required, httpEndpoint: enabled, httpPutResponseHopLimit: <not 1>, httpProtocolIpv6: disabled}, the metadataOptions GetInstance reports settle as {state: applied, httpTokens: optional, httpEndpoint: disabled, httpPutResponseHopLimit: 1, httpProtocolIpv6: disabled}. The two members the request named are applied correctly and `state` settles to `applied`; `httpTokens` — which the request never mentioned — is rewritten from `required` to the default `optional`. The handler evidently rebuilds the whole metadataOptions record from the request, substituting each absent member's default rather than the instance's stored value.

Why: a client that tightens an instance to IMDSv2-only (httpTokens=required) and later adjusts an unrelated metadata knob (hop limit, endpoint, IPv6) silently loses that enforcement — the instance drops back to accepting unsigned, v1 metadata credential requests with no error, no operation failure and no indication in the response. The same loss hits any member omitted from a partial update, so no partial update of metadata options is safe against this emulator, and read-back-based drift detection sees a change the caller never requested.

Fix: the UpdateInstanceMetadataOptions handler and the instance metadata-options state it writes — merge the present request members onto the instance's stored metadataOptions instead of constructing a fresh record with per-member defaults for the absent ones; defaults belong only to instance creation.

Traces: lightsail.metadata-options-update-settles-applied-in-both-reads (the check reads the settled options through both GetInstance and GetInstances; it fails on the GetInstance read, so the GetInstances read of the same record is untested but served from the same clobbered state).

## Evidence
Check lightsail.metadata-options-update-settles-applied-in-both-reads, verdict mismatch:

AssertionError: GetInstance metadata options equal to {'state': 'applied', 'httpTokens': 'required', 'httpEndpoint': 'disabled', 'httpPutResponseHopLimit': 1, 'httpProtocolIpv6': 'disabled'} never held; last read {'state': 'applied', 'httpTokens': 'optional', 'httpEndpoint': 'disabled', 'httpPutResponseHopLimit': 1, 'httpProtocolIpv6': 'disabled'}

Expected (AWS): the only members that change are the ones the request named — httpEndpoint enabled -> disabled, httpPutResponseHopLimit -> 1 — while httpTokens stays at the instance's existing value (`required` here) and state settles to `applied`.
Actual (emulator): httpTokens additionally changes required -> optional, the enum default for an unspecified httpTokens.

The pre-update read used as the baseline was accepted by the check's own guard (httpEndpoint == 'enabled' and httpPutResponseHopLimit != 1), so the divergence is confined to the member the request omitted. No error was returned: the update reported operationType=UpdateInstanceMetadataOptions, resourceType=Instance and the state reached `applied`.

## Steps to Reproduce
1. ImportKeyPair a key pair, then CreateInstances a nano instance (blueprintId amazon_linux_2023, bundleId nano_3_0) in an available zone of the region, and poll GetInstance until instance.state.name == "running".
2. Poll GetInstance until instance.metadataOptions.state == "applied" and record the whole metadataOptions map; note httpTokens (a freshly created Lightsail instance reports `required`) and that httpEndpoint is `enabled` with httpPutResponseHopLimit != 1.
3. Call UpdateInstanceMetadataOptions(instanceName=<name>, httpPutResponseHopLimit=1, httpEndpoint="disabled") — naming neither httpTokens nor httpProtocolIpv6.
4. Poll GetInstance until metadataOptions.state == "applied" again and compare the map to step 2 with only httpEndpoint and httpPutResponseHopLimit replaced.
5. Observe httpTokens has also changed to `optional`. Repeat the comparison via GetInstances (paging on nextPageToken until the instance is found) to confirm both read paths report the clobbered value.
