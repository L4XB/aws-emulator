Issue-Source: trace-sweep-divergence
Issue-Trace: glue-session-statement-run-get-and-list
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-session-statement-run-get-and-list glue-spark-connect-session-dashboard-url
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetSession|2xx->2xx|$.Session.Progress
Issue-Key: glue|RunStatement|2xx->2xx|$.Id
Issue-Key: glue|GetStatement|2xx->4xx|$
Issue-Key: glue|GetStatement|2xx->4xx|$.Statement
Issue-Key: glue|GetStatement|2xx->4xx|$.Statement.State
Issue-Key: glue|GetStatement|2xx->4xx|status
Issue-Key: glue|ListStatements|2xx->2xx|$.Statements[*]
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue interactive-session statements are 1-based and session progress never reaches 1.0

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSession

## Description
Four causes with one root in the interactive-session statement surface: statement ids are minted starting at 1 instead of 0, so the id RunStatement hands back and the id GetStatement/ListStatements report are off by one and a read of the real first statement is refused; and progress is reported as 0.0 on both the session and the statement after completion.

AWS: RunStatement returns the statement's Id, and the first statement in a session has Id 0 (Smithy: com.amazonaws.glue#Statement.Id targets IntegerValue with `default: 0`; StatementOutput carries the result Data/Status; Session.Progress and Statement.Progress target DoubleValue). A completed session reports Progress 1.0 and a completed statement reports Progress 1.0 with Output.Status "ok" and Data.TextPlain holding the program's output. GetStatement for that Id answers 200 with the statement.

Emulator: RunStatement returns Id 1 for the first statement; GetStatement for Id 0 therefore answers 400 EntityNotFoundException "Statement 0 not found." and never settles (polled 37 times); ListStatements reports Id 1, Progress 0.0, Output.Status "AVAILABLE" instead of "ok", and Data.TextPlain with a trailing newline; GetSession reports Progress 0.0 for a session AWS reports at 1.0.

Why: a client that submits a statement and then polls the Id AWS would have given it (0) gets a hard 400 forever — the normal submit-then-poll loop of the interactive-session API cannot complete. A client switching on Output.Status "ok" never sees success, and one gating on Progress == 1.0 never observes completion.

Fix: the session-statement state's id allocation (0-based) and the GetStatement/ListStatements/GetSession serializers (Progress on completion, Output.Status "ok", TextPlain without the added newline). The open issue 20261130T192905Z-glue-reopens-...-the-getstatement-refusal-check... concerns a GetStatement refusal check and carries none of these steps' replay keys.

Cause 1 of 4: GetSession reports Session.Progress 0.0 where AWS reports 1.0 for the completed session. Trace: glue-session-statement-run-get-and-list#task#4.
Cause 2 of 4: RunStatement returns Id 1 for the session's first statement; AWS returns 0. Trace: glue-session-statement-run-get-and-list#task#5.
Cause 3 of 4: consequence of cause 2 — GetStatement for Id 0 answers 400 EntityNotFoundException "Statement 0 not found." and never reaches AVAILABLE, where AWS answers 200 with the statement (State AVAILABLE, Progress 1.0, Output.Status 'ok', Output.Data.TextPlain the program's output, ExecutionCount 0). Trace: glue-session-statement-run-get-and-list#task#6.
Cause 4 of 4: ListStatements reports the statement with Id 1, Progress 0.0, Output.Status 'AVAILABLE' and ExecutionCount 1, and appends a trailing newline to Output.Data.TextPlain; AWS reports Id 0, Progress 1.0, Status 'ok', ExecutionCount 0 and the output text without a trailing newline. Trace: glue-session-statement-run-get-and-list#task#7.

## Evidence
Cause 1: $.Session.Progress expected 1.0, got 0.0.
Cause 2: $.Id expected 0, got 1.
Cause 3: status expected 200, got 400 {__type: 'EntityNotFoundException', Message: 'Statement 0 not found.'}; $.Statement missing; $.Statement.State not in ['AVAILABLE'] after 37 poll attempts (poll capped at 180s).
Cause 4: $.Statements[0] expected {Id: 0, Progress: 1.0, State: 'AVAILABLE', Code, StartedOn, CompletedOn}, got {Id: 1, Progress: 0.0, Output: {Status: 'AVAILABLE', ExecutionCount: 1, Data: {TextPlain: '135\n'}}, ...}.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-session-statement-run-get-and-list#task#4, #task#5, #task#6 and #task#7 — the fixture creates a session, runs one statement, reads it by its returned id and lists the session's statements.
