Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes ecs-register-task-definition-restart-attempt-period-bounds ecs-register-task-definition-restart-policy-ignored-exit-codes-limit ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Key: ecs|RegisterTaskDefinition|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 39f670ffd7a7d5f0e814e82ef18effc9e9292957

# ECS stores availabilityZoneRebalancing ENABLED and truncates the systemControls refusal

> _Note: this issue was identified against the code base at commit `39f670ffd7a7d5f0e814e82ef18effc9e9292957`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
THREE net-new causes: the emulator reports a service's availabilityZoneRebalancing as ENABLED where AWS reports DISABLED (on both the UpdateService response and every later DescribeServices), and RegisterTaskDefinition's systemControls refusal drops the closing sentence of AWS's message.

Cause 1 of 3: UpdateService answers 200 with service.availabilityZoneRebalancing = 'ENABLED' for a service AWS reports as 'DISABLED'. AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): UpdateService input and Service output carry availabilityZoneRebalancing -> AvailabilityZoneRebalancing, an enum whose only values are ENABLED and DISABLED; the model states no default, so the effective default is recorded behavior only — the recordings show a service that never requested rebalancing reporting DISABLED, and an UpdateService that does not mention the member leaving it DISABLED rather than flipping it on. Emulator: 'ENABLED'. Replay detail verbatim: "$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". Status 200 on both sides, body-only. Fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#5 (cluster also covers that fixture's step task#11 and ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair steps task#15 and task#17).

Cause 2 of 3: DescribeServices replays the same wrong value, so the defect is in the stored service record rather than the UpdateService serializer. Emulator: "$.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". Fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#6 (cluster also covers ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#16).

Cause 3 of 3: RegisterTaskDefinition refuses a systemControls namespace outside the permitted prefixes with the right status (400) and error class, but the message is truncated: AWS closes the sentence with the quote-and-remediation tail "'. Change the value and try again.", the emulator stops after the closing bracket of the allowed-namespace list. AWS message template (fixed text, with the namespace taken from the request): "The 'systemControls' namespace <namespace> must start with ipc prefix 'fs.mqueue.' or network prefix 'net.' or be one of: [kernel.msgmax, kernel.msgmnb, kernel.msgmni, kernel.sem, kernel.shmall, kernel.shmmax, kernel.shmmni, kernel.shm_rmid_forced]'. Change the value and try again." — only <namespace> is variable (the recording's instance is vm.swappiness); the prefixes, the enumerated kernel namespaces and the trailing remediation sentence are all fixed. Emulator: the identical string minus the final "'. Change the value and try again.". Recorded behavior only for the text; Smithy confirms RegisterTaskDefinition models ClientException/InvalidParameterException at HTTP 400. Fixture ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes, step task#1 (cluster also covers ecs-register-task-definition-restart-attempt-period-bounds task#1/task#2, ecs-register-task-definition-restart-policy-ignored-exit-codes-limit#task#1 and ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#3).

Why: availabilityZoneRebalancing governs whether ECS relocates tasks to rebalance across AZs. A client that reads the service back to confirm rebalancing is off — or an IaC tool that diffs the service against its template — sees ENABLED and either reports spurious drift or writes the member back, and a client relying on the emulator to model AZ rebalancing behaviour draws the opposite conclusion from AWS about what the service will do. For the refusal, code that matches or displays AWS's message text (including the remediation sentence operators are told to act on) does not match, so the refusal is reported differently than on AWS.

Fix: for causes 1-2, the service-state default and the UpdateService handler's handling of an omitted availabilityZoneRebalancing in the ecs crate (the value DescribeServices replays); for cause 3, the systemControls validation message in the RegisterTaskDefinition validation path, which must emit AWS's full sentence including the trailing remediation clause.

Nearest open issues, none of which owns these clusters: 20261216T235015Z-ecs-parameter-refusals-answer-aws-s-error-class.md and 20261219T053758Z-ecs-request-validation-diverges-createservice-strategy-limit-message.md report other emulator-authored refusal messages. Replay reports owned_by EMPTY for all three clusters here.

Traces: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5, ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#6, ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes#task#1.

## Evidence
Cause 1 — fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#5, UpdateService, status 200 expected / 200 actual. Detail verbatim: "$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". Key: service=ecs|UpdateService|status=200->200|keys=$.service.availabilityZoneRebalancing; affected_count 4 (ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5 and #task#11, ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#15 and #task#17).

Cause 2 — same fixture, step task#6, DescribeServices, 200/200. Detail: "$.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')"; affected_count 2 (also ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#16).

Cause 3 — fixture ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes, step task#1, RegisterTaskDefinition, status 400 expected / 400 actual, error class matches; only $.message diverges. Detail verbatim: "$.message: value_mismatch (expected \"The 'systemControls' namespace vm.swappiness must start with ipc prefix 'fs.mqueue.' or network prefix 'net.' or be one of: [kernel.msgmax, kernel.msgmnb, kernel.msgmni, kernel.sem, kernel.shmall, kernel.shmmax, kernel.shmmni, kernel.shm_rmid_forced]'. Change the value and try again.\", got \"The 'systemControls' namespace vm.swappiness must start with ipc prefix 'fs.mqueue.' or network prefix 'net.' or be one of: [kernel.msgmax, kernel.msgmnb, kernel.msgmni, kernel.sem, kernel.shmall, kernel.shmmax, kernel.shmmni, kernel.shm_rmid_forced]\")". affected_count 5. Fixed vs variable: everything in the sentence is fixed text except the offending namespace, which is copied from the request's systemControls entry (here vm.swappiness); the emulator's divergence is the omitted trailing "'. Change the value and try again.".

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#5: call UpdateService on the EC2 service without naming availabilityZoneRebalancing and read service.availabilityZoneRebalancing in the 200 response — AWS reports DISABLED, the emulator reports ENABLED.
4. Step task#6: DescribeServices on the same service and confirm the stored record also reports ENABLED.
5. Fixture ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes, step task#1: RegisterTaskDefinition with a container systemControls namespace outside the ipc/network prefixes and the permitted kernel list, and compare the 400 response's message with AWS's — the emulator's string stops after the allowed-namespace list and omits the closing "'. Change the value and try again.".
