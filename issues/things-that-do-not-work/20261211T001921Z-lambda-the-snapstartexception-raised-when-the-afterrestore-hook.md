Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.invoke-snapstart-after-restore-hook-that-raises-is-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.invoke-snapstart-after-restore-hook-that-raises-is-rejected|run#7|AssertionError|assert (code, msg) == ("SnapStartException", _EXPECTED), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 72325fe5bf93983727132db28ab3a625eb61df6e

# lambda: the SnapStartException raised when the afterRestore() hook fails carries the Smithy doc sentence as its message instead of AWS's runtime-restore-hook text

> _Note: this issue was identified against the code base at commit `72325fe5bf93983727132db28ab3a625eb61df6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: invoking a SnapStart-enabled version whose registered after-restore hook raises is correctly refused with SnapStartException, but the message the emulator returns is the error shape's API-reference documentation sentence rather than the message AWS returns on that path. Failing check: lambda.invoke-snapstart-after-restore-hook-that-raises-is-rejected.

AWS: Smithy: lambda Invoke error SnapStartException (client error, httpError 400) with members Type and Message; its modeled documentation reads "The afterRestore() runtime hook encountered an error. For more information, check the Amazon CloudWatch logs." — that is the reference prose for the error class, not the wire message. The message AWS actually puts in Message for a hook that raises is the fixed text "Runtime restore hook has encountered an error during the execution. Please see your CloudWatch logs for more detail" (no variable parts; the detail is left to CloudWatch). The status and error code on this path are 400 / SnapStartException, which the emulator already gets right.

Emulator: Message is "The afterRestore() runtime hook encountered an error. For more information, check the Amazon CloudWatch logs." — i.e. the shape's doc string is being used as the error message, so the whole fixed text diverges. The refusal is otherwise correct, including that the sibling version republished with a passing hook resumes and serves, and that the broken version keeps being refused afterwards.

Why: a client that matches on the refusal text (log scraping, runbook matching, a test asserting the documented runtime-hook message) sees a message AWS never emits, and the wording points at a different thing — the API-reference summary of the error class rather than the runtime's own report of a failed restore hook.

Fix: the Invoke handler's SnapStart restore path (where the SnapStartException is constructed) must carry AWS's wire message for a failing restore hook instead of defaulting the Message member to the error shape's documentation text; any other error whose message is defaulted from its Smithy doc string is the same defect.

Traces: lambda.invoke-snapstart-after-restore-hook-that-raises-is-rejected (error code matches, message does not).

## Evidence
Expected (AWS): lambda Invoke(FunctionName=<fn>, Qualifier=<version whose @register_after_restore hook raises>) is refused 400 SnapStartException with Message "Runtime restore hook has encountered an error during the execution. Please see your CloudWatch logs for more detail".

Actual: 400 SnapStartException with Message "The afterRestore() runtime hook encountered an error. For more information, check the Amazon CloudWatch logs." — the text of the SnapStartException shape's documentation trait in the lambda Smithy model. Check report: AssertionError: invoking version 1 whose hook raises answered 'SnapStartException': 'The afterRestore() runtime hook encountered an error. For more information, check the Amazon CloudWatch logs.'

## Steps to Reproduce
1. CreateFunction (python runtime) with SnapStart ApplyOn=PublishedVersions and code registering an after-restore hook via snapshot_restore_py.register_after_restore that raises when RESUME_MODE=raise; set RESUME_MODE=raise.
2. PublishVersion and wait for the version to settle.
3. Invoke that version: the refusal is 400 SnapStartException (correct) but its message is the model's documentation sentence, not "Runtime restore hook has encountered an error during the execution. Please see your CloudWatch logs for more detail".
4. UpdateFunctionConfiguration to RESUME_MODE=pass, PublishVersion again and invoke: it resumes and serves, and re-invoking the broken version is refused with the same wrong message.
