Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.get-random-password-exclude-include-conflict-rejected
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager.get-random-password-exclude-include-conflict-rejected|run#3|AssertionError|assert err.get("Code") == "InvalidParameterException", f"expected InvalidParameterException, got {err}"
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7d4df423a1d9583c90b56f6658fd098638406a82

# secretsmanager: GetRandomPassword answers InvalidRequestException with an emulator-authored sentence when every candidate character is excluded

> _Note: this issue was identified against the code base at commit `7d4df423a1d9583c90b56f6658fd098638406a82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRandomPassword

## Description
Cause 1 of 1: GetRandomPassword classifies an ExcludeCharacters value that covers the whole default alphabet as a resource-state conflict instead of an invalid parameter value, and words the refusal itself.

AWS: GetRandomPassword takes no resource, so an ExcludeCharacters value that removes every character Secrets Manager would draw from is an invalid parameter VALUE. Smithy (com.amazonaws.secretsmanager#GetRandomPassword): errors are InternalServiceError, InvalidParameterException and InvalidRequestException; InvalidParameterException is documented 'The parameter name or value is invalid.' while InvalidRequestException is documented 'A parameter value is not valid for the current state of the resource' (secret scheduled for deletion, rotation state, etc.) — a state class that cannot apply to an operation with no SecretId at all. ExcludeCharacters is @length(0..4096) and PasswordLength is @range(1..4096), so neither constraint rejects this request; the refusal is a semantic one the handler must raise. Recorded behavior: HTTP 400 with Code 'InvalidParameterException' and the fixed message text 'All characters of the desired type have been excluded.' — that sentence is entirely fixed text, it interpolates nothing from the request. An unconstrained GetRandomPassword(PasswordLength=20) still returns a 20-character RandomPassword.

Emulator: HTTP 400 with Code 'InvalidRequestException' and Message 'All characters have been excluded from selection.' — the wrong error class and a sentence AWS never emits (the emulator drops 'of the desired type' and replaces 'have been excluded.' with 'have been excluded from selection.').

Why: a client that branches on the error class — botocore's `client.exceptions.InvalidParameterException`, or a retry/validation layer that treats InvalidRequestException as a transient resource-state problem worth retrying after the secret settles — never catches this refusal and either crashes on an unexpected ClientError or retries a request that can never succeed. Clients that match on the message text to tell 'your exclusion set is empty' from the other InvalidParameter causes also mis-route the error.

Fix: the GetRandomPassword handler's parameter validation in the secretsmanager service — the alphabet-exhaustion check must raise InvalidParameterException (HTTP 400) carrying AWS's fixed sentence, not InvalidRequestException.

Traces: secretsmanager.get-random-password-exclude-include-conflict-rejected (the assertion fails on the code first: expected InvalidParameterException, got {'Message': 'All characters have been excluded from selection.', 'Code': 'InvalidRequestException'}).

## Evidence
Check: secretsmanager.get-random-password-exclude-include-conflict-rejected
Request: GetRandomPassword(ExcludeCharacters=<all 26 upper + 26 lower + 10 digits + the documented default punctuation set>, PasswordLength=10)

Expected (AWS): HTTP 400
  Error.Code    = "InvalidParameterException"
  Error.Message = "All characters of the desired type have been excluded."   (entirely fixed text)

Actual (emulator): HTTP 400
  Error.Code    = "InvalidRequestException"
  Error.Message = "All characters have been excluded from selection."

AssertionError raised by the check:
  assert err.get("Code") == "InvalidParameterException", f"expected InvalidParameterException, got {err}"
  AssertionError: expected InvalidParameterException, got {'Message': 'All characters have been excluded from selection.', 'Code': 'InvalidRequestException'}

Smithy: GetRandomPassword errors = [InternalServiceError, InvalidParameterException(400), InvalidRequestException(400)];
  InvalidParameterException doc = "The parameter name or value is invalid."
  InvalidRequestException doc  = "A parameter value is not valid for the current state of the resource." (secret pending deletion / rotation state)
The control case in the same check (GetRandomPassword(PasswordLength=20) returning a 20-char password) is unaffected.

## Steps to Reproduce
1. Point a botocore secretsmanager client at the emulator.
2. Call GetRandomPassword with PasswordLength=10 and ExcludeCharacters set to every default-alphabet character: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~".
3. Inspect the raised ClientError's response["Error"]: the emulator reports Code 'InvalidRequestException' / Message 'All characters have been excluded from selection.'; AWS reports Code 'InvalidParameterException' / Message 'All characters of the desired type have been excluded.'.
4. Re-replay secretsmanager.get-random-password-exclude-include-conflict-rejected to confirm.
