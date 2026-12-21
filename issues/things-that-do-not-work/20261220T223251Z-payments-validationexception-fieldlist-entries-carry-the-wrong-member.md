Issue-Source: trace-sweep-divergence
Issue-Trace: payments-balance-and-instrument-request-validation
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: payments-balance-and-instrument-request-validation payments-financial-record-request-validation
Issue-Shape-Id: com.amazonaws.payments#AWSPayments
Issue-Key: payments|GetPaymentInstrument|4xx->4xx|$.fieldList[*].message
Issue-Key: payments|GetFinancialRecord|4xx->4xx|$.fieldList[*]
Issue-Key: payments|GetFinancialRecord|4xx->4xx|$.fieldList[*].message
Issue-Key: payments|ListFinancialRecords|4xx->4xx|$.fieldList[*]
Issue-Related: 20261217T200124Z-payments-validationexception-omits-reason-and-fieldlist-and-inlines.md
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Trace-Services: com.amazonaws.payments#AWSPayments
Issue-Commit: caed7ae943c220414d0d9ea78ab188b3664acfe4

# payments: ValidationException fieldList entries carry the wrong member name, constraint sentence and ordering

> _Note: this issue was identified against the code base at commit `caed7ae943c220414d0d9ea78ab188b3664acfe4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPaymentInstrument

## Description
Four net-new causes, all one family: AWS Payments now answers 400 ValidationException with the right envelope (message/reason/fieldList), but the CONTENT of each `fieldList` entry is produced by the generic Smithy constraint framework rather than by the Payments contract — the entry's `name` is a generated constraint path instead of the request member, the constraint sentence is the wrong one (or carries regex anchors AWS strips), and multiple entries for one member come out in the opposite order from AWS. Each cause below is a separate operation/validation path with its own expected fieldList content and must be closed separately.

Shared AWS reference (Smithy, com.amazonaws.payments#AWSPayments, awsJson1_0): ValidationException @error client @httpError 400 with required `message`, required `reason` (ValidationExceptionReason) and `fieldList` (ValidationExceptionFieldList @length 1..100). ValidationExceptionField has required `name` (@length 1..128, documented as "The name of the request member that failed validation. For a member nested inside another member, the name is a path from the request root, with the segments separated by periods.") and required `message` ("A description of why this member failed validation."). Across all recordings the per-member sentence is fixed text whose only variable parts are the member name, the modelled bound, the modelled pattern or the modelled enum value set; the submitted value is never echoed.

Cause 1 of 4 — GetPaymentInstrument: the identifier field error reports nullity instead of the instrument-identifier rule.
AWS: Smithy GetPaymentInstrumentRequest.identifier is @required, target PaymentInstrumentIdentifier @length 1..128 @pattern '^(arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument:[a-z0-9-]{1,64}|[a-z0-9-]{1,64})$'. Recorded response: 400 ValidationException, message '1 validation error detected', fieldList [{name: 'identifier', message: 'Member must be a valid payment instrument ARN or id'}] — Payments collapses the ARN/id rule into that one fixed sentence; the only variable part of the message is the count of failed members, and the field entry's only variable part is the member name taken from the request.
Emulator: same status and error code, but fieldList[0].message is 'Member must not be null' and the top-level message is '1 validation error(s) detected' where the recording has '1 validation error detected'.
Why: a client is told a value was null rather than that the identifier must be a payment-instrument ARN or id, so it cannot correct the request; message/field-message matching against AWS text fails.
Fix: GetPaymentInstrument's input validation (emit the Payments instrument-identifier sentence for this member instead of the generic required/null constraint), plus the message-count assembly in the shared ValidationException builder.
Traces: payments-balance-and-instrument-request-validation#task#5.

Cause 2 of 4 — GetFinancialRecord: identifier length/pattern field errors are emitted in the wrong order and the pattern keeps its anchors.
AWS: Smithy FinancialRecordIdentifier @length 17..23 @pattern '^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$'. Recorded response: 400 ValidationException whose fieldList lists the PATTERN error first — {name: 'identifier', message: 'Member must satisfy regular expression pattern: [A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?'} — and the LENGTH error second — {name: 'identifier', message: 'Member must have length greater than or equal to 17'}. Fixed text: 'Member must satisfy regular expression pattern: ' and 'Member must have length greater than or equal to '; the variable parts are the modelled pattern, quoted WITHOUT the leading ^ and trailing $, and the modelled minimum.
Emulator: emits the length error first and the pattern error second, and quotes the pattern with its anchors ('^[A-Z]{2,3}-...(-[0-9]{4})?$').
Why: a client that reads fieldList positionally (or compiles the reported regex, or diffs it against the published member pattern) gets a regex AWS does not publish and the faults in the opposite order.
Fix: GetFinancialRecord's member validation — order constraint violations pattern-before-length and strip the ^/$ anchors when rendering a modelled pattern into the field message (shared constraint-sentence renderer).
Traces: payments-financial-record-request-validation#task#2.

Cause 3 of 4 — GetFinancialRecord: the invoiceIdentifier pattern sentence keeps its anchors.
AWS: Smithy InvoiceId @length 1..1024 @pattern '^\\S(.*\\S)?$'. Recorded response: 400 ValidationException, fieldList [{name: 'invoiceIdentifier', message: 'Member must satisfy regular expression pattern: \\S(.*\\S)?'}] — again the modelled pattern with the anchors removed.
Emulator: 'Member must satisfy regular expression pattern: ^\\S(.*\\S)?$'.
Why: same as cause 2 — the emulator advertises a pattern that differs from the one AWS reports for the member, so client-side revalidation or message matching diverges. It is a distinct cause because it is a different member on a different validation branch (whitespace-trim pattern, no length fault alongside it).
Fix: the same constraint-sentence renderer, applied on GetFinancialRecord's invoiceIdentifier branch.
Traces: payments-financial-record-request-validation#task#3.

Cause 4 of 4 — ListFinancialRecords: an out-of-set enum inside the types list is reported against a generated member path instead of the request member.
AWS: Smithy ListFinancialRecordsRequest.types is @required, FinancialRecordTypeList @length 1..20 @uniqueItems of FinancialRecordType (values INVOICE, CREDIT_MEMO). Recorded response: 400 ValidationException with ONE fieldList entry naming the request member — {name: 'types', message: 'Member must satisfy constraint: [Member must satisfy enum value set: [CREDIT_MEMO, INVOICE]]'} — i.e. the collection member's violation is wrapped in the fixed 'Member must satisfy constraint: [...]' form and attributed to the top-level list member, with the enum values listed in the recorded order.
Emulator: one entry {name: 'types.1.member', message: 'Member must satisfy enum value set: [CREDIT_MEMO, INVOICE]'} — it names an index/member path that is not a request member path, and drops the 'Member must satisfy constraint: [ ... ]' wrapper.
Why: ValidationExceptionField.name is documented as a path from the request root; 'types.1.member' names a Smithy member of the list shape, not a request path, so a client that maps field errors back onto its request members fails to resolve it, and the message differs from AWS's wrapped form.
Fix: ListFinancialRecords' input validation / the shared field-error projection — attribute a collection element's constraint violation to the request member and wrap the element sentence in 'Member must satisfy constraint: [...]'.
Traces: payments-financial-record-request-validation#task#6.

Related but not covering: the open issue 20261217T200124Z-payments-validationexception-omits-reason-and-fieldlist-and-inlines.md owns the envelope family (missing reason/fieldList, inlined per-member detail) and the GetFinancialRecord exactly-one-of wording; the replay attributes only payments-financial-record-request-validation#task#1 to it. None of the four causes above is attributed to it or to 20261217T200124Z-payments-non-field-validation-refusals-use-the-wrong.md.

## Evidence
All four causes replayed 400 -> 400 with a diverging body (verdict: mismatch).
Cause 1 — payments-balance-and-instrument-request-validation#task#5, GetPaymentInstrument: $.fieldList[0].message expected 'Member must be a valid payment instrument ARN or id', got 'Member must not be null'; $.message expected '1 validation error detected', got '1 validation error(s) detected'.
Cause 2 — payments-financial-record-request-validation#task#2, GetFinancialRecord: $.fieldList[0] expected {'name':'identifier','message':'Member must satisfy regular expression pattern: [A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?'}, got {'name':'identifier','message':'Member must have length greater than or equal to 17'}; $.fieldList[1] expected {'name':'identifier','message':'Member must have length greater than or equal to 17'}, got {'name':'identifier','message':'Member must satisfy regular expression pattern: ^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$'}.
Cause 3 — payments-financial-record-request-validation#task#3, GetFinancialRecord: $.fieldList[0].message expected 'Member must satisfy regular expression pattern: \\S(.*\\S)?', got 'Member must satisfy regular expression pattern: ^\\S(.*\\S)?$'.
Cause 4 — payments-financial-record-request-validation#task#6, ListFinancialRecords: $.fieldList[0] expected {'name':'types','message':'Member must satisfy constraint: [Member must satisfy enum value set: [CREDIT_MEMO, INVOICE]]'}, got {'name':'types.1.member','message':'Member must satisfy enum value set: [CREDIT_MEMO, INVOICE]'}.
Smithy cited: ValidationExceptionField (required name @length 1..128 — "a path from the request root, with the segments separated by periods" — and required message); GetPaymentInstrumentRequest.identifier @required, PaymentInstrumentIdentifier @length 1..128 @pattern '^(arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument:[a-z0-9-]{1,64}|[a-z0-9-]{1,64})$'; GetFinancialRecordRequest.identifier -> FinancialRecordIdentifier @length 17..23 @pattern '^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$'; GetFinancialRecordRequest.invoiceIdentifier -> InvoiceId @length 1..1024 @pattern '^\\S(.*\\S)?$'; ListFinancialRecordsRequest.types @required -> FinancialRecordTypeList @length 1..20 @uniqueItems of FinancialRecordType [INVOICE, CREDIT_MEMO]. Status (400) and error code (ValidationException) match in all four; only the fieldList content, its ordering and the message count sentence diverge.

## Steps to Reproduce
Replay the corpus (replay_wire_corpus) and inspect the ValidationException bodies, or drive the emulator's payments endpoint directly with awsJson1_0 requests:
1. GetPaymentInstrument with no identifier — expect 400 ValidationException, message '1 validation error detected', fieldList [{name:'identifier', message:'Member must be a valid payment instrument ARN or id'}]. Emulator answers fieldList[0].message 'Member must not be null' and message '1 validation error(s) detected'. (fixture payments-balance-and-instrument-request-validation, step task#5)
2. GetFinancialRecord with an identifier too short and not matching the record pattern — expect fieldList with the PATTERN error first, quoted without ^/$, then the length error. Emulator answers length first and keeps the anchors. (fixture payments-financial-record-request-validation, step task#2)
3. GetFinancialRecord with an invoiceIdentifier that violates the whitespace-trim pattern — expect fieldList[0].message 'Member must satisfy regular expression pattern: \\S(.*\\S)?'. Emulator keeps '^...$'. (same fixture, step task#3)
4. ListFinancialRecords with types containing a value outside [INVOICE, CREDIT_MEMO] — expect one fieldList entry {name:'types', message:'Member must satisfy constraint: [Member must satisfy enum value set: [CREDIT_MEMO, INVOICE]]'}. Emulator answers {name:'types.1.member', message:'Member must satisfy enum value set: [CREDIT_MEMO, INVOICE]'}. (same fixture, step task#6)
