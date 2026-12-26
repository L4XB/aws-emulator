Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__elbv2__sns__sqs.obs-elbv2-2-alb-idle-silence-then-target-5xx-drives-alarm-through-sns-to-sqs
Issue-Key: cloudwatch__ec2__elbv2__sns__sqs.obs-elbv2-2-alb-idle-silence-then-target-5xx-drives-alarm-through-sns-to-sqs|_body#1|AssertionError|assert (status, body) == (500, expect), (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ec2: an instance's user-data program that writes and starts a PYTHON server is never run, so the instance listens on nothing and an ALB in front of it answers its own 502 instead of the target's response

> _Note: this cause was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was cause 2 of 2 of `20261216T215331Z-cloudwatch-ec2-elbv2-sns-sqs-the-load-balancer.md`. Cause 1 of that issue (a load-balancer-generated status carried no body, so an ELB 5xx could not be told from a target 5xx) is fixed and that report now sits under `issues/things-that-now-work/`; this cause is unfixed and is re-filed here so its check is not recorded as working. Its `Issue-Key` line and its `Issue-Trace-Ids` entry moved with it._

> _The check is cross-service (its id leads with the composite token `cloudwatch__ec2__elbv2__sns__sqs`); the diverging component is the Amazon EC2 guest, so it is filed here under service 'ec2'._

## Operation
RunInstances (the user-data program its boot performs)

## Description
The filed cause said the Elastic Load Balancing v2 data plane "replaces the target's status and discards its body", so a target's own `500` arrives as `502` with an empty body. That is not where the divergence is: the pass-through is implemented and pinned —
`services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/service/instance_target.rs` answers the client with the TARGET's own status, media type and bytes, and that crate's `tests/all/alb_instance_target.rs` drives it end to end (a guest's `200` document, another document of the same root, and the guest's own `404`).

AWS: an instance launched with user data that writes an HTTP server and starts it serves that server's own responses on the port the registration receives traffic on, so a load balancer forwarding to it answers the client with the target's status and body — recorded here as a `500` carrying the server's own payload. The load balancer's own `502` is reserved for a target it cannot connect to or whose reply is malformed.

Emulator: the registered instance is listening on NOTHING, so the forward finds no server and the load balancer answers its own `502` (now carrying the load balancer's own `502 Bad Gateway` page). The recorded launch's user data writes a Python program and runs it:

```
#!/bin/bash
cat > /opt/sim2real_srv.py <<'PYEOF'

import http.server
...
```

and the Amazon EC2 guest performs no run of the interpreter over a program the guest itself wrote: `services/service-com-amazonaws-ec2-amazonec2/src/state/guest_services.rs` performs the distribution's packaged servers (`yum install` + `systemctl start httpd`/`nginx`) and the interpreter's own module invocation (`python3 -m http.server`) and nothing else of the interpreter, which that crate's `tests/all/instance_guest_unperformed_program.rs` pins as the rule ("the interpreter handed a program the GUEST wrote, which this emulator performs nothing of"). The boot records the command as unperformed, the guest's listening ports are therefore not known, and the data plane has no target response to pass on.

Why: every scenario whose target is a workload the launch's own user data deploys — the ordinary way an EC2-backed target group is filled — is answered by the load balancer rather than by the workload. The target-5xx half of the `AWS/ApplicationELB` attribution (`HTTPCode_Target_5XX_Count`, and any alarm, notification or queue delivery built on it) cannot be exercised at all, because no status of a target's own is ever produced.

The ONE blocker, for whoever picks this up: answering the request means RUNNING the guest's own program, and the contained Python engine this workspace embeds lives in the Lambda service crate (`services/service-com-amazonaws-lambda-awsgirapiservice/src/state/execution/python`, with that crate's own `posix`, `_thread` and socket replacements under it). That crate already depends on `service-com-amazonaws-ec2-amazonec2`, so the EC2 crate cannot depend on it, and every service that already runs such a program on a guest (Systems Manager's `state/guest_python.rs`, Amazon ECS's `state/container_python.rs`, Elastic Beanstalk's `state/python_program.rs`) sits above that edge and supplies its interpreter into a session it opens with a request's own context. The EC2 BOOT path has no such caller: `state/instance_boots.rs` performs the user-data program under the store's own guard with no engine handle. Writing a status and a body for a server that never ran would be an outcome no engine produced, so it is not a fix.

What is left to do: a seam by which the crate that owns the interpreter hands the EC2 guest one — registered into the shared engine and read at boot the way `state/guest_aws_cli/objects.rs` already reads the object stores it was attached (`attach_guest_object_stores`) — and, in the EC2 crate, the layering of those programs under the guest's own (`state/guest_services::installed_programs`, already layered for the boot in `state/guest_console.rs`) so a program the user data starts binds its port through `GuestServer::served_by_program` and answers through `::service_common::posix_shell_session::SERVING_LAYER_MODULE`, exactly as the three services above do. The serving layer, the `ServedProgram` handle and the `bound_served_programs` hand-off are already shared workspace code; what is missing is the interpreter on the boot's own session.

Related but NOT covering this check: `20261110T192713Z-cloudwatch-ec2-elbv2-an-alb-answers-http-502.md` reports the same shape (an ALB answering 502 for an instance target the emulator reports healthy) for four OTHER checks of the `cloudwatch__ec2__elbv2` suite and carries their replay keys, not this one; `20261217T011029Z-cloudwatch-ec2-elbv2-the-alb-listener-never-forwards.md` is the same shape for one more. Fix them together.

## Evidence
From the `simparity-behavioral-aws-v1` replay against the emulator built from this checkout:

```
AssertionError: request 0 must be the target's own 500, got 502 b'<html>\n<head><title>502 Bad Gateway</title></head>\n<body>\n<center><h1>502 Bad Ga'
```

Expected: `(500, <the server's own payload>)` — the status and body the instance's own program answered with.

A diagnostic build of the elbv2 data plane (not merged) reported, for the forward that is answered `502`, that the resolved instance's guest holds NO listening ports at all and that its stored user data is the `cat > /opt/sim2real_srv.py <<'PYEOF' … import http.server …` script above.

## Steps to Reproduce
1. ec2 `RunInstances` with user data that writes a Python HTTP server to a file (`cat > /opt/srv.py <<'PYEOF' … PYEOF`) whose handler answers `500` with a payload, and starts it with the interpreter (`python3 /opt/srv.py 80 &`); wait for `instance_running`.
2. elbv2: create an ALB, an HTTP:80 target group in the same VPC and a listener forwarding to it; `RegisterTargets` with that instance id.
3. GET the listener. Observed: `502` with the load balancer's own error page. Expected: the target's own `500` and its payload.

Replay: cloudwatch__ec2__elbv2__sns__sqs.obs-elbv2-2-alb-idle-silence-then-target-5xx-drives-alarm-through-sns-to-sqs.
