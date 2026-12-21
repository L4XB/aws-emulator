Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb-proxy.delete-proxy-with-deletion-protection-rejected-until-disabled elb-proxy.proxy-attributes-read-back-creation-value
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy|GetProxyAttributes|NotImplemented
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 8cd8a08ca5350a26a9ba2671420fe9f098c25692

# Implement elb-proxy GetProxyAttributes: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8cd8a08ca5350a26a9ba2671420fe9f098c25692`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProxyAttributes

## Description
`GetProxyAttributes` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-elbproxy-elbproxy/src/ops/get_proxy_attributes.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `GetProxyAttributes` call, so each one unblocks only when `GetProxyAttributes` works: `elb-proxy.delete-proxy-with-deletion-protection-rejected-until-disabled`, `elb-proxy.proxy-attributes-read-back-creation-value`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-elbproxy-elbproxy/src/ops/get_proxy_attributes.rs`. Replaying the corpus, the emulator refused the `GetProxyAttributes` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the GetProxyAttributes operation: operation GetProxyAttributes is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the elb-proxy emulator
Call GetProxyAttributes and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
