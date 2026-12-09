Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-blob-differences-after-blob-required
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-blob-differences-after-blob-required codecommit-compared-commit-comment-listing-for-absent-commit codecommit-deleted-comment-reactions-refused codecommit-get-differences-empty-commit-specifier codecommit-merge-options-commit-required codecommit-pull-request-squash-merge-onto-moved-destination codecommit-pull-request-three-way-merge-onto-moved-destination repository-trigger-test-reports-reachable-and-unreachable-targets
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetBlobDifferences|4xx->4xx|$.message
Issue-Key: codecommit|GetCommentsForComparedCommit|4xx->4xx|$.message
Issue-Key: codecommit|GetCommentReactions|4xx->4xx|$.message
Issue-Key: codecommit|PutCommentReaction|4xx->4xx|$.message
Issue-Key: codecommit|GetDifferences|4xx->4xx|$.__type
Issue-Key: codecommit|GetDifferences|4xx->4xx|$.message
Issue-Key: codecommit|GetMergeOptions|4xx->4xx|$.message
Issue-Key: codecommit|GetMergeOptions|4xx->4xx|$.__type
Issue-Key: codecommit|MergePullRequestBySquash|4xx->4xx|$.message
Issue-Key: codecommit|MergePullRequestByThreeWay|4xx->4xx|$.message
Issue-Key: codecommit|TestRepositoryTriggers|2xx->2xx|$.failedExecutions[*].failureMessage
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeCommit commit, comment and conflict validation errors diverge in message text and error code (10 causes)

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlobDifferences

## Description
This bundle carries 10 distinct causes in codecommit's commit/comment/conflict refusal paths: the emulator serves the right HTTP status but the wrong error payload — a missing message, invented message wording, an extra message where AWS serves none, or the wrong __type. All 10 causes must be closed before this issue is submitted.

Cause 1 of 10: GetBlobDifferences with afterBlobId absent — no message member at all.
AWS: Smithy: GetBlobDifferences.afterBlobId @required; modeled error BlobIdRequiredException (client, httpError 400). Recorded response: HTTP 400 with message "afterBlobId is required." — fixed text apart from the member name, which is the missing required member from the request.
Emulator: HTTP 400 but $.message is absent from the body entirely.
Why: SDKs surface the service message to the caller; with no message the client reports an empty-reason 400 and nothing tells the caller which blob id was missing.
Fix: the error serializer / validation for GetBlobDifferences must populate message for BlobIdRequiredException.
Traces: codecommit-blob-differences-after-blob-required#task#5.

Cause 2 of 10: GetCommentsForComparedCommit against a commit id that does not exist.
AWS: Smithy: GetCommentsForComparedCommit.afterCommitId @required; modeled error CommitDoesNotExistException (client, 400). Recorded response: HTTP 400 with message "The initial commit <commitId> does not exist" — fixed text "The initial commit " / " does not exist" around the commit id taken from the request.
Emulator: HTTP 400 with "Could not find commit <commitId>".
Fix: the CommitDoesNotExistException message template used by GetCommentsForComparedCommit's commit resolution.
Traces: codecommit-compared-commit-comment-listing-for-absent-commit#task#5.

Cause 3 of 10: GetCommentReactions on a comment that has been deleted.
AWS: Smithy: GetCommentReactions errors include CommentDeletedException (client, 400). Recorded response: HTTP 400 with message "The content for the comment ID has been deleted. Comment ID: <commentId>." — fixed text with the comment id from the request interpolated after "Comment ID: ".
Emulator: HTTP 400 with "The specified comment has already been marked as deleted.  Verify that you specified a valid comment ID, and then try again." — different wording and it never names the comment id.
Fix: the CommentDeletedException message template in the comment-state check.
Traces: codecommit-deleted-comment-reactions-refused#task#9.

Cause 4 of 10: PutCommentReaction on a comment that has been deleted.
AWS: Smithy: PutCommentReaction errors include CommentDeletedException (client, 400); recorded message is the same template as cause 3, with the request's comment id.
Emulator: the same "already been marked as deleted" wording as cause 3.
Fix: as cause 3, verified through PutCommentReaction.
Traces: codecommit-deleted-comment-reactions-refused#task#10.

Cause 5 of 10: GetDifferences with an EMPTY commit specifier — wrong __type.
AWS: Smithy: GetDifferences.afterCommitSpecifier @required; errors include both CommitRequiredException and InvalidCommitException (client, 400). Recorded response for a present-but-empty specifier: HTTP 400, __type InvalidCommitException, message "Commit Specifier cannot be empty" (fixed text).
Emulator: HTTP 400, __type CommitRequiredException, message "a commit was not specified".
Why: an SDK maps __type to a typed exception, so a client catching InvalidCommitException sees an unexpected CommitRequiredException, and the emulator conflates "omitted" with "present but empty".
Fix: commit-specifier validation must branch on absent vs blank and select InvalidCommitException with the empty-specifier message.
Traces: codecommit-get-differences-empty-commit-specifier#task#4.

Cause 6 of 10: GetMergeOptions with a commit specifier omitted — message present where AWS serves none.
AWS: Smithy: GetMergeOptions.sourceCommitSpecifier/destinationCommitSpecifier @required; error CommitRequiredException (client, 400). Recorded response: HTTP 400 with NO message member in the body.
Emulator: HTTP 400 with an added message "A commit was not specified."
Why: clients that key on the presence of message, and strict response-shape comparisons, see a member AWS does not send for this refusal.
Fix: the GetMergeOptions refusal path / error serializer must not synthesize a message for this error.
Traces: codecommit-merge-options-commit-required#task#6 (cluster also covers #task#7).

Cause 7 of 10: GetMergeOptions with an EMPTY commit specifier — wrong __type.
AWS: Smithy: GetMergeOptions errors include InvalidCommitException and CommitRequiredException (client, 400). Recorded response: HTTP 400, __type InvalidCommitException, message "Commit Specifier cannot be empty".
Emulator: HTTP 400, __type CommitRequiredException, message "a commit was not specified".
Fix: as cause 5, in GetMergeOptions' specifier validation.
Traces: codecommit-merge-options-commit-required#task#8.

Cause 8 of 10: MergePullRequestBySquash with an unsupported conflictDetailLevel.
AWS: Smithy: MergePullRequestBySquash.conflictDetailLevel targets ConflictDetailLevelTypeEnum; error InvalidConflictDetailLevelException (client, 400). Recorded response: HTTP 400 with message "The conflict detail level parameter is not valid. The supported values are: FILE_LEVEL, LINE_LEVEL. Provide a valid value for the conflict detail level parameter, and then try again." — fixed text that enumerates the enum's accepted values.
Emulator: HTTP 400 with "The specified conflict detail level is not valid.", which omits the accepted values.
Fix: the InvalidConflictDetailLevelException message template in the merge handlers' enum validation.
Traces: codecommit-pull-request-squash-merge-onto-moved-destination#task#9.

Cause 9 of 10: MergePullRequestByThreeWay with an unsupported conflictDetailLevel.
AWS: as cause 8 (InvalidConflictDetailLevelException, client, 400, same recorded fixed text listing FILE_LEVEL, LINE_LEVEL).
Emulator: the same truncated "The specified conflict detail level is not valid."
Fix: as cause 8, verified through MergePullRequestByThreeWay.
Traces: codecommit-pull-request-three-way-merge-onto-moved-destination#task#9.

Cause 10 of 10: TestRepositoryTriggers failureMessage for a trigger destination that does not exist.
AWS: Smithy: TestRepositoryTriggers output failedExecutions targets RepositoryTriggerExecutionFailureList, whose entries carry trigger and failureMessage; this is a 200 response, not an error. Recorded response: HTTP 200 with failedExecutions[0].failureMessage "The destination does not exist." — fixed text, with no ARN or downstream detail.
Emulator: HTTP 200 but failureMessage "Unable to send the notification to <topicArn>: NotFound: Topic does not exist", i.e. it leaks its internal SNS publish error (and an environment-specific ARN) instead of AWS's fixed sentence.
Why: callers that classify trigger-test results on failureMessage never match, and the emulator's text varies with its own backend rather than being a stable requirement.
Fix: the TestRepositoryTriggers handler must map an unresolvable destination to the fixed failureMessage instead of propagating the publish error.
Traces: repository-trigger-test-reports-reachable-and-unreachable-targets#task#4.

Related open issue (does NOT cover these): 20261022T213415Z-codecommit-putcommentreaction-is-a-501-stub-cmk-disablement.md reports PutCommentReaction as a 501 stub and two other message templates; here PutCommentReaction answers 400 and the divergence is the CommentDeletedException text, which that issue does not carry a replay key for.

## Evidence
Replay of simparity-wire-aws-v1 (emulator up, 844 steps, 44 mismatched):
- codecommit-blob-differences-after-blob-required#task#5 (GetBlobDifferences) 400->400, $.message: missing (expected 'afterBlobId is required.', got None)
- codecommit-compared-commit-comment-listing-for-absent-commit#task#5 (GetCommentsForComparedCommit) 400->400, $.message: expected 'The initial commit a1b2c3d4e5f60718293a4b5c6d7e8f9012345678 does not exist', got 'Could not find commit a1b2c3d4e5f60718293a4b5c6d7e8f9012345678'
- codecommit-deleted-comment-reactions-refused#task#9 (GetCommentReactions) 400->400, $.message: expected 'The content for the comment ID has been deleted. Comment ID: <commentId>.', got 'The specified comment has already been marked as deleted.  Verify that you specified a valid comment ID, and then try again.'
- codecommit-deleted-comment-reactions-refused#task#10 (PutCommentReaction) 400->400, identical $.message divergence
- codecommit-get-differences-empty-commit-specifier#task#4 (GetDifferences) 400->400, $.__type: expected 'InvalidCommitException', got 'CommitRequiredException'; $.message: expected 'Commit Specifier cannot be empty', got 'a commit was not specified'
- codecommit-merge-options-commit-required#task#6,#task#7 (GetMergeOptions) 400->400, $.message: unexpected_present (expected None, got 'A commit was not specified.')
- codecommit-merge-options-commit-required#task#8 (GetMergeOptions) 400->400, $.__type: expected 'InvalidCommitException', got 'CommitRequiredException'; $.message: expected 'Commit Specifier cannot be empty', got 'a commit was not specified'
- codecommit-pull-request-squash-merge-onto-moved-destination#task#9 (MergePullRequestBySquash) 400->400, $.message: expected 'The conflict detail level parameter is not valid. The supported values are: FILE_LEVEL, LINE_LEVEL. Provide a valid value for the conflict detail level parameter, and then try again.', got 'The specified conflict detail level is not valid.'
- codecommit-pull-request-three-way-merge-onto-moved-destination#task#9 (MergePullRequestByThreeWay) 400->400, identical $.message divergence
- repository-trigger-test-reports-reachable-and-unreachable-targets#task#4 (TestRepositoryTriggers) 200->200, $.failedExecutions[0].failureMessage: expected 'The destination does not exist.', got 'Unable to send the notification to <snsTopicArn>: NotFound: Topic does not exist'
Smithy model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json (BlobIdRequiredException, CommitDoesNotExistException, CommentDeletedException, CommitRequiredException + InvalidCommitException, InvalidConflictDetailLevelException — all client, httpError 400; TestRepositoryTriggers failedExecutions/failureMessage on the 200 path).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Representative: fixture codecommit-blob-differences-after-blob-required, step task#5 — call GetBlobDifferences without afterBlobId and observe the 400 body has no message member.
3. Replay each fixture#step in trace_ids for the other nine causes: GetCommentsForComparedCommit with an absent commit; GetCommentReactions and PutCommentReaction on a deleted comment; GetDifferences and GetMergeOptions with an empty commit specifier (expect __type InvalidCommitException); GetMergeOptions with the specifier omitted (expect no message member); MergePullRequestBySquash and MergePullRequestByThreeWay with an invalid conflictDetailLevel; and TestRepositoryTriggers against a destination ARN that does not exist.
