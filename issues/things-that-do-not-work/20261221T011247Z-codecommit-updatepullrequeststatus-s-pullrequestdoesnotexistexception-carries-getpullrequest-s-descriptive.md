Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.deleted-repository-pull-request-is-withdrawn-rejected
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.deleted-repository-pull-request-is-withdrawn-rejected|run#20|AssertionError|assert closed == ("PullRequestDoesNotExistException", ""), (
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: e3b9b254ef613686d82454b4adaba7ea4546cf09

# codecommit: UpdatePullRequestStatus's PullRequestDoesNotExistException carries GetPullRequest's descriptive message instead of AWS's empty message

> _Note: this issue was identified against the code base at commit `e3b9b254ef613686d82454b4adaba7ea4546cf09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePullRequestStatus

## Description
Cause 1 of 1: when UpdatePullRequestStatus is called for a pullRequestId that no longer addresses any pull request (here, because the repository that owned it was deleted, which withdraws its pull requests), the emulator refuses with the right code but the WRONG message body — it serves the descriptive "following pull request ID does not exist" sentence that belongs to GetPullRequest's refusal. Failing check: codecommit.deleted-repository-pull-request-is-withdrawn-rejected.

AWS: the Smithy model (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json) binds PullRequestDoesNotExistException to UpdatePullRequestStatus as a client error, httpError 400, with a single optional `message` member; the model does not state the wire text, so this is recorded behavior only. The recording grades UpdatePullRequestStatus's refusal for an absent pull request id as code PullRequestDoesNotExistException (HTTP 400) with an EMPTY message — the error has no Message text at all (the check asserts the exact pair ("PullRequestDoesNotExistException", "")). This is per-operation: the SAME check grades GetPullRequest for the SAME withdrawn id and there AWS DOES carry text, fixed head "The following pull request ID does not exist in the specified repository: " + the requested pullRequestId + fixed tail ". To get a list of valid pull requests for this repository, use ListPullRequests." — and the emulator already matches AWS on that GetPullRequest refusal, which passed. So the defect is only that UpdatePullRequestStatus reuses GetPullRequest's message template where AWS sends none.

Emulator: after CreateRepository / CreateCommit / CreateBranch / CreatePullRequest / PostCommentForPullRequest, DeleteRepository, and a correctly-refused GetPullRequest, UpdatePullRequestStatus(pullRequestId=<withdrawn id>, pullRequestStatus="CLOSED") answers PullRequestDoesNotExistException with Message "The following pull request ID does not exist in the specified repository: <pullRequestId>. To get a list of valid pull requests for this repository, use ListPullRequests." In that message the head and tail are the fixed text of GetPullRequest's template and the only variable part is the pullRequestId echoed from the request (the replay's run happened to show the id 1; that value is filled from the request and emulator state and is NOT part of any requirement). AWS returns this same code and status with no message.

Why: a client that keys off the refusal's Message — error-comparison harnesses, log matchers, or code that distinguishes a read refusal from a write refusal on the same id — sees a message AWS never sends for this operation, so a withdrawn pull request is reported with text that implies a repository-scoped lookup that UpdatePullRequestStatus never performed. Message text is part of the contract, and here AWS's contract for this operation is the absence of text.

Fix: belongs in the UpdatePullRequestStatus handler's pull-request-lookup refusal path, services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/update_pull_request_status.rs lines 207-215, which constructs PullRequestDoesNotExistException { message: Some(crate::state::pull_request_does_not_exist_message(&input.pull_request_id)) }. That shared state helper is GetPullRequest's wording; this operation must not populate `message` at all. If other write-side operations in this crate construct PullRequestDoesNotExistException through the same helper, the per-operation split belongs with that helper rather than being copied into each handler.

Traces: codecommit.deleted-repository-pull-request-is-withdrawn-rejected (assertion at check line 124, after the GetPullRequest refusal on the same withdrawn id matched AWS).

## Evidence
Check codecommit.deleted-repository-pull-request-is-withdrawn-rejected, verdict [mismatch]:
  File "check_codecommit_deleted_repository_pull_request_is_withdrawn_rejected.py", line 124, in run
    assert closed == ("PullRequestDoesNotExistException", ""), (
  AssertionError: closing the pull request of a deleted repository answered ('PullRequestDoesNotExistException', 'The following pull request ID does not exist in the specified repository: 1. To get a list of valid pull requests for this repository, use ListPullRequests.')

Expected (AWS), for UpdatePullRequestStatus(pullRequestId=<withdrawn id>, pullRequestStatus="CLOSED"):
  HTTP status = 400
  code        = PullRequestDoesNotExistException
  message     = "" (no Message member on the wire)

Actual (emulator):
  HTTP status = 400                                <- correct
  code        = PullRequestDoesNotExistException    <- correct
  message     = "The following pull request ID does not exist in the specified repository: <pullRequestId>. To get a list of valid pull requests for this repository, use ListPullRequests."
                 fixed text: "The following pull request ID does not exist in the specified repository: " ... ". To get a list of valid pull requests for this repository, use ListPullRequests."
                 variable part: the pullRequestId echoed from the request (shown as 1 in this run; a per-run value, not a requirement)

Contrast inside the SAME check, which passed: GetPullRequest(pullRequestId=<withdrawn id>) correctly answers PullRequestDoesNotExistException with exactly that descriptive message (the check asserts startswith/endswith on that head and tail). The emulator therefore has the right text for the read path and wrongly reuses it on the write path.

Source: services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/update_pull_request_status.rs:207-215 —
  store.pull_request_mut(pull_request_id).ok_or_else(|| ... PullRequestDoesNotExistException { message: Some(crate::state::pull_request_does_not_exist_message(&input.pull_request_id)) })

Smithy: UpdatePullRequestStatus { input: pullRequestId required (PullRequestId), pullRequestStatus required (PullRequestStatusEnum: OPEN|CLOSED); errors include PullRequestDoesNotExistException (errorKind client, httpError 400, member message -> Message) }. The model does not fix the wire message, so the empty message is recorded behavior only.

Everything else in the check matched AWS: the live pull request read back OPEN on its own repository, listed its comment, appeared in ListPullRequests, DeleteRepository returned a repositoryId, GetPullRequest was refused with AWS's message both before and after a repository of the same name was recreated, and the recreated repository listed no pull requests.

## Steps to Reproduce
1. Boot the emulator and point a codecommit client at it.
2. CreateRepository(repositoryName=<repo>).
3. CreateCommit on branch 'main' with one file; CreateBranch 'draft' at that commit; CreateCommit on 'draft' with the file extended.
4. CreatePullRequest(targets=[{repositoryName:<repo>, sourceReference:'draft', destinationReference:'main'}]) and keep the returned pullRequestId.
5. DeleteRepository(repositoryName=<repo>) — this withdraws the repository's pull requests.
6. GetPullRequest(pullRequestId=<id>) -> HTTP 400 PullRequestDoesNotExistException with "The following pull request ID does not exist in the specified repository: <id>. To get a list of valid pull requests for this repository, use ListPullRequests." (this already matches AWS).
7. UpdatePullRequestStatus(pullRequestId=<id>, pullRequestStatus='CLOSED') -> observe HTTP 400 PullRequestDoesNotExistException carrying that same descriptive Message; AWS returns this code and status with NO message.
8. Re-replay codecommit.deleted-repository-pull-request-is-withdrawn-rejected to confirm.
