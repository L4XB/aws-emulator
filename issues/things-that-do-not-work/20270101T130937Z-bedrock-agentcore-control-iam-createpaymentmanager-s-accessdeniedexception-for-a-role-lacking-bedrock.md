Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__iam.create-payment-manager-rejected-until-service-role-may-create-workload-identity
Issue-Key: bedrock-agentcore-control__iam.create-payment-manager-rejected-until-service-role-may-create-workload-identity|run#19|AssertionError|message.startswith("Access denied while creating workload identity.")
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 8c56517f918bdc44088508ab67357c014231baba

# CreatePaymentManager's AccessDeniedException for a role lacking bedrock-agentcore:CreateWorkloadIdentity omits the closing deny clause

> _Note: this issue was identified against the code base at commit `8c56517f918bdc44088508ab67357c014231baba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePaymentManager

## Description
Cause 1 of 1: the AccessDeniedException message CreatePaymentManager returns when its service role may not create the manager's workload identity is missing its final clause, so the refusal never states what denies the action. Failing check: bedrock-agentcore-control__iam.create-payment-manager-rejected-until-service-role-may-create-workload-identity.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model) — CreatePaymentManager (POST /payments/managers, success 202) models AccessDeniedException with @httpError 403; the message text itself is recorded behavior only. CreatePaymentManager creates the manager's workload identity as the role named in roleArn, so when that role's policy does not allow bedrock-agentcore:CreateWorkloadIdentity the call is refused 403 AccessDeniedException and the recorded message is a three-part sentence: it begins with the fixed text "Access denied while creating workload identity.", it names the action bedrock-agentcore:CreateWorkloadIdentity together with the principal and the workload identity it tried to create, and it CLOSES with a clause naming what denies the action, whose fixed tail is " denies it." (Hypothesis: the standard IAM tail, "...because no identity-based policy allows the <action> action" followed by the explicit-deny/SCP clause ending "denies it."). Fixed text in that message: "Access denied while creating workload identity.", "User: ", " is not authorized to perform: bedrock-agentcore:CreateWorkloadIdentity", the action name itself, and the closing " denies it.". Variable parts taken from the request and state: the role ARN (the request's roleArn), and the workload identity name, which is the request's `name` followed by '-' and the ten lowercase-alphanumeric characters the service draws for the attempt.

Emulator: the refusal does carry code AccessDeniedException and does begin with "Access denied while creating workload identity." and name the action, but the sentence stops after the identity-based-policy clause — it ends "...because no identity-based policy allows the bedrock-agentcore:CreateWorkloadIdentity action for workload identity '<name>'." with no closing " denies it." clause at all. Observed verbatim: "Access denied while creating workload identity. User: arn:aws:iam::<account>:role/<role> is not authorized to perform: bedrock-agentcore:CreateWorkloadIdentity because no identity-based policy allows the bedrock-agentcore:CreateWorkloadIdentity action for workload identity '<manager>-<10 chars>'." (the account, role name and identity name are per-run values; the defect is the absent terminal clause, not those values).

Why: a client or operator parsing the refusal to learn WHY the create was denied gets only half the diagnosis — the emulator's sentence never distinguishes "no identity-based policy allows it" from an explicit deny or an SCP, and tooling that matches the documented message tail (or presents it to an operator to fix the role policy) sees a message AWS never writes.

Fix: the AccessDeniedException message construction in the CreatePaymentManager handler's authorization path (the code in the bedrock-agentcore-control crate that renders the workload-identity permission refusal), so the message is emitted with its full three-part form including the closing deny clause.

Traces: bedrock-agentcore-control__iam.create-payment-manager-rejected-until-service-role-may-create-workload-identity.

## Evidence
Expected (AWS): CreatePaymentManager with a role whose inline policy grants only bedrock-agentcore:DeleteWorkloadIdentity and bedrock-agentcore:GetWorkloadAccessToken is refused 403 AccessDeniedException, with a message that starts "Access denied while creating workload identity.", contains "bedrock-agentcore:CreateWorkloadIdentity", names the workload identity it tried to create as <name>-<ten characters>, and ENDS with " denies it.".

Actual (emulator): code AccessDeniedException, but the message ends at the identity-based-policy clause. Replay assertion: AssertionError: the refusal did not name bedrock-agentcore:CreateWorkloadIdentity: "Access denied while creating workload identity. User: arn:aws:iam::000000000000:role/sim2real-xsvc-pmcreate-9c930f17239e is not authorized to perform: bedrock-agentcore:CreateWorkloadIdentity because no identity-based policy allows the bedrock-agentcore:CreateWorkloadIdentity action for workload identity 'sim2realcw6abdbf7ba997-d8t6xlo7hg'." — the assertion that failed is message.endswith(" denies it.").

## Steps to Reproduce
1. iam.CreateRole with a trust policy allowing bedrock-agentcore.amazonaws.com to sts:AssumeRole.
2. iam.PutRolePolicy on that role granting only bedrock-agentcore:DeleteWorkloadIdentity on the workload-identity-directory/default (and its /workload-identity/*) plus bedrock-agentcore:GetWorkloadAccessToken — deliberately NOT bedrock-agentcore:CreateWorkloadIdentity.
3. bedrock-agentcore-control.CreatePaymentManager(name=<manager>, authorizerType='AWS_IAM', roleArn=<that role>).
4. Read the Error.Message of the returned AccessDeniedException: it stops after "...action for workload identity '<manager>-<10 chars>'." instead of closing with the deny clause ending " denies it.".
