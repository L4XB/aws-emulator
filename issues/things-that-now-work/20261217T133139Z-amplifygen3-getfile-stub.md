Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-git-file-read-without-connection
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-git-file-read-without-connection
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|stub:GetFile
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# Implement amplifygen3 GetFile: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFile

## Description
`GetFile` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-amplifygen3-omega/src/ops/get_file.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetFile` call, so each one unblocks only when `GetFile` works: `amplifygen3-git-file-read-without-connection#task#3`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-amplifygen3-omega/src/ops/get_file.rs`. Replaying the corpus, the emulator refused the `GetFile` call: status: expected 400, got 501
$.message: value_mismatch (expected "1 validation error detected: Value null at 'branch' failed to satisfy constraint: Member must not be null", got 'operation GET /git-connections/file is not implemented in this emulator')
$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'NotImplemented')

## Steps to Reproduce
Boot the amplifygen3 emulator
Call GetFile and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
