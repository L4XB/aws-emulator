Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.get-random-password-exclude-all-characters-rejected secretsmanager.get-random-password-satisfies-every-constraint
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager.get-random-password-exclude-all-characters-rejected|run#3|AssertionError|assert err.get("Code") == "InvalidRequestException", f"expected InvalidRequestException, got {err!r}"
Issue-Key: secretsmanager.get-random-password-satisfies-every-constraint|run#28|AssertionError|assert err.get("Code") == "InvalidRequestException", (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 1df1214bb807b696614181054dbdf20ae644b69c

# secretsmanager: GetRandomPassword with every character class excluded is refused as InvalidParameterException instead of InvalidRequestException, with the emulator's own sentence

> _Note: this issue was identified against the code base at commit `1df1214bb807b696614181054dbdf20ae644b69c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRandomPassword

## Description
1 net-new root cause in secretsmanager's GetRandomPassword refusal path. Neither failing check was marked ALREADY FILED or OWNED. The open issue 20261217T030607Z-secretsmanager-input-validation-modeled-refusals-replaced-by-generic.md covers SecretId/Name/RotationRules/PolicyName validation on other operations and does not name GetRandomPassword or this error class, so it does not cover this.

Cause 1 of 1: a GetRandomPassword request whose Exclude* flags empty the alphabet is refused with the wrong error code and the wrong message.
AWS: Smithy GetRandomPassword models exactly three errors — InternalServiceError (500), InvalidParameterException (400) and InvalidRequestException (400). A request in which every character class is excluded (ExcludeUppercase=true, ExcludeLowercase=true, ExcludeNumbers=true, ExcludePunctuation=true, with IncludeSpace left at its default false) leaves no legal alphabet; AWS refuses it with HTTP 400, error code InvalidRequestException and the message "All characters have been excluded from selection." (recorded behavior only for the code/message pairing — the model declares both candidate errors but not which applies; the recorded response states the refusal). The message is entirely fixed text: it interpolates no member name, no request value and no limit. The same refusal applies whether or not RequireEachIncludedType=true is also set, because the refusal is about the alphabet being empty, not about an individual member being out of range — i.e. the request is invalid as a whole (InvalidRequestException), not because one parameter value is illegal (InvalidParameterException).
Emulator: it answers HTTP 400 with error code InvalidParameterException and the message "All characters of the desired type have been excluded." — a different error class and an emulator-authored sentence. Both failing checks observe the identical response dict {'Message': 'All characters of the desired type have been excluded.', 'Code': 'InvalidParameterException'}, so the single all-excluded guard is the one defect behind both.
Why: a client that catches the modeled InvalidRequestException (the SDK's SecretsManager.Client.exceptions.InvalidRequestException) does not catch this refusal at all and sees an unrelated InvalidParameterException escape; a client that branches on the refusal text, or logs/diffs it, never matches AWS's sentence. Password-generation wrappers that treat InvalidParameterException as "a single bad knob — retry with it dropped" and InvalidRequestException as "the constraint set is contradictory — ask the operator" take the wrong recovery branch.
Fix: the GetRandomPassword handler's alphabet/constraint validation in the secretsmanager service crate — the empty-alphabet guard must raise the service's InvalidRequestException carrying AWS's fixed sentence, not InvalidParameterException with a locally worded one. The rest of GetRandomPassword (length, per-class exclusion, IncludeSpace, ExcludeCharacters, randomness, the 32-character default) passed both checks and needs no change.
Traces: secretsmanager.get-random-password-exclude-all-characters-rejected, secretsmanager.get-random-password-satisfies-every-constraint.

## Evidence
Check secretsmanager.get-random-password-exclude-all-characters-rejected — GetRandomPassword(ExcludeUppercase=True, ExcludeLowercase=True, ExcludeNumbers=True, ExcludePunctuation=True):
  expected Error.Code == "InvalidRequestException", Error.Message == "All characters have been excluded from selection."
  got {'Message': 'All characters of the desired type have been excluded.', 'Code': 'InvalidParameterException'}
  AssertionError: expected InvalidRequestException, got {'Message': 'All characters of the desired type have been excluded.', 'Code': 'InvalidParameterException'}

Check secretsmanager.get-random-password-satisfies-every-constraint (step 6) — GetRandomPassword(PasswordLength=32, ExcludeNumbers=True, ExcludePunctuation=True, ExcludeUppercase=True, ExcludeLowercase=True, RequireEachIncludedType=True):
  expected Error.Code == "InvalidRequestException", Error.Message == "All characters have been excluded from selection."
  got {'Message': 'All characters of the desired type have been excluded.', 'Code': 'InvalidParameterException'}
  AssertionError: excluding every character class while requiring each included type leaves no legal alphabet and must be rejected with InvalidRequestException

Message breakdown: "All characters have been excluded from selection." is 100% fixed text — there are no request- or state-derived parts to substitute. The emulator's "All characters of the desired type have been excluded." is not AWS's wording for this error class.

Smithy (com.amazonaws.secretsmanager#secretsmanager, GetRandomPassword): errors = InternalServiceError (server, 500), InvalidParameterException (client, 400), InvalidRequestException (client, 400); input members PasswordLength (long, range 1..4096), ExcludeCharacters (length 0..4096), ExcludeNumbers / ExcludePunctuation / ExcludeUppercase / ExcludeLowercase / IncludeSpace / RequireEachIncludedType (boolean); output RandomPassword (length 0..4096, sensitive).

## Steps to Reproduce
1. Call secretsmanager GetRandomPassword with ExcludeUppercase=true, ExcludeLowercase=true, ExcludeNumbers=true, ExcludePunctuation=true and IncludeSpace omitted (default false).
2. Observe the refusal: the emulator answers HTTP 400 with Code "InvalidParameterException" and Message "All characters of the desired type have been excluded."; AWS answers HTTP 400 with Code "InvalidRequestException" and Message "All characters have been excluded from selection."
3. Repeat with RequireEachIncludedType=true and PasswordLength=32 added — the same wrong code and message come back, confirming one guard behind both checks.
4. Control (already passing, must keep passing): GetRandomPassword() with no arguments returns a 32-character password, and the per-class exclusions, IncludeSpace, ExcludeCharacters and randomness assertions of secretsmanager.get-random-password-satisfies-every-constraint all succeed.
