Issue-Source: trace-sweep-divergence
Issue-Trace: braket-search-and-inspect-devices
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: braket-search-and-inspect-devices
Issue-Shape-Id: com.amazonaws.braket#Braket
Issue-Key: braket|GetDevice|2xx->2xx|$.deviceCapabilities
Issue-Finder-Service: com.amazonaws.braket#Braket
Issue-Trace-Services: com.amazonaws.braket#Braket
Issue-Commit: 13a50d8b8a8f859083ab382ec5ef5b54333f5c66

# Braket GetDevice capability document tail sections diverge from the published document

> _Note: this issue was identified against the code base at commit `13a50d8b8a8f859083ab382ec5ef5b54333f5c66`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDevice

## Description
Cause 1 of 1: the `deviceCapabilities` document GetDevice serves for a published device still does not equal the device's published capability document. Fixture braket-search-and-inspect-devices, step task#2 (GetDevice on the Amazon Braket state-vector simulator, arn:aws:braket:::device/quantum-simulator/amazon/sv1). Replay reports `$.deviceCapabilities: value_mismatch`, expected status 200 / actual status 200, divergence key `service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities`, 1 further affected step in the cluster. The cluster is neither stub-blocked (stub_path empty) nor owned by an open issue (owned_by empty).

AWS: Smithy (services/service-com-amazonaws-braket-braket/smithy-model/com-amazonaws-braket-braket.json) — GetDevice is GET /device/{deviceArn}, success 200 (codeDefaulted); output member `deviceCapabilities` targets `JsonValue`, @required, @mediaType("application/json"), documented only as "Details about the capabilities of the device." The model constrains the member's presence and media type and says NOTHING about the document's members, so the contents are recorded behavior only. What the recording shows is the device's PUBLISHED Braket device-schema document carried verbatim as that member's string value: a `service` section (braketSchemaHeader `braket.device_schema.device_service_properties` v1, executionWindows, shotsRange, deviceCost {price, unit}, deviceDocumentation {imageUrl, summary, externalDocumentationUrl}, updatedAt), an `action` map keyed by action type whose entries carry the members of that action's device-action schema, a `deviceParameters` section holding the device's published device-parameter JSON Schema, the document-level `braketSchemaHeader` naming the device-capability schema of the device's family, and the device's own computing-properties section. The document is published TEXT — a client caches, fingerprints and diffs it — so its member set, member ORDER and the bytes between its tokens are all part of what AWS serves. In the recorded document the schema names, section keys and the action-schema vocabulary (the gate catalog, the pragma lists, maximumQubitArrays/maximumClassicalArrays, forbiddenArrayOperations) are the document's fixed text; the per-device values (shot range, deviceCost price/unit, summary, imageUrl, updatedAt, qubit count) are the catalog row of the device named in the request. No status, error code or error message is at issue: both sides answer 200 with no error.

Emulator: answers 200 with a `deviceCapabilities` string whose text is NOT that document. It serves a document the service crate composes per request from its own seed table rather than the published one: `crate::state::capabilities_document` renders `service`, then one `action` entry per action type, then `deviceParameters`, then the document-level `braketSchemaHeader`, then the computing-properties section, and `ops/get_device.rs` copies the composed string through unchanged.

Where the residual difference is: the replay prints the expected document's leading text, and that prefix is reproduced EXACTLY by the composer — the `service` section (every member, in order, with this device's seeded shotsRange [0, 100000], deviceCost {price 0.075, unit minute}, summary, fingerprinted imageUrl and updatedAt 2022-06-22T10:18:00) and the `braket.ir.openqasm.program` entry's `version`, `actionType`, `supportedOperations` (the standard gate catalog followed by the provider-native gates gpi/gpi2/ms), `supportedPragmas`, `forbiddenPragmas`, `maximumQubitArrays` 1, `maximumClassicalArrays` 1 and `forbiddenArrayOperations` all agree, and the published framing (one space after each member-name colon and each separating comma, nothing else between tokens) is what `state/published_capability_framing.rs` writes. The divergence therefore lies in the sections the recorded prefix stops before: the remainder of each action entry (`supportedResultTypes` and the OpenQASM constraint booleans), the `deviceParameters` schema, the document-level `braketSchemaHeader`, and the `paradigm`/`provider` computing-properties section. Hypothesis: the likeliest residuals are (a) `supportedResultTypes`, where the composer derives minShots/maxShots from a single `exact` flag per result type — every sampled type gets 1..shotsRange.max and every exact type 0..0 — rather than publishing the per-result-type shot range the device's published document states, and (b) the published `deviceParameters` schema, where the composer emits the members of the parameters model but not the per-property `title`/`description` entries a published Braket schema document carries. Neither is stated by the model or printed in full by the replay detail, so a fixer must diff the two documents section by section rather than take either as given.

Why: the capability document is the contract a Braket client reads BEFORE it submits anything — the Braket SDK and any client that validates locally decide from it which operations, pragmas and result types a program may use, how many shots a result type needs, and whether its own `deviceParameters` document will be accepted. A document whose tail sections differ from the published one makes a client build a program or a parameters document the service then refuses, or refuse one it would have accepted; and because the member is published text, a client that caches, fingerprints or diffs it sees a change nobody published.

Fix: the capability-document composer in the braket service's state module — `capabilities_document` and the section helpers it calls (`supported_result_types`, `action_result_types`, `device_parameters_schema`, `device_properties`, `capabilities_schema`, `device_properties_schema`), the published-schema builder in `state/published_device_parameters.rs`, and the seed rows these read. Each published device's document must be reproduced as published, member set, member order and framing included. Not a handler, serializer or state-mutation defect: the handler serves the stored string verbatim.

History: every earlier issue on this member is RESOLVED and none covers this failure — 20261216T010551Z-braket-getdevice-publishes-a-composed-devicecapabilities-document-that-differs.md (fixed) named the then-permissive `deviceParameters` stand-in, which has since been replaced by `state/published_device_parameters.rs`; 20261211T151057Z, 20261128T191634Z, 20261124T121559Z and 20261208T124138Z (the imageUrl fingerprint) are likewise fixed. The one OPEN braket issue, 20261119T014646Z-braket-204-no-content-answers-omit-the-content.md, is about `content-length` on the 204 tag mutations and does not touch this document.

Traces: braket-search-and-inspect-devices#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up: /__admin/health answered 200 and the :36769 data listener accepts): 39 steps total, 37 passed, 2 mismatched, 0 errored, 0 blocked, score 94.9%, 1 divergence cluster.

Cluster (net-new; stub_path empty, owned_by empty):
  fixture_id: braket-search-and-inspect-devices
  step_key:   task#2
  service:    braket
  operation:  GetDevice
  verdict:    mismatch
  expected_status 200 / actual_status 200
  divergence_key: service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities
  detail: $.deviceCapabilities: value_mismatch
  affected: braket-search-and-inspect-devices#task#2 (affected_count 1)

Expected (recorded), as the replay detail prints it, is the published capability document beginning:
'{"service": {"braketSchemaHeader": {"name": "braket.device_schema.device_service_properties", "version": "1"}, "executionWindows": [{"executionDay": "Everyday", "windowStartHour": "00:00:00", "windowEndHour": "23:59:59"}], "shotsRange": [0, 100000], "deviceCost": {"price": 0.075, "unit": "minute"}, "deviceDocumentation": {"imageUrl": "https://d1.awsstatic.com/about-aws/whats-new/lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.d5a91c3e3fa666a2c33b8a912c21d1cb4ef270fb.png", "summary": "Amazon Braket state vector simulator", "externalDocumentationUrl": "https://docs.aws.amazon.com/braket/latest/developerguide/braket-devices.html#choose-a-simulator"}, "updatedAt": "2022-06-22T10:18:00"}, "action": {"braket.ir.openqasm.program": {"version": ["1.0"], "actionType": "braket.ir.openqasm.program", "supportedOperations": ["barrier", "ccnot", "cnot", "cphaseshift", "cphaseshift00", "cphaseshift01", "cphaseshift10", "cswap", "cy", "cz", "ecr", "h", "i", "iswap", "pswap", "phaseshift", "rx", "ry", "rz", "s", "si", "swap", "t", "ti", "v", "vi", "x", "xx", "xy", "y", "yy", "z", "zz", "gpi", "gpi2", "ms"], "supportedPragmas": ["braket_unitary_matrix", "braket_basis_rotation", "braket_result_type_sample", "braket_result_type_expectation", "braket_result_type_variance", "braket_result_type_probability", "braket_result_type_amplitude", "braket_result_type_adjoint_gradient"], "forbiddenPragmas": ["braket_result_type_state_vector", "braket_result_type_density_matrix", "braket_noise_amplitude_damping", "braket_noise_bit_flip", "braket_noise_depolarizing", "braket_noise_kraus", "braket_noise_pauli_channel", "braket_noise_generalized_amplitude_damping", "braket_noise_phase_flip", "braket_noise_phase_damping", "braket_noise_two_qubit_dephasing", "braket_noise_two_qubit_depolarizing"], "maximumQubitArrays": 1, "maximumClassicalArrays": 1, "forbiddenArrayOperations": ["concatenation", "negativeIndex", "range", "rangeWithStep", "slicing", "sel...'
and continuing with the remaining published sections (the rest of this action entry, the jaqcd action entry, deviceParameters, the document-level braketSchemaHeader and the computing-properties section). The replay detail clips the expected text at that point and does not print the actual document.

Actual (emulator): HTTP 200 with the correct response shape, but $.deviceCapabilities carries a different document text, so the whole member compares unequal.

Corroborating code evidence that the quoted prefix is NOT where the difference is, and that the composer is the component at fault:
- services/service-com-amazonaws-braket-braket/src/ops/get_device.rs:241-250 — the handler copies `device.device_capabilities` through verbatim.
- services/service-com-amazonaws-braket-braket/src/state.rs:1649-1708 — `capabilities_document` composes service / action / deviceParameters / braketSchemaHeader / computing-properties in exactly the recorded order.
- services/service-com-amazonaws-braket-braket/src/state.rs:1255-1280 — the SV1 seed row carries the shotsRange (0, 100000), cost (0.075, "minute"), summary, fingerprinted image_url and published_at "2022-06-22T10:18:00" the recorded `service` section states.
- services/service-com-amazonaws-braket-braket/src/state.rs:1115-1154 and :1865-1873 — `GATE_MODEL_OPERATIONS` plus the device's (empty) native gates reproduce the recorded `supportedOperations`, gpi/gpi2/ms included.
- services/service-com-amazonaws-braket-braket/src/state.rs:1931-1961, :1034, :1044, :966-973, :943-952 — the pragma lists, maximumQubitArrays/maximumClassicalArrays and forbiddenArrayOperations reproduce the recorded values and order.
- services/service-com-amazonaws-braket-braket/src/state/published_capability_framing.rs:24-72 — the published framing (space after each colon and comma, nothing else between tokens) is what the recorded text shows.
- Remaining, unverified-against-the-recording sections: services/service-com-amazonaws-braket-braket/src/state.rs:1890-1914 (`supported_result_types`, shot ranges derived from one `exact` flag), :1785-1790 with src/state/published_device_parameters.rs:56-97 (the published deviceParameters schema), :1966-1985 (`device_properties`) and :1733-1759 (the two schema-name helpers).

Every value quoted here is this device's published catalog value; no request id, clock time, generated name or per-run id takes part in the comparison.

## Steps to Reproduce
1. git_clone the repository and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). One divergence cluster is reported.
3. Fixture braket-search-and-inspect-devices, step task#2: GET /device/arn%3Aaws%3Abraket%3A%3A%3Adevice%2Fquantum-simulator%2Famazon%2Fsv1 (GetDevice on the published Amazon Braket state-vector simulator).
4. The emulator answers HTTP 200. Take the response body's `deviceCapabilities` string as TEXT and compare it with the recorded one; the replay reports `$.deviceCapabilities: value_mismatch`.
5. Diff the two documents section by section — service / each action entry / deviceParameters / the document-level braketSchemaHeader / the computing-properties section — and also compare the raw text for member order and inter-token framing. The sections the recorded prefix covers (service, and this action entry through `forbiddenArrayOperations`) already agree, so the difference is in the tail: start with `supportedResultTypes` (its per-result-type minShots/maxShots) and the published `deviceParameters` schema.
6. Expected after a fix: the body's `deviceCapabilities` text equals the published document for that device byte for byte, and step task#2 passes.
