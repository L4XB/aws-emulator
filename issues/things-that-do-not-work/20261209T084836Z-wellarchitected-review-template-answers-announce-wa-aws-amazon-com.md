Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-review-template-answer-update
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-review-template-answer-update
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpdateReviewTemplateAnswer|2xx->2xx|$.Answer.ChoiceAnswers[*].ChoiceId
Issue-Key: wellarchitected|UpdateReviewTemplateAnswer|2xx->2xx|$.Answer.ChoiceAnswers[*].Notes
Issue-Key: wellarchitected|UpdateReviewTemplateAnswer|2xx->2xx|$.Answer.ChoiceAnswers[*].Reason
Issue-Key: wellarchitected|UpdateReviewTemplateAnswer|2xx->2xx|$.Answer.ChoiceAnswers[*].Status
Issue-Key: wellarchitected|GetReviewTemplateAnswer|2xx->2xx|$.Answer.ChoiceAnswers[*].ChoiceId
Issue-Key: wellarchitected|GetReviewTemplateAnswer|2xx->2xx|$.Answer.ChoiceAnswers[*].Notes
Issue-Key: wellarchitected|GetReviewTemplateAnswer|2xx->2xx|$.Answer.ChoiceAnswers[*].Reason
Issue-Key: wellarchitected|GetReviewTemplateAnswer|2xx->2xx|$.Answer.ChoiceAnswers[*].Status
Issue-Related: 20261209T084836Z-wellarchitected-answer-payloads-omit-members-aws-always-returns-empty.md
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# Review-template answers announce wa.aws.amazon.com URLs and reorder ChoiceAnswers

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetReviewTemplateAnswer

## Description
Five causes, one shared fault in the review-template answer path: the emulator hands back guidance URLs on a host it is not reachable on, and it returns ChoiceAnswers in a different order from the lens's choice order.

Cause 1 of 5: GetReviewTemplateAnswer returns a HelpfulResourceUrl on a foreign host.
AWS: Smithy ReviewTemplateAnswer.HelpfulResourceUrl is a URL the service itself serves/redirects for the lens and question. The replay flags the emulator's value host_not_own: the emulator announced an address other than the one it is reached on.
Emulator: HelpfulResourceUrl points at the public AWS documentation host (https://wa.aws.amazon.com/wellarchitected/<version>/TypeII/en/wellarchitected/<question>.helpful-resources.en.html) rather than at the emulator's own endpoint.
Why: a client that follows the URL leaves the emulated environment and either egresses to the internet or fails name resolution, instead of fetching the guidance the emulator serves. Nothing inside the emulated account can resolve a URL the emulator does not own.
Fix: GetReviewTemplateAnswer's response serializer — build guidance URLs from the request's own host/endpoint.
Traces: wellarchitected-review-template-answer-update#task#2.

Cause 2 of 5: UpdateReviewTemplateAnswer returns ChoiceAnswers in the wrong order (and the same foreign-host URLs).
AWS: recorded 200 returns ChoiceAnswers in the lens's declared choice order for the question, so each ChoiceAnswers[i] carries that choice's own ChoiceId/Status/Reason/Notes.
Emulator: entries 1 and 2 are transposed — the choice the request marked NOT_APPLICABLE/OUT_OF_SCOPE appears where the SELECTED choice belongs, and both ImprovementPlanUrl and HelpfulResourceUrl are foreign-host URLs.
Why: a client that reads ChoiceAnswers positionally (or diffs two answers index by index) attributes a status, reason and note to the wrong choice, silently corrupting the review.
Fix: UpdateReviewTemplateAnswer's handler/state — order ChoiceAnswers by the lens's choice order — plus the URL construction from Cause 1.
Traces: wellarchitected-review-template-answer-update#task#3.

Cause 3 of 5: GetReviewTemplateAnswer reads back the same transposed ChoiceAnswers and foreign-host URLs.
AWS/Emulator/Why: as Cause 2, on the read path.
Fix: GetReviewTemplateAnswer's serializer and the stored choice ordering.
Traces: wellarchitected-review-template-answer-update#task#4.

Cause 4 of 5: UpdateReviewTemplateAnswer still returns the transposed ChoiceAnswers and a foreign HelpfulResourceUrl after a second update to the same answer.
Fix: as Cause 2.
Traces: wellarchitected-review-template-answer-update#task#6.

Cause 5 of 5: GetReviewTemplateAnswer reads back the transposed ChoiceAnswers and foreign HelpfulResourceUrl after that second update.
Fix: as Cause 3.
Traces: wellarchitected-review-template-answer-update#task#7.

## Evidence
Cause 1: $.Answer.HelpfulResourceUrl verdict host_not_own — actual 'https://wa.aws.amazon.com/wellarchitected/<version>/TypeII/en/wellarchitected/wellarchitected.cloud-financial-management.helpful-resources.en.html', a host the emulator does not serve.
Causes 2-5: expected $.Answer.ChoiceAnswers[1].ChoiceId '<budget-forecast choice>' with Status 'SELECTED', Reason '' and Notes ''; actual ChoiceAnswers[1] is the partnership choice with Status 'NOT_APPLICABLE', Reason 'OUT_OF_SCOPE' and the request's note — i.e. indices 1 and 2 are swapped. $.Answer.ImprovementPlanUrl / HelpfulResourceUrl flagged host_not_own on the same steps.

## Steps to Reproduce
Replay the wellarchitected wire fixtures and inspect wellarchitected-review-template-answer-update#task#2 (GetReviewTemplateAnswer), #task#3 and #task#6 (UpdateReviewTemplateAnswer marking one choice SELECTED and another NOT_APPLICABLE/OUT_OF_SCOPE), and #task#4 and #task#7 (GetReviewTemplateAnswer read-back). Compare ChoiceAnswers order against the lens's choice order and the host in HelpfulResourceUrl/ImprovementPlanUrl against the emulator's endpoint.
