Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: af512fc45ccaac7c400767e4020e1e329c47c562

# A DASH manifest's DvbSettings and FixedAvailabilityStartTime are stored unvalidated, although the model states the rules each must satisfy

_Filed: 2026-12-08T14:49:02Z_
_Operation: CreateOriginEndpoint | Class: validation_

> _Note: this issue was identified against the code base at commit `af512fc45ccaac7c400767e4020e1e329c47c562`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`stored_dash_manifest` is the ONE place a submitted DASH manifest is turned into the stored (`Get*`) projection that `CreateOriginEndpoint`, `UpdateOriginEndpoint`, `GetOriginEndpoint` and `ListOriginEndpoints` all report. It materialises every DASH member whose default the model documents (manifest window, `UriPathType`, `BandwidthReportingMode`, the SCTE block) but passes two members straight through with no rule read against them, although the model states a rule for each:

1. `DvbSettings` is accepted on a DASH manifest whose `Profiles` list does NOT name `DVB_DASH` — the only value `DashProfile` declares — even though the member's own doc restricts it to endpoints that use that profile, and the model's `ValidationExceptionType` enum carries `DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE` for exactly that combination. The handler reads `profiles` and `dvb_settings` side by side and relates them to nothing.

2. `AvailabilityStartTimeConfiguration.FixedAvailabilityStartTime` is accepted at any instant — minutes/seconds non-zero, before `2024-01-01T00:00:00Z`, or inside the last 14 days — although the member's doc states all three requirements outright. None of them is expressible as a model constraint on a timestamp, so the boundary validator cannot have refused them: they are the handler's to read, exactly as the crate already reads `StartTag$TimeOffset`'s documented bound (`state/manifest_start_tag.rs`) and `FilterConfiguration$TimeDelaySeconds`'s (`state/manifest_filters.rs`).

Both values are therefore persisted and echoed back by every later read of the endpoint. The rule belongs in the one reading both endpoint writers share: `UpdateOriginEndpoint` replaces the whole manifest set through the same `stored_dash_manifest`, so it stores the same unjudged values.

## Evidence

Smithy, `CreateDashManifestConfiguration$DvbSettings` (smithy_query query="shape" shape="com.amazonaws.mediapackagev2#CreateDashManifestConfiguration"):
  "For endpoints that use the DVB-DASH profile only. The font download and error reporting information that you want MediaPackage to pass through to the manifest."
and `DashDvbFontDownload`: "For use with DVB-DASH profiles only."
`DashProfile` declares exactly one value: `["DVB_DASH"]`, and `ValidationExceptionType` declares `"DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE"`.

Smithy, `DashAvailabilityStartTimeConfiguration$FixedAvailabilityStartTime`:
  "The fixed availability start time for the DASH manifest, in ISO 8601 date-time format. The value must have hourly granularity, meaning that the minutes, seconds, and fractional seconds must be zero. The value must be on or after 2024-01-01T00:00:00Z and must be at least 14 days before the current time."

Handler side — services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:3158-3195 (`stored_dash_manifest`):
  3177: `        profiles: submitted.profiles,`
  3180: `        dvb_settings: submitted.dvb_settings,`
  3194: `        availability_start_time_configuration: submitted.availability_start_time_configuration,`
and its own doc, state.rs:3155-3157: "the bandwidth reporting mode is the DASH family's own one ([`DEFAULT_DASH_BANDWIDTH_REPORTING_MODE`]); everything else is reported only when it was configured."

No other reading exists: grep for `dvb_settings|DvbSettings|availability_start_time|AvailabilityStartTime|DVB_DASH` over the crate matches only state.rs:3180, state.rs:3194, the generated shapes in src/ops/types/shared_types.rs:229/235/271/305-309/375/381 and the enum-value list at shared_types.rs:496/592 — i.e. no validation and no reference to `DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE`.

Contrast, the same class of rule the crate DOES read for the same submitted manifest set:
  src/state/manifest_start_tag.rs:144-171 `start_tag_time_offset_violation` ("the member's own doc states a bound the request alone cannot express"), called from src/ops/create_origin_endpoint.rs:511-519 and src/ops/update_origin_endpoint.rs:610-618;
  src/state/manifest_filters.rs:304-322 `filter_time_delay_violation`, called from create_origin_endpoint.rs:497-502 and update_origin_endpoint.rs:601-606.

Test coverage: tests/all/server_materialised_members.rs:332-343 and :855-938 pin the DASH members the service applies (`/DashManifests/0/ManifestWindowSeconds`, `/UriPathType`, `/BandwidthReportingMode`, `/Compactness`, `/DrmSignaling`); no test in tests/all/ mentions `DvbSettings` or `AvailabilityStartTimeConfiguration` at all, so nothing pins the current acceptance.

## Steps to Reproduce

1. CreateChannelGroup `g`, then CreateChannel `c` in it (any InputType that serves DASH, e.g. CMAF).
2. POST /channelGroup/g/channel/c/originEndpoint with `{"ContainerType":"CMAF","DashManifests":[{"ManifestName":"dash","DvbSettings":{"FontDownload":{"Url":"https://fonts.example.com/f.woff","MimeType":"font/woff","FontFamily":"sans"}}}]}` and no `Profiles`.
3. Observe HTTP 200 and the endpoint stored with `DvbSettings`; GetOriginEndpoint echoes it. Expected: 400 ValidationException with `ValidationExceptionType` `DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE`, because the member is "For endpoints that use the DVB-DASH profile only" and the manifest names no `DVB_DASH` profile.
4. Repeat with `{"ContainerType":"CMAF","DashManifests":[{"ManifestName":"dash","AvailabilityStartTimeConfiguration":{"FixedAvailabilityStartTime":"2030-06-15T12:34:56Z"}}]}` — a value with non-zero minutes/seconds and not at least 14 days before now.
5. Observe HTTP 200 and the instant stored and reported verbatim, although the member's doc requires hourly granularity, an instant on or after 2024-01-01T00:00:00Z, and one at least 14 days in the past.
6. Send the same two bodies to PUT .../originEndpoint/<name> (UpdateOriginEndpoint): the replacement set goes through the same `stored_dash_manifest`, so both are accepted there too.
