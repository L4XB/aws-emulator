Issue-Source: trace-sweep-divergence
Issue-Trace: dataexchange-event-action-export-encryption-type-outside-enum
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dataexchange-event-action-export-encryption-type-outside-enum
Issue-Shape-Id: com.amazonaws.dataexchange#DataExchange
Issue-Key: dataexchange|CreateEventAction|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.dataexchange#DataExchange
Issue-Trace-Services: com.amazonaws.dataexchange#DataExchange
Issue-Commit: 829d6b99ac22c8513ce777abb3d9e0f33b7a268d

# DataExchange CreateEventAction ValidationException uses generic Smithy constraint wording instead of DataExchange parameter message

> _Note: this issue was identified against the code base at commit `829d6b99ac22c8513ce777abb3d9e0f33b7a268d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventAction

## Description
Cause 1 of 1: CreateEventAction rejects an out-of-enum Action.ExportRevisionToS3.Encryption.Type with the right HTTP status and error code but the wrong message text.

AWS: Smithy model services/service-com-amazonaws-dataexchange-dataexchange — CreateEventAction (POST /v1/event-actions, success 201) models ValidationException (errorKind client, httpError 400) whose required member Message is documented as "The message that informs you about what was invalid about the request." The member Action.ExportRevisionToS3.Encryption.Type targets ServerSideEncryptionTypes, a string enum whose only values are [aws:kms, AES256]; ExportServerSideEncryption.Type is @required. The recorded AWS response for a value outside that enum is HTTP 400 ValidationException with Message:
  The following parameter(s) are not valid: "<ParameterPath>" must be one of [aws:kms, AES256].
Fixed text of that message class: 'The following parameter(s) are not valid: ' + the quoted parameter path + ' must be one of [' + the enum's values + '].' — i.e. DataExchange names the offending parameter with the API's PascalCase member path, wrapped in double quotes. The variable parts are the parameter path taken from the request body (here the path reaching the rejected member) and the admissible enum value list taken from the model; the rejected value itself is NOT echoed. The enum list is not a per-recording value: it is ServerSideEncryptionTypes' modelled value set.

Emulator: returns HTTP 400 (status matches) but serialises the generic cross-service Smithy constraint message instead:
  "1 validation error detected: Value '<value>' at '<lowerCamelMemberPath>' failed to satisfy constraint: Member must satisfy enum value set: [aws:kms, AES256]"
Three things diverge from AWS's wording: the 'N validation error(s) detected' prefix and 'failed to satisfy constraint: Member must satisfy enum value set' phrasing are not DataExchange's; the member path is rendered in lowerCamelCase with the operation-input prefix ('action.exportRevisionToS3.encryption.type') rather than the quoted API path DataExchange reports; and the rejected value is echoed, which AWS's message for this class does not do.

Why: clients and SDK integrations that branch on, log, or surface the ValidationException message for DataExchange parameter validation see text from a different error vocabulary. Anything matching the documented 'The following parameter(s) are not valid:' prefix, or parsing the quoted parameter path out of the message to point a user at the offending field, fails to match or extracts a differently-cased path, so an invalid-enum rejection is reported to the caller as an unrecognised/unclassified validation failure even though the status and error code are right.

Fix: the DataExchange input-validation layer for CreateEventAction — the enum/constraint validation of Action.ExportRevisionToS3.Encryption.Type must raise DataExchange's own ValidationException message template (quoted PascalCase parameter path + modelled enum value list) rather than falling through to the shared/generic Smithy constraint-violation message builder used by other protocols. The same template applies to the service's other parameter validations, so the handler-local ValidationException construction, not the fixture's literal string, is what needs correcting.

Related but NOT covering this: open issue 20261216T214700Z-dataexchange-s3-dataexchange-createjob-accepts-four-invalid-s3-export-jobs — that one is CreateJob accepting invalid S3 export configurations at all; here CreateEventAction does reject, with the wrong message wording.

## Evidence
Fixture dataexchange-event-action-export-encryption-type-outside-enum, step task#2, operation CreateEventAction, verdict mismatch.
Expected status 400, actual status 400 (status agrees).
Diverging key $.Message:
  expected: 'The following parameter(s) are not valid: "Action.ExportRevisionToS3.Encryption.Type" must be one of [aws:kms, AES256].'
  actual:   "1 validation error detected: Value 'AES512' at 'action.exportRevisionToS3.encryption.type' failed to satisfy constraint: Member must satisfy enum value set: [aws:kms, AES256]"
Fixed text vs values: the expected message's fixed text is 'The following parameter(s) are not valid: "<path>" must be one of [<values>].'; the parameter path comes from the request body and the value list from ServerSideEncryptionTypes in the model ([aws:kms, AES256]). 'AES512' is the request's rejected value and is an input, not part of the required message.
Model references: CreateEventAction errors include ValidationException (client, httpError 400); ExportServerSideEncryption.Type is @required and targets ServerSideEncryptionTypes with values [aws:kms, AES256].

## Steps to Reproduce
1. Boot the emulator from this checkout and point a DataExchange client at it.
2. Call CreateEventAction (POST /v1/event-actions) with an Event and an Action whose ExportRevisionToS3.Encryption.Type is a string outside the ServerSideEncryptionTypes enum (e.g. anything other than 'aws:kms' or 'AES256'), with the rest of the export action otherwise well-formed.
3. Observe HTTP 400 ValidationException. Read the Message field: the emulator returns the generic '<n> validation error(s) detected: Value ... failed to satisfy constraint: Member must satisfy enum value set: [...]' text with a lowerCamelCase member path, instead of DataExchange's 'The following parameter(s) are not valid: "Action.ExportRevisionToS3.Encryption.Type" must be one of [aws:kms, AES256].'
4. Replay fixture dataexchange-event-action-export-encryption-type-outside-enum step task#2 to confirm.
