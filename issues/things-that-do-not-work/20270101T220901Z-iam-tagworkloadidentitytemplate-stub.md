Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.workload-identity-template-tag-key-differing-only-in-case-rejected iam.workload-identity-template-untag-restores-prior-tag-set
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|TagWorkloadIdentityTemplate|NotImplemented
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 9d0d5f1150b4ba87122697338e821d02085f8d67

# Implement iam TagWorkloadIdentityTemplate: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `9d0d5f1150b4ba87122697338e821d02085f8d67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagWorkloadIdentityTemplate

## Description
`TagWorkloadIdentityTemplate` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/tag_workload_identity_template.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `TagWorkloadIdentityTemplate` call, so each one unblocks only when `TagWorkloadIdentityTemplate` works: `iam.workload-identity-template-tag-key-differing-only-in-case-rejected`, `iam.workload-identity-template-untag-restores-prior-tag-set`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/tag_workload_identity_template.rs`. Replaying the corpus, the emulator refused the `TagWorkloadIdentityTemplate` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the TagWorkloadIdentityTemplate operation: operation TagWorkloadIdentityTemplate is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the iam emulator
Call TagWorkloadIdentityTemplate and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
