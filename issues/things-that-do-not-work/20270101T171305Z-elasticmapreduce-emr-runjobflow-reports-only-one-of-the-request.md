Issue-Source: trace-sweep-divergence
Issue-Trace: emr-run-job-flow-ec2-key-name-length-limit
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-run-job-flow-ec2-key-name-length-limit emr-run-job-flow-fleet-on-demand-allocation-strategy-enum emr-run-job-flow-job-flow-role-bell-character emr-run-job-flow-scale-down-and-repo-upgrade-enum-edge
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|RunJobFlow|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 783b18203db32d74abe2b856166ab83770b38df1

# EMR RunJobFlow reports only one of the request's constraint violations, understating the validation-error count

> _Note: this issue was identified against the code base at commit `783b18203db32d74abe2b856166ab83770b38df1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunJobFlow

## Description
One net-new root cause in the EMR crate (service token `elasticmapreduce`): on a RunJobFlow request that breaks SEVERAL modeled constraints, the emulator's 400 body reports only the top-level required-member violation and drops every other one, so both the violation list and the count prefix that leads the message are wrong. The HTTP status (400) is correct; only the message diverges.

Cause 1 of 1: the aggregated validation-error message omits the request's non-required-member constraint violations.

AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) RunJobFlow — `Name` targets XmlStringMaxLen256 and is @required (clientOptional), `Instances` targets JobFlowInstancesConfig and is @required; `JobFlowInstancesConfig$Ec2KeyName` targets XmlStringMaxLen256 with @length(min 0, max 256) and @pattern; `JobFlowRole` targets XmlString with @length(min 0, max 10280) and the same @pattern (which excludes control characters such as U+0007); `ScaleDownBehavior` and `RepoUpgradeOnBoot` are enums, and an instance fleet's on-demand allocation strategy is the enum OnDemandProvisioningAllocationStrategy (values `lowest-price`, `prioritized`). RunJobFlow models only InternalServerError (500), so the 400 validation envelope is recorded behavior. The recording shows AWS aggregating EVERY violation it detected into ONE message: the fixed frame `<N> validation error<s> detected: ` followed by one clause per violation, each of the form `Value <rendered value> at '<wire member path>' failed to satisfy constraint: <constraint sentence>`, the clauses joined by `; `. The variable parts are N (the number of violations detected), the rejected value as the request sent it (or the literal `null` for an absent required member), the lowerCamel wire member path (`instances.ec2KeyName`, `name`, `jobFlowRole`, ...) and the bound taken from the model; the constraint sentences themselves (`Member must have length less than or equal to <max>`, `Member must not be null`) are fixed text. In the representative recording, a 261-character Ec2KeyName plus an absent Name yields exactly two clauses, the nested `instances.ec2KeyName` length clause first and the `name` not-null clause second.

Emulator: for the same request it answers 400 with `1 validation error detected: Value null at 'name' failed to satisfy constraint: Member must not be null` — the frame and the one clause it does emit are correct, but the `instances.ec2KeyName` @length clause is missing entirely and the count prefix is therefore `1` where AWS says `2`. Hypothesis: the request-validation walk that builds this envelope only collects required-member/not-null violations on the top-level input and never evaluates the other modeled constraints (@length, @pattern, enum membership) — neither on nested structures such as `Instances`/`InstanceFleets` nor on top-level members — so any request whose only fault is one of those is not reported at that member at all, and any request with a mix of faults is reported short.

Why: this message is the sole machine-readable statement of WHICH members a rejected launch must fix. A client, CLI wrapper or CI gate that parses the clauses (or trusts the leading count) fixes the one member it was told about, resubmits, and is refused again for a member the first response never mentioned — an unbounded correct-and-retry loop. A caller that asserts the count, or that renders the clause list to an operator, sees a different number of problems from the one AWS reports for the identical request.

Fix: the request-validation / constraint walk that renders the `N validation error(s) detected` envelope for RunJobFlow input in the EMR crate (the validate stage of the request walk over RUN_JOB_FLOW_INPUT's schema, before `crate::ops::run_job_flow`'s own handler refusals run). It must traverse nested structures and lists and collect every modeled constraint violation — @length, @pattern and enum membership as well as required/not-null — render one clause per violation in AWS's order (nested member clauses ahead of the top-level not-null clause in the recorded case), and set the count prefix from the number of clauses actually emitted.

Traces: emr-run-job-flow-ec2-key-name-length-limit#task#5 (representative), plus the three further steps the replay clusters under the same divergence key: emr-run-job-flow-fleet-on-demand-allocation-strategy-enum#task#6, emr-run-job-flow-job-flow-role-bell-character#task#4, emr-run-job-flow-scale-down-and-repo-upgrade-enum-edge#task#4. Each of those sends a RunJobFlow whose input carries a further constraint violation of the kind named in its fixture name (an instance-fleet on-demand allocation-strategy enum value, a control character in `jobFlowRole` against that member's @pattern, and a scale-down-behavior / repo-upgrade-on-boot enum edge) and each diverges on `$.message` in the same way.

Related but NOT covering: open issue 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md covers EMR authoring its own 400 refusal text on GetPersistentAppUIPresignedURL and CreateStudio, and open issue 20261229T232535Z-emr-getsystemtablesconfiguration-refuses-an-out-of-enum-platform.md covers the opposite direction (a generic framework constraint sentence where EMR words its own). Neither carries this replay key and neither is about the completeness of the aggregated envelope.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: 894 steps total, 884 passed, 10 mismatched, score 98.9%, emulator_up true, bootstrap_signal false, 86 fixtures replayed). This cluster is net-new: empty `stub_path` and empty `owned_by`.

Fixture emr-run-job-flow-ec2-key-name-length-limit, step task#5, operation RunJobFlow, expected status 400 / actual 400:
  `$.message: value_mismatch (expected "2 validation errors detected: Value 'sim2real-probe-key-kkkk…kx' at 'instances.ec2KeyName' failed to satisfy constraint: Member must have length less than or equal to 256; Value null at 'name' failed to satisfy constraint: Member must not be null", got "1 validation error detected: Value null at 'name' failed to satisfy constraint: Member must not be null")`
  divergence_key: service=elasticmapreduce|RunJobFlow|status=400->400|keys=$.message
  affected_count: 4 — emr-run-job-flow-ec2-key-name-length-limit#task#5, emr-run-job-flow-fleet-on-demand-allocation-strategy-enum#task#6, emr-run-job-flow-job-flow-role-bell-character#task#4, emr-run-job-flow-scale-down-and-repo-upgrade-enum-edge#task#4.

Fixed vs variable text in the expected message: `<N> validation error(s) detected: `, `Value `, ` at '`, `' failed to satisfy constraint: `, `Member must have length less than or equal to <max>`, `Member must not be null` and the `; ` separator are fixed; N, the rendered rejected value (the long key-pair name shown in the recording is that run's input, not part of the template), the wire member path and the bound are variable and come from the request and the model. The defect is independent of those values: a clause the request earned is absent and the count is short by the number of absent clauses.

Model references used: smithy_query(operation=RunJobFlow) — Name: XmlStringMaxLen256, required, length 0..256; Instances: JobFlowInstancesConfig, required; JobFlowRole: XmlString, length 0..10280, pattern `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$`; ScaleDownBehavior/RepoUpgradeOnBoot: enums; errors: InternalServerError only. smithy_query(shape=JobFlowInstancesConfig) — Ec2KeyName: XmlStringMaxLen256, length 0..256. smithy_query(shape=OnDemandProvisioningAllocationStrategy) — values lowest-price, prioritized.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`):
1. Fixture `emr-run-job-flow-ec2-key-name-length-limit`, step task#5: call RunJobFlow with NO `Name` and with `Instances.Ec2KeyName` longer than 256 characters. Assert HTTP 400 and a message carrying TWO clauses — the `instances.ec2KeyName` length clause first, then the `name` not-null clause — joined by `; ` and prefixed `2 validation errors detected: `.
2. Fixture `emr-run-job-flow-fleet-on-demand-allocation-strategy-enum`, step task#6: RunJobFlow with an instance fleet whose on-demand allocation strategy is outside `lowest-price|prioritized`.
3. Fixture `emr-run-job-flow-job-flow-role-bell-character`, step task#4: RunJobFlow whose `JobFlowRole` contains a U+0007 control character, which that member's @pattern excludes.
4. Fixture `emr-run-job-flow-scale-down-and-repo-upgrade-enum-edge`, step task#4: RunJobFlow with out-of-enum `ScaleDownBehavior` / `RepoUpgradeOnBoot` values.
In each case compare the 400 body's `message` against the recording: every constraint the request breaks must appear as its own clause at its own wire member path, and the leading count must equal the number of clauses.
