Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers ecs-register-task-definition-awsvpc-refuses-container-hostname ecs-register-task-definition-refuses-success-dependency-on-essential-container ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes ecs-register-task-definition-restart-attempt-period-bounds ecs-register-task-definition-restart-policy-ignored-exit-codes-limit ecs-container-health-check-upper-bounds ecs-register-task-definition-health-check-bounds ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected ecs-task-set-epoch-millisecond-timestamps
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes
Issue-Related: 20261216T235015Z-ecs-task-definition-responses-omit-the-derived-requiresattributes.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 39f670ffd7a7d5f0e814e82ef18effc9e9292957

# ECS task-definition responses derive the wrong requiresAttributes capability set

> _Note: this issue was identified against the code base at commit `39f670ffd7a7d5f0e814e82ef18effc9e9292957`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
NINE net-new causes, one root fault: the emulator does not derive TaskDefinition.requiresAttributes from the submitted containerDefinitions. Depending on the definition it omits individual derived entries, omits the whole list, or emits a lower docker-remote-api version than the submitted fields require — and because the defect is in the derivation/state rather than the serializer, DescribeTaskDefinition replays the same wrong list. Every cause below is a 200->200 body-only divergence; no status, error code or error message is in play for any of them.

AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): RegisterTaskDefinition output TaskDefinition.requiresAttributes -> RequiresAttributes, a list of Attribute whose `name` member is required; DescribeTaskDefinition returns the same stored list. The model documents requiresAttributes as the container-instance attributes required by the task but does NOT enumerate the derived names, so the name set itself is recorded behavior only. The recordings show AWS deriving, for every EC2/bridge task definition, one `com.amazonaws.ecs.capability.docker-remote-api.<minimum agent API version>` entry per feature floor implied by the submitted fields: a plain definition yields the base entry, and a definition that carries a container `healthCheck` additionally yields the higher entry that feature's minimum Docker Remote API version requires. The prefix `com.amazonaws.ecs.capability.docker-remote-api.` is fixed text; the trailing version is a value derived from the submitted fields, and the particular version strings in these recordings are instances of that template, not literal requirements.

Cause 1 of 9: RegisterTaskDefinition for an awsvpc definition returns a requiresAttributes list that is missing the base docker-remote-api entry. Emulator: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)'. Fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#3 (cluster also covers 6 further steps across the awsvpc/system-control/restart-policy register fixtures).

Cause 2 of 9: RegisterTaskDefinition for a definition carrying a container healthCheck omits the healthCheck-derived entry — the second list element. Emulator: '$.taskDefinition.requiresAttributes[1]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.29'}, got None)'. Fixture ecs-container-health-check-upper-bounds, step task#1.

Cause 3 of 9: DescribeTaskDefinition on that same revision replays the truncated list, confirming the stored definition — not just the register response — lacks the derived entry. Emulator: '$.taskDefinition.requiresAttributes[1]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.29'}, got None)'. Fixture ecs-container-health-check-upper-bounds, step task#6.

Cause 4 of 9: DescribeTaskDefinition for an awsvpc definition is missing the base docker-remote-api entry. Emulator: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (... got None)'. Fixture ecs-register-task-definition-awsvpc-refuses-container-hostname, step task#4 (cluster covers 5 further describe steps).

Cause 5 of 9: RegisterTaskDefinition for a health-check definition omits BOTH derived entries (base and healthCheck floor). Emulator: both '...docker-remote-api.1.21' and '...docker-remote-api.1.29' report 'missing (... got None)'. Fixture ecs-register-task-definition-health-check-bounds, step task#8.

Cause 6 of 9: DescribeTaskDefinition on those revisions returns the same two-entry gap. Fixture ecs-register-task-definition-health-check-bounds, step task#10.

Cause 7 of 9: DescribeTaskDefinition returns no requiresAttributes member at all for a definition AWS answers with the one-element derived list. Emulator: '$.taskDefinition.requiresAttributes: missing (expected [{'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}], got None)'. Fixture ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected, step task#5.

Cause 8 of 9: RegisterTaskDefinition emits a derived entry naming a LOWER Docker Remote API version than the submitted fields require — the list is present but its single element names the wrong floor. Emulator: '$.taskDefinition.requiresAttributes[0]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.18'})'. Fixture ecs-task-set-epoch-millisecond-timestamps, step task#4.

Cause 9 of 9: DescribeTaskDefinition replays that wrong version floor from state. Fixture ecs-task-set-epoch-millisecond-timestamps, step task#8.

Why: requiresAttributes is the contract a scheduler or client reads to decide which container instances can run a task. With entries missing or naming too low an agent API version, every container instance looks like a valid placement candidate and agent-version gating silently disappears; clients that pre-flight placement, diff task-definition revisions (CDK/CloudFormation drift detection) or assert on golden Register/DescribeTaskDefinition bodies disagree with AWS for every EC2-hosted definition, and a definition requiring a newer agent is placed on an instance that cannot honour it.

Fix: the requiresAttributes derivation in the ecs crate's RegisterTaskDefinition handler — the mapping from containerDefinitions/networkMode and the per-feature fields (healthCheck and the other version-gated members) to capability attribute names and their minimum Docker Remote API versions — and the task-definition state it writes, which DescribeTaskDefinition replays.

Nearest open issues, none of which owns these clusters: 20261221T070049Z-ecs-registertaskdefinition-omits-the-derived-docker-remote-api.md and 20261216T235015Z-ecs-task-definition-responses-omit-the-derived-requiresattributes.md report the same derivation gap for other fixtures. Replay reports owned_by EMPTY for all nine clusters here (only the unrelated ecs-register-task-definition-ten-placement-constraints...#task#2 cluster is owned), so no open issue carries these replay keys and closing them would leave these steps unexercised.

Traces: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#3, ecs-container-health-check-upper-bounds#task#1, ecs-container-health-check-upper-bounds#task#6, ecs-register-task-definition-awsvpc-refuses-container-hostname#task#4, ecs-register-task-definition-health-check-bounds#task#8, ecs-register-task-definition-health-check-bounds#task#10, ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#5, ecs-task-set-epoch-millisecond-timestamps#task#4, ecs-task-set-epoch-millisecond-timestamps#task#8.

## Evidence
All nine causes replay status 200 expected / 200 actual — body-only divergences.

Cause 1 — ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#3, RegisterTaskDefinition. Key: service=ecs|RegisterTaskDefinition|status=200->200|keys=$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]. affected_count 7 (also ecs-register-task-definition-awsvpc-refuses-container-hostname#task#3, ecs-register-task-definition-refuses-success-dependency-on-essential-container#task#3, ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes#task#3, ecs-register-task-definition-restart-attempt-period-bounds#task#4 and #task#5, ecs-register-task-definition-restart-policy-ignored-exit-codes-limit#task#3). Detail verbatim: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)'.

Cause 2 — ecs-container-health-check-upper-bounds#task#1, RegisterTaskDefinition. Detail: '$.taskDefinition.requiresAttributes[1]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.29'}, got None)'.

Cause 3 — ecs-container-health-check-upper-bounds#task#6, DescribeTaskDefinition. Same detail; key service=ecs|DescribeTaskDefinition|status=200->200|keys=$.taskDefinition.requiresAttributes[1].

Cause 4 — ecs-register-task-definition-awsvpc-refuses-container-hostname#task#4, DescribeTaskDefinition, affected_count 6. Detail: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)'.

Cause 5 — ecs-register-task-definition-health-check-bounds#task#8, RegisterTaskDefinition, affected_count 2 (also #task#9). Detail: both the '...1.21' and '...1.29' entries report 'missing (... got None)'.

Cause 6 — ecs-register-task-definition-health-check-bounds#task#10, DescribeTaskDefinition, affected_count 2 (also #task#11). Same two entries missing.

Cause 7 — ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#5, DescribeTaskDefinition. Detail: '$.taskDefinition.requiresAttributes: missing (expected [{'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}], got None)' — the whole member is absent.

Cause 8 — ecs-task-set-epoch-millisecond-timestamps#task#4, RegisterTaskDefinition. Detail: '$.taskDefinition.requiresAttributes[0]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.18'})'.

Cause 9 — ecs-task-set-epoch-millisecond-timestamps#task#8, DescribeTaskDefinition. Same wrong element replayed from state.

Fixed vs variable: Attribute.name's prefix 'com.amazonaws.ecs.capability.docker-remote-api.' is fixed text; the trailing version is derived from the submitted containerDefinitions (the base floor for a plain definition, a higher floor when a container healthCheck is present). The specific versions quoted above are the recordings' instances of that template.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. RegisterTaskDefinition a plain EC2/bridge or awsvpc definition (fixtures ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers step task#3, ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected step task#2/#5) and read taskDefinition.requiresAttributes in the 200 response: AWS returns the derived docker-remote-api capability entry, the emulator returns a list missing it or no member at all.
4. RegisterTaskDefinition a definition that carries a container healthCheck (ecs-container-health-check-upper-bounds step task#1, ecs-register-task-definition-health-check-bounds step task#8): the additional healthCheck-floor entry is absent too.
5. Call DescribeTaskDefinition on each returned revision (steps task#6, task#4, task#10, task#5, task#8) and confirm the stored definition replays the same truncated or wrong-version list, i.e. the gap is in the derivation/state, not the serializer.
6. In ecs-task-set-epoch-millisecond-timestamps step task#4 confirm the list IS present but names a lower Docker Remote API version than the submitted fields require.
