Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.deleted-quick-connect-leaves-search-and-refuses-describe
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|CreateQuickConnect|ValidationException
Issue-Commit: 7b478f4d2891f127360fddff18179a35c4b626d8

# connect CreateQuickConnect refuses a valid E.164 phone number: the model's double-escaped @pattern is applied verbatim, so every PhoneConfig.PhoneNumber is rejected 400 ValidationException

> _Note: this issue was identified against the code base at commit `7b478f4d2891f127360fddff18179a35c4b626d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQuickConnect

## Description
Cause 1 of 1: a PHONE_NUMBER quick connect with a well-formed E.164 number is refused by the shared input-validation stage before the operation runs.
AWS: Smithy: Connect CreateQuickConnect -> PUT /quick-connects/{InstanceId}, input QuickConnectConfig required, QuickConnectConfig.PhoneConfig of shape PhoneNumberQuickConnectConfig whose required member PhoneNumber targets the PhoneNumber string; the model records that member's @pattern in double-escaped form (the on-disk model string is literally ^\\+[1-9]\\d{1,14}$), and the member doc says "The phone number in E.164 format." The constraint AWS enforces is the E.164 regex ^\+[1-9]\d{1,14}$ — a leading '+', a non-zero first digit, then 1..14 more digits. "+12065550177" satisfies it, so AWS answers 200 with QuickConnectId (a UUID) and QuickConnectARN; the modeled refusals for a bad input are InvalidParameterException / InvalidRequestException (400), not a constraint rejection of a valid number.
Emulator: the call is refused 400 with error code ValidationException and message "1 validation error detected: Value '+12065550177' at 'quickConnectConfig.phoneConfig.phoneNumber' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\+[1-9]\\d{1,14}$". In that message the fixed text is "<n> validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"; the value and member path come from the request. Two things diverge: (a) a number that DOES satisfy E.164 is rejected, and (b) the pattern echoed back is the model's double-escaped text (\\+, \\d) rather than the regex AWS states (^\+[1-9]\d{1,14}$). Hypothesis: the validator compiles the model's @pattern string verbatim, where \\+ means "a literal backslash followed by one or more" and so can match no real phone number — i.e. no PhoneNumber value can ever pass, and the same mis-compilation will refuse every other Connect member whose modeled pattern is double-escaped.
Why: no client can create a PHONE_NUMBER (External) quick connect at all; the whole quick-connect lifecycle (create, list, describe, delete, search) is unreachable, and the refusal is a ValidationException that an SDK surfaces as a client input error, so callers are told their valid E.164 number is malformed. The echoed pattern also misleads anyone debugging against the message.
Emulator Fix: the Connect crate's shared @pattern validation at the protocol/validation seam (unescape the model's double-escaped pattern once when compiling member constraints, so PhoneNumber and every sibling double-escaped pattern enforce the regex AWS enforces, and report that regex in the message). Note CreateQuickConnect's handler itself is still a scaffold stub answering 501, so the operation also needs implementing — but the validation stage refuses the request first and is what this check observes.
Traces: connect.deleted-quick-connect-leaves-search-and-refuses-describe.

## Evidence
check connect.deleted-quick-connect-leaves-search-and-refuses-describe:
  Request: CreateQuickConnect(InstanceId=<instance>, Name=<generated>, QuickConnectConfig={"QuickConnectType": "PHONE_NUMBER", "PhoneConfig": {"PhoneNumber": "+12065550177"}})
  Expected: 200 with QuickConnectId (UUID) and QuickConnectARN (arn:...:instance/<instance id>/transfer-destination/<quick connect id>); "+12065550177" matches ^\+[1-9]\d{1,14}$.
  Actual:   botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the CreateQuickConnect operation: 1 validation error detected: Value '+12065550177' at 'quickConnectConfig.phoneConfig.phoneNumber' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\+[1-9]\\d{1,14}$
  (the number is a per-run fixture value; any E.164 number is refused the same way.)

## Steps to Reproduce
1. Create or obtain a Connect instance id.
2. Call CreateQuickConnect(InstanceId=<id>, Name=<any name>, QuickConnectConfig={"QuickConnectType":"PHONE_NUMBER","PhoneConfig":{"PhoneNumber":"+12065550177"}}) — any E.164 number works.
3. Observe the 400 ValidationException quoting the double-escaped pattern ^\\+[1-9]\\d{1,14}$ instead of a 200 carrying QuickConnectId/QuickConnectARN.
4. The follow-on contract this blocks: after DeleteQuickConnect, SearchQuickConnects stops returning it and DescribeQuickConnect answers 404 ResourceNotFoundException.
