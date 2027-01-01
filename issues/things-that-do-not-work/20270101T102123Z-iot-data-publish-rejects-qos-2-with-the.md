Issue-Source: trace-sweep-divergence
Issue-Trace: iotdata-publish-mqtt5-option-guards
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotdata-publish-mqtt5-option-guards
Issue-Shape-Id: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Key: iot-data|Publish|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Trace-Services: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Commit: fa33d8eecae4dbdb6f9339cb0d34fdf75b2e5172

# iot-data Publish rejects qos=2 with the wrong error message text

> _Note: this issue was identified against the code base at commit `fa33d8eecae4dbdb6f9339cb0d34fdf75b2e5172`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Cause 1 of 1: the iot-data `Publish` guard on the `qos` query parameter returns a non-AWS error message when the requested QoS level is above the supported range.

AWS: Smithy model `com-amazonaws-iotdataplane-iotmoonrakerservice`, operation `Publish` (POST /topics/{topic}), input member `PublishRequest$qos` -> shape `Qos`, `@httpQuery("qos")`, `@default(0)`, `@range(min: 0, max: 1)`; modeled client error `InvalidRequestException` (`@httpError(400)`). The model constrains qos to 0..1, so QoS 2 is out of range; the model does not state the message wording, so the wording is taken from the recorded response (recorded behavior only): HTTP 400 with message `QoS 2 is currently not supported`. Fixed text of that message class: `QoS ` ... ` is currently not supported`; the variable part is the single value taken verbatim from the request's `qos` query parameter (here `2`). AWS names the rejected QoS level, not a generic "invalid value" phrasing.

Emulator: answers HTTP 400 (status and error shape match) but with message `Invalid QoS value: 2` — different fixed text, and a different message template (`Invalid QoS value: <qos>`) from the one AWS serves for an unsupported-but-well-formed QoS level.

Why: a client that branches on the error message — log scraping, retry/fallback logic that downgrades an unsupported QoS to 1, or test assertions written against the real data plane — does not recognize the emulator's text, so the "QoS not supported" condition is mistaken for a malformed-parameter error and the request is never retried at a supported QoS. The message is part of the API contract for this error class, so the divergence is a fidelity defect even though status 400 and the error shape are right.

Fix: the `Publish` operation's input validation for the `qos` query parameter in the iot-data (IoT data plane / Moonraker) service handler — the out-of-range branch must emit `InvalidRequestException` with the message `QoS <qos> is currently not supported`, interpolating the value from the request rather than the generic `Invalid QoS value: <qos>` text. Status (400) and error shape are already correct and must not change.

Traces: fixture `iotdata-publish-mqtt5-option-guards`, step `task#2` (expected 400/`QoS 2 is currently not supported`, actual 400/`Invalid QoS value: 2`, divergence on `$.message`). No open issue covers this: the existing open iot/iot-data issues all concern the MQTT broker's policy/certificate evaluation and GetConnection socket info, not the HTTP Publish qos guard's message.

## Evidence
Replay divergence (verdict=mismatch, divergence_key `service=iot-data|Publish|status=400->400|keys=$.message`):
- expected_status: 400, actual_status: 400 (match)
- detail: `$.message: value_mismatch (expected 'QoS 2 is currently not supported', got 'Invalid QoS value: 2')`
- fixture_id: iotdata-publish-mqtt5-option-guards, step_key: task#2, affected_count: 1

Expected (AWS, per recorded response): HTTP 400, message `QoS 2 is currently not supported`.
Actual (emulator): HTTP 400, message `Invalid QoS value: 2`.

Model evidence: Smithy `Publish.qos` -> `Qos` with `@range(min: 0, max: 1)`, `@default(0)`, `@httpQuery("qos")`; modeled error `InvalidRequestException` with `@httpError(400)`.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture `iotdata-publish-mqtt5-option-guards`, step `task#2`: send the iot-data `Publish` request POST /topics/{topic} with query parameter `qos=2` (a QoS level above the modeled max of 1) and the fixture's payload/MQTT5 option headers.
3. Observe the response body's `message` field: the emulator returns `Invalid QoS value: 2` where AWS returns `QoS 2 is currently not supported` (HTTP status 400 in both cases).
