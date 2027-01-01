Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.put-form-type-client-token-with-newline-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.put-form-type-client-token-with-newline-rejected|run#9|AssertionError|assert got == expected, f"PutFormType with a line feed in ClientToken answered {got!r}"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: b64b185052c8f09b89dbbc69a5e5c41bdbb77f7c

# Glue PutFormType refuses a ClientToken off its pattern with an unmodeled ValidationException that echoes the rejected token

> _Note: this issue was identified against the code base at commit `b64b185052c8f09b89dbbc69a5e5c41bdbb77f7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFormType

## Description
Cause 1 of 1: PutFormType's ClientToken carries a @pattern that excludes control characters other than tab; a token holding a line feed must be refused, but the emulator refuses it with the wrong error CODE and a message that interpolates the rejected token.

AWS: Smithy (com.amazonaws.glue#AWSGlue) binds PutFormType only to AccessDeniedException, ConcurrentModificationException, InternalServiceException, InvalidInputException and ThrottlingException — ValidationException is NOT in the operation's error list, and the service does not model that shape for this surface at all. PutFormType.ClientToken targets HashString with @length 1..255 and @pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*$". A pattern miss is refused HTTP 400 `InvalidInputException` whose message is the fixed template "<n> validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — the variable parts are the violation count, the lowerCamel member name taken from the request ('clientToken') and the pattern rendered without its ^…$ anchors; the REJECTED VALUE IS NOT INCLUDED.

Emulator: answers code `ValidationException` and the message "1 validation error detected: Value '<the whole rejected token, line feed and all>' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*" — i.e. the right constraint sentence under the wrong error code, with a "Value '<value>' " clause AWS omits.

Why: a client writing `except glue.exceptions.InvalidInputException` never catches this refusal — botocore raises a bare ClientError for an error code the Glue model does not declare — so idempotency-token validation failures escape the branch that is supposed to handle them and surface as unclassified errors. Echoing the value additionally writes the caller's raw idempotency token (and its embedded control character) into error logs.

Fix: the PutFormType handler's input validation and the Glue metadata-catalog refusal mapping that chooses the error code and formats the constraint message. The open issue 20261216T225108Z-glue-metadata-catalog-refusals-use-an-unmodeled-validationexception.md reports the same code/message fault for the LENGTH constraints of this surface (including glue.put-form-type-client-token-over-255-rejected) but does not name the ClientToken PATTERN refusal, so this check stays failing when that issue is closed.

Traces: glue.put-form-type-client-token-with-newline-rejected.

## Evidence
Check glue.put-form-type-client-token-with-newline-rejected, assertion at line 58 of check_glue_put_form_type_client_token_with_newline_rejected.py — PutFormType(Name=<FormTypeName>, Schema=<schema>, ClientToken="<16 hex>\n<16 hex>"):

  expected (AWS): ('InvalidInputException', "1 validation error detected: Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*")
  actual (emulator): ('ValidationException', "1 validation error detected: Value 'b89e434f8938483c\na8241d05aaf843cb' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*")

Fixed text of the AWS message: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the violation count, the member name 'clientToken' and the pattern from the model (anchors stripped). The token shown above is one run's value and is not part of the template — the defect is that any value appears at all, plus the error code. HTTP status is 400 in both.

Smithy: PutFormType errors = AccessDeniedException, ConcurrentModificationException, InternalServiceException, InvalidInputException, ThrottlingException (no ValidationException); PutFormType.ClientToken @length 1..255, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$.

## Steps to Reproduce
1. Boot the emulator and replay glue.put-form-type-client-token-with-newline-rejected.
2. Minimal repro: glue.put_form_type(Name='Sim2realLine<hex>', Schema='structure Sim2realLine<hex> { steward: String }', ClientToken='<16 hex>\n<16 hex>').
3. AWS answers 400 InvalidInputException with "1 validation error detected: Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*"; the emulator answers ValidationException and interpolates the token into the message.
4. The same call with a tab instead of the line feed must be ACCEPTED (the pattern allows \t) and GetFormType(Identifier=<name>) must then return the Name and Schema — the check verifies this after the refusal.
