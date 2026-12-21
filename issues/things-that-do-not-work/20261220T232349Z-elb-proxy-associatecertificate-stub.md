Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb-proxy.proxy-rejects-association-of-missing-certificate
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy.proxy-rejects-association-of-missing-certificate|run#29|AssertionError|assert (code, msg) == ("ResourceNotFoundException", f"Certificate not found: {missing_cert}"), (
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 8cd8a08ca5350a26a9ba2671420fe9f098c25692

# Implement elb-proxy AssociateCertificate: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8cd8a08ca5350a26a9ba2671420fe9f098c25692`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateCertificate

## Description
`AssociateCertificate` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-elbproxy-elbproxy/src/ops/associate_certificate.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `AssociateCertificate` call, so each one unblocks only when `AssociateCertificate` works: `elb-proxy.proxy-rejects-association-of-missing-certificate`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-elbproxy-elbproxy/src/ops/associate_certificate.rs`. Replaying the corpus, the emulator refused the `AssociateCertificate` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_elb_proxy_proxy_rejects_association_of_missing_certificate.py", line 365, in run
    assert (code, msg) == ("ResourceNotFoundException", f"Certificate not found: {missing_cert}"), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: associating a certificate that does not exist answered 'NotImplemented': 'operation AssociateCertificate is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the elb-proxy emulator
Call AssociateCertificate and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
