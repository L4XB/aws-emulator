Issue-Source: trace-sweep-divergence
Issue-Trace: partnercentral-marketing-search-templates-search-text-length
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: partnercentral-marketing-search-templates-search-text-length partnercentral-marketing-template-and-campaign-read-input-bounds
Issue-Shape-Id: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Key: partnercentral-marketing|SearchCampaignTemplates|4xx->4xx|$.FieldList[*].Code
Issue-Key: partnercentral-marketing|SearchCampaignTemplates|4xx->4xx|$.FieldList[*].Message
Issue-Key: partnercentral-marketing|GetCampaignTemplate|4xx->4xx|$.FieldList[*].Code
Issue-Related: 20261217T114115Z-partnercentral-marketing-template-read-list-and-search-operations-return-validationexception.md
Issue-Related: 20261220T073621Z-partnercentral-marketing-validationexception-enum-value-set-lists-rendered-in-model.md
Issue-Finder-Service: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Trace-Services: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Commit: ff883235c9af1f3f63a8835ce62b814bae3ce0fd

# Multiple constraint failures on one scalar member are emitted length-before-pattern

> _Note: this issue was identified against the code base at commit `ff883235c9af1f3f63a8835ce62b814bae3ce0fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchCampaignTemplates

## Description
When one scalar string member violates BOTH its @pattern and one of its @length bounds, partnercentral-marketing emits the pattern clause first and the length clause second -- in FieldList and in the Message sentence alike. The emulator emits them in the opposite order, so FieldList[0] and FieldList[1] are transposed: the Code and Message of each entry land on the wrong index, and the two clauses inside Message are swapped.

Shared grounding for both causes. Smithy: ValidationException models FieldList as ValidationExceptionField{Name REQUIRED, Message REQUIRED, Code: ValidationExceptionFieldCode} and Message as REQUIRED prose; ValidationExceptionFieldCode defines PATTERN_MISMATCH ("The value does not match the field's Pattern"), VALUE_TOO_SHORT ("shorter than the field's MinLength") and VALUE_TOO_LONG ("longer than the field's MaxLength"). Protocol rpcv2Cbor, no jsonName. For a single member failing several constraints AWS emits one entry PER violated constraint, all sharing the same Name, and Message counts them all -- "2 validation errors detected: Value at '<Member>' failed to satisfy constraint: <clause 1>; Value at '<Member>' failed to satisfy constraint: <clause 2>". Recorded behavior for the sequence: the pattern clause precedes the length clause, whichever length bound was broken. The fixed text is the scaffolding plus the clause stems ('Member must satisfy regular expression pattern: ', 'Member must have length greater than or equal to ', 'Member must have length less than or equal to '); the variable parts are the member name from the request, the regex source from the model with the leading ^ and trailing $ removed, and the numeric bound from the model. The rejected value never appears. The emulator already renders each clause's text and the anchor-stripping correctly -- only the order, and hence the index each Code sits at, is wrong.

There are 2 causes; both must be closed before this issue is resolved.

--------------------------------------------------
Cause 1 of 2: SearchCampaignTemplates orders a SearchText double failure length-before-pattern.

AWS: 400 ValidationException with FieldList = [{Name 'SearchText', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: [^\n\r]+'}, {Name 'SearchText', Code 'VALUE_TOO_SHORT', Message 'Member must have length greater than or equal to 1'}] and Message "2 validation errors detected: Value at 'SearchText' failed to satisfy constraint: Member must satisfy regular expression pattern: [^\n\r]+; Value at 'SearchText' failed to satisfy constraint: Member must have length greater than or equal to 1". Smithy: SearchCampaignTemplates.SearchText -> TemplateSearchText, @length 1..512, @pattern ^[^\n\r]+$ (the message carries the pattern without the anchors).

Emulator: the same two entries with the same texts, but transposed -- FieldList[0].Code 'VALUE_TOO_SHORT' with the length clause and FieldList[1].Code 'PATTERN_MISMATCH' with the pattern clause, and Message listing the length clause first.

Why: FieldList[0] is the entry a client reports or highlights first, so a partner UI shows "too short" where the service shows "invalid characters", and any consumer that reads FieldList[0].Code as the primary reason branches on the wrong code. The Message sentence likewise differs from the service's text byte for byte.

Fix: the shared ValidationException FieldList assembly in the request-validation layer -- within one member, order the per-constraint entries pattern-before-length, and render Message from that same ordered list so the two cannot disagree.

Traces: partnercentral-marketing-search-templates-search-text-length#task#2.

--------------------------------------------------
Cause 2 of 2: GetCampaignTemplate orders an Identifier double failure length-before-pattern (max-length side).

AWS: FieldList = [{Name 'Identifier', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}'}, {Name 'Identifier', Code 'VALUE_TOO_LONG', Message 'Member must have length less than or equal to 18'}] and Message "2 validation errors detected: Value at 'Identifier' failed to satisfy constraint: Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}; Value at 'Identifier' failed to satisfy constraint: Member must have length less than or equal to 18". Smithy: GetCampaignTemplate.Identifier -> CampaignTemplateId, @required, @length 18..18, @pattern ^tmpl-[0-9a-z]{13}$.

Emulator: transposed -- FieldList[0] is the VALUE_TOO_LONG length entry and FieldList[1] the PATTERN_MISMATCH entry, with Message in the same wrong order.

Why: same as cause 1; this cause shows the rule is pattern-before-length and not pattern-before-min-length, so a fix that only reorders the minimum-length case leaves over-long identifiers wrong.

Fix: same FieldList assembly, covering both length bounds.

Traces: partnercentral-marketing-template-and-campaign-read-input-bounds#task#6 (cluster also covers that fixture's task#7).

--------------------------------------------------
Related open issue, which does NOT cover these causes: "Campaign and tagging operations return ValidationException with no Message, Reason or FieldList" owns partnercentral-marketing-campaign-asset-identifier-pattern-validation#task#1, which is the same ordering fault on CampaignAssetIdentifier; that step is deliberately not bundled here, but a fix to the shared assembly should close it too.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up: /__admin/health 200, data listener accepting): 84 steps, 57 passed, 27 mismatched, score 67.9%, 12 clusters, all partnercentral-marketing. Status 400 -> 400 in both clusters below; the clause texts match, only their order does not.

Cause 1 -- partnercentral-marketing-search-templates-search-text-length#task#2, SearchCampaignTemplates:
  $.FieldList[0].Code    expected 'PATTERN_MISMATCH'                                       actual 'VALUE_TOO_SHORT'
  $.FieldList[0].Message expected 'Member must satisfy regular expression pattern: [^\n\r]+'  actual 'Member must have length greater than or equal to 1'
  $.FieldList[1].Code    expected 'VALUE_TOO_SHORT'                                        actual 'PATTERN_MISMATCH'
  $.FieldList[1].Message expected 'Member must have length greater than or equal to 1'      actual 'Member must satisfy regular expression pattern: [^\n\r]+'
  $.Message expected "2 validation errors detected: Value at 'SearchText' failed to satisfy constraint: Member must satisfy regular expression pattern: [^\n\r]+; Value at 'SearchText' failed to satisfy constraint: Member must have length greater than or equal to 1"
            actual   the same sentence with the two clauses swapped.

Cause 2 -- partnercentral-marketing-template-and-campaign-read-input-bounds#task#6, GetCampaignTemplate (2 steps in cluster, also task#7):
  $.FieldList[0].Code    expected 'PATTERN_MISMATCH'                                          actual 'VALUE_TOO_LONG'
  $.FieldList[0].Message expected 'Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}'  actual 'Member must have length less than or equal to 18'
  $.FieldList[1].Code    expected 'VALUE_TOO_LONG'                                            actual 'PATTERN_MISMATCH'
  $.FieldList[1].Message expected 'Member must have length less than or equal to 18'          actual 'Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}'
  $.Message expected "2 validation errors detected: Value at 'Identifier' failed to satisfy constraint: Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}; Value at 'Identifier' failed to satisfy constraint: Member must have length less than or equal to 18"
            actual   the same sentence with the two clauses swapped.

Smithy evidence (services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/smithy-model/com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator.json): TemplateSearchText @length 1..512 @pattern ^[^\n\r]+$; CampaignTemplateId @length 18..18 @pattern ^tmpl-[0-9a-z]{13}$ (doc: "tmpl- and 13 lowercase letters or digits"); ValidationExceptionFieldCode values include PATTERN_MISMATCH, VALUE_TOO_SHORT and VALUE_TOO_LONG with exactly the meanings used in each entry. The model does not state an ordering for multiple failures on one member -- the pattern-before-length sequence is recorded behavior only.

## Steps to Reproduce
Against the emulator with any rpcv2Cbor PartnerCentral Marketing client (us-east-1). Each call is refused HTTP 400 / ValidationException; deserialize the body and read FieldList in order together with the clause order inside Message.

1. SearchCampaignTemplates with a valid Catalog and SearchText set to a value that is both empty-after-trim and contains a newline/carriage return, so it breaks @pattern ^[^\n\r]+$ and the @length minimum of 1 at once. Expect FieldList[0].Code='PATTERN_MISMATCH' then FieldList[1].Code='VALUE_TOO_SHORT', and Message listing the pattern clause first; observed the two entries and the two clauses in the reverse order.
2. GetCampaignTemplate with a valid Catalog and Identifier longer than 18 characters that also does not match ^tmpl-[0-9a-z]{13}$. Expect FieldList[0].Code='PATTERN_MISMATCH' then FieldList[1].Code='VALUE_TOO_LONG', with Message listing the pattern clause first; observed the reverse.

To confirm a fix, re-replay partnercentral-marketing-search-templates-search-text-length#task#2 and the binding in Issue-Trace-Ids.
