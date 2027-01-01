Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-auth-token-empty-port-list-refused
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-auth-token-empty-port-list-refused lambdamicrovms-auth-token-range-start-port-bounds
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|CreateMicrovmAuthToken|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: fa33d8eecae4dbdb6f9339cb0d34fdf75b2e5172

# CreateMicrovmAuthToken 404 names a non-address microvmIdentifier instead of AWS's fixed <invalid-microvm-id> token

> _Note: this issue was identified against the code base at commit `fa33d8eecae4dbdb6f9339cb0d34fdf75b2e5172`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmAuthToken

## Description
Cause 1 of 1: the MicroVM not-found sentence picks its VARIABLE form for an identifier that is no address of a MicroVM of this API, so the token-mint path echoes a caller-chosen name where AWS states its fixed token.

AWS: Smithy com.amazonaws.lambdamicrovms#CreateMicrovmAuthToken, POST /2025-09-09/microvms/{microvmIdentifier}/auth-token, success 200; input member microvmIdentifier -> MicrovmIdentifier, @httpLabel @required, @length {min:1, max:256} and NO @pattern (the member is documented as "The ARN or ID of the MicroVm"); bound errors include ResourceNotFoundException (errorKind=client, @httpError 404) and ValidationException (@httpError 400). The model says nothing about the message text, so the sentence is recorded behavior only. The recordings show the 404 message has TWO forms after its fixed text 'MicroVM not found: ': an identifier that reads as an ADDRESS of a MicroVM of this API (a handle carrying the MicroVM id kind prefix, or an ARN of its microvm resource type) is named exactly as the request spelled it, while an identifier that is no such address is named by the FIXED literal token '<invalid-microvm-id>', angle brackets included, naming no caller value at all. In these steps the request addresses the MicroVM by a caller-chosen NAME that carries no MicroVM id kind prefix and is no ARN, and the recorded response is HTTP 404 with $.message exactly 'MicroVM not found: <invalid-microvm-id>' — every character of it fixed text, with no variable part; the specific name in any one run is only the value that was sent, never part of the template. Hypothesis: the discriminator AWS applies is whether the label carries the MicroVM id kind prefix (the emulator writes it 'microvm-', crate::state::MICROVM_ID_PREFIX) or is a microvm-type ARN — that reading also keeps the already-recorded echo of a prefixed-but-absent id (e.g. a minted id with a '-absent' suffix) intact.

Emulator: status 404 and error code ResourceNotFoundException are correct, but $.message is 'MicroVM not found: ' + the label the request carried — in this run 'MicroVM not found: sim2real-probe-mvmports-9bc5709c' (that string is this run's probe-generated name, not a literal of any template) — instead of 'MicroVM not found: <invalid-microvm-id>'. The cause is the boundary the shared builder draws: crate::state::microvm_not_found_message chooses the echoing form whenever crate::state::names_the_addressed_microvm is true, and that predicate is satisfied by crate::state::reads_as_a_microvm_label — ANY non-empty value of at most 64 characters drawn from [A-Za-z0-9_-]. A caller-chosen name of that width therefore takes the echo form even though it is no address of a MicroVM at all; only an over-wide or out-of-alphabet label falls through to the fixed token. Three recorded steps of two fixtures diverge on exactly this, all on CreateMicrovmAuthToken, all with the status and error class correct and only $.message wrong.

Why: a client loses the one signal AWS gives at this refusal — that the value it sent was not even a readable MicroVM address, as against an address naming a MicroVM that is absent or gone. The two conditions become indistinguishable in the emulator's vocabulary, matchers and log scrapers keyed on AWS's constant sentence never match, and the response reflects unvalidated caller input back into the body where AWS reflects none.

Fix: the shared not-found message builder in the MicroVM state module and the predicate it branches on — narrow the address test so a value that merely LOOKS like a handle (right width, right alphabet) but carries no MicroVM id kind prefix and is not a microvm-type ARN takes the fixed-token form, while a prefixed-but-absent id and a well-formed ARN keep being echoed verbatim. The decision must stay in that one helper, because all four instance operations and both endpoint-token mints word this refusal through it, so the shell-token mint and the instance paths cannot drift apart.

Traces: lambda-microvms-auth-token-empty-port-list-refused#task#2 (representative), lambdamicrovms-auth-token-range-start-port-bounds#task#3, lambdamicrovms-auth-token-range-start-port-bounds#task#4.

Related issues, named for the fixer: 20261225T114821Z-lambda-microvms-microvm-not-found-refusals-echo-an-unparseable-microvmidentifier.md (RESOLVED) introduced the two-form sentence for the over-length labels of GetMicrovm/SuspendMicrovm/ResumeMicrovm/TerminateMicrovm; a resolved issue owns nothing, and this divergence is the boundary that fix drew being too WIDE on the token-mint path. 20261228T205538Z-lambda-microvms-getmicrovm-404-resourcenotfoundexception-message-emits-the.md (open) is the OPPOSITE direction on GetMicrovm — a prefixed identifier that must be echoed — so any narrowing here must not regress it.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 57 fixtures, 279 steps, 266 passed, 13 mismatched, 8 divergence clusters (score 95.3%). This cluster is reported with an EMPTY owned_by and an EMPTY stub_path; the other seven clusters are owned by open issues.

Cluster: divergence_key service=lambda-microvms|CreateMicrovmAuthToken|status=404->404|keys=$.message, verdict mismatch, 3 affected steps:
  - lambda-microvms-auth-token-empty-port-list-refused#task#2 (representative)
  - lambdamicrovms-auth-token-range-start-port-bounds#task#3
  - lambdamicrovms-auth-token-range-start-port-bounds#task#4

Status: expected 404, got 404 — correct. Error code ResourceNotFoundException not reported diverging — correct. Only $.message diverges:
  expected: 'MicroVM not found: <invalid-microvm-id>'
  actual:   'MicroVM not found: sim2real-probe-mvmports-9bc5709c'

Message breakdown: fixed text 'MicroVM not found: ' (emulator correct); remainder for an identifier that is no MicroVM address = the FIXED literal '<invalid-microvm-id>' with no variable part (emulator wrong — it substitutes the request's label). 'sim2real-probe-mvmports-9bc5709c' is this run's probe-generated name and is not part of any requirement; what is required is that no caller value appear there at all for this identifier class.

Emulator source: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs:1154-1159 (microvm_not_found_message branches on names_the_addressed_microvm), :1134-1136 (names_the_addressed_microvm = addressed_microvm_id(..).is_some() || reads_as_a_microvm_label(..)), :1122-1128 (reads_as_a_microvm_label accepts any value of <=64 chars over [A-Za-z0-9_-]), :1103 (INVALID_MICROVM_IDENTIFIER = "<invalid-microvm-id>"), :2247 (MICROVM_ID_PREFIX = "microvm-"), :2301-2313 (addressed_microvm_id: minted id or microvm-type ARN). Call site: src/ops/create_microvm_auth_token.rs:171-182 passes input.microvm_identifier to that builder on the store miss.

Smithy grounding (model services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/com-amazonaws-lambdamicrovms-lambdamicrovms.json): CreateMicrovmAuthToken input microvmIdentifier @httpLabel @required @length 1..256; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. The model states no message text for ResourceNotFoundException, hence 'recorded behavior only'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a lambda-microvms client at it.
2. POST /2025-09-09/microvms/{microvmIdentifier}/auth-token with a microvmIdentifier that satisfies the modelled @length (1..256) and is written in handle characters but is NOT an address of a MicroVM of this API — e.g. a caller-chosen name such as 'my-probe-name-1234' that carries no MicroVM id kind prefix and is no microvm-type ARN — with any valid expirationInMinutes and allowedPorts.
3. Observe HTTP 404 with code ResourceNotFoundException (both correct) and body message 'MicroVM not found: my-probe-name-1234' instead of AWS's 'MicroVM not found: <invalid-microvm-id>'.
4. Repeat with a different such name: the message changes with the input, confirming the echoing form is taken where AWS's sentence is constant.
5. Re-replay lambda-microvms-auth-token-empty-port-list-refused#task#2, lambdamicrovms-auth-token-range-start-port-bounds#task#3 and lambdamicrovms-auth-token-range-start-port-bounds#task#4: each must answer 404 with $.message exactly 'MicroVM not found: <invalid-microvm-id>'.
6. Confirm no regression of the echoing form: a microvmIdentifier that carries the MicroVM id kind prefix but names no record (a minted id with a '-absent' suffix) and a well-formed microvm-type ARN must still be echoed verbatim after 'MicroVM not found: ' — those steps pass today.
