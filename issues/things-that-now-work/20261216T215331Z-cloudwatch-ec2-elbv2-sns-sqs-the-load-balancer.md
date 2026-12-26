Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__elbv2__sns__sqs.obs-elbv2-2-alb-elb-5xx-alarm-notification-to-queue-without-policy-denied
Issue-Key: cloudwatch__ec2__elbv2__sns__sqs.obs-elbv2-2-alb-elb-5xx-alarm-notification-to-queue-without-policy-denied|_body#1|AssertionError|assert status == 503 and b"503 Service Temporarily Unavailable" in body, (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudwatch__ec2__elbv2__sns__sqs: the load balancer serves empty bodies — its own 503 has no body and a target's 500 is rewritten to 502

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: cause 1 of 2 is FIXED — every answer the load balancer generates itself now carries the load balancer's own error page, rendered once in the elbv2 crate's `src/service/generated_error_page.rs` and carried by the one constructor those answers are built from (`Served::status`). Cause 2 of 2 is NOT this service's defect and is UNFIXED: the data plane's pass-through of a target's own status and body is implemented and pinned (`tests/all/alb_instance_target.rs`), and the `502` the recorded check reads is the load balancer's own answer for a registration nothing is listening behind — the instance's user-data program writes and starts a PYTHON server, which the Amazon EC2 guest performs no run of. That cause is re-filed, with its `Issue-Key` line and its `Issue-Trace-Ids` entry, as `issues/things-that-do-not-work/20261217T120000Z-ec2-an-instance-user-data-python-server-is-never-run-so-an-alb-answers-502.md`, so its check is not recorded as working._

## Operation
CreateLoadBalancer

## Description
Two independent causes in the emulated Application Load Balancer's data path; both block the ELB 5xx alarm scenarios that depend on telling the LB's own error from the target's.

Cause 1 of 2 — the load balancer's own 503 carries no body.
AWS: when an ALB has no healthy target it answers the client itself with HTTP 503 and its own error page, whose body contains the line '503 Service Temporarily Unavailable'. This body is what distinguishes an ELB-generated 5xx (counted in HTTPCode_ELB_5XX_Count) from a target-generated one.
Emulator: answers 503 with an empty body (b'').
Why: a client (or an alarm scenario) that inspects the body to attribute a 5xx to the load balancer rather than the target cannot do so, so ELB-5xx-driven alarms cannot be exercised.
Fix: the ALB-generated error response in the elbv2 data-plane listener.
Traces: cloudwatch__ec2__elbv2__sns__sqs.obs-elbv2-2-alb-elb-5xx-alarm-notification-to-queue-without-policy-denied.

Cause 2 of 2 — a target's own 500 is served as a 502 with an empty body.
AWS: when a registered target answers 500 with its own body, the ALB passes that status and body through to the client unchanged (and counts it as HTTPCode_Target_5XX_Count); 502 is reserved for a malformed or unreachable target response.
Emulator: the request comes back as 502 with an empty body, replacing the target's status and discarding its body.
Why: target errors are indistinguishable from gateway errors, so target-5xx alarms and any client that reads the upstream error payload see the wrong thing.
Fix: response pass-through (status and body) from the registered target in the elbv2 data-plane listener.
Traces: cloudwatch__ec2__elbv2__sns__sqs.obs-elbv2-2-alb-idle-silence-then-target-5xx-drives-alarm-through-sns-to-sqs.

## Evidence
Cause 1: 'the load balancer must answer its own 503, got 503 b\'\'' — expected the body to contain '503 Service Temporarily Unavailable'.
Cause 2: "request 0 must be the target's own 500, got 502 b''" — expected (500, <the target's body>).

## Steps to Reproduce
1. Create an ALB with a target group holding no healthy target and GET the listener — the 503 arrives with an empty body.
2. Register a target that answers 500 with a body and GET the listener — the client receives 502 with an empty body instead of the target's 500 and body.
