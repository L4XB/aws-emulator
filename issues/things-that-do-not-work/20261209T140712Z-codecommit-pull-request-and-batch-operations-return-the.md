Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-batch-associate-template-name-required
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-batch-associate-template-name-required codecommit-batch-disassociate-template-name-required codecommit-describe-merge-conflicts-missing-commit codecommit-get-merge-commit-missing-commit codecommit-pull-request-approval-override-and-revoke pull-request-override-state-set-and-revoked codecommit-pull-request-approval-rule-create-evaluate-delete codecommit-pull-request-events-unknown-actor-refused pull-request-approval-rule-content-update-and-stale-hash
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|BatchAssociateApprovalRuleTemplateWithRepositories|2xx->4xx|$.associatedRepositoryNames
Issue-Key: codecommit|BatchAssociateApprovalRuleTemplateWithRepositories|2xx->4xx|$.errors
Issue-Key: codecommit|BatchAssociateApprovalRuleTemplateWithRepositories|2xx->4xx|status
Issue-Key: codecommit|BatchDisassociateApprovalRuleTemplateFromRepositories|2xx->4xx|$.disassociatedRepositoryNames
Issue-Key: codecommit|BatchDisassociateApprovalRuleTemplateFromRepositories|2xx->4xx|$.errors
Issue-Key: codecommit|BatchDisassociateApprovalRuleTemplateFromRepositories|2xx->4xx|status
Issue-Key: codecommit|DescribeMergeConflicts|2xx->4xx|$.baseCommitId
Issue-Key: codecommit|DescribeMergeConflicts|2xx->4xx|$.destinationCommitId
Issue-Key: codecommit|DescribeMergeConflicts|2xx->4xx|$.mergeHunks
Issue-Key: codecommit|DescribeMergeConflicts|2xx->4xx|$.sourceCommitId
Issue-Key: codecommit|DescribeMergeConflicts|2xx->4xx|status
Issue-Key: codecommit|GetMergeCommit|4xx->2xx|$.__type
Issue-Key: codecommit|GetMergeCommit|4xx->2xx|$.message
Issue-Key: codecommit|GetMergeCommit|4xx->2xx|status
Issue-Key: codecommit|OverridePullRequestApprovalRules|2xx->4xx|$
Issue-Key: codecommit|OverridePullRequestApprovalRules|2xx->4xx|status
Issue-Key: codecommit|DeletePullRequestApprovalRule|2xx->2xx|$
Issue-Key: codecommit|DescribePullRequestEvents|4xx->2xx|$.__type
Issue-Key: codecommit|DescribePullRequestEvents|4xx->2xx|$.message
Issue-Key: codecommit|DescribePullRequestEvents|4xx->2xx|status
Issue-Key: codecommit|GetPullRequest|2xx->2xx|$.pullRequest.approvalRules[*].approvalRuleContent
Issue-Key: codecommit|GetPullRequest|2xx->2xx|$.pullRequest.approvalRules[*].ruleContentSha256
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeCommit pull-request and batch operations return the wrong status and response shape (8 causes)

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchAssociateApprovalRuleTemplateWithRepositories

## Description
This bundle carries 8 distinct causes where codecommit answers with the wrong HTTP status, the wrong response shape, or stale state — not merely different wording. All 8 causes must be closed before this issue is submitted.

Cause 1 of 8: BatchAssociateApprovalRuleTemplateWithRepositories must report an unknown repository per item, not fail the whole call.
AWS: Smithy: output BatchAssociateApprovalRuleTemplateWithRepositoriesOutput has associatedRepositoryNames @required and errors @required (BatchAssociateApprovalRuleTemplateWithRepositoriesErrorsList); RepositoryDoesNotExistException is modeled as an operation error but, per the recording, a repository that does not exist is reported inside the errors list rather than as a request-level failure. Recorded response: HTTP 200 with associatedRepositoryNames [] and one errors entry {errorCode "RepositoryDoesNotExistException", repositoryName <the requested name>, errorMessage "No repository with the name <repositoryName> was found. Please specify a valid repository name"} — fixed text around the repository name from the request.
Emulator: HTTP 400 with neither associatedRepositoryNames nor errors in the body.
Why: the whole point of the batch API is partial success; a client batching N repositories gets a hard 400 and no per-item result, so it cannot tell which names associated and which did not.
Fix: the BatchAssociate handler must resolve each repository name independently and accumulate per-item errors into the 200 output instead of raising.
Traces: codecommit-batch-associate-template-name-required#task#3.

Cause 2 of 8: BatchDisassociateApprovalRuleTemplateFromRepositories, same partial-failure contract.
AWS: Smithy: output has disassociatedRepositoryNames @required and errors @required. Recorded response: HTTP 200 with disassociatedRepositoryNames [] and one errors entry with errorCode "RepositoryDoesNotExistException", the requested repositoryName, and the same fixed "No repository with the name <repositoryName> was found. Please specify a valid repository name" text.
Emulator: HTTP 400 with no output members.
Fix: as cause 1, in the BatchDisassociate handler.
Traces: codecommit-batch-disassociate-template-name-required#task#1.

Cause 3 of 8: DescribeMergeConflicts refuses a comparison the recording answers with an empty merge result.
AWS: Smithy: DescribeMergeConflicts output has conflictMetadata/mergeHunks/destinationCommitId/sourceCommitId @required, baseCommitId optional; CommitDoesNotExistException is modeled but is not what the recording shows here. Recorded response: HTTP 200 with mergeHunks [] and sourceCommitId, destinationCommitId and baseCommitId all equal to the resolved commit — i.e. when source and destination resolve to the same commit there are no conflicts to describe.
Emulator: HTTP 400 with none of those output members.
Why: a client that enumerates conflicts before merging sees a request-level failure instead of "no conflicts", so it aborts a merge that AWS would allow.
Fix: DescribeMergeConflicts' commit resolution / conflict computation must return the empty-conflict 200 for this case rather than refusing.
Traces: codecommit-describe-merge-conflicts-missing-commit#task#5.

Cause 4 of 8: GetMergeCommit answers 200 where the recording refuses the lookup.
AWS: Smithy: GetMergeCommit errors include CommitDoesNotExistException (client, httpError 400); all four output members (sourceCommitId/destinationCommitId/baseCommitId/mergedCommitId) are optional. Recorded response for a merge that was never made with the given parameters: HTTP 400, __type CommitDoesNotExistException, message "No merge commit was found that matches the input parameters. Either the merge was made by fast-forward, which does not create a merge commit, or one of the parameters does not match the merge information. Verify that the source and destination are correct, and that the conflict resolution strategy and detail level match those used in the merge, and then try again." (entirely fixed text).
Emulator: HTTP 200 with no __type and no message.
Why: the caller cannot distinguish "no such merge commit" from a successful lookup, so code that branches on the typed exception treats a nonexistent merge as found.
Fix: the GetMergeCommit handler's lookup must raise CommitDoesNotExistException with that message when no merge commit matches the parameters.
Traces: codecommit-get-merge-commit-missing-commit#task#5.

Cause 5 of 8: OverridePullRequestApprovalRules cannot re-override after a REVOKE — stale override state.
AWS: Smithy: OverridePullRequestApprovalRules input overrideStatus @required (OverrideStatus enum), output is empty (Unit); OverrideAlreadySetException (client, 400) exists for overriding while an override is already in effect. Recorded response: after an OVERRIDE followed by a REVOKE, a further OVERRIDE succeeds with HTTP 200 and an empty body {}.
Emulator: HTTP 400 with __type OverrideAlreadySetException and message "The pull request has already had its approval rules set to override." — it still believes the earlier override is in effect.
Why: REVOKE is not clearing the recorded override, so an approval-override workflow is permanently wedged after one revoke; a client gets a typed exception on a legal call.
Fix: the pull-request approval-override state (the handler and the state it mutates) must clear the override flag on REVOKE before the already-set check runs.
Traces: codecommit-pull-request-approval-override-and-revoke#task#12 (cluster also covers pull-request-override-state-set-and-revoked#task#11).

Cause 6 of 8: DeletePullRequestApprovalRule serializes an empty approvalRuleId instead of omitting it.
AWS: Smithy: DeletePullRequestApprovalRuleOutput.approvalRuleId is @required. Recorded response for this step: HTTP 200 with an empty body {} — no approvalRuleId member. Hypothesis: AWS omits the member when there was no rule to delete, making the call idempotent.
Emulator: HTTP 200 with {"approvalRuleId": ""}.
Why: a client reads approvalRuleId as the id of the deleted rule; an empty string is a value that never identifies a rule, and shape-strict consumers see a member AWS did not send.
Fix: the DeletePullRequestApprovalRule serializer must omit approvalRuleId rather than emit a placeholder empty string.
Traces: codecommit-pull-request-approval-rule-create-evaluate-delete#task#14.

Cause 7 of 8: DescribePullRequestEvents accepts an actorArn that does not exist.
AWS: Smithy: DescribePullRequestEvents.actorArn targets Arn; errors include ActorDoesNotExistException (client, 400). Recorded response: HTTP 400, __type ActorDoesNotExistException, message "The pull request events could not be filtered because the specified user identity does not exist. Specified identity: <actorArn>. Verify that you provided a valid Amazon Resource Name (ARN) for this user, and then try again." — fixed text with the request's actorArn after "Specified identity: ".
Emulator: HTTP 200 with no __type and no message, i.e. it filters by an unknown identity and returns a result set.
Why: a typo in actorArn silently yields an empty/unfiltered event list instead of the typed refusal AWS gives, so clients validate nothing.
Fix: DescribePullRequestEvents must resolve actorArn against known identities and raise ActorDoesNotExistException when it is unknown.
Traces: codecommit-pull-request-events-unknown-actor-refused#task#7.

Cause 8 of 8: GetPullRequest serves the pre-update approval-rule content and hash after UpdatePullRequestApprovalRuleContent.
AWS: Smithy: UpdatePullRequestApprovalRuleContent takes newRuleContent @required plus optional existingRuleContentSha256 and returns the updated ApprovalRule; GetPullRequest returns pullRequest @required, whose approvalRules carry approvalRuleContent and ruleContentSha256. Recorded response: after the rule content is updated to require two approvals, GetPullRequest reports that new content and the SHA-256 of that new content.
Emulator: HTTP 200 but approvalRules[0].approvalRuleContent is still the original one-approval document and ruleContentSha256 is still the original digest.
Why: the update does not reach the pull request's stored approval rule, so approval evaluation and optimistic-concurrency checks (which hash the content a client just read) operate on stale content.
Fix: UpdatePullRequestApprovalRuleContent must persist the new content and recompute ruleContentSha256 on the pull-request approval-rule state that GetPullRequest reads.
Traces: pull-request-approval-rule-content-update-and-stale-hash#task#9.
Related open issue (does NOT cover this): "Implement codecommit UpdatePullRequestApprovalRuleContent: unimplemented scaffold stub" (20261029T180833Z-codecommit-updatepullrequestapprovalrulecontent-stub.md) — in this replay the update step itself was not reported as blocked; the divergence filed here is the stale read on GetPullRequest and carries its own replay key.

## Evidence
Replay of simparity-wire-aws-v1 (emulator up, 844 steps, 44 mismatched):
- codecommit-batch-associate-template-name-required#task#3 (BatchAssociateApprovalRuleTemplateWithRepositories) status expected 200, got 400; $.associatedRepositoryNames missing (expected []); $.errors missing (expected one entry errorCode 'RepositoryDoesNotExistException', errorMessage 'No repository with the name <repositoryName> was found. Please specify a valid repository name')
- codecommit-batch-disassociate-template-name-required#task#1 (BatchDisassociateApprovalRuleTemplateFromRepositories) status expected 200, got 400; $.disassociatedRepositoryNames missing (expected []); $.errors missing (same per-item RepositoryDoesNotExistException entry)
- codecommit-describe-merge-conflicts-missing-commit#task#5 (DescribeMergeConflicts) status expected 200, got 400; $.mergeHunks missing (expected []); $.sourceCommitId/$.destinationCommitId/$.baseCommitId missing (expected the same resolved commit id)
- codecommit-get-merge-commit-missing-commit#task#5 (GetMergeCommit) status expected 400, got 200; $.__type missing (expected 'CommitDoesNotExistException'); $.message missing (expected 'No merge commit was found that matches the input parameters. ...')
- codecommit-pull-request-approval-override-and-revoke#task#12 (OverridePullRequestApprovalRules) status expected 200, got 400; body expected {}, got {'__type': 'OverrideAlreadySetException', 'message': 'The pull request has already had its approval rules set to override.'} (also pull-request-override-state-set-and-revoked#task#11)
- codecommit-pull-request-approval-rule-create-evaluate-delete#task#14 (DeletePullRequestApprovalRule) 200->200, body expected {}, got {'approvalRuleId': ''}
- codecommit-pull-request-events-unknown-actor-refused#task#7 (DescribePullRequestEvents) status expected 400, got 200; $.__type missing (expected 'ActorDoesNotExistException'); $.message missing (expected 'The pull request events could not be filtered because the specified user identity does not exist. Specified identity: <actorArn>. ...')
- pull-request-approval-rule-content-update-and-stale-hash#task#9 (GetPullRequest) 200->200, $.pullRequest.approvalRules[0].approvalRuleContent expected '{"Version":"2018-11-08","Statements":[{"Type":"Approvers","NumberOfApprovalsNeeded":2}]}', got the pre-update document with NumberOfApprovalsNeeded 1; ruleContentSha256 correspondingly stale
Smithy model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json (batch outputs' required associatedRepositoryNames/disassociatedRepositoryNames + errors lists; DescribeMergeConflicts required mergeHunks/commit ids; GetMergeCommit CommitDoesNotExistException 400; OverridePullRequestApprovalRules Unit output + OverrideAlreadySetException; DeletePullRequestApprovalRuleOutput.approvalRuleId; DescribePullRequestEvents ActorDoesNotExistException; UpdatePullRequestApprovalRuleContent/GetPullRequest approvalRules).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Representative: fixture codecommit-batch-associate-template-name-required, step task#3 — call BatchAssociateApprovalRuleTemplateWithRepositories with a repository name that does not exist and observe 400 instead of 200 with a per-item errors entry.
3. Replay each fixture#step in trace_ids for the other seven causes: the BatchDisassociate equivalent; DescribeMergeConflicts where source and destination resolve to the same commit (expect 200, empty mergeHunks); GetMergeCommit for a merge that was never made (expect 400 CommitDoesNotExistException); OverridePullRequestApprovalRules OVERRIDE -> REVOKE -> OVERRIDE (expect 200 {}); DeletePullRequestApprovalRule (expect {} with no approvalRuleId); DescribePullRequestEvents with an actorArn that does not exist (expect 400 ActorDoesNotExistException); and UpdatePullRequestApprovalRuleContent followed by GetPullRequest (expect the new content and its SHA-256).
