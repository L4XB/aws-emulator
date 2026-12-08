Issue-Source: trace-sweep-divergence
Issue-Trace: braket-search-and-inspect-devices
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: braket-search-and-inspect-devices
Issue-Shape-Id: com.amazonaws.braket#Braket
Issue-Key: braket|GetDevice|2xx->2xx|$.deviceCapabilities
Issue-Commit: f50306d1aa1422800e32982fb1d09abb098c9e5e

# Braket GetDevice device-capability document publishes an imageUrl without the asset content fingerprint

> _Note: this issue was identified against the code base at commit `f50306d1aa1422800e32982fb1d09abb098c9e5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDevice

## Description
GetDevice answers 200 with a device-capability document whose published documentation asset URL is not the one AWS publishes: the asset's content-fingerprint segment is dropped, so $.deviceCapabilities does not equal the recorded published document.

Cause 1 of 1: $.service.deviceDocumentation.imageUrl is missing the published asset fingerprint.

AWS: Smithy: GetDevice (GET /device/{deviceArn}, success 200) returns deviceCapabilities, a required JsonValue with @mediaType("application/json"); the model types the document as an opaque JSON string, so its CONTENT is recorded behavior only. The recorded response for the Amazon-managed state-vector simulator carries, under $.service.deviceDocumentation.imageUrl, the published asset URL in the form <asset-base-path>/<asset-name>.<content-fingerprint>.png — i.e. the asset path and extension are the fixed text, and the asset name and the hex content fingerprint between it and the extension are values of that catalog row. In the recording that is ".../lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.d5a91c3e3fa666a2c33b8a912c21d1cb4ef270fb.png". The fingerprint is a FIXED property of the published catalog entry, not a per-run value: devices are published by Amazon Braket rather than created through the API, so the same device read twice (and across restarts) returns the same URL.

Emulator: it serves the same document with the fingerprint segment omitted — ".../lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.png" — because the seeded inventory row carries only the asset's bare path and the capability-document builder copies the row verbatim. The replay reports verdict=mismatch, expected_status 200, actual_status 200, detail "$.deviceCapabilities: value_mismatch": the response shape, status and every other member match; only the capability document's value differs.

Why: a client that resolves or renders the device's published documentation image gets a URL that does not exist, and any client that caches, diffs or hashes the published capability document (the Braket SDK surfaces this document as-is) sees a catalog that differs from the published one — a difference nobody published, which defeats change detection over the device catalog.

Fix: the Braket device inventory in the service's state — the per-device published catalog row that supplies deviceDocumentation.imageUrl (services/service-com-amazonaws-braket-braket/src/state.rs, DEVICE_SEEDS). The capability-document builder (capabilities_document) copies the row verbatim, so the published URL, fingerprint included, belongs in the row rather than being synthesized. NOTE for the fixer: the replay compares $.deviceCapabilities as ONE value against the whole recorded document, and the report clips the expected document, so after correcting the asset URL re-replay the step to confirm no further property of the document (action entries, supportedResultTypes, deviceParameters schema, paradigm section) also diverges.

Traces: braket-search-and-inspect-devices#task#2 (GetDevice on the Amazon state-vector simulator device ARN).

## Evidence
Fixture braket-search-and-inspect-devices, step task#2, operation GetDevice, service braket.
verdict: mismatch; expected_status 200, actual_status 200; divergence_key "service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities".
detail: "$.deviceCapabilities: value_mismatch".

Expected (recorded) $.deviceCapabilities.service.deviceDocumentation:
  {"imageUrl": "https://d1.awsstatic.com/about-aws/whats-new/lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.d5a91c3e3fa666a2c33b8a912c21d1cb4ef270fb.png", "summary": "Amazon Braket state vector simulator", "externalDocumentationUrl": "https://docs.aws.amazon.com/braket/latest/developerguide/braket-devices.html#choose-a-simulator"}

Actual: the emulator builds the same section from its seeded catalog row, whose image_url omits the content-fingerprint segment (services/service-com-amazonaws-braket-braket/src/state.rs:1260, with the comment stating the digest is "taken over bytes this emulator neither serves nor holds" and that "the row carries the asset's own path"); services/service-com-amazonaws-braket-braket/src/state.rs:1655-1663 copies that row into $.service.deviceDocumentation.imageUrl, and services/service-com-amazonaws-braket-braket/src/ops/get_device.rs:248 returns the stored document unchanged.

All other members of the GetDevice response (deviceArn, deviceName, providerName, deviceType, deviceStatus, deviceQueueInfo) matched, and the status matched: the only diverging key is $.deviceCapabilities.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay wire fixture braket-search-and-inspect-devices.
2. At step task#2 the fixture issues GET /device/{deviceArn} (GetDevice) for the Amazon-managed state-vector simulator device ARN.
3. Parse the 200 response's deviceCapabilities JSON string and read $.service.deviceDocumentation.imageUrl.
4. Observed: the published asset URL without its content-fingerprint segment (".../SiteMerch_Qx_Editorial-reInvent.png"). Expected: the published URL carrying the fingerprint between the asset name and the .png extension, as the recorded response carries it. The whole-document comparison of $.deviceCapabilities therefore reports value_mismatch at status 200.
