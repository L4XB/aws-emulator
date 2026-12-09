Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-lens-review-improvements-by-risk
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-lens-review-improvements-by-risk wellarchitected-lens-review-upgrade-to-new-version wellarchitected-review-template-answers-listing wellarchitected-review-template-lens-guidance-and-answers wellarchitected-review-template-lens-upgrade-and-shares
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpdateAnswer|2xx->2xx|$.Answer.Choices[*].Description
Issue-Key: wellarchitected|UpdateAnswer|2xx->2xx|$.Answer.HelpfulResourceUrl
Issue-Key: wellarchitected|UpdateAnswer|2xx->2xx|$.Answer.ImprovementPlanUrl
Issue-Key: wellarchitected|ListLensReviewImprovements|2xx->2xx|$.ImprovementSummaries[*].ImprovementPlanUrl
Issue-Key: wellarchitected|UpdateReviewTemplateAnswer|2xx->2xx|$.Answer.Choices[*].Description
Issue-Key: wellarchitected|UpdateReviewTemplateAnswer|2xx->2xx|$.Answer.HelpfulResourceUrl
Issue-Key: wellarchitected|ListReviewTemplateAnswers|2xx->2xx|$.AnswerSummaries[*].Choices[*].Description
Issue-Key: wellarchitected|UpdateReviewTemplateAnswer|2xx->2xx|$.Answer.ImprovementPlanUrl
Issue-Key: wellarchitected|GetReviewTemplateAnswer|2xx->2xx|$.Answer.Choices[*].Description
Issue-Key: wellarchitected|GetReviewTemplateAnswer|2xx->2xx|$.Answer.HelpfulResourceUrl
Issue-Key: wellarchitected|GetReviewTemplateAnswer|2xx->2xx|$.Answer.ImprovementPlanUrl
Issue-Key: wellarchitected|GetReviewTemplateAnswer|2xx->2xx|$.Answer.Status
Issue-Key: wellarchitected|GetLensReview|2xx->2xx|$.MilestoneNumber
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# Answer payloads omit members AWS always returns: empty URLs, choice descriptions, status

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAnswer

## Description
Ten causes, one shared fault: the emulator's answer/review serializers drop members whose value is the empty string (or, for GetLensReview, a number it never populates), where AWS serializes them. Smithy: Answer and ReviewTemplateAnswer both carry ImprovementPlanUrl and HelpfulResourceUrl; Choice carries Description; ReviewTemplateAnswer carries AnswerStatus; the recorded AWS responses return these as "" for a custom lens that defines no URL or description rather than omitting the key. Treat "present with the empty string" as the requirement for a custom-lens answer, and "present" as the requirement for GetLensReview.MilestoneNumber.

Cause 1 of 10: UpdateAnswer omits HelpfulResourceUrl, ImprovementPlanUrl and Choices[].Description.
AWS: recorded 200 carries Answer.HelpfulResourceUrl = "", Answer.ImprovementPlanUrl = "", and Answer.Choices[i].Description = "" for every choice of a custom-lens question that defines none.
Emulator: those keys are absent from the JSON body.
Why: a strongly typed client sees null/None where AWS gives an empty string, so code that concatenates or length-checks the URL or description faults instead of treating it as "not set".
Fix: UpdateAnswer's response serializer (the shared Answer/Choice serializer).
Traces: wellarchitected-lens-review-improvements-by-risk#task#4.

Cause 2 of 10: UpdateAnswer omits HelpfulResourceUrl and Choices[].Description on a question whose improvement plan IS set — same serializer, different member subset.
AWS: HelpfulResourceUrl "" and Choices[i].Description "" present.
Emulator: absent.
Fix: as Cause 1.
Traces: wellarchitected-lens-review-improvements-by-risk#task#8.

Cause 3 of 10: ListLensReviewImprovements omits ImprovementSummaries[].ImprovementPlanUrl.
AWS: recorded 200 carries ImprovementPlanUrl = "" on each improvement summary for a custom lens.
Emulator: the key is absent.
Fix: ListLensReviewImprovements' response serializer.
Traces: wellarchitected-lens-review-improvements-by-risk#task#9.

Cause 4 of 10: UpdateReviewTemplateAnswer omits HelpfulResourceUrl and Choices[].Description.
AWS: both present as "".
Emulator: absent.
Fix: UpdateReviewTemplateAnswer's response serializer (ReviewTemplateAnswer/Choice).
Traces: wellarchitected-review-template-answers-listing#task#5.

Cause 5 of 10: ListReviewTemplateAnswers omits AnswerSummaries[].Choices[].Description.
AWS: Description present as "" on every listed choice.
Emulator: absent.
Fix: ListReviewTemplateAnswers' response serializer.
Traces: wellarchitected-review-template-answers-listing#task#6.

Cause 6 of 10: UpdateReviewTemplateAnswer omits HelpfulResourceUrl, ImprovementPlanUrl and Choices[].Description on a guidance lens answer.
AWS: all three present as "".
Emulator: absent.
Fix: as Cause 4.
Traces: wellarchitected-review-template-lens-guidance-and-answers#task#6.

Cause 7 of 10: GetReviewTemplateAnswer omits HelpfulResourceUrl, ImprovementPlanUrl and Choices[].Description.
AWS: all three present as "".
Emulator: absent.
Fix: GetReviewTemplateAnswer's response serializer.
Traces: wellarchitected-review-template-lens-guidance-and-answers#task#7.

Cause 8 of 10: GetReviewTemplateAnswer omits HelpfulResourceUrl and Choices[].Description on a second question of the same template — same serializer.
AWS: present as "".
Emulator: absent.
Fix: as Cause 7.
Traces: wellarchitected-review-template-lens-guidance-and-answers#task#8.

Cause 9 of 10: GetReviewTemplateAnswer additionally omits Answer.Status after a lens upgrade.
AWS: recorded 200 carries Answer.Status = "Unacknowledged" (the answer's acknowledgement state for an upgraded lens) alongside HelpfulResourceUrl "" and Choices[].Description "".
Emulator: Status, HelpfulResourceUrl and Choices[0].Description all absent.
Why: a client cannot tell that the answer still needs acknowledging after the lens upgrade, so an upgrade-review workflow stalls silently.
Fix: GetReviewTemplateAnswer's handler/state — track and serialize the per-answer acknowledgement status.
Traces: wellarchitected-review-template-lens-upgrade-and-shares#task#11.

Cause 10 of 10: GetLensReview omits MilestoneNumber.
AWS: recorded 200 for a lens review read inside a milestone carries MilestoneNumber (the milestone's number from state, e.g. the second milestone of the workload).
Emulator: the key is absent.
Why: a client reading a milestone-scoped lens review cannot tell which milestone it got, so it cannot correlate the review with the milestone it asked for.
Fix: GetLensReview's handler/state — carry the requested MilestoneNumber through to the response.
Traces: wellarchitected-lens-review-upgrade-to-new-version#task#9.

## Evidence
Causes 1-8: expected '' (empty string) for $.Answer.HelpfulResourceUrl, $.Answer.ImprovementPlanUrl, $.Answer.Choices[*].Description, $.AnswerSummaries[*].Choices[*].Description and $.ImprovementSummaries[*].ImprovementPlanUrl; actual the member is missing (None).
Cause 9: expected $.Answer.Status 'Unacknowledged' (plus HelpfulResourceUrl '' and Choices[0].Description ''); actual all missing.
Cause 10: expected $.MilestoneNumber 2 (the milestone number held in state); actual missing.

## Steps to Reproduce
Replay the wellarchitected wire fixtures and inspect: wellarchitected-lens-review-improvements-by-risk#task#4, #task#8 (UpdateAnswer) and #task#9 (ListLensReviewImprovements); wellarchitected-review-template-answers-listing#task#5 (UpdateReviewTemplateAnswer) and #task#6 (ListReviewTemplateAnswers); wellarchitected-review-template-lens-guidance-and-answers#task#6 (UpdateReviewTemplateAnswer), #task#7 and #task#8 (GetReviewTemplateAnswer); wellarchitected-review-template-lens-upgrade-and-shares#task#11 (GetReviewTemplateAnswer after UpgradeReviewTemplateLensReview); wellarchitected-lens-review-upgrade-to-new-version#task#9 (GetLensReview with a MilestoneNumber).
