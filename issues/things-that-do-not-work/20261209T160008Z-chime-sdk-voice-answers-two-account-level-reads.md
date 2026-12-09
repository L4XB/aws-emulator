Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-connector-regions-hold-created-region
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-connector-regions-hold-created-region chime-sdk-voice-phone-number-settings-clean-account
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|ListAvailableVoiceConnectorRegions|2xx->5xx|$.VoiceConnectorRegions
Issue-Key: chime-sdk-voice|ListAvailableVoiceConnectorRegions|2xx->5xx|status
Issue-Key: chime-sdk-voice|GetPhoneNumberSettings|2xx->5xx|$
Issue-Key: chime-sdk-voice|GetPhoneNumberSettings|2xx->5xx|status
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# chime-sdk-voice answers two account-level reads with 501 NotImplemented

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAvailableVoiceConnectorRegions

## Description
Two root causes: two account-level GET routes of this service are not served at all and answer the emulator's scaffold 501 instead of their modelled 200. They are numbered; each must be closed before this issue is submitted. Neither is marked as a known scaffold stub by the replay (no stub_path), so neither is covered by the two open "unimplemented scaffold stub" issues for this service (ListVoiceConnectorGroups, GetVoiceConnectorLoggingConfiguration).

=== Cause 1 of 2: ListAvailableVoiceConnectorRegions is not implemented ===
AWS: Smithy: ListAvailableVoiceConnectorRegions (GET /voice-connector-regions, input Unit, modelled success 200) returns ListAvailableVoiceConnectorRegionsResponse with VoiceConnectorRegions: VoiceConnectorAwsRegionList. It takes no input and models no not-found error -- its errors are BadRequestException 400, ForbiddenException 403, ThrottledClientException 429, UnauthorizedClientException 401, ServiceFailureException 500 and ServiceUnavailableException 503 -- so for any authenticated caller it answers HTTP 200 with the list of AWS Regions a Voice Connector may be created in. Recorded behavior: that list includes every Region the account's connectors live in (the recording expects the Region of a connector created earlier in the fixture to appear in it).
Emulator: answers HTTP 501 with no VoiceConnectorRegions member -- the operation's scaffold is still in place, so the route is unimplemented rather than wrong. 501 is not a status this operation models at all.
Why: a client that enumerates the valid Regions before creating a Voice Connector -- the normal use of this call -- cannot run against the emulator: it gets an unmodelled 501 that its generated SDK surfaces as an unknown/unexpected error rather than a modelled failure, so there is no code path for it, and any flow that validates an AwsRegion against this list is blocked outright.
Fix: implement the operation's handler, projecting the Regions from the service's state (it must at least include the AwsRegion of every stored Voice Connector) and returning the modelled 200 response shape; remove the scaffold 501 path for it.
Traces: chime-sdk-voice-connector-regions-hold-created-region#task#1.

=== Cause 2 of 2: GetPhoneNumberSettings is not implemented ===
AWS: Smithy: GetPhoneNumberSettings (GET /settings/phone-number, input Unit, modelled success 200) returns GetPhoneNumberSettingsResponse with CallingName (pattern ^$|^[a-zA-Z0-9 ]{2,15}$, sensitive) and CallingNameUpdatedTimestamp (Iso8601Timestamp, date-time). It models no not-found error either, so an account that has never set a calling name is answered HTTP 200 -- recorded behavior for a clean account is a 200 with an EMPTY body ({}), i.e. both optional members absent, not an error.
Emulator: answers HTTP 501 with body {"__type": "NotImplemented", "message": "operation GET /settings/phone-number is not implemented in this emulator"} -- an unmodelled status and an unmodelled error shape (__type is not how this restJson1 service reports errors; its error payloads carry Code/Message).
Why: a client reading the account's default outbound calling name gets an unmodelled 501 and an error document its SDK cannot deserialize into any modelled error, instead of the empty 200 AWS serves for an unset calling name. Any flow that reads the setting before updating it is blocked.
Fix: implement the operation's handler over the service's state (an account with no calling name set answers 200 with both members absent; once a calling name has been set, report it with its update timestamp) and remove the scaffold 501 path for it.
Traces: chime-sdk-voice-phone-number-settings-clean-account#task#1.

## Evidence
Cause 1 -- chime-sdk-voice-connector-regions-hold-created-region#task#1 [mismatch, expected 200 / actual 501, affected_count 1]
  detail: status: expected 200, got 501
          $.VoiceConnectorRegions: missing (expected ['us-west-2'], got None)
  (the Region list of one run fills the member; the requirement is a 200 carrying VoiceConnectorRegions that includes the Region of the connector the fixture created.)

Cause 2 -- chime-sdk-voice-phone-number-settings-clean-account#task#1 [mismatch, expected 200 / actual 501]
  detail: status: expected 200, got 501
          $: value_mismatch (expected {}, got {'__type': 'NotImplemented', 'message': 'operation GET /settings/phone-number is not implemented in this emulator'})
  Expected (AWS): HTTP 200 with an empty body for an account whose calling name was never set.
  Actual (emulator): HTTP 501 with a __type/message scaffold document -- neither the status nor the error shape is modelled for this operation.

Neither cluster carries a stub_path or an owned_by in the replay report, so neither is already filed.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: fixture chime-sdk-voice-connector-regions-hold-created-region, step task#1 -- GET /voice-connector-regions (ListAvailableVoiceConnectorRegions). Observe HTTP 501; AWS answers 200 with VoiceConnectorRegions listing the Regions a Voice Connector may be created in (including the Region of the connector created in the fixture).
3. Cause 2: fixture chime-sdk-voice-phone-number-settings-clean-account, step task#1 -- GET /settings/phone-number (GetPhoneNumberSettings) on an account that has never set a calling name. Observe HTTP 501 with {"__type":"NotImplemented",...}; AWS answers HTTP 200 with an empty body.
