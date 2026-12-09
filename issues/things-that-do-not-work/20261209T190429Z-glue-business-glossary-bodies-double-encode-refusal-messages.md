Issue-Source: trace-sweep-divergence
Issue-Trace: glue-glossary-term-partial-update-and-rename
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-glossary-term-partial-update-and-rename glue-glossary-terms-disassociated-from-reference-link-asset glue-glossary-update-rename-and-clear-description
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|UpdateGlossaryTerm|4xx->4xx|$.Message
Issue-Key: glue|UpdateGlossaryTerm|2xx->2xx|$.LongDescription
Issue-Key: glue|GetGlossaryTerm|2xx->2xx|$.LongDescription
Issue-Key: glue|DisassociateGlossaryTerms|4xx->4xx|$.Message
Issue-Key: glue|UpdateGlossary|2xx->2xx|$.Description
Issue-Key: glue|GetGlossary|2xx->2xx|$.Description
Issue-Key: glue|UpdateGlossary|4xx->4xx|$.Message
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue business-glossary bodies double-encode refusal messages and return cleared descriptions as empty strings

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGlossaryTerm

## Description
Seven causes, one serializer fault with two faces in the Glue business-glossary surface: (a) the error body's `Message` member holds a JSON document instead of a string — the whole {"Message":"..."} envelope is serialized a second time and stuffed into Message; (b) a description that was cleared by an update is returned as the empty string rather than omitted.

AWS (general): a Glue error body is a flat JSON object whose `Message` is a plain string (Smithy: com.amazonaws.glue#InvalidInputException/EntityNotFoundException both declare `Message` targeting MessageString — a string, not a document). And an optional string member with no value is OMITTED from the response, not emitted as ""; Glue's Description/LongDescription members (DescriptionString) are optional, so once an update clears them the member disappears from subsequent reads.

Emulator (general): (a) `Message` is the serialized form of the entire error body, so a client reads the literal text '{"Message":"Business glossary term ... not found."}'; (b) cleared descriptions are serialized as "".

Why: every SDK surfaces `Message` verbatim as the exception message, so callers get a JSON blob instead of a sentence, and any code that parses or matches the message fails. On the read side, a client distinguishing "no description" from "empty description" (the usual has-value test) sees a present-but-empty value where AWS says absent.

Fix: the Glue error serializer for the business-glossary handlers (it must emit Message as a string, not re-encode the body) and the glossary/glossary-term response serializers (omit empty optional strings).

Cause 1 of 7: UpdateGlossaryTerm for an absent term — AWS: 400 with Message "Business glossary term <termId> not found." (fixed text with the requested term id); emulator puts the whole encoded body in Message. Trace: glue-glossary-term-partial-update-and-rename#task#8.
Cause 2 of 7: UpdateGlossaryTerm response emits LongDescription as "" after the field was cleared; AWS omits it. Trace: glue-glossary-term-partial-update-and-rename#task#5.
Cause 3 of 7: GetGlossaryTerm likewise returns LongDescription ""; AWS omits it. Trace: glue-glossary-term-partial-update-and-rename#task#6.
Cause 4 of 7: DisassociateGlossaryTerms for an absent asset — AWS: 400 with Message "Asset not found: <assetId>" (fixed text with the requested asset id); emulator double-encodes the body into Message. Trace: glue-glossary-terms-disassociated-from-reference-link-asset#task#10.
Cause 5 of 7: UpdateGlossary response emits Description as "" after it was cleared; AWS omits it. Trace: glue-glossary-update-rename-and-clear-description#task#4.
Cause 6 of 7: GetGlossary likewise returns Description ""; AWS omits it. Trace: glue-glossary-update-rename-and-clear-description#task#5.
Cause 7 of 7: UpdateGlossary for an absent glossary — AWS: 400 with Message "Business glossary <glossaryId> not found." (fixed text with the requested glossary id); emulator double-encodes the body into Message. Trace: glue-glossary-update-rename-and-clear-description#task#6.

## Evidence
Cause 1: $.Message expected 'Business glossary term <id> not found.', got '{"Message":"Business glossary term <id> not found."}'.
Cause 2: $.LongDescription unexpected_present (expected None, got '').
Cause 3: $.LongDescription unexpected_present (expected None, got '').
Cause 4: $.Message expected 'Asset not found: <assetId>', got '{"Message":"Asset not found: <assetId>"}'.
Cause 5: $.Description unexpected_present (expected None, got '').
Cause 6: $.Description unexpected_present (expected None, got '').
Cause 7: $.Message expected 'Business glossary <id> not found.', got '{"Message":"Business glossary <id> not found."}'.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-glossary-term-partial-update-and-rename#task#5, #task#6 and #task#8; glue-glossary-update-rename-and-clear-description#task#4, #task#5 and #task#6; glue-glossary-terms-disassociated-from-reference-link-asset#task#10.
