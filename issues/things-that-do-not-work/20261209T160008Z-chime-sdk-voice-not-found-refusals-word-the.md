Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-termination-credentials-lifecycle
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-termination-credentials-lifecycle chime-sdk-voice-termination-credentials-put-semantics-and-refusals chime-sdk-voice-voice-connector-group-update-membership-then-delete
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|PutVoiceConnectorTerminationCredentials|4xx->4xx|$.Message
Issue-Key: chime-sdk-voice|DeleteVoiceConnectorTerminationCredentials|4xx->4xx|$.Message
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|4xx->4xx|$.Message
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# chime-sdk-voice not-found refusals word the wrong sentence for three operations

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutVoiceConnectorTerminationCredentials

## Description
Three independent root causes: three operations answer the right status (404) and the right error class/Code but the wrong SENTENCE. They are numbered; each must be closed before this issue is submitted. This service words its not-found sentence PER OPERATION on the wire (the code in src/state.rs says so in its own comments), so each of the three is its own message constructor and they must not be collapsed into one.

=== Cause 1 of 3: PutVoiceConnectorTerminationCredentials's 404 message ===
AWS: Smithy: PutVoiceConnectorTerminationCredentials (POST /voice-connectors/{VoiceConnectorId}/termination/credentials?operation=put) models NotFoundException @httpError 404 ("The requested resource couldn't be found"); VoiceConnectorId is @required @httpLabel with pattern ^([a-z0-9]{21,22}|<uuid>)$. The model does not state message text, so the sentence is recorded behavior only: for a well-formed connector id that names no stored Voice Connector the wire answers 404 with Code "NotFound" and Message "Could not find VoiceConnector for <VoiceConnectorId>" -- fixed text "Could not find VoiceConnector for " followed by the id BARE (no "with Id", no quotes). The only variable part is the VoiceConnectorId from the URI label.
Emulator: answers 404 with Code "NotFound" but Message "Could not find VoiceConnector with Id '<VoiceConnectorId>'" -- it reuses the shared connector not-found sentence (src/state.rs voice_connector_not_found(), called from src/ops/put_voice_connector_termination_credentials.rs) instead of this operation's own wording. The id substitution is correct; only the fixed text diverges.
Why: a client that branches on or regexes the not-found wording to tell "this connector id is unknown" apart from the service's other per-operation 404s sees text AWS never emits, and message-level fixtures recorded against AWS fail even though status and Code line up.
Fix: a dedicated not-found message constructor for this operation beside the existing per-operation constructors in the service's state module, called from the PutVoiceConnectorTerminationCredentials handler; keep status 404 and Code "NotFound" as they are.
Traces: chime-sdk-voice-termination-credentials-lifecycle#task#10.

=== Cause 2 of 3: DeleteVoiceConnectorTerminationCredentials's 404 message ===
AWS: Smithy: DeleteVoiceConnectorTerminationCredentials (POST /voice-connectors/{VoiceConnectorId}/termination/credentials?operation=delete) models NotFoundException @httpError 404; same @required @httpLabel VoiceConnectorId. Recorded behavior only: 404 with Code "NotFound" and Message "Could not find Voice Connector: '<VoiceConnectorId>'" -- fixed text "Could not find Voice Connector: " (resource named as TWO words, a colon) followed by the id in single quotes. Variable part: the request's VoiceConnectorId.
Emulator: 404 with Message "Could not find VoiceConnector with Id '<VoiceConnectorId>'" -- again the shared connector sentence, which spells the resource as one word and labels the id "with Id".
Why: as Cause 1 -- a consumer that distinguishes the delete's refusal from the put's (AWS words them differently, deliberately) cannot, and recorded assertions on the sentence fail.
Fix: this operation's own not-found message constructor in the state module, called from the DeleteVoiceConnectorTerminationCredentials handler.
Traces: chime-sdk-voice-termination-credentials-put-semantics-and-refusals#task#13.

=== Cause 3 of 3: UpdateVoiceConnectorGroup's 404 message ===
AWS: Smithy: UpdateVoiceConnectorGroup (PUT /voice-connector-groups/{VoiceConnectorGroupId}) models NotFoundException @httpError 404; VoiceConnectorGroupId is @required @httpLabel, NonEmptyString pattern \S. Recorded behavior only: 404 with Code "NotFound" and Message "Could not find VoiceConnectorGroup for Id '<VoiceConnectorGroupId>'" -- fixed text "Could not find VoiceConnectorGroup for Id " followed by the id in single quotes (label "Id", NO colon). Variable part: the request's group id.
Emulator: 404 with Message "Could not find VoiceConnectorGroup for <VoiceConnectorGroupId>" -- the id appended BARE, no "Id" label and no quotes. The wrong text is written in src/state.rs update_voice_connector_group_not_found(), which formats "Could not find VoiceConnectorGroup for {id}".
Why: as above. A group id that an earlier step deleted now reports a sentence AWS never emits for the update path.
Fix: the format string of update_voice_connector_group_not_found() in the service's state module (the update's sentence only -- the read's and the delete's are separate helpers and separate wordings).
Traces: chime-sdk-voice-voice-connector-group-update-membership-then-delete#task#11.

Related but NOT covering these: the open issue "GetVoiceConnectorGroup NotFoundException message uses wrong id phrase" (20261209T003951Z-chime-sdk-voice-getvoiceconnectorgroup-notfoundexception-message-uses-wrong-id-phrase.md) is the READ of a group and owns only that step's replay key; it explicitly leaves the update's and the delete's sentences, and the two termination-credential sentences, alone.

## Evidence
Cause 1 -- chime-sdk-voice-termination-credentials-lifecycle#task#10 [mismatch, expected 404 / actual 404, affected_count 1]
  detail: $.Message: value_mismatch
    expected 'Could not find VoiceConnector for zf6b56a561d2240066adee'
    got      "Could not find VoiceConnector with Id 'zf6b56a561d2240066adee'"
  (the id is this run's; required fixed text: "Could not find VoiceConnector for " + bare id)

Cause 2 -- chime-sdk-voice-termination-credentials-put-semantics-and-refusals#task#13 [mismatch, 404 -> 404]
  detail: $.Message: value_mismatch
    expected "Could not find Voice Connector: 'q2c2cfca5495573eaf7cae'"
    got      "Could not find VoiceConnector with Id 'q2c2cfca5495573eaf7cae'"
  (required fixed text: "Could not find Voice Connector: " + quoted id)

Cause 3 -- chime-sdk-voice-voice-connector-group-update-membership-then-delete#task#11 [mismatch, 404 -> 404]
  detail: $.Message: value_mismatch
    expected "Could not find VoiceConnectorGroup for Id '1618cab408c3ae9a54afa'"
    got      'Could not find VoiceConnectorGroup for 1618cab408c3ae9a54afa'
  (required fixed text: "Could not find VoiceConnectorGroup for Id " + quoted id)

Status (404) and error class/Code ("NotFound") agree in all three; the fixed text of the message is the only divergence. Source of the wrong text: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs -- voice_connector_not_found() (lines 232-236, reused by both credential operations) and update_voice_connector_group_not_found() (lines 282-286).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: fixture chime-sdk-voice-termination-credentials-lifecycle, step task#10 -- POST /voice-connectors/<well-formed id no connector holds>/termination/credentials?operation=put. Observe 404 Code "NotFound" with "Could not find VoiceConnector with Id '<id>'"; AWS answers "Could not find VoiceConnector for <id>".
3. Cause 2: fixture chime-sdk-voice-termination-credentials-put-semantics-and-refusals, step task#13 -- the same connector id against ?operation=delete. AWS answers "Could not find Voice Connector: '<id>'".
4. Cause 3: fixture chime-sdk-voice-voice-connector-group-update-membership-then-delete, step task#11 -- PUT /voice-connector-groups/<deleted group id> with a valid Name and VoiceConnectorItems. AWS answers "Could not find VoiceConnectorGroup for Id '<id>'"; the emulator appends the id bare.
