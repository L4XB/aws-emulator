Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gamelift.describe-ec2-instance-limits-filters-by-type-and-location
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|DescribeEC2InstanceLimits|NotImplemented
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: 7b885897e973b1fe02d97c77e4404124124d0ff2

# Implement gamelift DescribeEC2InstanceLimits: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `7b885897e973b1fe02d97c77e4404124124d0ff2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEC2InstanceLimits

## Description
`DescribeEC2InstanceLimits` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-gamelift-gamelift/src/ops/describe_ec2_instance_limits.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DescribeEC2InstanceLimits` call, so each one unblocks only when `DescribeEC2InstanceLimits` works: `gamelift.describe-ec2-instance-limits-filters-by-type-and-location`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-gamelift-gamelift/src/ops/describe_ec2_instance_limits.rs`. Replaying the corpus, the emulator refused the `DescribeEC2InstanceLimits` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the DescribeEC2InstanceLimits operation: operation DescribeEC2InstanceLimits is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the gamelift emulator
Call DescribeEC2InstanceLimits and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
