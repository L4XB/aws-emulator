Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.cancel-command-ends-an-in-progress-shell-script-as-cancelled
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.cancel-command-ends-an-in-progress-shell-script-as-cancelled|run#31|AssertionError|assert lines == ["sleep-gone", "finished-absent"], (
Issue-Commit: a9bef1cf542db1971a477afe2172cabba9e1356a

# ssm: CancelCommand reports the invocation Cancelled but the guest script keeps running to completion (the line after the cancelled sleep still runs)

> _Note: this issue was identified against the code base at commit `a9bef1cf542db1971a477afe2172cabba9e1356a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelCommand

## Description
One net-new cause in SSM Run Command, found on the CancelCommand scenario. It is downstream of the already-FIXED issue 20261127T125407Z-ssm-8-causes-run-command-never-settles-for.md (its Cause 2 was 'the invocation ends Success — the cancel is a no-op'): the invocation record now does end Cancelled, so this is a different, still-open defect about the guest process behind that record, not a refusal.

Cause 1 of 1: CancelCommand changes only the invocation's reported status; the script that invocation is running on the managed node is never interrupted.
AWS: Smithy SSM CancelCommand (errors DuplicateInstanceId, InvalidCommandId, InvalidInstanceId, InternalServerError) is documented as 'Attempts to cancel the command specified by the Command ID. There is no guarantee that the command will be terminated and the underlying process stopped.' Recorded behavior: cancelling an in-progress AWS-RunShellScript invocation kills the running document on the host — an independent probe invocation sent afterwards finds no process matching the script's sleep AND finds that the command line AFTER the sleep never ran, i.e. the file that line would create does not exist. The command/invocation also reports Status/StatusDetails 'Cancelled' and ListCommands reports 'Cancelled' (both of those the emulator already gets right in this scenario).
Emulator: after CancelCommand on an invocation running `touch <marker>.started; sleep <N>; touch <marker>.finished`, a follow-up AWS-RunShellScript probe on the same node reports `sleep-gone` AND `finished-present` — the post-sleep line executed, so the script was carried to its end instead of being stopped. (It also completed far sooner than the script's own sleep of N seconds would allow, so the guest runner does not spend the script's wall-clock time either.) The variable parts here are the marker path and the sleep length, both taken from the request's `commands`; the invariant is that no command after the point of cancellation may have run.
Why: a client that cancels a long-running command is told the work was cancelled while the node in fact completes it — every side effect after the cancellation point (files written, services started, packages installed) still lands. Cancellation cannot be used to stop runaway work, and post-cancel state on the host contradicts the API's own report.
Fix: the invocation runner's cancellation path in the SSM run-command component (ops/cancel_command.rs must propagate the cancellation to the in-flight guest execution, not only to the invocation's status record); the same runner's handling of a script's elapsed time is what makes the script reach its last line at all.
Traces: ssm.cancel-command-ends-an-in-progress-shell-script-as-cancelled.

## Evidence
Check ssm.cancel-command-ends-an-in-progress-shell-script-as-cancelled:
  AssertionError: after CancelCommand the host reports ['sleep-gone', 'finished-present']; the script must be killed mid-sleep
Expected (recorded AWS): ['sleep-gone', 'finished-absent'].
The earlier assertions in the same check passed: the cancelled invocation reported Status 'Cancelled', StatusDetails 'Cancelled', and ListCommands reported ['Cancelled'] — only the guest-side effect diverges.

## Steps to Reproduce
1. Launch an instance with an instance profile whose role carries AmazonSSMManagedInstanceCore and wait for DescribeInstanceInformation PingStatus 'Online'.
2. SendCommand AWS-RunShellScript with commands ['touch /tmp/<marker>.started', 'sleep 873', 'touch /tmp/<marker>.finished'] and wait for the invocation to reach InProgress.
3. SendCommand a probe that waits for /tmp/<marker>.started to appear (confirming the script is running).
4. CancelCommand(CommandId=<long command id>, InstanceIds=[<instance id>]); wait for the invocation to reach a terminal status (Cancelled).
5. SendCommand a probe reporting `pgrep -f 'sleep 873'` and whether /tmp/<marker>.finished exists. AWS answers 'sleep-gone' + 'finished-absent'; the emulator answers 'sleep-gone' + 'finished-present'.
