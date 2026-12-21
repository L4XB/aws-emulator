Issue-Source: trace-sweep-divergence
Issue-Trace: elementalinference-function-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elementalinference-function-lifecycle elementalinference-question-set-draft-lifecycle elementalinference-question-set-draft-versions
Issue-Shape-Id: com.amazonaws.elementalinference#ElementalInference
Issue-Key: elemental-inference|CreateFunction|4xx->4xx|$.message
Issue-Key: elemental-inference|CreateQuestionSet|4xx->4xx|$.message
Issue-Key: elemental-inference|CreateQuestionSetVersion|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.elementalinference#ElementalInference
Issue-Trace-Services: com.amazonaws.elementalinference#ElementalInference
Issue-Commit: 0f2ab5ef8f2dbdad7d1044c17c171e0754898b69

# elemental-inference refusal messages are emulator-authored on three write paths

> _Note: this issue was identified against the code base at commit `0f2ab5ef8f2dbdad7d1044c17c171e0754898b69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQuestionSet

## Description
Three net-new causes, all the same fault: the emulator classifies the refusal correctly (the HTTP status and the error code match AWS on every one of them) but emits its OWN sentence instead of the sentence AWS emits for that error class. An error message is part of the contract — SDK wrappers, operator tooling and message-based dispatch surface and match on it.

Cause 1 of 3 — CreateFunction refusing a passthrough target whose request expression references media.frames (fixture elementalinference-function-lifecycle, step task#3).
AWS: Smithy: CreateFunction models ValidationException with httpError 400; the rule is stated on PassthroughFunctionTarget ("A passthrough function can't reference media.frames") and on CreateFunctionRequest$requestExpression ("For a passthrough target, it can't reference media.frames"). The message itself is recorded behavior only: 400 ValidationException with "A passthrough function invokes no model, so its request expression can't reference media.frames. Remove it, or use a Bedrock target." — entirely fixed text, no variable part.
Emulator: 400 ValidationException with the single clause "A passthrough function can't reference media.frames." — AWS's reason clause ("invokes no model") and its remedy clause ("Remove it, or use a Bedrock target.") are absent.
Why: the caller is told the request is inadmissible but not why or what the alternative target is, and a client matching AWS's text does not recognise the refusal.
Fix: the passthrough/frames refusal message in the function-validation component shared by CreateFunction and UpdateFunction. Traces: elementalinference-function-lifecycle#task#3; services/service-com-amazonaws-elementalinference-elementalinference/src/state/functions.rs lines 167-182 (passthrough_frames_message).

Cause 2 of 3 — CreateQuestionSet with no question in any of the three lists (fixture elementalinference-question-set-draft-lifecycle, step task#4).
AWS: Smithy: CreateQuestionSet models ValidationException with httpError 400; yesNo/yesNoPerOption/chooseOne are all optional lists, and the operation documents "You must specify at least one question". The message is recorded behavior only: 400 ValidationException with "A question set must have at least one question." — entirely fixed text, no variable part.
Emulator: 400 ValidationException with "A question set must contain at least one question. Specify at least one of yesNo, yesNoPerOption, and chooseOne, and try again." — a different verb and a second sentence AWS does not emit.
Why: the documented refusal is unrecognisable from its message, so a client that reports or dispatches on the validation text diverges.
Fix: the shared question-set content validator both CreateQuestionSet and UpdateQuestionSet call. Traces: elementalinference-question-set-draft-lifecycle#task#4; src/state/question_sets.rs lines 96-103 (invalid_question_set_message).

Cause 3 of 3 — CreateQuestionSetVersion published with a superseded sha256 (fixture elementalinference-question-set-draft-versions, step task#4).
AWS: Smithy: CreateQuestionSetVersion models ConflictException with httpError 409 (retryable); sha256 is documented as the DRAFT hash supplied "so that Elemental Inference publishes DRAFT only if it hasn't changed". The message is recorded behavior only: 409 ConflictException with "The question set's DRAFT has changed since you read it, so its sha256 no longer matches. Get the question set and try again." — entirely fixed text; it carries NO hash value.
Emulator: 409 ConflictException with "The DRAFT version of this question set has the SHA-256 hash <current DRAFT digest>. Read the question set again and retry with the hash of the DRAFT you want to publish." — different wording, and it interpolates the current DRAFT digest, a value AWS's sentence does not contain at all (the 64-hex digest in the replay output is one run's state, not part of any template).
Why: the conflict is correctly classified but its text diverges, and the emulator discloses server-side state in an error AWS keeps value-free.
Fix: the stale-hash conflict message builder CreateQuestionSetVersion uses. Traces: elementalinference-question-set-draft-versions#task#4; src/state/question_sets.rs (question_set_sha256_mismatch_message).

Not covered by the open issue 20261216T194104Z-elementalinference-refusal-messages-diverge-from-aws-wording-on.md: that issue carries the BEHAVIORAL check ids for the question-set and passthrough wording and no wire replay key, so these fixture steps are not gated by it — causes 2 and 3 and the message of cause 1 overlap its findings and should be fixed once, but these steps must be re-replayed to confirm.

## Evidence
Wire replay, service elemental-inference. In all three the status and the error code match AWS; only the message text diverges.

1) fixture elementalinference-function-lifecycle, step task#3, CreateFunction — status 400 expected and 400 got:
   $.message: expected "A passthrough function invokes no model, so its request expression can't reference media.frames. Remove it, or use a Bedrock target."
                actual   "A passthrough function can't reference media.frames."

2) fixture elementalinference-question-set-draft-lifecycle, step task#4, CreateQuestionSet — status 400 expected and 400 got:
   $.message: expected 'A question set must have at least one question.'
                actual   'A question set must contain at least one question. Specify at least one of yesNo, yesNoPerOption, and chooseOne, and try again.'

3) fixture elementalinference-question-set-draft-versions, step task#4, CreateQuestionSetVersion — status 409 expected and 409 got:
   $.message: expected "The question set's DRAFT has changed since you read it, so its sha256 no longer matches. Get the question set and try again."
                actual   'The DRAFT version of this question set has the SHA-256 hash 6e00f1342a75dfc0bccd07b02f12143cab373942810a5cbcd3cffc9164cf7a45. Read the question set again and retry with the hash of the DRAFT you want to publish.'
   The digest shown is that run's DRAFT hash — a per-run state value, not a template part; AWS's message carries no hash.

## Steps to Reproduce
Against the emulator's elemental-inference endpoint:
1. Cause 1: CreateFunction(name=<valid>, target={"passthrough":{}}, requestExpression='{"images": $count(media.frames)}'). Read Error.Code/Error.Message — expect 400 ValidationException "A passthrough function invokes no model, so its request expression can't reference media.frames. Remove it, or use a Bedrock target."
2. Cause 2: CreateQuestionSet(name=<valid>) with no question lists (and, equivalently, with yesNo=[], yesNoPerOption=[], chooseOne=[]). Expect 400 ValidationException 'A question set must have at least one question.'
3. Cause 3: CreateQuestionSet(name=<valid>, yesNo=[one question]) and record the returned sha256; UpdateQuestionSet(id, ...) so the DRAFT changes and its hash is superseded; CreateQuestionSetVersion(id, sha256=<the first, now stale hash>). Expect 409 ConflictException "The question set's DRAFT has changed since you read it, so its sha256 no longer matches. Get the question set and try again." — with no hash value anywhere in the message.
