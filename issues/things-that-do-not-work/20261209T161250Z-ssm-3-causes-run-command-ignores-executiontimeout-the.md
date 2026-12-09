Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.command-invocation-keeps-the-first-24000-stdout-characters-and-a-failing-script-s-exact-stderr ssm.run-command-execution-timeout-ends-the-invocation-timed-out-and-stops-the-script ssm.user-data-boot-marker-read-by-run-command-matches-in-list-and-get-invocation
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.command-invocation-keeps-the-first-24000-stdout-characters-and-a-failing-script-s-exact-stderr|run#7|AssertionError|assert outcome == ("Success", "Success", 0), (
Issue-Key: ssm.run-command-execution-timeout-ends-the-invocation-timed-out-and-stops-the-script|run#15|AssertionError|assert slow["Status"] == "TimedOut", (
Issue-Key: ssm.user-data-boot-marker-read-by-run-command-matches-in-list-and-get-invocation|run#20|KeyError|assert [(i["InstanceId"], i["CommandPlugins"]) for i in brief] == [(instance_id, [])], (
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# ssm: 3 causes — Run Command ignores executionTimeout, the guest shell refuses a POSIX seq command form, and ListCommandInvocations omits CommandPlugins

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Three net-new causes in Run Command. The fixed issues 20261127T125407Z-ssm-8-causes-run-command-never-settles-for.md and 20261202T021008Z-ssm-getcommandinvocation-appends-a-trailing-newline-to-standardoutputcontent.md cover tag-target settling, CancelCommand, MaxErrors and the GetCommandInvocation stdout newline; none of them covers the executionTimeout enforcement, the guest command form, or the ListCommandInvocations projection below.

Cause 1 of 3: the AWS-RunShellScript executionTimeout parameter is not enforced.
AWS: AWS-RunShellScript's executionTimeout bounds how long the plugin may run on the node. A script that runs past it is stopped and the invocation ends Status 'TimedOut' with StatusDetails 'Execution Timed Out' — Smithy CommandInvocation$StatusDetails documents `Execution Timed Out: Command execution started on the managed node, but the execution wasn't complete before the execution timeout expired. Execution timeouts count against the MaxErrors limit of the parent command. This is a terminal state.` The script's own work is cut short, it does not run to completion.
Emulator: a script that sleeps 120 s submitted with executionTimeout 30 ends Status 'Success' — the timeout is accepted and ignored, and the script runs to completion.
Why: the timeout is a safety bound; a client relying on it to bound a run gets an unbounded one, a TimedOut-handling branch is dead, and a long-running invocation is reported Success where AWS reports a terminal failure that counts against MaxErrors.
Fix: the Run Command invocation executor in the SSM crate must arm the plugin's executionTimeout and terminate the invocation as TimedOut when it expires.
Traces: ssm.run-command-execution-timeout-ends-the-invocation-timed-out-and-stops-the-script.

Cause 2 of 3: the emulated guest shell refuses a POSIX `seq` invocation form, so the script fails instead of producing output.
AWS: `seq -f %05g 1 5000` is an ordinary coreutils invocation on an Amazon Linux node; the AWS-RunShellScript invocation that runs it ends Status 'Success' with ResponseCode 0, its stdout truncated to the first 24000 characters with the `--output truncated--` notice, and its stderr empty.
Emulator: the invocation ends Status 'Failed' with ResponseCode 127 and stderr `sh: seq -f %05g 1 5000: this command form is not performed\n` — the guest's shell emulation recognises the program but not this argument form, and reports it as command-not-found.
Why: the emulator serves this invocation's output, so a client gets a failed command and an emulator-authored stderr string AWS never emits; every scenario that generates bulk stdout to exercise truncation, and any guest script using this form, fails for a reason that does not exist on a real node.
Fix: the in-guest command interpreter in the SSM crate's node/agent emulation must accept `seq` with its format and range arguments (and must not report a recognised program's unsupported argument form as exit 127 with that invented message).
Traces: ssm.command-invocation-keeps-the-first-24000-stdout-characters-and-a-failing-script-s-exact-stderr.

Cause 3 of 3: ListCommandInvocations omits the CommandPlugins member.
AWS: Smithy CommandInvocation$CommandPlugins (target CommandPluginList) — `Plugins processed by the command.` ListCommandInvocations takes Details (default false); with Details absent the member is present as an EMPTY list, and with Details=true it carries one entry per plugin. The member is part of the structure either way.
Emulator: the CommandInvocation records returned by ListCommandInvocations have no 'CommandPlugins' key at all, so reading it raises KeyError in the client.
Why: a client iterating plugins — the documented way to read a plugin's Output/ResponseCode/StandardOutputUrl from a listing — breaks on a modelled member rather than seeing the empty list AWS returns.
Fix: the ListCommandInvocations response projection in the SSM crate must always emit CommandPlugins, empty unless Details=true.
Traces: ssm.user-data-boot-marker-read-by-run-command-matches-in-list-and-get-invocation.

## Evidence
Cause 1: SendCommand(DocumentName='AWS-RunShellScript') with a ~120 s script and executionTimeout 30 ended Status 'Success' (StatusDetails 'Success'); expected Status 'TimedOut'.
Cause 2: the invocation running `seq -f %05g 1 5000` ended ('Failed', 'Failed', ResponseCode 127) with StandardErrorContent 'sh: seq -f %05g 1 5000: this command form is not performed\n'; expected ('Success', 'Success', 0) with stdout truncated at 24000 characters and the '--output truncated--' notice and empty stderr.
Cause 3: ListCommandInvocations(CommandId=..., InstanceId=...) returned invocation records without a 'CommandPlugins' key (KeyError: 'CommandPlugins'); expected the member present and equal to [] when Details is not requested.

## Steps to Reproduce
1. Launch an Amazon Linux managed node (instance profile with AmazonSSMManagedInstanceCore) and wait for PingStatus Online.
2. SendCommand(DocumentName='AWS-RunShellScript', InstanceIds=[node], Parameters={'commands': ['sleep 120'], 'executionTimeout': ['30']}); poll GetCommandInvocation until terminal and compare Status against 'TimedOut' (Cause 1).
3. SendCommand(DocumentName='AWS-RunShellScript', Parameters={'commands': ['seq -f %05g 1 5000']}); poll to terminal and compare Status/ResponseCode/StandardErrorContent (Cause 2).
4. SendCommand any AWS-RunShellScript command, then ListCommandInvocations(CommandId=<id>, InstanceId=<node>) without Details and read CommandPlugins on each returned invocation (Cause 3).
