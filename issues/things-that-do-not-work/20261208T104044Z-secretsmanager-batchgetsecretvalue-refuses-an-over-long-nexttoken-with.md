Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.batch-get-secret-value-next-token-past-4096-characters-rejected-as-invalid-token
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager.batch-get-secret-value-next-token-past-4096-characters-rejected-as-invalid-token|run#8|AssertionError|assert got == _STALE, f"a {length}-character NextToken gave {got!r}, expected {_STALE!r}"
Issue-Commit: 9b4624bb3a61bff9e9e2649d730bc912bfa93d26

# secretsmanager: BatchGetSecretValue refuses an over-long NextToken with a constraint ValidationException instead of InvalidNextTokenException

> _Note: this issue was identified against the code base at commit `9b4624bb3a61bff9e9e2649d730bc912bfa93d26`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetSecretValue

## Description
1 cause, grounded in 1 failing check.

Cause 1 of 1: a fabricated (unparseable) pagination token longer than the modelled maximum is refused as a generic input-constraint violation rather than as an invalid pagination token, so the error code and message a paginating client sees are not AWS's.

AWS: Smithy (services/service-com-amazonaws-secretsmanager-secretsmanager/smithy-model/com-amazonaws-secretsmanager-secretsmanager.json) models BatchGetSecretValue$NextToken as NextTokenType with @length min 1, max 4096, and binds the operation's errors to DecryptionFailure, InternalServiceError, InvalidNextTokenException, InvalidParameterException, InvalidRequestException and ResourceNotFoundException — 'ValidationException' is NOT one of them, and Secrets Manager does not use that code at all. InvalidNextTokenException is documented 'The NextToken value is invalid.' and carries HTTP 400. Recorded behavior: a fabricated NextToken of 4096 AND of 4097 characters is refused with code 'InvalidNextTokenException' and message 'The pagination token is no longer valid.' — the token is classified as a bad pagination cursor before any length constraint is reported, and the subsequent unpaginated filtered read still serves the secret. That message is entirely fixed text for this error class; it interpolates nothing from the request or from state.

Emulator: at 4096 characters the refusal matches, but at 4097 characters the emulator reports the modelled length constraint instead, answering code 'ValidationException' with the message "1 validation error detected: Value 'QQQQ…' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 4096" (the quoted-and-elided value and the member path 'nextToken' are taken from the request; '1 validation error detected: …failed to satisfy constraint: Member must have length less than or equal to 4096' is the fixed template of that generic validator). So the boundary at which the emulator switches from the pagination classification to the constraint classification is exactly 4096/4097, where AWS never switches.

Why: a client paginating BatchGetSecretValue handles InvalidNextTokenException — typically by discarding the cursor and restarting the walk — and keys that handling off the error code, which botocore exposes as the modelled exception class. An unmodelled 'ValidationException' is not caught by that handler, so a stale or corrupted cursor surfaces as an unexpected, non-retryable client error instead of a recoverable pagination fault; code that asserts on the modelled error set sees an error the service's model says cannot occur.

Fix: BatchGetSecretValue's input validation / token decoding in the secretsmanager crate — the NextToken path must classify an undecodable token as InvalidNextTokenException (HTTP 400, message 'The pagination token is no longer valid.') rather than letting the generic @length constraint validator answer first, and must not emit the unmodelled 'ValidationException' code for this operation.

Traces: secretsmanager.batch-get-secret-value-next-token-past-4096-characters-rejected-as-invalid-token.

## Evidence
Expected (AWS), for both a 4096- and a 4097-character fabricated token:
  HTTP 400, Error.Code = 'InvalidNextTokenException'
  Error.Message = 'The pagination token is no longer valid.'  (fixed text; no request or state values interpolated)

Actual (emulator), 4097-character token:
  Error.Code = 'ValidationException'
  Error.Message = "1 validation error detected: Value 'QQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ ...' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 4096"

From the failing check:
  File "check_secretsmanager_batch_get_secret_value_next_token_past_4096_characters_rejected_as_invalid_token.py", line 73, in run
    assert got == _STALE, f"a {length}-character NextToken gave {got!r}, expected {_STALE!r}"
  AssertionError: a 4097-character NextToken gave ('ValidationException', "1 validation error detected: Value 'QQQQ…' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 4096"), expected ('InvalidNextTokenException', 'The pagination token is no longer valid.')

In the emulator's message, 'nextToken' is the member path from the request and the quoted 'QQQQ…' is the request's own token value; the limit 4096 is the modelled @length max. The 4096-character case already answers AWS's InvalidNextTokenException, which shows the correct classification exists and is simply pre-empted by the length validator one character later.

## Steps to Reproduce
1. CreateSecret with a unique name and SecretString 'batch payload'.
2. Call BatchGetSecretValue with Filters=[{Key:'name',Values:[<that name>]}] and confirm the secret is served.
3. Call BatchGetSecretValue with the same Filters and NextToken = 'Q' * 4096 — observe InvalidNextTokenException / 'The pagination token is no longer valid.' (matches AWS).
4. Call BatchGetSecretValue with the same Filters and NextToken = 'Q' * 4097 — observe the emulator answers 'ValidationException' with a '1 validation error detected: … at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 4096' message, where AWS answers InvalidNextTokenException / 'The pagination token is no longer valid.'.
5. Re-issue the unpaginated filtered read and confirm the secret is still served unchanged.
6. Replay check: secretsmanager.batch-get-secret-value-next-token-past-4096-characters-rejected-as-invalid-token
