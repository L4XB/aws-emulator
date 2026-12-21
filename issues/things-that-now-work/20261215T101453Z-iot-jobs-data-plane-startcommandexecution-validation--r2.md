Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: a4e1e779403f9e067b7bd48618be34c6ebe52b24

# StartCommandExecution enqueues a command execution for a targetArn no thing exists for

_Filed: 2026-12-15T10:14:53Z_
_Operation: StartCommandExecution | Class: validation_

> _Note: this issue was identified against the code base at commit `a4e1e779403f9e067b7bd48618be34c6ebe52b24`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartCommandExecution` judges its two `@required` ARN members by two different rules. For `commandArn` the handler deliberately refuses to trust the ARN's form and asks the shared command index whether the command was ever created, refusing a start whose command the registry does not hold. For `targetArn` it applies only a FORM test (is it an `iot` `thing/` ARN whose resource segment satisfies `ThingName`?) and never asks the IoT thing registry whether that device exists, so a start naming a thing nobody created is accepted: a `JobExecutionRecord` is persisted under that name (`QUEUED`, with a synthesized job document), the command request is published on `$aws/commands/things/{thingName}/executions/{executionId}/request/{format}`, and `$aws/things/{thingName}/jobs/notify-next` is announced for a device that does not exist. `GetPendingJobExecutions` and `DescribeJobExecution` then report pending work for that phantom thing.

The handler's own stated principle for the command applies verbatim to the device: the ARN's form "says nothing about whether the [resource] was ever created". The IoT control plane, whose state this crate already reaches (it calls `state::notify_next` from this same handler, and `Cargo.toml:44` depends on that crate, whose state carries `pub things: BTreeMap<String, RegisteredThing>`), records the consequence in its own code: it has to treat a device as present when the EXECUTION store addresses it precisely because this start is "OVER-PERMISSIVE about its target".

## Evidence

The form-only target check — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/ops/start_command_execution.rs:258-263:
```
    ::service_common::arn::resource_id_of_type(target_arn, THING_RESOURCE_TYPE)
        .filter(|thing_name| {
            ::service_common::iot_job_executions::is_modeled_thing_name(thing_name)
        })
        .map(str::to_string)
        .ok_or_else(|| invalid_request(invalid_target_arn_message(target_arn)))
```
and it is the whole of what `handle` applies to the target (start_command_execution.rs:489 `let thing_name = thing_name_from_target_arn(&input.target_arn)?;`).

The SAME handler, for the other ARN member, refuses exactly this kind of guess — start_command_execution.rs:526-531:
```
        // What the referenced COMMAND admits, read as ONE snapshot before anything is
        // judged by it. An execution can only be started for a command that EXISTS:
        // "using the command created with the CreateCommand API, start a command
        // execution on a specific device". Commands are owned by the IoT control
        // plane, so the store that answers it is the shared command index — never
        // this operation's own guess from the ARN's form, which says nothing about
        // whether the command was ever created, what it admits, or whether it is
        // still one new executions may be created from.
```
enforced at start_command_execution.rs:594-596:
```
        let Some(command) = command else {
            return Err(invalid_request(command_not_found_message(command_name)));
        };
```

The store write and the device-facing announcements that follow for an unregistered target — start_command_execution.rs:630-650 (`JobExecutionRecord::queued(...)` + `state.try_insert_execution(record)`), :673 (`commands.deliver_request(&broker, &thing_name, &execution_id, &input.command_arn)`) and :683 (`::service_com_amazonaws_iot_awsiotservice::state::notify_next(&*self.engine, &thing_name)`).

The gap is acknowledged in the IoT control plane this crate depends on — services/service-com-amazonaws-iot-awsiotservice/src/state/command_execution_access.rs:114-117:
```
/// The execution store counts because a start is OVER-PERMISSIVE about its target: it
/// enqueues an execution against a `targetArn` the registry does not hold, and the record it
/// leaves is addressed by that same ARN, so the deleter of that record must resolve it.
```
with the registry membership test it pairs it with at command_execution_access.rs:126-127 (`state.lock().things.contains_key(&thing_name)`).

The model gives this operation the error for it: `ResourceNotFoundException (HTTP 404)` — "The specified resource does not exist." (OPERATIONS.md:45), and no handler path can currently produce it.

Test coverage: tests/all/command_execution_validation.rs and tests/all/command_execution_refusal_errors.rs register the command under test in the shared index (`command_registry(&*engine) ... register`) before every start, so every suite exercises an existing command, and none registers the TARGET thing at all — nothing pins the target's registry membership either way.

## Steps to Reproduce

1. Start the emulator with an empty IoT thing registry and register one command in the shared command index (as tests/all/command_execution_validation.rs:56-64 does).
2. POST /command-executions with {"targetArn":"arn:aws:iot:us-east-1:<account>:thing/never-created","commandArn":"<the registered command>"} — observe HTTP 200 with a minted executionId even though no thing named `never-created` was ever registered through iot:CreateThing.
3. GET /things/never-created/jobs — observe `queuedJobs` carrying a summary for the phantom device.
4. Compare with the same request carrying a commandArn that is NOT in the command index: that one is refused 400 (`The command <name> was not found.`) by start_command_execution.rs:594-596, showing the two @required ARN members are judged by different rules inside the one handler.
