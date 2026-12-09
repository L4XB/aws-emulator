Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-lens-review-upgrade-to-new-version
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-lens-review-upgrade-to-new-version wellarchitected-review-template-lens-upgrade-and-shares wellarchitected-custom-lens-version-difference-listing wellarchitected-lens-review-improvements-by-risk wellarchitected-review-template-answers-listing
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpgradeLensReview|2xx->4xx|$
Issue-Key: wellarchitected|UpgradeLensReview|2xx->4xx|status
Issue-Key: wellarchitected|ListMilestones|2xx->2xx|$.MilestoneSummaries[*]
Issue-Key: wellarchitected|ListMilestones|2xx->2xx|$.MilestoneSummaries[*].WorkloadSummary.Lenses[*]
Issue-Key: wellarchitected|GetReviewTemplate|2xx->2xx|$.ReviewTemplate.Lenses[*]
Issue-Key: wellarchitected|GetLensVersionDifference|2xx->2xx|$.VersionDifferences.PillarDifferences[*].PillarName
Issue-Key: wellarchitected|ListLensReviewImprovements|2xx->2xx|$.ImprovementSummaries[*]
Issue-Key: wellarchitected|ListReviewTemplateAnswers|2xx->2xx|$.AnswerSummaries[*]
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# Lens review upgrade, milestones and lens listings diverge from AWS

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpgradeLensReview

## Description
Six causes in the lens-review/milestone subsystem: a spurious conflict on upgrade, lens lists that omit the AWS-official lens, a pillar identifier carrying a display name, and two listings returned in the wrong order.

Cause 1 of 6: UpgradeLensReview rejects a distinct milestone name as a conflict.
AWS: Smithy UpgradeLensReview (PUT /workloads/{WorkloadId}/lensReviews/{LensAlias}/upgrade) takes a required MilestoneName and has an empty output; ConflictException (409) is modeled for a milestone name that already exists. The recorded response for an upgrade whose MilestoneName is not already in use is 200 with an empty body.
Emulator: 409 ConflictException with Message "[Conflict] Milestone with name <name> already exists under workload <workload id>. Capitalization and whitespace are ignored in milestone names." — and the name it reports is the earlier milestone's name, not the distinct name the request sent, so its uniqueness check compares the wrong value (a prefix/normalisation bug: the requested name extends the existing one).
Why: a client cannot upgrade a lens review a second time; the upgrade workflow dead-ends on a conflict AWS does not raise.
Fix: UpgradeLensReview's handler — the milestone-name uniqueness check (compare the full normalised name, not a prefix).
Traces: wellarchitected-lens-review-upgrade-to-new-version#task#10.

Cause 2 of 6: ListMilestones' embedded WorkloadSummary.Lenses omits the AWS-official lens, and the listing carries a milestone the recorded call does not.
AWS: recorded 200 returns WorkloadSummary.Lenses containing both the custom lens ARN and the AWS-official lens alias "wellarchitected", and exactly the milestones the workload has at that point.
Emulator: Lenses holds only the custom lens ARN (the "wellarchitected" entry is missing) and an extra milestone summary is returned.
Why: a client enumerating the lenses of a milestone's workload never sees the AWS-official lens, so it cannot read that lens review; the extra milestone shifts every index in the list.
Fix: ListMilestones' handler/state — the workload's lens list and the milestone set it snapshots.
Traces: wellarchitected-lens-review-upgrade-to-new-version#task#12.

Cause 3 of 6: GetReviewTemplate's Lenses omits the AWS-official lens.
AWS: recorded 200 returns ReviewTemplate.Lenses containing the custom lens ARN and the alias "wellarchitected".
Emulator: only the custom lens; the "wellarchitected" entry is missing.
Why: as Cause 2, for review templates — the client cannot discover the official lens review bound to the template.
Fix: GetReviewTemplate's handler/state.
Traces: wellarchitected-review-template-lens-upgrade-and-shares#task#7.

Cause 4 of 6: GetLensVersionDifference puts a display name in PillarName where AWS puts the pillar identifier.
AWS: Smithy PillarDifference carries both PillarId and PillarName; the recorded response's VersionDifferences.PillarDifferences[0].PillarName is the pillar's id as declared in the custom lens (the same token used as PillarId elsewhere).
Emulator: the pillar's human title.
Why: a client correlating a pillar difference with the lens's pillars by this value finds no match.
Fix: GetLensVersionDifference's serializer — emit the lens's pillar identifier for PillarName.
Traces: wellarchitected-custom-lens-version-difference-listing#task#6.

Cause 5 of 6: ListLensReviewImprovements returns improvement summaries in the wrong order.
AWS: recorded 200 orders ImprovementSummaries by the lens's pillar/question order (the monitoring pillar's alarm question first, then the recovery pillar's backup and restore questions).
Emulator: the recovery-pillar questions come first and the monitoring question last.
Why: a client that pages these summaries, or reads "the highest-risk improvement" positionally, gets a different improvement than AWS returns, and pagination across pages is unstable.
Fix: ListLensReviewImprovements' handler — order by the lens's pillar and question order.
Traces: wellarchitected-lens-review-improvements-by-risk#task#7.

Cause 6 of 6: ListReviewTemplateAnswers returns answer summaries in the wrong order.
AWS: recorded 200 orders AnswerSummaries by the lens's pillar/question order (alarm_coverage before backup_scope before restore_drill).
Emulator: the recovery-pillar answers come first; it also omits Choices[].Description (filed with the empty-member issue).
Why/Fix: as Cause 5, in ListReviewTemplateAnswers' handler.
Traces: wellarchitected-review-template-answers-listing#task#4.

## Evidence
Cause 1: expected status 200 with body {}; actual status 409 with {__type: 'ConflictException', Message: '[Conflict] Milestone with name <existing name> already exists under workload <workload id>. Capitalization and whitespace are ignored in milestone names.', ResourceType: 'MILESTONE'} while the request's MilestoneName differed from that name.
Cause 2: expected $.MilestoneSummaries[0].WorkloadSummary.Lenses[1] 'wellarchitected'; actual missing, plus an extra $.MilestoneSummaries[1].
Cause 3: expected $.ReviewTemplate.Lenses[1] 'wellarchitected'; actual missing.
Cause 4: expected $.VersionDifferences.PillarDifferences[0].PillarName 'recovery' (the lens's pillar id); actual 'Recovery readiness' (its title).
Cause 5: expected $.ImprovementSummaries[0].QuestionId 'alarm_coverage' then 'backup_scope' then 'restore_drill'; actual 'backup_scope', 'restore_drill', 'alarm_coverage'.
Cause 6: expected $.AnswerSummaries[0].QuestionId 'alarm_coverage' first; actual 'backup_scope' first.

## Steps to Reproduce
Replay the wellarchitected wire fixtures and inspect: wellarchitected-lens-review-upgrade-to-new-version#task#10 (UpgradeLensReview with a MilestoneName that extends an existing milestone's name) and #task#12 (ListMilestones); wellarchitected-review-template-lens-upgrade-and-shares#task#7 (GetReviewTemplate); wellarchitected-custom-lens-version-difference-listing#task#6 (GetLensVersionDifference); wellarchitected-lens-review-improvements-by-risk#task#7 (ListLensReviewImprovements); wellarchitected-review-template-answers-listing#task#4 (ListReviewTemplateAnswers).
