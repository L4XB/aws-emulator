Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected|_poll_stable#42|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 19b91fa0864f0e69d26d5ff03b73a3c9c2f3d644

# elbv2: the CloudFormation ListenerRule priority-collision update lifecycle reaches no verdict — the stack/ALB produce no observable step inside the check budget

> _Note: this issue was identified against the code base at commit `19b91fa0864f0e69d26d5ff03b73a3c9c2f3d644`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: a CloudFormation UpdateStack that moves an AWS::ElasticLoadBalancingV2::ListenerRule onto a priority another rule on the same listener already holds never produces an observable outcome, so neither the refusal/rollback nor the positive control (same rule to a free priority) can be observed.

AWS: ELBv2 refuses a rule priority that is already taken on the same listener. Smithy (elasticloadbalancingv2): CreateRule and SetRulePriorities both model PriorityInUseException — errorKind client, HTTP 400, awsQueryError code `PriorityInUse`, documented "The specified priority is in use." Driven through CloudFormation (recorded behavior for the event/rollback sequencing; the model only covers the ELBv2 refusal itself): the colliding UpdateStack fails the ListenerRule resource, the stack emits an `UPDATE_FAILED` event for that logical resource whose `ResourceStatusReason` carries the fixed text `HandlerErrorCode: AlreadyExists` (the surrounding elbv2 prose is variable; `AlreadyExists` is the fixed CloudFormation HandlerErrorCode), and the stack settles at `UPDATE_ROLLBACK_COMPLETE`. The rollback is total: the rule keeps the SAME RuleArn, keeps its original Priority, keeps its original fixed-response MessageBody, the other rule's Priority is undisturbed, and the ALB keeps serving the pre-update status/body on the matching path. A following UpdateStack that moves the same rule to a FREE priority succeeds — stack `UPDATE_COMPLETE`, same RuleArn, the new Priority read back by DescribeRules, and the new fixed-response body served at the load balancer's published DNS name. (Priorities, bodies and ARNs above are template/state values, not literals from any one run.)

Emulator: nothing at all is produced. The check is killed at its budget with `Error: Check timed out after 60.0s` before any assertion is reached, so none of create_stack -> CREATE_COMPLETE, the colliding update's `UPDATE_ROLLBACK_COMPLETE`, the `HandlerErrorCode: AlreadyExists` UPDATE_FAILED reason for the rule, the preserved RuleArn/Priority/MessageBody, nor the free-priority `UPDATE_COMPLETE` is observable. The stack either never leaves `*_IN_PROGRESS` for a terminal status, or the ALB's published DNSName answers nothing on the rule's path so the first convergence poll never returns — the replay cannot distinguish these, and both are emulator-side.

Why: a client that deploys ELBv2 listener rules through CloudFormation relies on a colliding priority being refused and rolled back cleanly. Against this emulator such a deploy hangs with no terminal stack status and no failure event, so infrastructure tooling (CloudFormation waiters, CDK, Terraform-style converge loops) blocks indefinitely instead of surfacing `AlreadyExists`/`PriorityInUse`, and a client cannot tell a rejected rule move from a successful one — nor can it verify that the failed update left the live routing unchanged.

Fix: the CloudFormation `AWS::ElasticLoadBalancingV2::ListenerRule` resource handler's UPDATE path (duplicate-priority detection, the `UPDATE_FAILED` event with `HandlerErrorCode: AlreadyExists`, and stack transition to `UPDATE_ROLLBACK_COMPLETE` with full property restore), the elbv2 rule state's duplicate-priority refusal (`PriorityInUse`, HTTP 400) behind CreateRule/SetRulePriorities, and the ALB request-routing data plane that must serve a rule's fixed-response action at the load balancer's published DNSName so convergence is observable. Adjacent open issues (20261209T022159Z-elbv2-2-net-new-causes-the-cfn-rule.md, 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md) describe neighbouring causes but do not carry this check's replay key.

Traces: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected

## Evidence
Expected (AWS): create_stack -> CREATE_COMPLETE; GET <alb-dns>/a serves the priority-10 rule's fixed response (200, body a1) stably; UpdateStack moving that rule to the taken priority 20 -> stack StackStatus `UPDATE_ROLLBACK_COMPLETE`, a stack event with LogicalResourceId of the rule, ResourceStatus `UPDATE_FAILED` and a ResourceStatusReason containing `HandlerErrorCode: AlreadyExists` (ELBv2's own refusal for the same condition is HTTP 400 / `PriorityInUse`, "The specified priority is in use."); after rollback DescribeRules shows the same RuleArn with Priority unchanged ('10') and the original MessageBody, the other rule still at '20', and the wire still serves 200/a1; a further UpdateStack to the free priority 15 -> `UPDATE_COMPLETE`, same RuleArn, Priority '15', wire serves 200/a2.

Actual (emulator): `[mismatch] elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected — Error: Check timed out after 60.0s`. No stack reached a terminal status, no UPDATE_FAILED event or HandlerErrorCode was observed, and no HTTP answer from the ALB was recorded; the check never got past its first convergence wait, so zero of the above assertions were evaluated.

## Steps to Reproduce
1. cloudformation.create_stack with a template owning a VPC, two subnets in two AZs, IGW + default route, a security group allowing TCP 80, an internet-facing application load balancer, an HTTP:80 listener with a fixed-response 404 default action, and two ListenerRules on that listener: RuleA at Priority 10 and RuleB at Priority 20, both with condition path-pattern /a and distinct fixed-response 200 bodies.
2. Wait for CREATE_COMPLETE; read the stack Outputs (ALB DNSName, ListenerArn, RuleA/RuleB ARNs) and confirm GET http://<DNSName>/a stably serves 200 with RuleA's body (priority 10 wins).
3. UpdateStack with the same template but RuleA's Priority changed to 20 (RuleB's priority) and RuleA's body changed.
4. Expect StackStatus `UPDATE_ROLLBACK_COMPLETE`, an `UPDATE_FAILED` event for RuleA whose ResourceStatusReason contains `HandlerErrorCode: AlreadyExists`, RuleA's ARN/Priority/body unchanged in DescribeRules, RuleB still at priority 20, and the wire still serving the original body.
5. UpdateStack again with RuleA at the free Priority 15 and the new body; expect `UPDATE_COMPLETE`, the same RuleA ARN at Priority 15, and the new body served.
Observed: the run is killed at the 60 s check budget before step 2 completes — no terminal stack status, no rule event and no HTTP answer.
