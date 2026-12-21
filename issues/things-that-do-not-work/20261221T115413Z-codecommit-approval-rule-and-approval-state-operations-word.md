Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-approval-apis-invalid-and-missing-pull-requests
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-approval-apis-invalid-and-missing-pull-requests codecommit-approval-state-and-evaluation-against-nonexistent-pull-request codecommit-approval-override-validation-errors codecommit-approval-rule-content-validation-errors codecommit-approval-rule-crud-against-nonexistent-pull-request codecommit-approval-rule-pull-request-id-errors codecommit-pull-request-approval-rule-create-evaluate-delete pull-request-approval-rule-content-update-and-stale-hash
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|EvaluatePullRequestApprovalRules|4xx->4xx|$.message
Issue-Key: codecommit|GetPullRequestOverrideState|4xx->4xx|$.message
Issue-Key: codecommit|OverridePullRequestApprovalRules|4xx->4xx|$.message
Issue-Key: codecommit|UpdatePullRequestApprovalState|4xx->4xx|$.message
Issue-Key: codecommit|CreatePullRequestApprovalRule|4xx->4xx|$.message
Issue-Key: codecommit|UpdatePullRequestApprovalRuleContent|4xx->4xx|$.message
Issue-Key: codecommit|DeletePullRequestApprovalRule|4xx->4xx|$.message
Issue-Key: codecommit|GetPullRequestApprovalStates|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 6fcc27b5a97b282c9ecc2892db2ed2cfc1cd55ea

# CodeCommit approval-rule and approval-state operations word PullRequestDoesNotExistException with the repository-scoped template (8 causes)

> _Note: this issue was identified against the code base at commit `6fcc27b5a97b282c9ecc2892db2ed2cfc1cd55ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EvaluatePullRequestApprovalRules

## Description
Every CodeCommit approval-rule / approval-state operation that takes a `pullRequestId` refuses an id no pull request was minted as with the right error code and HTTP status but the WRONG message: the emulator serves a repository-scoped sentence that names the requested id, where AWS serves a fixed, id-free sentence. All 8 causes below are the same single defect surfacing through 8 bound operations, because the crate words this code in exactly ONE helper.

Shared AWS requirement (applies to every cause): Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json) binds PullRequestDoesNotExistException to each of these operations as errorKind client, httpError 400, with one optional `message` member (target Message); the model does not fix the wire text, so the text itself is recorded behavior only. The recorded responses show AWS answering HTTP 400, __type PullRequestDoesNotExistException, and a message that is ENTIRELY FIXED TEXT with NO variable parts: "The pull request ID does not exist. Verify that you provided a valid pull request ID, and then try your operation again. To get a list of pull request IDs, use ListPullRequests." The requested pull request id does NOT appear in AWS's message for this error class.

Shared emulator behavior: the status (400) and the code (PullRequestDoesNotExistException) are correct; the `message` member instead carries "The following pull request ID does not exist in the specified repository: <pullRequestId>. To get a list of valid pull requests for this repository, use ListPullRequests." Its fixed text is the head "The following pull request ID does not exist in the specified repository: " and the tail ". To get a list of valid pull requests for this repository, use ListPullRequests."; its only variable part is the pullRequestId echoed from the request (the replayed steps happen to use 999999999, which is a per-run request value and not part of any requirement).

Shared why: a client that keys off the refusal's message — SDK error-matching helpers, log/alarm matchers, retry classifiers, or test harnesses comparing against AWS's documented wording — sees text AWS never sends for this error, and the emulator's wording additionally implies a repository-scoped lookup the request never named a repository for. The HTTP status, the error code and the error message are all contract.

Shared fix: belongs in the one place this crate words the code — services/service-com-amazonaws-codecommit-codecommit-20150413/src/state.rs lines 3268-3274, `pull_request_does_not_exist_message(pull_request_id)`, which formats the repository-scoped template. The helper must produce AWS's fixed sentence (and therefore need not take the id at all) for these operations' lookup-failure path; the per-operation handlers that call it need no change. NOTE: an existing open issue, 20261221T011247Z-codecommit-updatepullrequeststatus-s-pullrequestdoesnotexistexception-carries-getpullrequest-s-descriptive.md, reports that UpdatePullRequestStatus must carry NO message at all and treats the repository-scoped template as GetPullRequest's correct wording; it does NOT cover any of the 8 operations below, and the wire recordings here show the repository-scoped template is not AWS's wording for these either, so the helper split must be reconciled with both.

Cause 1 of 8: EvaluatePullRequestApprovalRules(pullRequestId=<absent id>, revisionId=<revision>). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence above (Smithy: EvaluatePullRequestApprovalRules errors include PullRequestDoesNotExistException, client, httpError 400). Emulator: 400 / PullRequestDoesNotExistException / the repository-scoped template. Why/Fix: as shared above. Traces: codecommit-approval-apis-invalid-and-missing-pull-requests#task#1 (also codecommit-approval-state-and-evaluation-against-nonexistent-pull-request#task#1).

Cause 2 of 8: GetPullRequestOverrideState(pullRequestId=<absent id>). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-approval-apis-invalid-and-missing-pull-requests#task#3 (also codecommit-approval-state-and-evaluation-against-nonexistent-pull-request#task#5).

Cause 3 of 8: OverridePullRequestApprovalRules(pullRequestId=<absent id>) on the lookup-failure path. AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-approval-apis-invalid-and-missing-pull-requests#task#4 (also codecommit-approval-override-validation-errors#task#2, codecommit-approval-state-and-evaluation-against-nonexistent-pull-request#task#4).

Cause 4 of 8: UpdatePullRequestApprovalState(pullRequestId=<absent id>). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-approval-apis-invalid-and-missing-pull-requests#task#5 (also codecommit-approval-state-and-evaluation-against-nonexistent-pull-request#task#3).

Cause 5 of 8: CreatePullRequestApprovalRule(pullRequestId=<absent id>, approvalRuleName, approvalRuleContent). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-approval-rule-content-validation-errors#task#2 (also codecommit-approval-rule-crud-against-nonexistent-pull-request#task#1, codecommit-approval-rule-pull-request-id-errors#task#2).

Cause 6 of 8: UpdatePullRequestApprovalRuleContent(pullRequestId=<absent id>, ...). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-approval-rule-crud-against-nonexistent-pull-request#task#2 (also codecommit-approval-rule-pull-request-id-errors#task#3, codecommit-pull-request-approval-rule-create-evaluate-delete#task#15, pull-request-approval-rule-content-update-and-stale-hash#task#10 and #task#11).

Cause 7 of 8: DeletePullRequestApprovalRule(pullRequestId=<absent id>, approvalRuleName). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-approval-rule-crud-against-nonexistent-pull-request#task#3 (also codecommit-approval-rule-pull-request-id-errors#task#4).

Cause 8 of 8: GetPullRequestApprovalStates(pullRequestId=<absent id>, revisionId=<revision>). AWS: 400 / PullRequestDoesNotExistException / the fixed sentence. Emulator: the repository-scoped template. Traces: codecommit-approval-state-and-evaluation-against-nonexistent-pull-request#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (8 divergence clusters, verdict mismatch, all service=codecommit, expected_status 400 and actual_status 400 — only $.message diverges).

Expected (AWS), identical for all 8 operations:
  HTTP 400
  __type  = PullRequestDoesNotExistException
  message = "The pull request ID does not exist. Verify that you provided a valid pull request ID, and then try your operation again. To get a list of pull request IDs, use ListPullRequests."
            (entirely fixed text; the requested pull request id does NOT appear)

Actual (emulator), identical for all 8 operations:
  HTTP 400                                   <- correct
  __type  = PullRequestDoesNotExistException  <- correct
  message = "The following pull request ID does not exist in the specified repository: <pullRequestId>. To get a list of valid pull requests for this repository, use ListPullRequests."
            fixed text: "The following pull request ID does not exist in the specified repository: " ... ". To get a list of valid pull requests for this repository, use ListPullRequests."
            variable part: the pullRequestId echoed from the request (999999999 in the replayed steps — a per-run request value, not a requirement)

Per-cluster replay detail ($.message: value_mismatch, expected vs got as above):
  EvaluatePullRequestApprovalRules      codecommit-approval-apis-invalid-and-missing-pull-requests#task#1 (+1 affected)
  GetPullRequestOverrideState           codecommit-approval-apis-invalid-and-missing-pull-requests#task#3 (+1)
  OverridePullRequestApprovalRules      codecommit-approval-apis-invalid-and-missing-pull-requests#task#4 (+2)
  UpdatePullRequestApprovalState        codecommit-approval-apis-invalid-and-missing-pull-requests#task#5 (+1)
  CreatePullRequestApprovalRule         codecommit-approval-rule-content-validation-errors#task#2 (+2)
  UpdatePullRequestApprovalRuleContent  codecommit-approval-rule-crud-against-nonexistent-pull-request#task#2 (+4)
  DeletePullRequestApprovalRule         codecommit-approval-rule-crud-against-nonexistent-pull-request#task#3 (+1)
  GetPullRequestApprovalStates          codecommit-approval-state-and-evaluation-against-nonexistent-pull-request#task#2

Source: services/service-com-amazonaws-codecommit-codecommit-20150413/src/state.rs:3268-3274 —
  pub fn pull_request_does_not_exist_message(pull_request_id: &str) -> String {
      format!("The following pull request ID does not exist in the specified repository: {pull_request_id}. To get a list of valid pull requests for this repository, use ListPullRequests.")
  }
its doc comment states it is "the one place this crate words that code", which is why all 8 operations diverge identically.

Smithy: PullRequestDoesNotExistException { errorKind client, httpError 400 (defaulted), member message -> Message }, bound to all 8 operations above; the model does not state the wire text, so the expected wording is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator and point a codecommit client at its data listener.
2. Pick a well-formed pull request id that addresses no pull request (the fixtures use 999999999).
3. Call each of EvaluatePullRequestApprovalRules, GetPullRequestOverrideState, OverridePullRequestApprovalRules, UpdatePullRequestApprovalState, CreatePullRequestApprovalRule, UpdatePullRequestApprovalRuleContent, DeletePullRequestApprovalRule and GetPullRequestApprovalStates with that pullRequestId (plus each operation's other required members).
4. Observe each answers HTTP 400 / PullRequestDoesNotExistException with message "The following pull request ID does not exist in the specified repository: <id>. To get a list of valid pull requests for this repository, use ListPullRequests." AWS answers the same status and code with "The pull request ID does not exist. Verify that you provided a valid pull request ID, and then try your operation again. To get a list of pull request IDs, use ListPullRequests."
5. Re-replay fixtures codecommit-approval-apis-invalid-and-missing-pull-requests (task#1, task#3, task#4, task#5), codecommit-approval-rule-content-validation-errors (task#2), codecommit-approval-rule-crud-against-nonexistent-pull-request (task#2, task#3) and codecommit-approval-state-and-evaluation-against-nonexistent-pull-request (task#2) to confirm all 8 causes are closed.
