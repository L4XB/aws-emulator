Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.create-commit-delete-and-move-of-one-path-rejected codecommit.kept-empty-folder-placeholder-cannot-be-moved-rejected codecommit.create-commit-source-file-move-and-copy-report-their-paths-and-blob-ids codecommit.fast-forward-merge-with-stale-source-tip-rejected codecommit.pull-request-comment-naming-another-repository-rejected codecommit.pull-request-events-unlisted-type-filter-rejected codecommit.delete-file-branch-is-tag-name-rejected codecommit.squash-merge-target-branch-over-256-characters-rejected codecommit.unsupported-reaction-rejected-and-glyph-forms-replace codecommit.batch-get-repositories-over-25-names-rejected
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.create-commit-delete-and-move-of-one-path-rejected|run#10|AssertionError|assert refused == ("SamePathRequestException", _SAME_PATH.format(path="draft.md")), (
Issue-Key: codecommit.kept-empty-folder-placeholder-cannot-be-moved-rejected|run#16|AssertionError|assert refused == ("RestrictedSourceFileException", _RESTRICTED), (
Issue-Key: codecommit.create-commit-source-file-move-and-copy-report-their-paths-and-blob-ids|run#26|AssertionError|assert folder == ("FolderDoesNotExistException", "Could not find path docs"), (
Issue-Key: codecommit.fast-forward-merge-with-stale-source-tip-rejected|run#13|AssertionError|assert (code, message) == ("TipOfSourceReferenceIsDifferentException", ""), (
Issue-Key: codecommit.pull-request-comment-naming-another-repository-rejected|run#11|AssertionError|assert got == ("RepositoryNotAssociatedWithPullRequestException", ""), (
Issue-Key: codecommit.pull-request-events-unlisted-type-filter-rejected|run#14|AssertionError|assert msg == "", f"event type {bad!r} was refused with message {msg!r}, expected none"
Issue-Key: codecommit.delete-file-branch-is-tag-name-rejected|run#23|AssertionError|assert code == "BranchDoesNotExistException", (
Issue-Key: codecommit.squash-merge-target-branch-over-256-characters-rejected|run#16|AssertionError|assert got == want, f"a 257-character targetBranch answered {got!r}, expected {want!r}"
Issue-Key: codecommit.unsupported-reaction-rejected-and-glyph-forms-replace|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codecommit.batch-get-repositories-over-25-names-rejected|run#13|AssertionError|assert errors == want_errors, (
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# CodeCommit: 10 refusal-class defects — wrong error type, a message where AWS sends none, an unsupported value accepted, and BatchGetRepositories' errors member never populated

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCommit

## Description
TEN net-new root causes on CodeCommit's refusal classification and refusal payloads. A fixer must close ALL TEN before submitting.

=== Cause 1 of 10: CreateCommit that both deletes and moves one path — SamePathRequestException message ===
AWS: CreateCommit models SamePathRequestException (client, httpError 400). Recorded behavior: a commit that names the same path in deleteFiles and as a putFiles sourceFile is refused with the message 'Cannot delete the file at the specified path because there are one or more conflicting file change requests for that file. Either resolve the conflicts locally, or remove the duplicate requests for the path, and then try again.. Path: <filePath>' — fixed text (including the doubled full stop before ' Path:') plus <filePath> from the request.
Emulator: the correct code with 'the commit cannot be created because more than one change was requested for the path <filePath>' — a lower-case sentence of its own.
Why: clients that match AWS's sentence, or split the conflicting path off the ' Path: ' suffix, fail on this refusal.
Fix: the duplicate-path detection in the CreateCommit handler's validation (message template only; the refusal itself and the unchanged branch head are correct).
Traces: codecommit.create-commit-delete-and-move-of-one-path-rejected.

=== Cause 2 of 10: moving a kept-empty-folder placeholder — RestrictedSourceFileException message ===
AWS: CreateCommit models RestrictedSourceFileException (client, 400). Recorded behavior: moving the .gitkeep placeholder that keepEmptyFolders leaves behind is refused with 'The source file is a .gitkeep file, which cannot be copied or moved. Either specify empty content for the destination file, or move the .gitkeep file locally and push the change using a Git client.' (entirely fixed text).
Emulator: 'the commit cannot copy or move the .gitkeep file at <path>'.
Why: AWS's message states the two workarounds; the emulator's states none, and sentence-matching clients diverge.
Fix: the restricted-source-file refusal in the CreateCommit handler's validation.
Traces: codecommit.kept-empty-folder-placeholder-cannot-be-moved-rejected.

=== Cause 3 of 10: GetFolder for a folder a move emptied — FolderDoesNotExistException message ===
AWS: FolderDoesNotExistException (client, 400). Recorded behavior: reading a folder that no longer exists in a commit is refused with 'Could not find path <folderPath>' — fixed text 'Could not find path ' plus the requested path.
Emulator: 'the folder <folderPath> does not exist in the commit <commitId>'.
Why: the wording differs and the emulator leaks a per-call commit id into a message AWS keeps path-only, so clients normalising or matching this message diverge.
Fix: the FolderDoesNotExistException message template in the GetFolder handler.
Traces: codecommit.create-commit-source-file-move-and-copy-report-their-paths-and-blob-ids (the move/copy path and blob-id assertions before it passed).

=== Cause 4 of 10: MergePullRequestByFastForward with a superseded sourceCommitId carries a message AWS leaves empty ===
AWS: TipOfSourceReferenceIsDifferentException (client, 400). Recorded behavior: the refusal carries the error type with NO message content — recorded behavior only; the model permits a `message` member but AWS does not populate it on this refusal.
Emulator: the correct code plus 'The tip of the source branch in the destination repository does not match the tip of the source branch specified in your request. The pull request might have been updated. Make sure that you have the latest changes.'
Why: the error body carries a member AWS does not send, so error-payload comparisons and message-driven reporting disagree with AWS on exactly the concurrent-update path this refusal exists for.
Fix: the stale-tip refusal in the MergePullRequestByFastForward handler — raise the bare error type without synthesising a message.
Traces: codecommit.fast-forward-merge-with-stale-source-tip-rejected.

=== Cause 5 of 10: PostCommentForPullRequest naming an untargeted repository carries a message AWS leaves empty ===
AWS: RepositoryNotAssociatedWithPullRequestException (client, 400). Recorded behavior: the refusal carries the error type and no message content (recorded behavior only).
Emulator: the correct code plus 'The repository does not contain any pull requests with that pull request ID. Use GetPullRequest to verify the correct repository name for the pull request ID.'
Why: same as cause 4 — a `message` member AWS never sends.
Fix: the repository/pull-request association check in the PostCommentForPullRequest handler.
Traces: codecommit.pull-request-comment-naming-another-repository-rejected (the refusal left no stored comment, which is correct).

=== Cause 6 of 10: DescribePullRequestEvents with an off-enum event type carries a message AWS leaves empty ===
AWS: Smithy PullRequestEventType enumerates PULL_REQUEST_CREATED, PULL_REQUEST_STATUS_CHANGED, PULL_REQUEST_SOURCE_REFERENCE_UPDATED, PULL_REQUEST_MERGE_STATE_CHANGED, PULL_REQUEST_APPROVAL_RULE_CREATED/UPDATED/DELETED/OVERRIDDEN, PULL_REQUEST_APPROVAL_STATE_CHANGED — 'PULL_REQUEST_REOPENED' and lower-case variants are outside it; InvalidPullRequestEventTypeException (client, httpError 400). Recorded behavior: HTTP 400 with the error type and no message content.
Emulator: HTTP 400 and the right code, but with the message 'The pull request event type is not valid.'
Why: same as cause 4 — an extra member on the refusal body.
Fix: the pullRequestEventType validation in the DescribePullRequestEvents handler.
Traces: codecommit.pull-request-events-unlisted-type-filter-rejected.

=== Cause 7 of 10: DeleteFile whose branchName names only a git tag is classified BranchNameIsTagNameException instead of BranchDoesNotExistException ===
AWS: DeleteFile resolves branchName against refs/heads only. Recorded behavior: a branchName that exists solely as a tag is refused with BranchDoesNotExistException — the ref simply is not a branch; BranchNameIsTagNameException is reserved for the operations that take a ref which may be a tag.
Emulator: BranchNameIsTagNameException, i.e. it resolves branchName across refs/tags as well and then rejects it for being a tag.
Why: the two codes drive different client logic (create the branch vs supply a different ref), and a caller branching on the error code takes the wrong path.
Fix: branch resolution in the DeleteFile handler — look the name up under refs/heads only and raise BranchDoesNotExistException when it is absent there.
Traces: codecommit.delete-file-branch-is-tag-name-rejected.

=== Cause 8 of 10: MergeBranchesBySquash with a 257-character targetBranch answers a generic ValidationException instead of InvalidBranchNameException ===
AWS: Smithy MergeBranchesBySquash.targetBranch targets BranchName @length 1..256 and the operation models InvalidBranchNameException (client, httpError 400). Recorded behavior: a 257-character targetBranch is refused with InvalidBranchNameException and the message 'Branch name cannot exceed 100 characters.' — CodeCommit enforces its branch-name rule in the handler and never returns a constraint-validation error for this input.
Emulator: ValidationException with "1 validation error detected: Value '<the 257-character value>' at 'targetBranch' failed to satisfy constraint: Member must have length less than or equal to 256" — a generic Smithy constraint report, a different error code and a different limit.
Why: a client catching InvalidBranchNameException (a modeled error of the operation) does not catch ValidationException at all, so the refusal surfaces as an unexpected error; it also echoes the whole rejected branch name back, which AWS does not.
Fix: targetBranch validation in the MergeBranchesBySquash handler must raise the modeled InvalidBranchNameException with AWS's sentence before any generic constraint check reports.
Traces: codecommit.squash-merge-target-branch-over-256-characters-rejected.

=== Cause 9 of 10: PutCommentReaction accepts a reaction value outside the supported set ===
AWS: Smithy PutCommentReaction models InvalidReactionValueException (client, httpError 400); reactionValue is an unconstrained string whose accepted values are the supported emoji short codes and glyphs. Recorded behavior: an unsupported short code such as ':rocket:' is refused with InvalidReactionValueException and the message 'Unrecognized Reaction Value: <reactionValue>' — fixed text plus the value from the request — and the caller's existing reaction is unchanged.
Emulator: HTTP 200 with an empty body; the unsupported value is accepted.
Why: unsupported reactions are stored, so GetCommentReactions/GetComment report reaction short codes and counts AWS could never produce, and a client relying on the refusal to validate user input never sees one.
Fix: reactionValue validation in the PutCommentReaction handler (accept the supported short codes and their glyph forms, refuse anything else with the modeled error).
Traces: codecommit.unsupported-reaction-rejected-and-glyph-forms-replace. Note: open issue 20261022T213415Z-codecommit-putcommentreaction-is-a-501-stub-cmk-disablement.md reports PutCommentReaction answering 501; it now answers 200 and the glyph half of this check passed, so the missing validation is net-new and that issue does not cover this check.

=== Cause 10 of 10: BatchGetRepositories never populates the errors member for names it could not find ===
AWS: Smithy BatchGetRepositoriesOutput has repositories, repositoriesNotFound and errors (BatchGetRepositoriesErrorsList of BatchGetRepositoriesError {repositoryId, repositoryName, errorCode, errorMessage}). Recorded behavior: a batch naming repositories that do not exist returns each unknown name in repositoriesNotFound AND an errors entry for that name whose errorCode is RepositoryDoesNotExistException.
Emulator: errors comes back empty ([]) while repositoriesNotFound is correct.
Why: a client that reads errors (the member that carries the per-name reason, including states other than 'not found') sees a clean batch and cannot distinguish 'absent' from 'not in a valid state', so per-name error handling is silently dead.
Fix: the per-name result assembly in the BatchGetRepositories handler — emit a BatchGetRepositoriesError with errorCode RepositoryDoesNotExistException for every name reported not found.
Traces: codecommit.batch-get-repositories-over-25-names-rejected (its 26-name MaximumRepositoryNamesExceededException assertion was never reached).

## Evidence
Behavioral suite replay against the emulator built from this checkout (232/307 passed; codecommit 191/235, 44 failed; bootstrap_signal false).

1. codecommit.create-commit-delete-and-move-of-one-path-rejected: got ('SamePathRequestException', 'the commit cannot be created because more than one change was requested for the path draft.md'); expected ('SamePathRequestException', 'Cannot delete the file at the specified path because there are one or more conflicting file change requests for that file. Either resolve the conflicts locally, or remove the duplicate requests for the path, and then try again.. Path: draft.md').
2. codecommit.kept-empty-folder-placeholder-cannot-be-moved-rejected: got ('RestrictedSourceFileException', 'the commit cannot copy or move the .gitkeep file at assets/.gitkeep'); expected ('RestrictedSourceFileException', 'The source file is a .gitkeep file, which cannot be copied or moved. Either specify empty content for the destination file, or move the .gitkeep file locally and push the change using a Git client.').
3. codecommit.create-commit-source-file-move-and-copy-report-their-paths-and-blob-ids: got ('FolderDoesNotExistException', 'the folder docs does not exist in the commit <40-hex commit id>'); expected ('FolderDoesNotExistException', 'Could not find path docs').
4. codecommit.fast-forward-merge-with-stale-source-tip-rejected: got ('TipOfSourceReferenceIsDifferentException', 'The tip of the source branch in the destination repository does not match the tip of the source branch specified in your request. The pull request might have been updated. Make sure that you have the latest changes.'); expected ('TipOfSourceReferenceIsDifferentException', '').
5. codecommit.pull-request-comment-naming-another-repository-rejected: got ('RepositoryNotAssociatedWithPullRequestException', 'The repository does not contain any pull requests with that pull request ID. Use GetPullRequest to verify the correct repository name for the pull request ID.'); expected ('RepositoryNotAssociatedWithPullRequestException', '').
6. codecommit.pull-request-events-unlisted-type-filter-rejected: pullRequestEventType 'PULL_REQUEST_REOPENED' refused with the right code and HTTP 400 but message 'The pull request event type is not valid.'; the check asserts msg == ''.
7. codecommit.delete-file-branch-is-tag-name-rejected: got 'BranchNameIsTagNameException'; expected BranchDoesNotExistException (branchName resolves against refs/heads only, and the name exists solely as a tag).
8. codecommit.squash-merge-target-branch-over-256-characters-rejected: got ('ValidationException', "1 validation error detected: Value '<257-char branch name>' at 'targetBranch' failed to satisfy constraint: Member must have length less than or equal to 256"); expected ('InvalidBranchNameException', 'Branch name cannot exceed 100 characters.').
9. codecommit.unsupported-reaction-rejected-and-glyph-forms-replace: put_comment_reaction(reactionValue=':rocket:') returned HTTP 200 with an empty body ('expected a refusal, but the call succeeded'); expected ('InvalidReactionValueException', 'Unrecognized Reaction Value: :rocket:'). The glyph assertions earlier in the check passed.
10. codecommit.batch-get-repositories-over-25-names-rejected: with 25 names (1 real, 24 absent) repositories/repositoriesNotFound were correct but errors == [] ('errors carried 0 entries'); expected one entry per unknown name with errorCode RepositoryDoesNotExistException.

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json — PullRequestEventType enum (no PULL_REQUEST_REOPENED); MergeBranchesBySquash.targetBranch -> BranchName @length 1..256 with InvalidBranchNameException among its errors; PutCommentReaction errors include InvalidReactionValueException; BatchGetRepositoriesOutput.errors -> BatchGetRepositoriesErrorsList of BatchGetRepositoriesError{repositoryName, errorCode, errorMessage}.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Cause 1: create_commit with deleteFiles=[{filePath:'draft.md'}] and putFiles=[{filePath:'notes/draft.md', sourceFile:{filePath:'draft.md', isMove:true}}]; compare (Code, Message).
3. Cause 2: create_commit with keepEmptyFolders=true deleting the only file of a folder, then create_commit moving the resulting '<folder>/.gitkeep'; compare (Code, Message).
4. Cause 3: in a commit whose move emptied 'docs', call get_folder(folderPath='docs'); compare (Code, Message).
5. Cause 4: open a pull request, push a new source commit, then merge_pull_request_by_fast_forward with the OLD sourceCommitId; assert the error body carries no message.
6. Cause 5: post_comment_for_pull_request(pullRequestId=<pr>, repositoryName=<a different live repository>, ...); assert the error body carries no message.
7. Cause 6: describe_pull_request_events(pullRequestId=<pr>, pullRequestEventType='PULL_REQUEST_REOPENED'); assert HTTP 400, InvalidPullRequestEventTypeException and no message.
8. Cause 7: push a git tag 'not-a-branch-tag', then delete_file(branchName='not-a-branch-tag', ...); expect BranchDoesNotExistException.
9. Cause 8: merge_branches_by_squash(targetBranch=<257 characters>); expect InvalidBranchNameException 'Branch name cannot exceed 100 characters.'.
10. Cause 9: put_comment_reaction(commentId=<id>, reactionValue=':rocket:'); expect InvalidReactionValueException 'Unrecognized Reaction Value: :rocket:' and the caller's prior reaction unchanged.
11. Cause 10: batch_get_repositories with one existing and 24 absent names; expect an errors entry per absent name with errorCode RepositoryDoesNotExistException.
12. Re-replay the 10 check ids in trace_ids; all must pass.
