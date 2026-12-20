Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-template-applied-approval-rule-update-refused
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-template-applied-approval-rule-update-refused
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetPullRequest|2xx->2xx|$.pullRequest.approvalRules[*]
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# GetPullRequest omits the pull request's own approval rule once a template rule is attached

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPullRequest

## Description
ONE root cause. Cause 1 of 1: GetPullRequest returns only the template-originated approval rule for a pull request that also carries a rule created directly on it, so the pull request's own rule disappears from the response.

AWS: GetPullRequest returns PullRequest.approvalRules as the FULL list of approval rules on the pull request. A rule created with CreatePullRequestApprovalRule appears with its approvalRuleName, its approvalRuleContent, its approvalRuleId, its ruleContentSha256 and NO originApprovalRuleTemplate member; a rule applied from an approval rule template appears additionally with originApprovalRuleTemplate {approvalRuleTemplateId, approvalRuleTemplateName}. The two coexist - attaching a template rule does not displace a directly created rule, and a refused update to a template-applied rule leaves both in place. Recorded behavior for this fixture: approvalRules has TWO entries, the directly created rule (name 'own-review', content a Version 2018-11-08 Approvers statement with NumberOfApprovalsNeeded 2, with ruleContentSha256 matching that content) followed by the template-originated rule with its originApprovalRuleTemplate block. (Smithy: GetPullRequest output pullRequest -> PullRequest @required; approval-rule ids, creationDate, lastModifiedDate and lastModifiedUser are generated values and are not asserted.)
Emulator: approvalRules has ONE entry - only the template-originated rule. The directly created rule is absent from the response entirely: the replay reports $.pullRequest.approvalRules[0] as the template rule where the recording has 'own-review', and the second expected element as unmatched.
Why: a client reading a pull request to decide whether it can be merged sees a smaller approval-rule set than AWS has, so a rule that must be satisfied is invisible - approval evaluation, merge gating and any UI listing the rules are all computed against incomplete state. It also makes the refused-update scenario unverifiable, because the rule the update targeted cannot be read back at all.
Fix: the pull-request approval-rule state - GetPullRequest's serializer (or the state it reads) must return every approval rule attached to the pull request, both directly created and template-originated, not just the template-originated ones, and must preserve the directly created rule when a template rule is attached or a template-rule update is refused.
Traces: codecommit-template-applied-approval-rule-update-refused#task#12.

Not covered by any open issue: 20261029T180833Z-codecommit-updatepullrequestapprovalrulecontent-stub.md concerns the UpdatePullRequestApprovalRuleContent operation answering as an unimplemented stub, not GetPullRequest's response content, and carries no replay key for this step; 20261209T140712Z-codecommit-pull-request-and-batch-operations-return-the.md owns the separate GetPullRequest content/sha divergence at pull-request-approval-rule-content-update-and-stale-hash#task#9 and holds no key for this fixture.

## Evidence
Wire corpus replay 'simparity-wire-aws-v1' against the emulator built from this checkout (emulator_up true, bootstrap_signal false, 1216 steps, 1141 passed, 75 mismatched, score 93.8%). Verdict 'mismatch', expected_status 200, actual_status 200; diverging keys $.pullRequest.approvalRules[0] and $.pullRequest.approvalRules[1].

codecommit-template-applied-approval-rule-update-refused#task#12 (GetPullRequest):
- expected approvalRules[0]: the directly created rule - approvalRuleName 'own-review', approvalRuleContent '{"Version":"2018-11-08","Statements":[{"Type":"Approvers","NumberOfApprovalsNeeded":2,"ApprovalPoolMembers":["arn:aws:iam::000000000000:user/release-approver"]}]}', ruleContentSha256 matching that content, no originApprovalRuleTemplate; creationDate/lastModifiedDate/lastModifiedUser shaped-not-asserted.
- expected approvalRules[1]: the template-originated rule, with originApprovalRuleTemplate {approvalRuleTemplateId, approvalRuleTemplateName}.
- actual approvalRules: a single element, the template-originated rule (approvalRuleName equal to the template name, approvalRuleContent carrying DestinationReferences ['refs/heads/main'] and NumberOfApprovalsNeeded 1, originApprovalRuleTemplate present). The 'own-review' rule appears nowhere in the response.

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json - GetPullRequest input pullRequestId @required, output pullRequest -> PullRequest @required; errors InvalidPullRequestIdException / PullRequestDoesNotExistException / PullRequestIdRequiredException (client, 400 [defaulted]).

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout; point an AWS client at its data listener.
2. Create a repository with a commit on 'main' and a second branch, and create an approval rule template whose content targets refs/heads/main; associate the template with the repository.
3. Open a pull request from the second branch into main (the template rule is applied to it).
4. Call create_pull_request_approval_rule(pullRequestId=<id>, approvalRuleName='own-review', approvalRuleContent=<a valid Approvers statement>), then attempt update_pull_request_approval_rule_content on the TEMPLATE-originated rule (AWS refuses it).
5. Call get_pull_request(pullRequestId=<id>) and inspect pullRequest.approvalRules: AWS returns both 'own-review' and the template-originated rule; the emulator returns only the template-originated rule.
6. Re-replay codecommit-template-applied-approval-rule-update-refused#task#12; it must pass.
