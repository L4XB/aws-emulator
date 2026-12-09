Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-termination-credentials-put-semantics-and-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-termination-credentials-put-semantics-and-refusals
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|PutVoiceConnectorTerminationCredentials|4xx->2xx|$
Issue-Key: chime-sdk-voice|PutVoiceConnectorTerminationCredentials|4xx->2xx|$headers.content-length
Issue-Key: chime-sdk-voice|PutVoiceConnectorTerminationCredentials|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-voice|PutVoiceConnectorTerminationCredentials|4xx->2xx|status
Issue-Key: chime-sdk-voice|ListVoiceConnectorTerminationCredentials|2xx->2xx|$.Usernames[*]
Issue-Key: chime-sdk-voice|ListVoiceConnectorTerminationCredentials|2xx->2xx|$.Usernames
Issue-Key: chime-sdk-voice|DeleteVoiceConnectorTerminationCredentials|4xx->2xx|$
Issue-Key: chime-sdk-voice|DeleteVoiceConnectorTerminationCredentials|4xx->2xx|$headers.content-length
Issue-Key: chime-sdk-voice|DeleteVoiceConnectorTerminationCredentials|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-voice|DeleteVoiceConnectorTerminationCredentials|4xx->2xx|status
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# chime-sdk-voice termination-credential writes skip two refusals and replace the stored set

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutVoiceConnectorTerminationCredentials

## Description
Three independent root causes in the SIP termination-credential surface of a Voice Connector. They are numbered; each must be closed before this issue is submitted.

=== Cause 1 of 3: PutVoiceConnectorTerminationCredentials is accepted for a connector that has no termination configuration ===
AWS: Smithy: PutVoiceConnectorTerminationCredentials (POST /voice-connectors/{VoiceConnectorId}/termination/credentials?operation=put, modelled success 204, no output) models BadRequestException @httpError 400 with members Code (ErrorCode enum) and Message. The model cannot express the ordering rule, so it is recorded behavior only: SIP credentials are a sub-resource of the connector's TERMINATION configuration, so a put against a connector whose termination has never been configured (no PutVoiceConnectorTermination yet) is refused with HTTP 400, Code "BadRequest" and Message "Could not put termination credentials for non-existing termination. Request voice connector id is '<VoiceConnectorId>'" -- fixed text "Could not put termination credentials for non-existing termination. Request voice connector id is " followed by the id in single quotes; the only variable part is the VoiceConnectorId from the URI label. The refusal writes nothing: the connector keeps holding no credentials, and a RequestId accompanies the payload as it does for every 400 of this service.
Emulator: the put is ACCEPTED. It answers the modelled 204 with an empty body and no error headers, and it STORES the credentials: the following ListVoiceConnectorTerminationCredentials then reports a user name AWS would not have. src/ops/put_voice_connector_termination_credentials.rs resolves the connector (voice_connectors.get_mut) and assigns record.termination_credentials unconditionally -- it never consults record.termination, so the "termination must exist first" precondition is checked nowhere.
Why: a client that relies on AWS rejecting credentials written before termination is configured gets a success, and its error path never runs. Worse, the emulator ends up holding credential state AWS would not have, so every later read of the credential set diverges (see the read quoted under Traces) and a caller cannot use the emulator to test the "configure termination first" sequencing its production code depends on.
Fix: a precondition check in the PutVoiceConnectorTerminationCredentials handler, before the credential set is written, reading the connector record's termination sub-resource in the service's state module; the refusal payload belongs with the other BadRequestException constructors there (Code "BadRequest" + the sentence above).
Traces: chime-sdk-voice-termination-credentials-put-semantics-and-refusals#task#3 (representative; the same cluster also covers task#10) and its read-back consequence #task#4, where ListVoiceConnectorTerminationCredentials reports the user name the refused put should never have stored.

=== Cause 2 of 3: a put REPLACES the connector's credential set instead of merging the requested credentials into it ===
AWS: Smithy: the input carries Credentials: CredentialList of Credential{Username, Password} (both SensitiveString); ListVoiceConnectorTerminationCredentials returns Usernames: SensitiveStringList. The model states no merge semantics, so this is recorded behavior only: successive puts ACCUMULATE -- after a put naming one user name and a later put naming two further user names, the list reports all three, in the order they were first put (the recording reads back three user names, where the first came from the earlier put and the other two from the later one). A put therefore upserts the credentials it names (replacing the password of a user name it repeats) and leaves user names it does not name in place.
Emulator: the write replaces the WHOLE set -- the handler's own doc comment says so ("replacing every credential the connector held before") and src/ops/put_voice_connector_termination_credentials.rs builds TerminationCredentialSet::from_shapes(&requested) from the request alone and assigns it over record.termination_credentials. The read-back therefore reports only the last put's user names: two where AWS reports three, and one where AWS reports three later in the same fixture.
Why: a client that adds a SIP credential with a put naming only the new credential silently DESTROYS every credential the connector already had -- the connector then authenticates none of its existing peers. This is a data-loss divergence, not a cosmetic one, and it is invisible until a call fails.
Fix: the credential-set write in the PutVoiceConnectorTerminationCredentials handler plus the TerminationCredentialSet type in the service's state module: merge by user name (upsert, preserving first-put order) instead of assigning a fresh set.
Traces: chime-sdk-voice-termination-credentials-put-semantics-and-refusals#task#9 (2 user names instead of 3) and #task#14 (1 instead of 3).

=== Cause 3 of 3: DeleteVoiceConnectorTerminationCredentials is accepted with an empty Usernames list ===
AWS: Smithy: DeleteVoiceConnectorTerminationCredentials (POST .../termination/credentials?operation=delete, modelled success 204) declares Usernames: SensitiveStringList as @required and models BadRequestException @httpError 400; the model declares no @length on the list, so the non-empty rule is recorded behavior only: a delete whose Usernames list is present but EMPTY is refused with HTTP 400, Code "BadRequest" and Message "Given credential list is empty, voiceConnectorId: <VoiceConnectorId>" -- fixed text "Given credential list is empty, voiceConnectorId: " followed by the id UNQUOTED; the only variable part is the VoiceConnectorId from the URI label. Nothing is deleted.
Emulator: the delete is ACCEPTED -- it answers the modelled 204 with an empty body, no x-amzn-errortype and no content-length, i.e. it treats an empty list as a no-op delete.
Why: a client whose list of user names to remove came out empty by accident (an empty filter result, a mis-built request) is told the call succeeded instead of being refused, so it reports a successful credential removal that never happened; error-path code for this refusal never runs against the emulator.
Fix: an input check in the DeleteVoiceConnectorTerminationCredentials handler before any state is touched, with the refusal built by a constructor beside the service's other BadRequestException constructors in the state module.
Traces: chime-sdk-voice-termination-credentials-put-semantics-and-refusals#task#12.

No open issue covers these three. The open behavioral issue "Voice Connector group/termination writes skip three refusals and mint a Region-bearing vcg ARN" (20261209T141432Z-chime-sdk-voice-voice-connector-group-termination-writes-skip-three-refusals.md) concerns PutVoiceConnectorTermination's CidrAllowedList, a group member's Priority and the group ARN -- a different operation and different rules; it says nothing about credential ordering, merge semantics or an empty delete list.

## Evidence
Cause 1 -- chime-sdk-voice-termination-credentials-put-semantics-and-refusals#task#3 [mismatch, expected 400 / actual 204, affected: task#3, task#10]
  detail: status: expected 400, got 204
          $: empty_body (expected {'Code': 'BadRequest', 'Message': "Could not put termination credentials for non-existing termination. Request voice connector id is 'b71c2f7f381e345467615'", 'RequestId': '<shaped-not-asserted>'}, got {})
          $headers.content-length: missing; $headers.x-amzn-errortype: missing
  Consequence -- #task#4 [mismatch, 200 -> 200]: $.Usernames[0]: extra (expected None, got 'edgea5e14d323ad') -- the credential the refused put should not have stored.
  (ids/user names are this run's; the requirement is the 400, Code "BadRequest" and the sentence template.)

Cause 2 -- chime-sdk-voice-termination-credentials-put-semantics-and-refusals#task#9 [mismatch, 200 -> 200]
  detail: $.Usernames: poll: 2 item(s), not 3 after 20 attempt(s)
    expected ['edgea5e14d323ad', 'edgeb2928a3b0c1', 'edgec371634730b']
    got      ['edgeb2928a3b0c1', 'edgec371634730b']
          $.Usernames[0]: missing (expected 'edgea5e14d323ad', got 'edgeb2928a3b0c1')
  Same defect -- #task#14 [mismatch, 200 -> 200]: $.Usernames[1]: missing (expected 'edgeb2928a3b0c1'), $.Usernames[2]: missing (expected 'edgec371634730b').
  The earlier put's user name is gone because the later put replaced the whole set; the requirement is that a put accumulates, not the literal user names.

Cause 3 -- chime-sdk-voice-termination-credentials-put-semantics-and-refusals#task#12 [mismatch, expected 400 / actual 204]
  detail: status: expected 400, got 204
          $: empty_body (expected {'Code': 'BadRequest', 'Message': 'Given credential list is empty, voiceConnectorId: b71c2f7f381e345467615', 'RequestId': '<shaped-not-asserted>'}, got {})
          $headers.content-length: missing; $headers.x-amzn-errortype: missing

Code: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/ops/put_voice_connector_termination_credentials.rs lines 189-212 (set built from the request alone, assigned over record.termination_credentials, no termination precondition).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: fixture chime-sdk-voice-termination-credentials-put-semantics-and-refusals, step task#3 -- CreateVoiceConnector, then POST /voice-connectors/<id>/termination/credentials?operation=put with one credential WITHOUT having called PutVoiceConnectorTermination. AWS: 400 Code "BadRequest", "Could not put termination credentials for non-existing termination. Request voice connector id is '<id>'", nothing stored. Emulator: 204 and the credential is stored -- visible at step task#4, where ListVoiceConnectorTerminationCredentials returns that user name.
3. Cause 2: same fixture -- configure termination, put credential A (204), then put credentials B and C. GET .../termination/credentials (step task#9). AWS: [A, B, C]. Emulator: [B, C]. Later in the fixture (step task#14) AWS reports three user names and the emulator reports one.
4. Cause 3: same fixture, step task#12 -- POST .../termination/credentials?operation=delete with Usernames: []. AWS: 400 Code "BadRequest", "Given credential list is empty, voiceConnectorId: <id>". Emulator: 204, empty body.
