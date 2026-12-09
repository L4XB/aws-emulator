Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wellarchitected.export-of-aws-official-lens-rejected wellarchitected.review-template-lens-upgrade-carries-answers-forward wellarchitected.review-template-upgrade-of-unattached-lens-rejected wellarchitected.template-answer-moves-review-template-question-counts
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected.export-of-aws-official-lens-rejected|run#12|AssertionError|assert alias_message == "[Validation] Invalid lens alias(allowed value as alias is LensARN)", (
Issue-Key: wellarchitected.review-template-lens-upgrade-carries-answers-forward|run#14|AssertionError|assert sorted(stale["Lenses"]) == sorted(["wellarchitected", lens_arn]), (
Issue-Key: wellarchitected.review-template-upgrade-of-unattached-lens-rejected|_expect_masked#14|AssertionError|assert (got_code, got_message) == (code, template), (
Issue-Key: wellarchitected.template-answer-moves-review-template-question-counts|_counts_reach#25|AssertionError|raise AssertionError(
Issue-Commit: e2db41a94409c2480f7b8b97323c448b77322545

# wellarchitected: 4 net-new causes in the lens / review-template plane — official-lens export refusal wording, the framework lens missing from a template's Lenses, the unattached-lens upgrade refusal class, and a cleared template answer staying ANSWERED

> _Note: this issue was identified against the code base at commit `e2db41a94409c2480f7b8b97323c448b77322545`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateReviewTemplateAnswer

## Description
Four net-new root causes, all in the lens and review-template surface of one service, bundled into one issue; a fixer must close all four before submitting. Related open issues that do NOT carry these checks: 20261209T084836Z-wellarchitected-lens-review-upgrade-milestones-and-lens-listings-diverge.md, 20261209T084836Z-wellarchitected-review-template-answers-announce-wa-aws-amazon-com.md, 20261209T084836Z-wellarchitected-validationexception-message-reason-and-fields-diverge-from-aws.md and 20261209T084836Z-wellarchitected-resourcenotfoundexception-is-missed-or-mis-shaped-wrong-status.md.

Cause 1 of 4: ExportLens of an AWS-official lens BY ALIAS is refused with the emulator's own constraint sentence instead of AWS's alias-not-allowed message.
AWS: ExportLens (Smithy: GET /lenses/{LensAlias}/export, LensAlias @length 1..128, errors include ValidationException 400) refuses an AWS-official lens two different ways. Named by ALIAS, the refusal is 400 ValidationException with Message "[Validation] Invalid lens alias(allowed value as alias is LensARN)" — entirely fixed text, no variable parts, i.e. an alias is not an accepted spelling for this operation at all. Named by its ARN, the refusal is 400 ValidationException "[Validation] <lens arn> is an AWS official lens. This operation on AWS official lenses is not currently supported" (fixed text around the LensArn from the request). The caller's own custom lens exports normally in both spellings.
Emulator: the by-alias call is refused 400 ValidationException but with Message "[Validation] Value at LensAlias failed to satisfy constraint: Member must be the ARN of a custom lens; a lens provided by Amazon Web Services cannot be exported" — emulator-authored constraint prose that collapses AWS's two distinct refusals into one.
Why: a client that distinguishes "you must pass an ARN here" from "this lens is an official lens" (to decide whether to retry with the ARN it already has) cannot tell the two apart, and message assertions fail.
Fix: ExportLens' handler/validation — refuse a non-ARN LensAlias with AWS's alias message before the official-lens check, and keep the official-lens sentence for the ARN form.
Traces: wellarchitected.export-of-aws-official-lens-rejected.

Cause 2 of 4: a review template's Lenses omit the framework lens that AWS joins to every template.
AWS: recorded behavior only (Smithy: ReviewTemplate.Lenses is a list of ReviewTemplateLenses). The AWS Well-Architected Framework lens joins every review template, so a template created with Lenses=[<custom lens ARN>] reads back from GetReviewTemplate with Lenses containing both "wellarchitected" and that custom lens ARN; a template created naming only "wellarchitected" reads back as ["wellarchitected"].
Emulator: GetReviewTemplate.Lenses contains only the custom lens ARN the request named — the framework lens is never added.
Why: a client enumerating a template's lens reviews (to answer or to upgrade them) never sees the framework lens review, so the template looks like it carries no framework questions.
Fix: CreateReviewTemplate's state — always include the framework lens in the template's lens set — and GetReviewTemplate's serializer.
Traces: wellarchitected.review-template-lens-upgrade-carries-answers-forward.

Cause 3 of 4: UpgradeReviewTemplateLensReview for a lens the template does not carry is refused as a validation error instead of as not-found.
AWS: 404 ResourceNotFoundException with Message "[ResourceNotFound] LENS with id <LensAlias> not found. Lens <LensAlias> is not associated with this review template" — fixed text in two sentences, with the LensAlias from the request appearing twice and no template ARN. Smithy: UpgradeReviewTemplateLensReview models ResourceNotFoundException (404) and ValidationException (400); AWS uses the former for a lens that is not part of the template. The refused call must leave the template's Lenses and the carried lens review's LensVersion untouched.
Emulator: 400 ValidationException "[Validation] No lens review for lens alias <lens> was found in review template <TemplateArn>." — wrong status, wrong error code, wrong sentence, and it names the template ARN AWS's message does not.
Why: a client that branches on ResourceNotFoundException (to associate the lens and retry) instead treats the call as a malformed request and gives up.
Fix: UpgradeReviewTemplateLensReview's handler — classify an unassociated lens as ResourceNotFoundException with AWS's two-sentence LENS message.
Traces: wellarchitected.review-template-upgrade-of-unattached-lens-rejected.

Cause 4 of 4: clearing a review-template answer (SelectedChoices=[]) leaves the question ANSWERED, so the template's QuestionCounts never move back.
AWS: recorded behavior only (Smithy: UpdateReviewTemplateAnswer takes SelectedChoices, output Answer; ReviewTemplate.QuestionCounts is a QuestionCounts map documented as "a count of how many total questions are answered and unanswered in the review template"). Selecting one choice moves one question to ANSWERED — counts (ANSWERED 1, UNANSWERED total-1) — and a subsequent UpdateReviewTemplateAnswer with SelectedChoices=[] clears the answer, moving the question back to UNANSWERED and the counts back to (0, total), the two always summing to the number of questions the lens lists.
Emulator: after the clearing call, GetReviewTemplate.QuestionCounts stay at (ANSWERED 1, UNANSWERED total-1) indefinitely — the empty selection is treated as a no-op instead of as a clear.
Why: a reviewer who un-answers a template question still sees it counted as answered, so the template's completion roll-up is permanently wrong and can never return to zero.
Fix: UpdateReviewTemplateAnswer's handler/state — an explicit empty SelectedChoices clears the stored selection and the derived AnswerStatus — and the QuestionCounts derivation GetReviewTemplate serves.
Traces: wellarchitected.template-answer-moves-review-template-question-counts.

## Evidence
Cause 1: expected ValidationException '[Validation] Invalid lens alias(allowed value as alias is LensARN)' for ExportLens(LensAlias='wellarchitected'); actual '[Validation] Value at LensAlias failed to satisfy constraint: Member must be the ARN of a custom lens; a lens provided by Amazon Web Services cannot be exported'.
Cause 2: expected GetReviewTemplate.Lenses == sorted(['wellarchitected', <custom lens arn>]); actual ['arn:aws:wellarchitected:<region>:<account>:lens/<id>'] only.
Cause 3: expected ResourceNotFoundException '[ResourceNotFound] LENS with id <lens> not found. Lens <lens> is not associated with this review template'; actual ValidationException '[Validation] No lens review for lens alias <lens> was found in review template arn:aws:wellarchitected:<region>:<account>:review-template/<id>.'
Cause 4: expected GetReviewTemplate QuestionCounts (ANSWERED, UNANSWERED) == (0, 57) after UpdateReviewTemplateAnswer with SelectedChoices=[]; actual stayed (1, 56).

## Steps to Reproduce
Replay the four wellarchitected behavioral checks in trace_ids. By hand: (1) ImportLens a custom lens, ExportLens it (succeeds), then ExportLens(LensAlias='wellarchitected') and observe the wrong ValidationException message (Cause 1). (2) ImportLens + CreateLensVersion a custom lens, CreateReviewTemplate with Lenses=[<lens arn>], GetReviewTemplate and observe Lenses lacks 'wellarchitected' (Cause 2). (3) With a second published custom lens the template does not carry, call UpgradeReviewTemplateLensReview naming it and observe 400 ValidationException instead of 404 ResourceNotFoundException (Cause 3). (4) CreateReviewTemplate with Lenses=['wellarchitected'], UpdateReviewTemplateAnswer on one question with one SelectedChoices entry (counts become 1/total-1), then the same call with SelectedChoices=[] and poll GetReviewTemplate: the counts never return to 0/total (Cause 4).
