Issue-Source: trace-sweep-divergence
Issue-Trace: b2bi-mapping-template-and-test-mapping
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: b2bi-mapping-template-and-test-mapping b2bi-starter-mapping-template-transaction-set-enum-validation
Issue-Shape-Id: com.amazonaws.b2bi#B2BI
Issue-Key: b2bi|CreateStarterMappingTemplate|2xx->2xx|$.mappingTemplate
Issue-Finder-Service: com.amazonaws.b2bi#B2BI
Issue-Trace-Services: com.amazonaws.b2bi#B2BI
Issue-Commit: 6c9d6d51c2af891e9e787915089b37708a80f899

# b2bi CreateStarterMappingTemplate: generated mappingTemplate transaction body diverges from AWS's starter template

> _Note: this issue was identified against the code base at commit `6c9d6d51c2af891e9e787915089b37708a80f899`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStarterMappingTemplate

## Description
Cause 1 of 1: CreateStarterMappingTemplate answers HTTP 200 with the right response shape, but the TEXT of the required `mappingTemplate` member is not the starter-template document AWS answers with for the same request. The replay reports exactly one diverging key, `$.mappingTemplate` (value_mismatch), on all three steps of the cluster (two fixtures).

AWS: Smithy (model services/service-com-amazonaws-b2bi-b2bi/smithy-model/com-amazonaws-b2bi-b2bi.json): CreateStarterMappingTemplate is an awsJson RPC op (POST /createmappingstarttemplate, success 200) whose input is `mappingType` (enum MappingType, required), `templateDetails` (union TemplateDetails -> X12Details{transactionSet: X12TransactionSet, version: X12Version}, required) and the optional `outputSampleLocation` (S3Location); its output is `CreateStarterMappingTemplateResponse$mappingTemplate` (String, required). The model constrains NOTHING about the document's content, so the requirement for the content is recorded behavior only. The recording shows a pretty-printed JSON document — two-space indent, a space on BOTH sides of each `:`, an array opened on the line of its member — holding one `interchanges` entry, holding one `functional_groups` entry, holding one `transactions` entry, holding `segments`. Its FIXED text is the member naming and the operation's own worked-example envelope: ISA_01_AuthorizationQualifier/ISA_03_SecurityQualifier the no-information qualifier, ISA_02_AuthorizationInformation and ISA_04_SecurityInformation blank at their ten-character width, ISA_05_SenderQualifier/ISA_07_ReceiverQualifier the mutually-defined qualifier, ISA_06_SenderId/ISA_08_ReceiverId the example party ids padded to fifteen characters, ISA_09_Date/ISA_10_Time the example stamp (ISA09 the century-less form of the date GS04 carries), ISA_11_StandardsId "U" below release 4020, ISA_12_Version the five-digit release form, ISA_13_InterchangeControlNumber at its nine-digit width, ISA_14_AcknowledgmentRequested "0", ISA_15_TestIndicator "P", NO ISA16 and NO envelope trailer; then GS_01_FunctionalIdentifierCode..GS_08_Version (GS07 the responsible-agency code, GS08 the six-digit version/release code), ST_01_TransactionSetIdentifierCode/ST_02_TransactionSetControlNumber, then `segments`: one object per segment of THAT transaction set's X12 table, every element position keyed `<SEGMENT>_<position>` and carrying the bare token `PLACEHOLDER`, with the transaction set's detail table grouped into a single `<SEGMENT>-<position>_loop` entry and the summary segments beside that loop. The VARIABLE parts are taken from the request: the three-digit transaction set code, the version/release code, and which segments and how many element positions that transaction set's table defines. The envelope values are the operation's fixed worked example and never move with the clock.

Emulator: HTTP 200 and the member are right, but the generated text is not the recorded one. The recorded prefix through the ISA/GS/ST envelope and the first two body segments (BEG_01..BEG_12, CUR_01..CUR_09, all bare `PLACEHOLDER`) is exactly what the handler builds today, so the diverging material is the REMAINDER of the transaction body — the part of the requested transaction set's table that is not read off a recording. Hypothesis: the segment list, the per-segment element counts and the detail-loop/summary grouping are hand-transcribed from the ASC X12 segment directory rather than from AWS: for "850" the table is CUR(9)/REF(4)/PER(9)/DTM(6)/N1(6)/N2(2)/N3(2)/N4(6, raised to 7 from release 5010)/PO1(25)/PID(9)/CTT(7), with only the CUR count taken from the recording, and the grouping comes from the X12 reader's detail_loop_segment/SUMMARY_SEGMENTS. A segment AWS's own table places there that this list omits, or an element count or loop grouping taken from the directory instead of from AWS, makes the two documents differ past the point that was transcribed from the recording.

Why: a client calls this operation to get the skeleton it writes its JSONata/XSLT mapping against, then uses that mapping with TestMapping/CreateTransformer. A template whose segment list, element positions or loop grouping differs from AWS's is answered 200 and looks valid, so a mapping authored against the emulator addresses paths the real document does not have and omits ones it does — the mapping then evaluates to a document that fails or silently drops fields only against real AWS, which is precisely the failure an emulator exists to prevent.

Fix: the starter-template document GENERATOR in the CreateStarterMappingTemplate handler — the per-transaction-set segment table and element counts the transaction's `segments` list is built from, and the detail-loop/summary grouping it shares with this service's X12 reader. NOT the serializer (the recorded JSON layout — `" : "` separator, two-space indent, array on its opening line — is already produced) and NOT the envelope (every recorded ISA/GS/ST element value matches).

Not covered by any OPEN issue. The replay marks this cluster with no `owned_by` and no `stub_path`. The previously filed issue 20261216T185051Z-b2bi-createstartermappingtemplate-returns-a-mappingtemplate-document-that-diverges-from.md describes the same operation but is RESOLVED (it sits in the fixed set, as do a dozen earlier attempts at this generator), so it covers nothing; the cluster still diverges and has additionally grown a third member in a second fixture. The open b2bi issue 20261217T075706Z-b2bi-enum-value-set-validationexception-clause-is-worded.md owns the 400 ValidationException WORDING clusters of this service, not this 200 document, and 20261109T123922Z-b2bi-cloudformation-... is about CloudFormation resource-type registration.

Traces: b2bi-mapping-template-and-test-mapping#task#1 (representative), b2bi-mapping-template-and-test-mapping#task#2, b2bi-starter-mapping-template-transaction-set-enum-validation#task#3 — all three answer 200 and all three report `$.mappingTemplate` as the sole diverging key.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200). Fixture `b2bi-mapping-template-and-test-mapping`, step `task#1`, operation CreateStarterMappingTemplate, verdict `mismatch`, divergence_key `service=b2bi|CreateStarterMappingTemplate|status=200->200|keys=$.mappingTemplate`.

Expected status 200, actual status 200 — status and response shape agree. Diverging key: `$.mappingTemplate` (value_mismatch), the operation's only output member.

Expected value, as recorded (prefix, verbatim from the replay detail):
{
  "interchanges" : [ {
    "ISA_01_AuthorizationQualifier" : "00",
    "ISA_02_AuthorizationInformation" : "          ",
    "ISA_03_SecurityQualifier" : "00",
    "ISA_04_SecurityInformation" : "          ",
    "ISA_05_SenderQualifier" : "ZZ",
    "ISA_06_SenderId" : "04000          ",
    "ISA_07_ReceiverQualifier" : "ZZ",
    "ISA_08_ReceiverId" : "58401          ",
    "ISA_09_Date" : "090122",
    "ISA_10_Time" : "0519",
    "ISA_11_StandardsId" : "U",
    "ISA_12_Version" : "00401",
    "ISA_13_InterchangeControlNumber" : "000015712",
    "ISA_14_AcknowledgmentRequested" : "0",
    "ISA_15_TestIndicator" : "P",
    "functional_groups" : [ {
      "GS_01_FunctionalIdentifierCode" : "PO",
      "GS_02_ApplicationSenderCode" : "11111",
      "GS_03_ApplicationReceiverCode" : "22222",
      "GS_04_Date" : "20090122",
      "GS_05_Time" : "0519",
      "GS_06_GroupControlNumber" : "000001",
      "GS_07_ResponsibleAgencyCode" : "X",
      "GS_08_Version" : "004010",
      "transactions" : [ {
        "ST_01_TransactionSetIdentifierCode" : "850",
        "ST_02_TransactionSetControlNumber" : "000001",
        "segments" : [ { "BEG_01".."BEG_12" : "PLACEHOLDER" }, { "CUR_01".."CUR_09" : "PLACEHOLDER" }, ...
(the party ids, control numbers, date and time above are the operation's fixed worked example, not per-run values; the transaction set code, the version/release code and the segment/element positions are what the request determines)

Actual value: the emulator's own generated document for the same request — the replay reports the member as a whole mismatched. The recorded prefix through BEG_01..BEG_12 and CUR_01..CUR_09 is reproduced by the current generator, so the diverging material is the rest of the requested transaction set's `segments`.

Affected cluster members (affected_count 3): b2bi-mapping-template-and-test-mapping#task#1, b2bi-mapping-template-and-test-mapping#task#2, b2bi-starter-mapping-template-transaction-set-enum-validation#task#3.

Code evidence for the suspect component: services/service-com-amazonaws-b2bi-b2bi/src/ops/create_starter_mapping_template.rs — `BODY_SEGMENTS` (line 764) hand-transcribes each transaction set's table from the ASC X12 segment directory ("850" at lines 765-781: CUR/REF/PER/DTM/N1/N2/N3/N4/PO1/PID/CTT), with only `CUR_ELEMENTS` (line 704) read off the recording and `RELEASE_GROWN_SEGMENTS` (line 732) adjusting N4 per release; `transaction_set_segments` (line 895) concatenates the beginning segment with that table and `transaction_body` (line 958) applies the reader's detail-loop/summary grouping (`detail_loop_segment`, `SUMMARY_SEGMENTS`, imported at lines 255-260). The envelope constants (lines 1113-1193) match the recording element for element.

Model evidence: smithy_query(operation="CreateStarterMappingTemplate") -> input {mappingType (required, enum MappingType), templateDetails (required, TemplateDetails), outputSampleLocation (S3Location)}, output {mappingTemplate (String, required)}, http {POST /createmappingstarttemplate, 200, inert (RPC)}; no constraint trait on mappingTemplate, i.e. the content is recorded behavior only.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. replay_wire_corpus() against trace set simparity-wire-aws-v1.
3. Fixture `b2bi-mapping-template-and-test-mapping`, steps `task#1` and `task#2`, and fixture `b2bi-starter-mapping-template-transaction-set-enum-validation`, step `task#3`: each POSTs CreateStarterMappingTemplate with a `templateDetails.x12` naming an X12 purchase-order transaction set and an X12 version, plus a `mappingType`.
4. Each answers 200 with `mappingTemplate` present, and each reports `$.mappingTemplate: value_mismatch` — the generated template is not the one AWS recorded for that transaction set and version.
5. Equivalently by hand: call CreateStarterMappingTemplate with mappingType JSONATA and templateDetails.x12 = {transactionSet: X12_850, version: VERSION_4010}, then diff the returned document against AWS's starter template for the same pair. The envelope, the GS/ST header and the first body segments agree; the transaction's remaining `segments` (which segments the table carries, their element counts, and how the detail table is grouped) do not.
