Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sagemaker.deploy-sagemaker-mlflow-tracking-server-read-back-retagged-in-place-then-gone
Issue-Key: sagemaker|UpdateMlflowTrackingServer|NotImplemented
Issue-Commit: f5b69fe9023f6f573bbf24a5ef82c398151c80c1

# Implement sagemaker UpdateMlflowTrackingServer: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f5b69fe9023f6f573bbf24a5ef82c398151c80c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMlflowTrackingServer

## Description
`UpdateMlflowTrackingServer` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/update_mlflow_tracking_server.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateMlflowTrackingServer` call, so each one unblocks only when `UpdateMlflowTrackingServer` works: `cloudformation__sagemaker.deploy-sagemaker-mlflow-tracking-server-read-back-retagged-in-place-then-gone`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/update_mlflow_tracking_server.rs`. Replaying the corpus, the emulator refused the `UpdateMlflowTrackingServer` call: File "check_cloudformation__sagemaker_deploy_sagemaker_mlflow_tracking_server_read_back_retagged_in_place_then_gone.py", line 325, in run
    expect_error(lambda: sm.update_mlflow_tracking_server(TrackingServerName=server,
  File "check_cloudformation__sagemaker_deploy_sagemaker_mlflow_tracking_server_read_back_retagged_in_place_then_gone.py", line 171, in expect_error
    assert ok, f"expected {code!r} matching {message.pattern!r}, got {got!r}"
           ^^
AssertionError: expected 'ResourceNotFound' matching 'Tracking Server with the following ARN does not exist: arn:aws[a-z-]*:sagemaker:[a-z0-9-]+:[0-9]{12}:mlflow-tracking-server/sim2real\\-mlf\\-6f8b32be9d80', got ('NotImplemented', 'operation UpdateMlflowTrackingServer is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the sagemaker emulator
Call UpdateMlflowTrackingServer and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
