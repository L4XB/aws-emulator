Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected|_poll_stable#42|Timeout|time.sleep(interval_s)
Issue-Commit: c088322033cd942eba2c009516665e1472d2b42c

# elbv2: the CFN rule-priority-collision scenario reaches no verdict — the ALB stack/data plane produces no observable step inside the 60 s check budget

> _Note: this issue was identified against the code base at commit `c088322033cd942eba2c009516665e1472d2b42c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetRulePriorities

## Description
Cause 1 of 1: a CloudFormation-deployed ALB whose listener carries two path-pattern ListenerRules never reaches an observable step, so the whole priority-collision rollback contract is ungraded. Failing check: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected.

AWS: the scenario it exercises is (a) the stack reaches CREATE_COMPLETE and the ALB's published DNSName serves the higher-precedence rule's fixed response — GET http://<DNSName>/a answers 200 with the body of the rule at the numerically lower Priority — and (b) an UpdateStack that moves that rule onto a priority already held by the sibling rule is refused by ELBv2 and rolled back: the stack ends UPDATE_ROLLBACK_COMPLETE, the rule resource records an UPDATE_FAILED event whose reason carries CloudFormation's closed handler vocabulary `HandlerErrorCode: AlreadyExists`, and the rule keeps its original ARN, its original Priority and the body it already served. Smithy (com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10): SetRulePriorities declares error PriorityInUseException (awsQueryError code `PriorityInUse`, HTTP 400) — a priority already in use on the listener is the modeled refusal; AWS words it "The specified priority is in use." with the fixed text and the priority taken from the request. Nothing in the model makes any of these steps slow; in AWS the only slow part is physical ALB provisioning, which the check budgets separately (900 s for a stack operation, 420 s for data-plane convergence).

Emulator: the replay produces no verdict at all — the check is killed by the harness at its 60 s cap ("Error: Check timed out after 60.0s") before any of its own waits expire. Nothing is asserted: not CREATE_COMPLETE, not the first stable 200/"a1" at the published DNSName, not the UPDATE_ROLLBACK_COMPLETE, not the HandlerErrorCode, not the unchanged rule ARN/priority/body, and not the positive control that moves the same rule to a free priority. The emulator is the only thing being waited on in that window (DescribeStacks, DescribeStackEvents, DescribeRules and plain HTTP GETs against the address CreateLoadBalancer published), so whichever of those never converges, the stall is the emulator's.

Why: a client cannot tell whether a colliding ListenerRule priority is refused at all. In AWS a bad priority update is a bounded, rolled-back failure that leaves live routing byte-identical; against the emulator the operator sees a scenario that simply never settles, so a template that would be rejected in AWS cannot be distinguished from one that deploys, and the rolled-back-but-unchanged guarantee (same rule ARN, same priority, same served body) is unverifiable.

Fix: the ALB listener/rule path and the address the control plane publishes for it — the elbv2 load-balancer data plane reached via the DNSName returned by CreateLoadBalancer, the listener-rule precedence/priority evaluation behind it, the PriorityInUse refusal in the rule-priority validation, and the CloudFormation ElasticLoadBalancingV2::ListenerRule update handler that must surface that refusal as `HandlerErrorCode: AlreadyExists` and roll the rule back unchanged. Related open issues that do NOT cover this check: 20261206T232043Z-elbv2-three-alb-data-plane-scenarios-zonal-dns.md (it carries deploy-elbv2-1-rule-update-tg-replace-deletion-protection, a different check) and 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md (the unserved DNSName authority); if the published-address defect is the stall here, this check must still be re-replayed to confirm the priority-collision contract itself.

Traces: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected.

## Evidence
Expected (AWS): create → stack CREATE_COMPLETE and 5 consecutive GET http://<AlbDns>/a answering 200 with the lower-priority rule's MessageBody; colliding-priority UpdateStack → stack UPDATE_ROLLBACK_COMPLETE, a RuleA UPDATE_FAILED event whose ResourceStatusReason contains `HandlerErrorCode: AlreadyExists` (ELBv2 refusing with PriorityInUse, HTTP 400), RuleA's ARN unchanged, DescribeRules reporting its original Priority and original fixed-response body, the sibling rule's priority undisturbed, and the wire still serving the original body; free-priority UpdateStack → UPDATE_COMPLETE, same RuleA ARN, new Priority, new body served.

Actual (emulator): "[mismatch] elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected — Error: Check timed out after 60.0s". The check is cut off while still waiting on emulator responses (its own budgets are 900 s per stack operation and 420 s for data-plane convergence, neither of which was reached), so no status, no error code and no served body were ever observed.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Replay check elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected: CreateStack a template owning its VPC/IGW/subnets/SG plus an internet-facing ALB, an HTTP:80 listener with a fixed-response 404 default, RuleA (Priority 10, path /a, fixed 200 "a1") and RuleB (Priority 20, path /a, fixed 200 "b1").
3. Wait for CREATE_COMPLETE, then GET http://<Outputs.AlbDns>/a repeatedly and observe whether 200/"a1" is ever served.
4. UpdateStack with RuleA Priority 20 and body "a2"; observe the final stack status, the RuleA UPDATE_FAILED ResourceStatusReason (HandlerErrorCode) and DescribeRules for RuleA/RuleB.
5. UpdateStack with RuleA Priority 15 and body "a2" and observe UPDATE_COMPLETE, the unchanged RuleA ARN and the newly served body.
Observed: step 3 onward never produces a verdict — the check is killed at the harness's 60 s cap.
