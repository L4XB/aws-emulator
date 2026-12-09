Issue-Source: trace-sweep-divergence
Issue-Trace: glue-create-script-refuses-malformed-dag
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-create-script-refuses-malformed-dag glue-csv-classifier-create-quote-equals-delimiter glue-csv-classifier-update-quote-equals-delimiter glue-custom-entity-type-regex-and-bound-validation
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateScript|4xx->4xx|$.Message
Issue-Key: glue|CreateClassifier|4xx->4xx|$.Message
Issue-Key: glue|UpdateClassifier|4xx->4xx|$.Message
Issue-Key: glue|CreateCustomEntityType|4xx->2xx|$.Message
Issue-Key: glue|CreateCustomEntityType|4xx->2xx|$.__type
Issue-Key: glue|CreateCustomEntityType|4xx->2xx|status
Issue-Key: glue|CreateCustomEntityType|2xx->4xx|$.Name
Issue-Key: glue|CreateCustomEntityType|2xx->4xx|status
Issue-Key: glue|GetCustomEntityType|2xx->2xx|$.ContextWords
Issue-Key: glue|GetCustomEntityType|2xx->2xx|$.RegexString
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue CreateScript, CSV classifier and custom entity type input handling diverge

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScript

## Description
Six causes, one shared fault: these authoring operations validate the wrong thing and store the wrong thing. Three refusals carry emulator-authored wording, one invalid regex is accepted, one legal create is refused, and the stored RegexString is TRUNCATED while ContextWords are dropped entirely.

AWS (general): these operations validate in their own handlers and word their own messages, and what they accept they store verbatim (Smithy: CreateCustomEntityType.RegexString is a required NameString @length 1..255, ContextWords is a ContextWords list @length 1..20, and GetCustomEntityType returns both back; CreateScript and CreateClassifier/UpdateClassifier are bound to InvalidInputException with httpError 400 and a `Message` member).

Emulator (general): the refusal wording is replaced, the regex validity check is missing, a legal create is refused by something that should not fire, and the stored regex is mangled on write (characters after the first quantifier brace are lost) with ContextWords discarded.

Why: a classifier or script author sees text AWS never sends; worse, an invalid regex is accepted and then read back in a corrupted form, so a custom entity type the caller created does not match what Glue would match — a silent data-classification defect — and a legal create is blocked outright.

Fix: the CreateScript DAG validator's message, the CSV classifier create/update validator's message, the CreateCustomEntityType regex validation and accept path, and the custom-entity-type state write/read (store RegexString unmodified, persist ContextWords).

Cause 1 of 6: CreateScript with a DAG edge whose target names no node. AWS Message: "Missing Node Definition for <nodeId>" — fixed text with the missing node's id. Emulator: "the edge from <src> to <dst> names <dst>, which is no node of the graph". Trace: glue-create-script-refuses-malformed-dag#task#2.
Cause 2 of 6: CreateClassifier for a CSV classifier whose QuoteSymbol equals its Delimiter. AWS Message: "Parameters Delimiter and QuoteSymbol cannot be equal." (fixed text). Emulator: "QuoteSymbol must be different from the column delimiter.". Trace: glue-csv-classifier-create-quote-equals-delimiter#task#1.
Cause 3 of 6: UpdateClassifier, same condition, same AWS message, same emulator replacement. Trace: glue-csv-classifier-update-quote-equals-delimiter#task#2.
Cause 4 of 6: CreateCustomEntityType with an unparseable RegexString is accepted with 200. AWS: 400 InvalidInputException, Message "RegexString is not valid" (fixed text). Trace: glue-custom-entity-type-regex-and-bound-validation#task#1.
Cause 5 of 6: a legal CreateCustomEntityType (valid regex, 20 context words — exactly the @length max) is refused with 400; AWS answers 200 echoing Name. Trace: glue-custom-entity-type-regex-and-bound-validation#task#5.
Cause 6 of 6: GetCustomEntityType returns a TRUNCATED RegexString (the stored value is cut short — everything from the first quantifier brace onward is lost) and omits ContextWords entirely; AWS returns the regex exactly as submitted and the full 20-element ContextWords list. Trace: glue-custom-entity-type-regex-and-bound-validation#task#6.

## Evidence
Cause 1: $.Message expected 'Missing Node Definition for absent', got 'the edge from src to absent names absent, which is no node of the graph'.
Causes 2 and 3: $.Message expected 'Parameters Delimiter and QuoteSymbol cannot be equal.', got 'QuoteSymbol must be different from the column delimiter.'.
Cause 4: status expected 400, got 200; $.__type missing (expected 'InvalidInputException'); $.Message missing (expected 'RegexString is not valid').
Cause 5: status expected 200, got 400; $.Name missing (expected the created type's name).
Cause 6: $.RegexString expected '[0-9]{3}-[0-9]{4}', got '[0-9]{3-[0-9'; $.ContextWords missing (expected the 20-element term00..term19 list).

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-create-script-refuses-malformed-dag#task#2; glue-csv-classifier-create-quote-equals-delimiter#task#1; glue-csv-classifier-update-quote-equals-delimiter#task#2; glue-custom-entity-type-regex-and-bound-validation#task#1, #task#5 and #task#6.
