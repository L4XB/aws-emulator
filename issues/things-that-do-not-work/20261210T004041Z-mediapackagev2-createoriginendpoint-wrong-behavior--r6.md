Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: e0b39d421e2619d67aa533ff68afd48d43166d3e

# A DASH manifest created without AvailabilityStartTimeConfiguration reports none, although the model states the service applies the default 2024-01-01T00:00:00Z

_Filed: 2026-12-10T00:40:41Z_
_Operation: CreateOriginEndpoint | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e0b39d421e2619d67aa533ff68afd48d43166d3e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`stored_dash_manifest` is the ONE place a submitted DASH manifest is turned into the stored (`Get*`) projection that `CreateOriginEndpoint`, `UpdateOriginEndpoint`, `GetOriginEndpoint` and `ListOriginEndpoints` all report. It materialises every other DASH member whose default the model documents in exactly this form — the manifest window, `UriPathType` ("If you don't specify a value, the default is LEAF"), `BandwidthReportingMode` ("AVERAGE ... This is the default"), and the manifest-side SCTE choice — but passes `AvailabilityStartTimeConfiguration` straight through from the request.

The model states a service-applied default for that member in the same words as the ones the crate does materialise: "If you don't specify a value, MediaPackage uses the default availability start time of `2024-01-01T00:00:00Z`." So a DASH manifest created without the member is stored with none and every later projection of the endpoint reports the member absent, where the service supplies `FixedAvailabilityStartTime: 2024-01-01T00:00:00Z`.

This is the rule the crate states for itself twice over: state.rs's module header says every member "the SERVICE applies rather than the caller" is "materialised ONCE, at create time, from the submitted value or the service's default, and stored — so the create response, a later read and the list projection all report the same concrete value", and `state.rs` carries one named constant per documented default (`DEFAULT_URI_PATH_TYPE`, `DEFAULT_DASH_BANDWIDTH_REPORTING_MODE`, `DEFAULT_URI_SEPARATOR`, `DEFAULT_STREAM_NAME_OUTPUT_MODE`, `DEFAULT_SEGMENT_NAME`, ...), each documented with the model sentence that states it. There is no such constant and no such materialisation for the availability start time.

Because `UpdateOriginEndpoint` replaces the whole manifest set through the same `stored_dash_manifest`, the same member stays absent after an update too.

This is a DIFFERENT defect from the open issue 20261208T144902Z-mediapackagev2-createoriginendpoint-validation--r4, which is about a value the caller DID send being stored unvalidated (hourly granularity, on/after 2024-01-01, at least 14 days in the past). This one is about the member being OMITTED and the documented default never being applied.

## Evidence

Smithy, `CreateDashManifestConfiguration$AvailabilityStartTimeConfiguration` (smithy_query query="shape" shape="CreateDashManifestConfiguration"):
  "The configuration for the DASH `availabilityStartTime` attribute of the Media Presentation Description (MPD). If you don't specify a value, MediaPackage uses the default availability start time of `2024-01-01T00:00:00Z`."
and `DashAvailabilityStartTimeConfiguration` is a union whose single member is `FixedAvailabilityStartTime` (timestamp, `date-time`), which `GetDashManifestConfiguration$AvailabilityStartTimeConfiguration` reports.

Handler side — services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:3158-3195 (`stored_dash_manifest`), the member passed through untouched:
  3194: `        availability_start_time_configuration: submitted.availability_start_time_configuration,`
beside the members of the SAME doc form that are materialised in the same struct literal:
  3182-3186: `        bandwidth_reporting_mode: Some(\n            submitted\n                .bandwidth_reporting_mode\n                .unwrap_or_else(|| DEFAULT_DASH_BANDWIDTH_REPORTING_MODE.to_string()),\n        ),`
  3189-3193: `        uri_path_type: Some(\n            submitted\n                .uri_path_type\n                .unwrap_or_else(|| DEFAULT_URI_PATH_TYPE.to_string()),\n        ),`
and the function's own doc, state.rs:3154-3157: "The stored form of a submitted DASH manifest. The window and the URI path type are the same server-applied settings the HLS families carry, and the bandwidth reporting mode is the DASH family's own one ([`DEFAULT_DASH_BANDWIDTH_REPORTING_MODE`]); everything else is reported only when it was configured."

The crate's own rule it breaks — state.rs:29-38 (module header): "The same holds for the members the SERVICE applies rather than the caller: ... and every manifest configuration's window, URI path type, child-manifest URL encoding and (on the HLS families) child manifest name are materialised ONCE, at create time, from the submitted value or the service's default, and stored — so the create response, a later read and the list projection all report the same concrete value."
and the per-default constants it is missing from — state.rs:176-178: "`UriPathType`. The model states the default on every create manifest shape that carries the member: \"If you don't specify a value, the default is `LEAF`.\"" / `pub const DEFAULT_URI_PATH_TYPE: &str = "LEAF";`, state.rs:180-185 `DEFAULT_DASH_BANDWIDTH_REPORTING_MODE`.

Test coverage: tests/all/server_materialised_members.rs:3-12 states the rule under test — "a member the service applies on the server side — the channel's `InputSwitchConfiguration` / `OutputHeaderConfiguration`, the endpoint's `Segment`, `StartoverWindowSeconds`, `UriSeparator` and `StreamNameOutputMode`, and each manifest configuration's `ManifestWindowSeconds` / `UriPathType` / `UrlEncodeChildManifest` — is reported with a CONCRETE value by every projection of the resource (create, read and, for the endpoint-level modes, list): the value the request named when it named one, and the service's own default when it did not." The availability start time is absent from that set, and `grep -r 'AvailabilityStartTime|availability_start_time'` over the crate matches only state.rs:3194 and the generated shapes in src/ops/types/shared_types.rs:235/305-309/381 — no test in tests/all/ mentions it, so nothing pins the current absence.

## Steps to Reproduce

1. CreateChannelGroup `g`, then CreateChannel `c` in it with an InputType that serves DASH (e.g. CMAF).
2. POST /channelGroup/g/channel/c/originEndpoint with `{"OriginEndpointName":"e","ContainerType":"CMAF","DashManifests":[{"ManifestName":"dash"}]}` — no `AvailabilityStartTimeConfiguration`.
3. Observe the 200 response: `DashManifests[0]` carries the materialised `ManifestWindowSeconds`, `UriPathType` (`LEAF`) and `BandwidthReportingMode` (`AVERAGE`), but NO `AvailabilityStartTimeConfiguration`.
4. GET /channelGroup/g/channel/c/originEndpoint/e and GET /channelGroup/g/channel/c/originEndpoint: the member is absent in both projections too.
5. Expected, from `CreateDashManifestConfiguration$AvailabilityStartTimeConfiguration`'s own doc ("If you don't specify a value, MediaPackage uses the default availability start time of 2024-01-01T00:00:00Z"): the stored manifest carries `AvailabilityStartTimeConfiguration: {"FixedAvailabilityStartTime": "2024-01-01T00:00:00Z"}`, reported identically by the create, the read and the list — the way the sibling documented defaults in the same struct literal are.
6. PUT the same body to .../originEndpoint/e (UpdateOriginEndpoint): the replacement set goes through the same `stored_dash_manifest`, so the member stays absent there as well.
