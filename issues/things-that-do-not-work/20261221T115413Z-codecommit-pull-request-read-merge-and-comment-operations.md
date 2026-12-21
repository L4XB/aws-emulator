Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-create-pull-request-error-paths
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-create-pull-request-error-paths codecommit-merge-pull-request-by-squash-not-found codecommit-merge-pull-request-validation-and-not-found-errors codecommit-post-comment-for-pull-request-error-paths codecommit-pull-request-comment-error-paths codecommit-pull-request-comment-operations-nonexistent-pr
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetPullRequest|4xx->4xx|$.message
Issue-Key: codecommit|MergePullRequestBySquash|4xx->4xx|$.message
Issue-Key: codecommit|MergePullRequestByThreeWay|4xx->4xx|$.message
Issue-Key: codecommit|PostCommentForPullRequest|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 6fcc27b5a97b282c9ecc2892db2ed2cfc1cd55ea

# CodeCommit pull-request read, merge and comment operations word PullRequestDoesNotExistException with the repository-scoped template (4 causes)

> _Note: this issue was identified against the code base at commit `6fcc27b5a97b282c9ecc2892db2ed2cfc1cd55ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPullRequest

## Description
The pull-request read, merge and comment operations refuse a `pullRequestId` that addresses no pull request with the right error code and HTTP status but the WRONG message: the emulator serves a repository-scoped sentence naming the requested id where AWS serves a fixed, id-free sentence. These 4 causes are the same defect as the approval-side bundle filed alongside this issue ("CodeCommit approval-rule and approval-state operations word PullRequestDoesNotExistException ...") — the crate words this code in one shared helper — but they are separate replay units and must each be re-run.

Shared AWS requirement (applies to every cause): Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json) binds PullRequestDoesNotExistException to each of these operations as errorKind client, httpError 400, with one optional `message` member (target Message); the model does not fix the wire text, so the text is recorded behavior only. The recordings show AWS answering HTTP 400, __type PullRequestDoesNotExistException, and a message that is ENTIRELY FIXED TEXT with NO variable parts: "The pull request ID does not exist. Verify that you provided a valid pull request ID, and then try your operation again. To get a list of pull request IDs, use ListPullRequests." The requested id does NOT appear in AWS's message for this error class.

Shared emulator behavior: status (400) and code (PullRequestDoesNotExistException) are correct; `message` instead carries "The following pull request ID does not exist in the specified repository: <pullRequestId>. To get a list of valid pull requests for this repository, use ListPullRequests." — fixed head "The following pull request ID does not exist in the specified repository: ", fixed tail ". To get a list of valid pull requests for this repository, use ListPullRequests.", and one variable part, the pullRequestId echoed from the request (999999999 in the replayed steps: a per-run request value, not a requirement).

Shared why: clients that key off the refusal message — SDK error matchers, log/alarm patterns, conformance harnesses comparing against AWS's wording — get text AWS never sends, and the wording implies a repository-scoped lookup that a read like GetPullRequest never performs (it takes no repositoryName at all). Status, code and message are all contract.

Shared fix: services/service-com-amazonaws-codecommit-codecommit-20150413/src/state.rs lines 3268-3274, `pull_request_does_not_exist_message(pull_request_id)` — the single place the crate words this code — must produce AWS's fixed sentence (and so need not take the id); the handlers calling it need no change. Note the existing open issue 20261221T011247Z-codecommit-updatepullrequeststatus-s-pullrequestdoesnotexistexception-carries-getpullrequest-s-descriptive.md asserts the repository-scoped template IS correct for GetPullRequest; the wire recording here contradicts that for a plain absent-id lookup, so whoever changes the helper must reconcile both.

Cause 1 of 4: GetPullRequest(pullRequestId=<absent id>). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence (Smithy: GetPullRequest input pullRequestId required; errors include PullRequestDoesNotExistException, client, httpError 400). Emulator: the repository-scoped template. Traces: codecommit-create-pull-request-error-paths#task#5.

Cause 2 of 4: MergePullRequestBySquash(pullRequestId=<absent id>, repositoryName=<existing repo>). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-merge-pull-request-by-squash-not-found#task#3 (also codecommit-merge-pull-request-validation-and-not-found-errors#task#4).

Cause 3 of 4: MergePullRequestByThreeWay(pullRequestId=<absent id>, repositoryName=<existing repo>). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-merge-pull-request-validation-and-not-found-errors#task#5.

Cause 4 of 4: PostCommentForPullRequest(pullRequestId=<absent id>, repositoryName, beforeCommitId, afterCommitId, content). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-post-comment-for-pull-request-error-paths#task#4 (also codecommit-pull-request-comment-error-paths#task#8, codecommit-pull-request-comment-operations-nonexistent-pr#task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (4 divergence clusters, verdict mismatch, service=codecommit, expected_status 400 and actual_status 400 — only $.message diverges).

Expected (AWS), identical for all 4 operations:
  HTTP 400
  __type  = PullRequestDoesNotExistException
  message = "The pull request ID does not exist. Verify that you provided a valid pull request ID, and then try your operation again. To get a list of pull request IDs, use ListPullRequests."
            (entirely fixed text; the requested id does NOT appear)

Actual (emulator):
  HTTP 400                                   <- correct
  __type  = PullRequestDoesNotExistException  <- correct
  message = "The following pull request ID does not exist in the specified repository: <pullRequestId>. To get a list of valid pull requests for this repository, use ListPullRequests."
            fixed text: "The following pull request ID does not exist in the specified repository: " ... ". To get a list of valid pull requests for this repository, use ListPullRequests."
            variable part: the pullRequestId echoed from the request (999999999 in the replayed steps — per-run, not a requirement)

Per-cluster replay detail:
  GetPullRequest             codecommit-create-pull-request-error-paths#task#5
  MergePullRequestBySquash   codecommit-merge-pull-request-by-squash-not-found#task#3 (+1 affected)
  MergePullRequestByThreeWay codecommit-merge-pull-request-validation-and-not-found-errors#task#5
  PostCommentForPullRequest  codecommit-post-comment-for-pull-request-error-paths#task#4 (+2 affected)

Source: services/service-com-amazonaws-codecommit-codecommit-20150413/src/state.rs:3268-3274 —
  pub fn pull_request_does_not_exist_message(pull_request_id: &str) -> String {
      format!("The following pull request ID does not exist in the specified repository: {pull_request_id}. To get a list of valid pull requests for this repository, use ListPullRequests.")
  }

Smithy: PullRequestDoesNotExistException { errorKind client, httpError 400 (defaulted), member message -> Message } is bound to GetPullRequest, MergePullRequestBySquash, MergePullRequestByThreeWay and PostCommentForPullRequest; the model does not state the wire text, so the expected wording is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator and point a codecommit client at its data listener.
2. CreateRepository(repositoryName=<repo>) so the merge/comment calls have an existing repository to name.
3. Pick a well-formed pull request id that addresses no pull request (the fixtures use 999999999).
4. Call GetPullRequest(pullRequestId=<id>); MergePullRequestBySquash(pullRequestId=<id>, repositoryName=<repo>); MergePullRequestByThreeWay(pullRequestId=<id>, repositoryName=<repo>); PostCommentForPullRequest(pullRequestId=<id>, repositoryName=<repo>, beforeCommitId=<commit>, afterCommitId=<commit>, content='x').
5. Observe each answers HTTP 400 / PullRequestDoesNotExistException with message "The following pull request ID does not exist in the specified repository: <id>. To get a list of valid pull requests for this repository, use ListPullRequests." AWS answers the same status and code with "The pull request ID does not exist. Verify that you provided a valid pull request ID, and then try your operation again. To get a list of pull request IDs, use ListPullRequests."
6. Re-replay fixtures codecommit-create-pull-request-error-paths (task#5), codecommit-merge-pull-request-by-squash-not-found (task#3), codecommit-merge-pull-request-validation-and-not-found-errors (task#5) and codecommit-post-comment-for-pull-request-error-paths (task#4) to confirm all 4 causes are closed.
