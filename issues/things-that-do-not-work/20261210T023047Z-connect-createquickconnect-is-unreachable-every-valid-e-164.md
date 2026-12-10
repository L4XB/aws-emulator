Issue-Source: trace-sweep-divergence
Issue-Trace: connect-quick-connect-phone-destination-lifecycle
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-quick-connect-phone-destination-lifecycle
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|CreateQuickConnect|2xx->4xx|$.QuickConnectARN
Issue-Key: connect|CreateQuickConnect|2xx->4xx|$.QuickConnectId
Issue-Key: connect|CreateQuickConnect|2xx->4xx|status
Issue-Key: connect|CreateQuickConnect|4xx->4xx|$.Message
Issue-Key: connect|CreateQuickConnect|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|CreateQuickConnect|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 727b5a301510142e60bcd63296c59beb7559e257

# connect CreateQuickConnect is unreachable: every valid E.164 PhoneNumber is refused 400 ValidationException, masking the 409 duplicate-name conflict

> _Note: this issue was identified against the code base at commit `727b5a301510142e60bcd63296c59beb7559e257`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQuickConnect

## Description
This issue bundles 2 causes in the connect crate, both on CreateQuickConnect, that share one fault: the request is refused by the shared pattern validator before the operation runs, so neither the success path nor the operation's own conflict refusal is reachable.

Note: an existing OPEN issue, 20261209T093316Z-connect-createquickconnect-refuses-a-valid-e-164-phone.md, describes the same double-escaped-pattern root cause from the BEHAVIORAL corpus. It carries no wire replay key (its Issue-Corpus is simparity-behavioral-aws-v1 and the replay reports these clusters as unowned), so this issue files the wire bindings a fixer must re-replay, and cause 2 below is not covered there at all.

Cause 1 of 2 — a well-formed E.164 PhoneNumber is rejected, so no PHONE_NUMBER quick connect can be created.
AWS: Smithy: CreateQuickConnect -> PUT /quick-connects/{InstanceId}, required input Name (QuickConnectName, @length 1..127) and QuickConnectConfig; QuickConnectConfig.PhoneConfig is PhoneNumberQuickConnectConfig whose required member PhoneNumber is documented "The phone number in E.164 format" and whose @pattern is stored in the on-disk model in double-escaped form (literally ^\\+[1-9]\\d{1,14}$). The constraint AWS enforces is the E.164 regex ^\+[1-9]\d{1,14}$ — a leading '+', a non-zero first digit, then 1..14 further digits. The success response is HTTP 200 carrying QuickConnectId and QuickConnectARN of the form arn:aws:connect:<region>:<account>:instance/<InstanceId>/transfer-destination/<QuickConnectId>. The modeled 400s are InvalidParameterException / InvalidRequestException; ValidationException is not modeled.
Emulator: HTTP 400 with x-amzn-errortype: ValidationException and Message "1 validation error detected: Value '<number>' at 'quickConnectConfig.phoneConfig.phoneNumber' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\+[1-9]\\d{1,14}$" — fixed text "N validation error(s) detected: Value '<v>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", with the value and member path from the request. The response carries no QuickConnectId and no QuickConnectARN. Two things diverge: a number that DOES satisfy E.164 is rejected, and the echoed pattern is the model's double-escaped text rather than the regex AWS states. Hypothesis: the validator compiles the model's @pattern string verbatim, so \\+ means "a literal backslash, one or more times" and no real phone number can ever match — the same mis-compilation will refuse every Connect member whose modeled pattern is double-escaped.
Why: the entire quick-connect (transfer destination) lifecycle is unreachable — create, describe, list, search, delete — and the caller is told, with a client-input error class, that a valid E.164 number is malformed. The echoed double-escaped pattern also misleads anyone debugging from the message.
Fix: the connect crate's shared @pattern validation at the protocol/validation seam (unescape the model's double-escaped pattern once when compiling member constraints, and report the effective regex in the message), plus the CreateQuickConnect handler behind it, which must mint a QuickConnectId and the transfer-destination ARN.
Traces: connect-quick-connect-phone-destination-lifecycle#task#3.

Cause 2 of 2 — the duplicate-name conflict is never reached, so CreateQuickConnect answers 400 ValidationException where AWS answers 409 DuplicateResourceException.
AWS: Smithy: CreateQuickConnect models DuplicateResourceException with @httpError 409, documented "A resource with the specified name already exists". Re-creating a quick connect whose Name already exists in the instance is refused HTTP 409 with Message "A quick connect with name <Name> already exists in Amazon Connect": the fixed text is "A quick connect with name " ... " already exists in Amazon Connect" and the single variable part is the Name member of the request (the recording's sim2real-probe-qc-fd6d4927 is that run's generated name, not part of the template).
Emulator: HTTP 400 with x-amzn-errortype: ValidationException and the same phone-number pattern message as cause 1 — the request never reaches the uniqueness check, so the conflict is reported as a client input error with the wrong status (400 not 409), the wrong error code and a message about an unrelated member.
Why: name uniqueness is the contract a provisioning client relies on for idempotent create-or-reuse: a 409 is retried/absorbed, a 400 ValidationException is a hard failure. The emulator therefore cannot express "this name is taken" at all, and once cause 1 is fixed the 409 path is still unverified unless this binding is replayed.
Fix: the CreateQuickConnect handler in the connect crate — after validation, check Name uniqueness within the instance and raise DuplicateResourceException (409) with AWS's message.
Traces: connect-quick-connect-phone-destination-lifecycle#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (2 divergence clusters, service=connect, fixture connect-quick-connect-phone-destination-lifecycle):

1) task#3 CreateQuickConnect — expected 200, got 400:
   status: expected 200, got 400
   $.QuickConnectId: missing (expected a generated id, got None)
   $.QuickConnectARN: missing (expected 'arn:aws:connect:<region>:<account>:instance/<InstanceId>/transfer-destination/<QuickConnectId>', got None)
   The refusal body is the generic pattern-constraint ValidationException on quickConnectConfig.phoneConfig.phoneNumber quoting the double-escaped pattern ^\\+[1-9]\\d{1,14}$, for a number that satisfies ^\+[1-9]\d{1,14}$.

2) task#7 CreateQuickConnect (second create, same Name) — expected 409, got 400:
   status: expected 409, got 400
   $.Message: expected 'A quick connect with name <Name> already exists in Amazon Connect',
              got "1 validation error detected: Value '<phone number>' at 'quickConnectConfig.phoneConfig.phoneNumber' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\+[1-9]\\d{1,14}$"
   $headers.x-amzn-errortype: got 'ValidationException' (AWS models DuplicateResourceException, @httpError 409)

The phone number and the quick-connect name in the recording are per-run fixture values; any E.164 number is refused identically, and any repeated Name should yield the 409.

## Steps to Reproduce
1. Create or obtain a Connect instance id.
2. CreateQuickConnect(InstanceId=<id>, Name=<n>, QuickConnectConfig={"QuickConnectType":"PHONE_NUMBER","PhoneConfig":{"PhoneNumber":"+12065550142"}}) — any E.164 number. Expect 200 with QuickConnectId and QuickConnectARN 'arn:aws:connect:<region>:<account>:instance/<id>/transfer-destination/<QuickConnectId>'; observe 400 ValidationException quoting the double-escaped pattern (cause 1).
3. Call CreateQuickConnect again with the SAME Name (and a valid config). Expect 409 DuplicateResourceException with Message 'A quick connect with name <n> already exists in Amazon Connect'; observe the same 400 ValidationException about phoneNumber (cause 2).
