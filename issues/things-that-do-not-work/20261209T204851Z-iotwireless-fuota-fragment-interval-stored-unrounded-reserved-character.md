Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotwireless.fuota-task-update-redundancy-above-100-rejected iotwireless.update-wireless-device-name-with-reserved-character-rejected iotwireless.wireless-gateway-duplicate-eui-rejected-until-holder-deleted
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless.fuota-task-update-redundancy-above-100-rejected|run#29|AssertionError|assert stored == (20, _to_second(1700)), (
Issue-Key: iotwireless.update-wireless-device-name-with-reserved-character-rejected|_refusal#27|AssertionError|raise AssertionError(f"the rename was accepted despite a reserved character: {result!r}")
Issue-Key: iotwireless.wireless-gateway-duplicate-eui-rejected-until-holder-deleted|run#10|AssertionError|assert code == "ConflictException" and _CLAIMED.match(message), (
Issue-Commit: 8afde4886ad2b87afb5dcc228255ab4c06d509a6

# iotwireless: FUOTA fragment interval stored unrounded, reserved-character device rename accepted, duplicate GatewayEui conflict misworded

> _Note: this issue was identified against the code base at commit `8afde4886ad2b87afb5dcc228255ab4c06d509a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateWirelessDevice

## Description
Three independent iotwireless defects found by behavioral replay: a stored-representation defect on FUOTA fragment interval, a missing input guard on wireless-device rename, and a misworded ConflictException on duplicate GatewayEui. None of these are covered by the open iotwireless issues 20261209T082312Z-iotwireless-not-found-refusals-reword-aws-messages-and.md (not-found messages only), 20261209T082312Z-iotwireless-validationexception-enum-messages-list-truncated-value-sets.md (enum-set messages only) or 20261209T082312Z-iotwireless-association-and-task-guards-answer-success-or.md (association/task guards only). Three causes; all three must be closed.

Cause 1 of 3: CreateFuotaTask (and GetFuotaTask's projection of it) stores FragmentIntervalMS verbatim instead of rounding it to a whole second.
AWS: Smithy: CreateFuotaTask input FragmentIntervalMS -> FragmentIntervalMS, integer @range min 1 (no rounding rule modeled); UpdateFuotaTask carries the same member. Recorded behavior only: the service quantises FragmentIntervalMS to the nearest whole second before storing it, so a created or updated task read back by GetFuotaTask reports round(ms/1000)*1000 — a request of 1700 ms reads back as 2000, 3400 ms reads back as 3000. The value is accepted (201 on create, 204 on update); only the stored/returned representation is quantised.
Emulator: GetFuotaTask echoes the submitted millisecond value unchanged — after CreateFuotaTask with FragmentIntervalMS=1700 and RedundancyPercent=20 the task reads (RedundancyPercent, FragmentIntervalMS) = (20, 1700) where AWS reads (20, 2000).
Why: a client that computes a FUOTA transfer window or a fragmentation schedule from the task it reads back gets a sub-second-precision interval the real device-side session will never use, so its timing model and any assertion that a task was persisted as AWS persists it are both wrong. The check fails on this assertion before it ever reaches the RedundancyPercent=101 refusal, so the 101 -> ValidationException path on UpdateFuotaTask is untested by this run and must be verified when the rounding is fixed (AWS: 400 ValidationException, message fixed text "1 validation error detected: Value '<value>' at 'redundancyPercent' failed to satisfy constraint: Member must have value less than or equal to 100", with the rejected value from the request; Smithy models RedundancyPercent @range 0..100).
Fix: the CreateFuotaTask / UpdateFuotaTask handlers' state write for FragmentIntervalMS (quantise to the nearest 1000 ms on store), so GetFuotaTask and ListFuotaTasks project the quantised value.
Traces: iotwireless.fuota-task-update-redundancy-above-100-rejected.

Cause 2 of 3: UpdateWirelessDevice accepts a Name containing a reserved character and renames the device.
AWS: Smithy: UpdateWirelessDevice, PATCH /wireless-devices/{Id}, success code 204, Name -> WirelessDeviceName @length 0..256 with NO pattern, so the character class is a runtime rule; ValidationException httpError 400 is modeled on the operation. Recorded behavior: a Name containing any of < > ^ # ~ $ is refused 400 ValidationException with the fixed message "Wireless Device name contains invalid characters.The following special characters are not allowed: <>^#~$" (fixed text in full, no variable part — note there is no space after the first period), and the device's stored Name is left unchanged. The same rename with a hyphen in that position succeeds (204).
Emulator: returns HTTP 204 with an empty body and applies the rename, so a device can be named "<name>#7".
Why: the emulator lets a client persist a device name AWS rejects; the name is used in log-level overrides, event configurations and downstream topic/metric paths, so a client built against the emulator creates names the real service refuses, and it never exercises its own validation/retry branch. It also means the check's "the refused rename must leave Name unchanged" invariant cannot hold.
Fix: UpdateWirelessDevice's input validation (and the same guard on CreateWirelessDevice's Name) — reject names containing <, >, ^, #, ~ or $ with 400 ValidationException and AWS's exact sentence, before any state mutation.
Traces: iotwireless.update-wireless-device-name-with-reserved-character-rejected.

Cause 3 of 3: CreateWirelessGateway's duplicate-GatewayEui refusal uses the right class and status but an emulator-authored message.
AWS: Smithy: CreateWirelessGateway, POST /wireless-gateways, success 201, ConflictException httpError 409. Recorded behavior: creating a second gateway whose LoRaWAN.GatewayEui is held by a live gateway is refused 409 ConflictException with the message template — fixed text "Cannot complete the step because resource already exists, with resource type " + the resource type (WirelessGateway) + ", resource Id " + the 16-hex-character GatewayEui from the request. The message names the EUI, not the holding gateway's id.
Emulator: 409 ConflictException with "GatewayEui <eui> is already registered to wireless gateway <holder uuid>" — different fixed text, and the variable part is the holder's WirelessGateway UUID rather than the conflicting GatewayEui.
Why: a caller that matches AWS's conflict sentence (or parses the resource type / resource Id out of it to decide whether to reuse or free the EUI) does not recognise the emulator's refusal, and is handed an internal gateway id AWS never discloses on this path. The divergence is the message only: status 409 and code ConflictException are correct.
Fix: the CreateWirelessGateway handler's GatewayEui uniqueness guard — render AWS's "Cannot complete the step because resource already exists, with resource type WirelessGateway, resource Id <gatewayEui>" template from the request's GatewayEui.
Traces: iotwireless.wireless-gateway-duplicate-eui-rejected-until-holder-deleted.

## Evidence
Cause 1 — CreateFuotaTask(Name=..., FirmwareUpdateImage=s3://<bucket>/v1.bin, FirmwareUpdateRole=<role arn>, LoRaWAN={RfRegion: EU868}, RedundancyPercent=20, FragmentSizeBytes=40, FragmentIntervalMS=1700) then GetFuotaTask(Id): AssertionError "created task stores redundancy/interval (20, 1700), expected (20, 2000)" — expected FragmentIntervalMS = round(1700/1000)*1000 = 2000, got 1700. [iotwireless.fuota-task-update-redundancy-above-100-rejected]

Cause 2 — UpdateWirelessDevice(Id=<deviceId>, Name='<original>#7'): expected 400 ValidationException with Message "Wireless Device name contains invalid characters.The following special characters are not allowed: <>^#~$"; got HTTP 204 (ResponseMetadata HTTPStatusCode 204, content-length 2, empty body) and the rename applied. AssertionError "the rename was accepted despite a reserved character". [iotwireless.update-wireless-device-name-with-reserved-character-rejected]

Cause 3 — CreateWirelessGateway(Name=<prefix>-b, LoRaWAN={GatewayEui: <eui held by a live gateway>, RfRegion: US915}): expected 409 ConflictException matching ^Cannot complete the step because resource already exists, with resource type WirelessGateway, resource Id [0-9a-f]{16}$; got 409 'ConflictException' with Message 'GatewayEui <eui> is already registered to wireless gateway 8ac43221-ce1c-45b5-9a64-28799e686e4c' (the uuid is a per-run value; the defect is the wording and that the holder id is substituted for the GatewayEui). [iotwireless.wireless-gateway-duplicate-eui-rejected-until-holder-deleted]

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite simparity-behavioral-aws-v1 (checks listed in trace_ids).
2. Cause 1: POST /fuota-tasks with FragmentIntervalMS=1700, RedundancyPercent=20, FragmentSizeBytes=40 and a valid FirmwareUpdateImage/Role, then GET /fuota-tasks/{Id} — expect FragmentIntervalMS 2000 (nearest whole second), observe 1700. Repeat with UpdateFuotaTask FragmentIntervalMS=3400 — expect 3000. Then PATCH /fuota-tasks/{Id} with RedundancyPercent=101 and confirm 400 ValidationException with "1 validation error detected: Value '101' at 'redundancyPercent' failed to satisfy constraint: Member must have value less than or equal to 100" (this path was never reached in this run).
3. Cause 2: create a destination, device profile, service profile and a LoRaWAN wireless device, then PATCH /wireless-devices/{Id} with Name set to "<existing-name>#7" — expect 400 ValidationException with "Wireless Device name contains invalid characters.The following special characters are not allowed: <>^#~$" and an unchanged Name, observe 204 and the rename applied. Then PATCH with "<existing-name>-7" and confirm 204.
4. Cause 3: POST /wireless-gateways with LoRaWAN.GatewayEui=<16 hex>, then POST again with the same GatewayEui — expect 409 ConflictException with "Cannot complete the step because resource already exists, with resource type WirelessGateway, resource Id <that GatewayEui>", observe the emulator's "GatewayEui ... is already registered to wireless gateway <uuid>" sentence.
