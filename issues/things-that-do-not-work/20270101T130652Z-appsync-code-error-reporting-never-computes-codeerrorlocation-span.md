Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-eval-code-error-detail
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-eval-code-error-detail appsync-eval-js-error-surface
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateFunction|4xx->4xx|$.detail.codeErrors[*].location.span
Issue-Key: appsync|EvaluateCode|2xx->2xx|$.error.codeErrors[*].location.span
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: fd47802b3e078e61caaca1eaa94cb7b516435292

# AppSync code-error reporting never computes CodeErrorLocation.span, always emitting the unknown sentinel -1

> _Note: this issue was identified against the code base at commit `fd47802b3e078e61caaca1eaa94cb7b516435292`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
The emulator's APPSYNC_JS code analyser reports the line and column of each code error correctly but never computes the error's span, so every CodeError.location.span it serialises is the "unknown" sentinel -1. The defect shows up on both surfaces that carry CodeError lists — the BadRequestException detail of a code-carrying control-plane write, and the EvaluateCode 200 error payload — so it is one cause in the shared location builder, not two per-operation bugs. 2 causes, both in appsync:

Cause 1 of 2: CreateFunction rejecting malformed APPSYNC_JS `code` returns 400 with `detail.codeErrors[*].location.span = -1` for every error (fixture appsync-eval-code-error-detail, step task#5).
  AWS: Smithy: CodeErrorLocation.span targets CodeErrorSpan, documented "The span/length of the error. Defaults to -1 if unknown" — i.e. -1 is the sentinel for an UNKNOWN span, not the normal value. CreateFunction models BadRequestException, and the recorded response is HTTP 400 whose body carries `detail.codeErrors`, each entry an object of errorType/value/location{line,column,span}; AWS fills span with the length of the offending source region (the recording shows spans 30 and 3 for the two errors it reports, i.e. a real measured length per error, differing per error).
  Emulator: the same 400 and the same codeErrors entries, with matching errorType/value/line/column, but `location.span` is -1 on every entry.
  Why: a client that highlights the failing source range (an IDE, a console editor, a CI linter wrapping CreateFunction) reads span as "length unknown" and cannot underline the offending token, or — if it uses span arithmetically — computes a negative end offset and highlights backwards from the error column. The error is reported, but it is unlocatable.
  Fix: the AppSync JS code-validation component that constructs CodeError.location — it must record the length of the matched source region when it records line/column, and only fall back to -1 when the analyser genuinely has no extent for that diagnostic.
  Traces: appsync-eval-code-error-detail#task#5 (`$.detail.codeErrors[0].location.span` expected 30, got -1; `$.detail.codeErrors[1].location.span` expected 3, got -1).

Cause 2 of 2: EvaluateCode on code that fails to parse/evaluate returns 200 with `error.codeErrors[*].location.span = -1` for every error (fixture appsync-eval-js-error-surface, step task#3).
  AWS: Smithy: EvaluateCode output carries `error` (EvaluateCodeErrorDetail) with `codeErrors` -> CodeErrors -> CodeError -> CodeErrorLocation, whose `span` member is documented "The span/length of the error. Defaults to -1 if unknown". EvaluateCode reports a code failure in the 200 body rather than as a modeled exception, and the recorded response populates each error's span with its real measured length (30 and 3 in the recording).
  Emulator: the same 200 and the same error list, errorType/value/line/column matching, but every `error.codeErrors[*].location.span` is -1.
  Why: EvaluateCode exists precisely so a developer can locate a resolver-code fault before deploying it; a tool that maps the returned diagnostics back onto the submitted code gets a zero-width/unknown region for each one and cannot point at the failing text, which silently degrades the only locate-the-fault surface AppSync offers.
  Fix: same component as Cause 1 — the shared CodeError.location builder used by the APPSYNC_JS analyser, reached here through the EvaluateCode handler's error serialiser.
  Traces: appsync-eval-js-error-surface#task#3 (`$.error.codeErrors[0].location.span` expected 30, got -1; `$.error.codeErrors[1].location.span` expected 3, got -1).

Note on message/value requirements: the requirement is that span carries the measured length of each diagnostic's source region, a value derived from the submitted `code`; the literal 30 and 3 in these recordings are that recording's code sample filling the template and are not themselves the requirement. The requirement violated in both causes is that -1 is reserved for an unknown extent. No open appsync issue covers this: the nearest ones (20261029T174359Z-appsync-control-plane-error-semantics-not-found-bad, 20261029T200818Z-appsync-apicache-refusal-wording-encryption-flags-and-applied) concern error codes/wording and ApiCache state, not CodeError locations, and 20261029T174359Z-appsync-evaluatemappingtemplate-stub is a different (VTL) operation.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (1551 steps, 18 mismatched):

Cause 1 — fixture appsync-eval-code-error-detail, step task#5, operation CreateFunction, verdict mismatch, expected_status 400, actual_status 400:
  $.detail.codeErrors[0].location.span: value_mismatch (expected 30, got -1)
  $.detail.codeErrors[1].location.span: value_mismatch (expected 3, got -1)

Cause 2 — fixture appsync-eval-js-error-surface, step task#3, operation EvaluateCode, verdict mismatch, expected_status 200, actual_status 200:
  $.error.codeErrors[0].location.span: value_mismatch (expected 30, got -1)
  $.error.codeErrors[1].location.span: value_mismatch (expected 3, got -1)

In both clusters the status, errorType, value, line and column all matched; span alone diverged, and it diverged to the identical sentinel (-1) on every entry of every list, which is what identifies one shared cause. Smithy (com.amazonaws.appsync#CodeErrorLocation): member `span` -> CodeErrorSpan, default 0, doc "The span/length of the error. Defaults to -1 if unknown."; member `line` doc "...Defaults to 0 if unknown"; `column` likewise. Smithy: CodeError{errorType,value,location}; EvaluateCodeErrorDetail{message,codeErrors}; CreateFunction errors include BadRequestException.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. replay_wire_corpus() and look at the two clusters whose divergence_key is `service=appsync|CreateFunction|status=400->400|keys=$.detail.codeErrors[0].location.span,$.detail.codeErrors[1].location.span` and `service=appsync|EvaluateCode|status=200->200|keys=$.error.codeErrors[0].location.span,$.error.codeErrors[1].location.span`.
3. Cause 1: replay fixture appsync-eval-code-error-detail step task#5 — CreateFunction with runtime APPSYNC_JS and a `code` body containing a parse/lint fault. The 400 BadRequestException body's `detail.codeErrors[*].location.span` is -1 on every entry instead of each error's measured source length.
4. Cause 2: replay fixture appsync-eval-js-error-surface step task#3 — EvaluateCode with runtime APPSYNC_JS and the same kind of faulty `code`. The 200 body's `error.codeErrors[*].location.span` is -1 on every entry instead of each error's measured source length.
5. Both fixtures must pass after the fix: re-replay appsync-eval-code-error-detail#task#5 AND appsync-eval-js-error-surface#task#3.
