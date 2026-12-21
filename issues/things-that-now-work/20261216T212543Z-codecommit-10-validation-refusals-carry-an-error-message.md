Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.approval-rule-content-past-3000-characters-rejected codecommit.approval-rule-template-description-at-its-length-limit-reads-back-whole codecommit.create-commit-unknown-file-mode-rejected codecommit.put-file-with-an-unlisted-file-mode-rejected codecommit.list-repositories-unknown-sort-order-rejected codecommit.rename-repository-to-a-101-character-name-rejected codecommit.retitle-pull-request-past-150-characters-rejected codecommit.update-repository-description-over-1000-characters-rejected codecommit.override-with-superseded-revision-rejected codecommit.put-file-path-beneath-an-existing-file-rejected codecommit.deleted-repository-pull-request-is-withdrawn-rejected
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.approval-rule-content-past-3000-characters-rejected|run#15|AssertionError|assert got == (
Issue-Key: codecommit.approval-rule-template-description-at-its-length-limit-reads-back-whole|run#19|AssertionError|assert refused == (
Issue-Key: codecommit.create-commit-unknown-file-mode-rejected|run#10|AssertionError|assert got == want, f"fileMode READ_ONLY answered {got!r}, expected {want!r}"
Issue-Key: codecommit.put-file-with-an-unlisted-file-mode-rejected|run#8|AssertionError|assert got == (
Issue-Key: codecommit.list-repositories-unknown-sort-order-rejected|run#12|AssertionError|assert got == _ORDER_REFUSED, f"order 'upward' answered {got!r}, expected {_ORDER_REFUSED!r}"
Issue-Key: codecommit.rename-repository-to-a-101-character-name-rejected|run#11|AssertionError|assert got == (
Issue-Key: codecommit.retitle-pull-request-past-150-characters-rejected|run#11|AssertionError|assert got == (
Issue-Key: codecommit.update-repository-description-over-1000-characters-rejected|run#12|AssertionError|assert got == want, (
Issue-Key: codecommit.override-with-superseded-revision-rejected|run#19|AssertionError|assert refused == expected, f"overriding with the superseded revision gave {refused!r}, expected {expected!r}"
Issue-Key: codecommit.put-file-path-beneath-an-existing-file-rejected|run#16|AssertionError|assert message == expected, f"refusal message {message!r}, expected {expected!r}"
Issue-Key: codecommit.deleted-repository-pull-request-is-withdrawn-rejected|run#18|AssertionError|assert (code == "PullRequestDoesNotExistException" and message.startswith(_GONE_HEAD)
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# CodeCommit: 10 validation refusals carry an error message that is not AWS's for that error class (limits, enums, path and revision conflicts)

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRepositoryDescription

## Description
TEN net-new root causes, one per refusal class. In every one the HTTP status (400) and the error CODE match AWS; the error MESSAGE does not. The messages below are AWS's wording for that error class: the quoted text is fixed, and the parts marked <...> are taken from the request or from the emulator's own state (never from one recording). A fixer must close ALL TEN.

=== Cause 1 of 10: CreatePullRequestApprovalRule, approvalRuleContent over the 3000-character ceiling ===
AWS: Smithy ApprovalRuleContent @length min 1 max 3000; CreatePullRequestApprovalRule models InvalidApprovalRuleContentException (client, httpError 400). Recorded behavior: well-formed JSON of 3001 characters is refused with InvalidApprovalRuleContentException and the message 'The content for the approval rule exceeds the maximum allowed. Maximum allowed characters: 3000.' (all fixed text; 3000 is the modeled maximum).
Emulator: the same code with 'The JSON in the approval rule is not valid. Review the JSON and make sure it is valid, and then try again.' — the malformed-JSON message, although the content parses.
Why: a client is told its rule JSON is invalid when it is merely too long, so it retries or reports a syntax fault instead of trimming the approval pool; message-driven handling cannot separate the two refusal classes.
Fix: the length check in the CreatePullRequestApprovalRule handler's validation must emit the over-length message instead of falling through to the JSON-parse message.
Traces: codecommit.approval-rule-content-past-3000-characters-rejected.

=== Cause 2 of 10: CreateApprovalRuleTemplate, description over the 1000-character ceiling ===
AWS: Smithy ApprovalRuleTemplateDescription @length min 0 max 1000; InvalidApprovalRuleTemplateDescriptionException (client, 400). Recorded behavior: 1001 characters are refused with the message 'The description of the approval rule template is not valid. Approval rule descriptions cannot exceed following number of characters: 1000' (fixed text; 1000 is the modeled maximum).
Emulator: 'The description for the approval rule template is not valid because it exceeds the maximum characters allowed for a description.'
Why: the message is the only place the actual limit is stated; a client that surfaces or parses it cannot tell the user (or its own retry logic) what length is acceptable.
Fix: the description-length refusal in the CreateApprovalRuleTemplate handler's validation.
Traces: codecommit.approval-rule-template-description-at-its-length-limit-reads-back-whole (the 1000-character accept-and-read-back half of the check passed).

=== Cause 3 of 10: InvalidFileModeException message, on CreateCommit putFiles and on PutFile ===
AWS: Smithy FileModeTypeEnum = EXECUTABLE | NORMAL | SYMLINK; both operations model InvalidFileModeException (client, 400). Recorded behavior: a fileMode outside the enum is refused with 'The file mode permission is not valid. For a list of valid file mode permissions, see the AWS CodeCommit API Reference.' (entirely fixed text).
Emulator: 'The specified file mode permission is not valid.' on both operations — one shared formatter, two call sites.
Why: the AWS sentence points the caller at the enumerated set; the emulator's does not, and any client asserting on the documented sentence sees a mismatch on both write paths.
Fix: the shared InvalidFileModeException message template used by the CreateCommit and PutFile handlers' validation; one correction closes both, but BOTH checks must be re-replayed.
Traces: codecommit.create-commit-unknown-file-mode-rejected (fileMode READ_ONLY), codecommit.put-file-with-an-unlisted-file-mode-rejected (fileMode READONLY).

=== Cause 4 of 10: ListRepositories, an order value outside the enum ===
AWS: Smithy OrderEnum = ascending | descending; ListRepositories models InvalidOrderException (client, 400). Recorded behavior: order 'upward' is refused with the message 'Valid order values are ascending, descending' (fixed text naming the enum members).
Emulator: 'The specified sort order is not valid.'
Why: the caller is not told which values are valid, so a programmatic correction (or a user-facing hint) is impossible from the refusal alone.
Fix: the order-validation refusal in the ListRepositories handler.
Traces: codecommit.list-repositories-unknown-sort-order-rejected.

=== Cause 5 of 10: UpdateRepositoryName, a newName of 101 characters ===
AWS: Smithy RepositoryName @length min 1 max 100, pattern ^[\w\.-]+$; UpdateRepositoryName models InvalidRepositoryNameException (client, 400). Recorded behavior: a 101-character name is refused with 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.' — note the leading sentence names the LENGTH violation specifically.
Emulator: the generic character-set sentence 'The repository name is not valid. Repository names can be any valid combination of ... Names are case sensitive. ...' — i.e. the message AWS uses for a name that violates the pattern, not the one for a name that is too long.
Why: the two refusal classes (illegal character vs too long) are reported identically, so a client cannot tell a caller which rule it broke even though AWS distinguishes them.
Fix: the newName validation in the UpdateRepositoryName handler must select the over-length sentence when only the length rule is broken.
Traces: codecommit.rename-repository-to-a-101-character-name-rejected.

=== Cause 6 of 10: UpdatePullRequestTitle, a title of 151 characters ===
AWS: Smithy Title @length min 0 max 150; InvalidTitleException (client, 400). Recorded behavior: the message is 'The title of the pull request is not valid. Titles must contain at least one valid character, and cannot exceed 150 valid characters.' (fixed text; 150 is the modeled maximum).
Emulator: the first sentence only — 'The title of the pull request is not valid.' — dropping the clause that states the rule.
Why: the caller cannot learn the limit from the refusal, so a UI or a retry path cannot trim the title to a legal length.
Fix: the title-length refusal in the UpdatePullRequestTitle handler's validation.
Traces: codecommit.retitle-pull-request-past-150-characters-rejected.

=== Cause 7 of 10: UpdateRepositoryDescription, a description of 1001 characters ===
AWS: Smithy RepositoryDescription @length min 0 max 1000; InvalidRepositoryDescriptionException (client, 400). Recorded behavior: 1001 characters are refused with 'The repository description cannot exceed 1000 characters.' (fixed text; 1000 is the modeled maximum).
Emulator: 'The specified repository description is not valid.'
Why: as above — the limit is stated nowhere in the emulator's refusal, so the caller cannot act on it.
Fix: the description-length refusal in the UpdateRepositoryDescription handler's validation.
Traces: codecommit.update-repository-description-over-1000-characters-rejected (the 1000-character accept half passed).

=== Cause 8 of 10: OverridePullRequestApprovalRules with a superseded revisionId ===
AWS: RevisionNotCurrentException (client, 400). Recorded behavior: the message is 'The revisionId provided in the request does not match the current revisionId for the pull request. Current revisionId: <currentRevisionId>. The pull request might have been updated. Make sure you have the latest changes, and then try your request again.' — fixed text around one variable, <currentRevisionId>, which is the 64-hex revision the emulator's own pull-request state currently holds (the value of a single run is not part of the requirement).
Emulator: 'The revision ID provided in the request does not match the current revision ID. Use GetPullRequest to retrieve the current revision ID.' — different wording and, decisively, it omits the current revisionId entirely.
Why: AWS's message lets a client recover in one step (it already holds the revision to retry with); the emulator forces an extra GetPullRequest, and a client that parses the revision out of the message gets nothing.
Fix: the revision comparison in the OverridePullRequestApprovalRules handler must format AWS's sentence and interpolate the pull request's current revisionId from state.
Traces: codecommit.override-with-superseded-revision-rejected.

=== Cause 9 of 10: PutFile at a path that runs through an existing file ===
AWS: PutFile models the path-conflict refusal (client, 400) for a filePath whose parent folder names an existing FILE. Recorded behavior: the message is 'Cannot add the file. The provided path name has the same name as a file in this repository. Either provide a different name for the path, or provide the name of an existing path. Conflicting folder name: <folderName>' — fixed text plus <folderName>, the path component from the request that collides with a file.
Emulator: 'a directory in the path notes/inner.md is the name of a file in this repository' — a lower-case sentence of its own invention that names the whole requested path rather than the conflicting component.
Why: the message is the caller's only guidance on which component collided and what to do; a client matching AWS's sentence or extracting the conflicting folder name gets neither.
Fix: the path/folder-conflict refusal in the PutFile handler's validation.
Traces: codecommit.put-file-path-beneath-an-existing-file-rejected.

=== Cause 10 of 10: GetPullRequest for a pull request whose repository was deleted ===
AWS: PullRequestDoesNotExistException (client, 400). Recorded behavior: the message is 'The following pull request ID does not exist in the specified repository: <pullRequestId>. To get a list of valid pull requests for this repository, use ListPullRequests.' — fixed head and tail around <pullRequestId> from the request.
Emulator: 'The pull request ID does not exist. Verify that you provided a valid pull request ID, and then try your operation again. To get a list of pull request IDs, use ListPullRequests.' — different wording and it never names the id.
Why: a caller handling many pull requests cannot tell from the message which id was rejected, and clients matching AWS's sentence fail on the withdraw-on-repository-delete path this check exercises.
Fix: the not-found message template in the GetPullRequest handler (the surrounding behavior — the pull request becoming unreadable after the repository is deleted — is correct).
Traces: codecommit.deleted-repository-pull-request-is-withdrawn-rejected.

Not covered by any open issue: 20261216T154844Z-codecommit-required-parameter-refusals-carry-an-error-message.md concerns absent REQUIRED members on GetBlob/GetMergeOptions and carries only those wire keys; 20261022T213415Z-codecommit-putcommentreaction-is-a-501-stub-cmk-disablement.md names two other message templates. Neither holds any check id listed here.

## Evidence
Behavioral suite replay against the emulator built from this checkout (232/307 passed; codecommit 191/235, 44 failed; bootstrap_signal false). Each line is 'actual' from the replay; 'expected' is the check's grading constant.

1. codecommit.approval-rule-content-past-3000-characters-rejected: got ('InvalidApprovalRuleContentException', 'The JSON in the approval rule is not valid. Review the JSON and make sure it is valid, and then try again.'); expected ('InvalidApprovalRuleContentException', 'The content for the approval rule exceeds the maximum allowed. Maximum allowed characters: 3000.').
2. codecommit.approval-rule-template-description-at-its-length-limit-reads-back-whole: got ('InvalidApprovalRuleTemplateDescriptionException', 'The description for the approval rule template is not valid because it exceeds the maximum characters allowed for a description.'); expected ('InvalidApprovalRuleTemplateDescriptionException', 'The description of the approval rule template is not valid. Approval rule descriptions cannot exceed following number of characters: 1000').
3. codecommit.create-commit-unknown-file-mode-rejected: got ('InvalidFileModeException', 'The specified file mode permission is not valid.'); expected ('InvalidFileModeException', 'The file mode permission is not valid. For a list of valid file mode permissions, see the AWS CodeCommit API Reference.'). codecommit.put-file-with-an-unlisted-file-mode-rejected: got the identical wrong message for fileMode 'READONLY'.
4. codecommit.list-repositories-unknown-sort-order-rejected: order 'upward' got ('InvalidOrderException', 'The specified sort order is not valid.'); expected ('InvalidOrderException', 'Valid order values are ascending, descending').
5. codecommit.rename-repository-to-a-101-character-name-rejected: got ('InvalidRepositoryNameException', 'The repository name is not valid. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'); expected the same code with 'The repository name exceeds the maximum number of allowed characters. Repository names can be ...'.
6. codecommit.retitle-pull-request-past-150-characters-rejected: got ('InvalidTitleException', 'The title of the pull request is not valid.'); expected ('InvalidTitleException', 'The title of the pull request is not valid. Titles must contain at least one valid character, and cannot exceed 150 valid characters.').
7. codecommit.update-repository-description-over-1000-characters-rejected: got ('InvalidRepositoryDescriptionException', 'The specified repository description is not valid.'); expected ('InvalidRepositoryDescriptionException', 'The repository description cannot exceed 1000 characters.').
8. codecommit.override-with-superseded-revision-rejected: got ('RevisionNotCurrentException', 'The revision ID provided in the request does not match the current revision ID. Use GetPullRequest to retrieve the current revision ID.'); expected ('RevisionNotCurrentException', 'The revisionId provided in the request does not match the current revisionId for the pull request. Current revisionId: <64-hex current revision>. The pull request might have been updated. Make sure you have the latest changes, and then try your request again.').
9. codecommit.put-file-path-beneath-an-existing-file-rejected: refusal message 'a directory in the path notes/inner.md is the name of a file in this repository'; expected 'Cannot add the file. The provided path name has the same name as a file in this repository. Either provide a different name for the path, or provide the name of an existing path. Conflicting folder name: notes'.
10. codecommit.deleted-repository-pull-request-is-withdrawn-rejected: got 'PullRequestDoesNotExistException' with 'The pull request ID does not exist. Verify that you provided a valid pull request ID, and then try your operation again. To get a list of pull request IDs, use ListPullRequests.'; expected the message to start with 'The following pull request ID does not exist in the specified repository: ' and end with '. To get a list of valid pull requests for this repository, use ListPullRequests.'.

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json — ApprovalRuleContent @length 1..3000; ApprovalRuleTemplateDescription @length 0..1000; FileModeTypeEnum [EXECUTABLE, NORMAL, SYMLINK]; OrderEnum [ascending, descending]; RepositoryName @length 1..100 pattern ^[\w\.-]+$; Title @length 0..150; RepositoryDescription @length 0..1000; UpdateRepositoryName errors include InvalidRepositoryNameException (client, httpError 400 [defaulted]).

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Create a repository, seed a commit, open a pull request as the checks do, then drive one call per cause and compare the (Code, Message) pair of the ClientError with the expected pair in Evidence:
   - create_pull_request_approval_rule with 3001 characters of valid rule JSON (cause 1);
   - create_approval_rule_template with a 1001-character description (cause 2);
   - create_commit putFiles fileMode='READ_ONLY' and put_file fileMode='READONLY' (cause 3);
   - list_repositories(order='upward') (cause 4);
   - update_repository_name(newName=<101 characters of legal characters>) (cause 5);
   - update_pull_request_title(title=<151 characters>) (cause 6);
   - update_repository_description(repositoryDescription=<1001 characters>) (cause 7);
   - push a new commit to the pull request's source branch, then override_pull_request_approval_rules with the FIRST revisionId (cause 8);
   - put_file(filePath='notes/inner.md') where 'notes' is an existing FILE (cause 9);
   - delete the repository of an open pull request, then get_pull_request(pullRequestId=<that id>) (cause 10).
3. Re-replay the 11 check ids in trace_ids; all must pass.
