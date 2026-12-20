Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal.discovery-calls-refused-without-a-configuration
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal.discovery-calls-refused-without-a-configuration|_expect#8|AssertionError|assert got == want, f"{what} answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 53d9e38e4cacd6cefbc99a1cae7350cf928477c3

# Implement apiportal StartDiscovery: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `53d9e38e4cacd6cefbc99a1cae7350cf928477c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDiscovery

## Description
`StartDiscovery` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/start_discovery.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `StartDiscovery` call, so each one unblocks only when `StartDiscovery` works: `apiportal.discovery-calls-refused-without-a-configuration`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/start_discovery.rs`. Replaying the corpus, the emulator refused the `StartDiscovery` call: File "check_apiportal_discovery_calls_refused_without_a_configuration.py", line 63, in run
    _expect("start", _refusal(lambda: ap.start_discovery(id=config_arn)), _NO_CONFIG)
  File "check_apiportal_discovery_calls_refused_without_a_configuration.py", line 28, in _expect
    assert got == want, f"{what} answered {got!r}, expected {want!r}"
           ^^^^^^^^^^^
AssertionError: start answered (501, 'NotImplemented', 'operation StartDiscovery is scaffolded but not implemented in this emulator'), expected (404, 'ResourceNotFoundException', 'No discovery configuration exists for account.')

## Steps to Reproduce
Boot the apiportal emulator
Call StartDiscovery and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
