Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.pull-request-approval-rule-lifecycle
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.pull-request-approval-rule-lifecycle|run#26|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 2c1b67277901e69f5b775918faed9bbd6d02493e

# codecommit: UpdatePullRequestApprovalRuleContent's ApprovalRuleDoesNotExistException carries the Smithy shape's documentation sentence instead of AWS's message

> _Note: this issue was identified against the code base at commit `2c1b67277901e69f5b775918faed9bbd6d02493e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePullRequestApprovalRuleContent

## Description
Cause 1 of 1: the refusal MESSAGE of ApprovalRuleDoesNotExistException on UpdatePullRequestApprovalRuleContent is the emulator's own text — it serves the exception shape's *documentation* sentence rather than the message AWS returns for a named-but-absent pull-request approval rule. Failing check: codecommit.pull-request-approval-rule-lifecycle.

AWS: Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json) binds ApprovalRuleDoesNotExistException to UpdatePullRequestApprovalRuleContent as a client error with httpError 400, whose `message` member is documented only as "Any message associated with the exception"; the shape's own doc string is "The specified approval rule does not exist." The shape doc is the API reference's one-line summary of the error CLASS, not the wire message. AWS's wire message for this class, as the recording grades it, is the three-sentence form:
  "No approval rule exists with the following name: <approvalRuleName>. Verify that you have provided the correct name, and that you have provided the ID of the pull request where this rule has been applied."
Fixed text: "No approval rule exists with the following name: ", then ". Verify that you have provided the correct name, and that you have provided the ID of the pull request where this rule has been applied." Variable part: exactly one — the `approvalRuleName` value taken verbatim from the request (the check's rule name is generated per run and is NOT part of the template; do not hard-code it). The HTTP status (400) and the error code (ApprovalRuleDoesNotExistException) are correct and must not change.

Emulator: after the rule is created, updated and then deleted with DeletePullRequestApprovalRule, re-calling UpdatePullRequestApprovalRuleContent for the same pullRequestId/approvalRuleName is correctly refused ApprovalRuleDoesNotExistException, but with Message "The specified approval rule does not exist." — the shape documentation verbatim, with no rule name and none of AWS's guidance sentence.

Why: a client that parses or surfaces the refusal gets no indication of WHICH approval rule was not found, so an operator or tool reconciling several rules on one pull request cannot tell which name was wrong; any assertion or log-matching on AWS's documented wording fails even though the code and status are right. Message text is part of the contract.

Fix: belongs in the UpdatePullRequestApprovalRuleContent handler's rule-lookup refusal path (services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/update_pull_request_approval_rule_content.rs) — the ApprovalRuleDoesNotExistException it constructs must format AWS's message with the requested approvalRuleName rather than defaulting to the error shape's documentation string. If the same default-to-shape-doc pattern feeds other approval-rule refusals in this crate, that shared helper is the real site.

NOTE on an existing issue: open issue 20261029T180833Z-codecommit-updatepullrequestapprovalrulecontent-stub.md ("Implement codecommit UpdatePullRequestApprovalRuleContent: unimplemented scaffold stub") names this operation and lists this same check id. That issue does NOT cover this finding and the replay did not mark this check as owned: the operation is no longer a 501 scaffold — it now accepts the create/update/read/delete sequence and only its refusal message diverges. This issue is the net-new, surviving cause.

Traces: codecommit.pull-request-approval-rule-lifecycle (assertion at check line 86: expected the "No approval rule exists with the following name: ..." message, got "The specified approval rule does not exist.").

## Evidence
Check codecommit.pull-request-approval-rule-lifecycle, [mismatch]:
  File "check_codecommit_pull_request_approval_rule_lifecycle.py", line 86, in run
    assert message == (
  AssertionError: The specified approval rule does not exist.

Expected (AWS), for request approvalRuleName=<name>:
  code    = ApprovalRuleDoesNotExistException (HTTP 400)
  message = "No approval rule exists with the following name: <name>. Verify that you have provided the correct name, and that you have provided the ID of the pull request where this rule has been applied."

Actual (emulator):
  code    = ApprovalRuleDoesNotExistException (HTTP 400)  <- correct
  message = "The specified approval rule does not exist."  <- the Smithy shape's `doc` string, verbatim

Smithy: ApprovalRuleDoesNotExistException { errorKind: client, httpError: 400, members: { message -> Message }, doc: "The specified approval rule does not exist." }; bound as an error of UpdatePullRequestApprovalRuleContent (input: pullRequestId required, approvalRuleName required @length 1..100, newRuleContent required @length 1..3000).

Everything before the refusal matched AWS: CreatePullRequestApprovalRule surfaced the rule on GetPullRequest with its approvalRuleId and content, UpdatePullRequestApprovalRuleContent changed the content and the ruleContentSha256, and DeletePullRequestApprovalRule removed it from pullRequest.approvalRules.

## Steps to Reproduce
1. Boot the emulator and point a codecommit client at it.
2. CreateRepository, CreateCommit on main, CreateBranch 'feature' + a commit on it, then CreatePullRequest feature -> main.
3. CreatePullRequestApprovalRule(pullRequestId, approvalRuleName=<name>, approvalRuleContent={"Version":"2018-11-08","Statements":[{"Type":"Approvers","NumberOfApprovalsNeeded":1}]}).
4. DeletePullRequestApprovalRule(pullRequestId, approvalRuleName=<name>).
5. Call UpdatePullRequestApprovalRuleContent(pullRequestId, approvalRuleName=<name>, newRuleContent=<any valid rule>).
6. Observe HTTP 400 ApprovalRuleDoesNotExistException with Message "The specified approval rule does not exist."; AWS returns "No approval rule exists with the following name: <name>. Verify that you have provided the correct name, and that you have provided the ID of the pull request where this rule has been applied."
7. Re-replay codecommit.pull-request-approval-rule-lifecycle to confirm.
