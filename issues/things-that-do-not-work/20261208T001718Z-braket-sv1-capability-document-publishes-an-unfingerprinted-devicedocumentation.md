Issue-Source: trace-sweep-divergence
Issue-Trace: braket-search-and-inspect-devices
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: braket-search-and-inspect-devices
Issue-Shape-Id: com.amazonaws.braket#Braket
Issue-Key: braket|GetDevice|2xx->2xx|$.deviceCapabilities
Issue-Commit: 1d73fdd6b43cc95fe51bc71bc6e1de0f21813e09

# Braket SV1 capability document publishes an unfingerprinted deviceDocumentation imageUrl

> _Note: this issue was identified against the code base at commit `1d73fdd6b43cc95fe51bc71bc6e1de0f21813e09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDevice

## Description
Cause 1 of 1: `GetDevice` on the Amazon Braket state-vector simulator (`arn:aws:braket:::device/quantum-simulator/amazon/sv1`) answers HTTP 200, as recorded, but the `deviceCapabilities` JSON document it carries is still not byte-equal to the document the published catalog entry serves. Replay reports `$.deviceCapabilities: value_mismatch` with expected status 200 and actual status 200 — the envelope, the status and every other output member agree, and the deltas earlier sweeps reported inside the document (the operation set, the non-alphabetical `braket_noise_*` ordering of `forbiddenPragmas`, the sixth `selection` entry of `forbiddenArrayOperations`, the `#choose-a-simulator` anchor, `updatedAt`, `shotsRange`, `deviceCost`, the top-level section order) are all present in the checkout now and match the recording. The one remaining delta is `service.deviceDocumentation.imageUrl`.

AWS: Smithy `GetDevice` (services/service-com-amazonaws-braket-braket/smithy-model/com-amazonaws-braket-braket.json) models `GetDeviceResponse.deviceCapabilities` as a **required** `JsonValue` member carrying `@mediaType("application/json")`, and documents it only as "Details about the capabilities of the device" — so the document's CONTENT is **recorded behavior only**. The recorded 200 response carries a Braket device-service-properties document whose `service.deviceDocumentation.imageUrl` is the published asset URL of the catalog row, and that URL carries the asset's CONTENT-FINGERPRINT segment between the asset name and the `.png` extension: `.../lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.<asset-fingerprint>.png`. The fingerprint is a FIXED property of the published catalog row — it is identical for every caller, every region and every run, it is not generated, clock-derived or account-specific — so the requirement is that the entry publish the catalog's asset URL verbatim, including that segment, rather than a path reassembled from the asset's bare name. No error code or message is involved: both sides are 200 successes.

Emulator: the document is not stored, it is GENERATED per request in `crate::state` from the fixed `DEVICE_SEEDS` catalog row and returned verbatim by the handler. The SV1 row sets `image_url` to the un-fingerprinted asset path `https://d1.awsstatic.com/about-aws/whats-new/lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.png`, above a comment that decides the fingerprint "is taken over bytes this emulator neither serves nor holds" and therefore stores the bare path; `capabilities_document()` copies `seed.image_url` straight into `service.deviceDocumentation.imageUrl`. That stored decision is exactly what diverges: the recording shows the fingerprint segment is part of the catalog ROW's published link, not something the emulator would have to compute from asset bytes.

Why: `deviceCapabilities` is the document a Braket client (the Braket SDK, the console, a device-catalog cache, a program builder) deserialises and compares. A client or test that diffs the capability document against the published one reports a difference on every read; a catalog cache keyed on the document sees a catalog change nobody made; and the link the SDK surfaces to a user resolves to a different (or absent) asset than the one the published entry points at. The whole document is unequal to the recorded one for any consumer that compares it, even though every other property now agrees.

Fix: the Braket device-inventory STATE — the per-device `DEVICE_SEEDS` row's `image_url` field — not the `GetDevice` handler, which correctly returns `device.device_capabilities` unchanged, and not the document builder, which correctly copies the row's link through. The seeded link must be the catalog's published asset URL, fingerprint segment included, and the comment that justifies dropping it has to go with it.

Traces: fixture `braket-search-and-inspect-devices`, step `task#2` (`GetDevice` on the SV1 simulator) — the only replayed step that reads this document.

Not covered by an open issue. The only OPEN braket issue, `20261119T014646Z-braket-204-no-content-answers-omit-the-content.md`, is the missing `content-length` on the tagging doors' 204s and does not touch this document. Three RESOLVED issues carried this same replay key and fixed the other deltas — `20261022T061137Z-braket-getdevice-devicecapabilities-omits-the-published-device-schema.md`, `20261124T121559Z-braket-getdevice-publishes-a-device-capability-document-that.md` and `20261128T191634Z-braket-getdevice-devicecapabilities-diverges-from-the-published-device.md` (the last of which named this imageUrl delta plus the pragma ordering and the sixth array operation; the latter two are now correct in the checkout, this one survives). A resolved issue covers nothing, so this is filed net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up; /__admin/health answered 200 and the :34781 data listener accepts): 39 steps total, 37 passed, 1 diverged, 0 errored, 0 blocked, score 94.9%, 1 divergence cluster (plus one step on an unimplemented operation whose stub issue is filed already).

Cluster — fixture `braket-search-and-inspect-devices`, step `task#2`, operation `GetDevice`, service `braket`, verdict `mismatch`, expected status 200 / actual status 200, affected_count 1, stub_path empty, owned_by empty:
  divergence_key: `service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities`
  detail: `$.deviceCapabilities: value_mismatch`

Expected (recorded) document, as the replay printed its prefix:
`{"service": {"braketSchemaHeader": {"name": "braket.device_schema.device_service_properties", "version": "1"}, "executionWindows": [{"executionDay": "Everyday", "windowStartHour": "00:00:00", "windowEndHour": "23:59:59"}], "shotsRange": [0, 100000], "deviceCost": {"price": 0.075, "unit": "minute"}, "deviceDocumentation": {"imageUrl": "https://d1.awsstatic.com/about-aws/whats-new/lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.<asset-fingerprint>.png", "summary": "Amazon Braket state vector simulator", "externalDocumentationUrl": "https://docs.aws.amazon.com/braket/latest/developerguide/braket-devices.html#choose-a-simulator"}, "updatedAt": "2022-06-22T10:18:00"}, "action": {"braket.ir.openqasm.program": {"version": ["1.0"], "actionType": "braket.ir.openqasm.program", "supportedOperations": [...], "supportedPragmas": [...], "forbiddenPragmas": ["braket_result_type_state_vector", "braket_result_type_density_matrix", "braket_noise_amplitude_damping", "braket_noise_bit_flip", "braket_noise_depolarizing", "braket_noise_kraus", "braket_noise_pauli_channel", "braket_noise_generalized_amplitude_damping", "braket_noise_phase_flip", "braket_noise_phase_damping", "braket_noise_two_qubit_dephasing", "braket_noise_two_qubit_depolarizing"], "maximumQubitArrays": 1, "maximumClassicalArrays": 1, "forbiddenArrayOperations": ["concatenation", "negativeIndex", "range", "rangeWithStep", "slicing", "sel…` (the replay detail is clipped there; the sixth entry is the selection form).

What the checkout generates for the same row:
* services/service-com-amazonaws-braket-braket/src/state.rs:1260 — the SV1 `DeviceSeed` (`arn: "arn:aws:braket:::device/quantum-simulator/amazon/sv1"`) sets `image_url: "https://d1.awsstatic.com/about-aws/whats-new/lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.png"`, with NO fingerprint segment, under the comment at state.rs:1255-1259 stating the fingerprint is deliberately omitted because it is "taken over bytes this emulator neither serves nor holds".
* services/service-com-amazonaws-braket-braket/src/state.rs:1655-1656 — `capabilities_document()` writes `seed.image_url` directly as `service.deviceDocumentation.imageUrl`.
* services/service-com-amazonaws-braket-braket/src/state.rs:954-961 — `FORBIDDEN_ARRAY_OPERATIONS` now carries six entries ending in `"selection"`, matching the recorded list.
* services/service-com-amazonaws-braket-braket/src/state.rs:979-990 — `NOISE_PRAGMAS` is now in the published (non-alphabetical) order `…depolarizing, kraus, pauli_channel, generalized_amplitude_damping, phase_flip, phase_damping, …`, matching the recorded list.
* services/service-com-amazonaws-braket-braket/src/ops/get_device.rs — the handler returns `device.device_capabilities` verbatim, so the handler and serializer are not at fault.

The fingerprint segment is a fixed literal of the published catalog row rather than a per-run value: it is the same for every caller and every replay, so it is a requirement of the document and not an environment-dependent datum.

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Fixture `braket-search-and-inspect-devices`, step `task#2`: `GET /device/arn%3Aaws%3Abraket%3A%3A%3Adevice%2Fquantum-simulator%2Famazon%2Fsv1` (`GetDevice` on the Amazon Braket state-vector simulator). boto3 equivalent: `braket.get_device(deviceArn="arn:aws:braket:::device/quantum-simulator/amazon/sv1")`.
4. The response is 200, as recorded. Parse the `deviceCapabilities` member (a JSON string) and compare it against the recorded document.
5. Observe `$.deviceCapabilities: value_mismatch`: `service.deviceDocumentation.imageUrl` is the bare `.../services/SiteMerch_Qx_Editorial-reInvent.png` path, while the recorded catalog entry publishes the same asset URL with its content-fingerprint segment between the asset name and `.png`. Every other property of the document, including `forbiddenPragmas`' published ordering and `forbiddenArrayOperations`' sixth selection entry, now agrees.
6. Re-replay `braket-search-and-inspect-devices#task#2` to confirm a fix: the step must pass with the whole document equal to the recorded one.
