Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__ssm.application-configuration-document-without-a-schema-rejected
Issue-Key: appconfig__ssm.application-configuration-document-without-a-schema-rejected|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.ssm#AmazonSSM
Issue-Commit: 68e0d4ac90beb0a45c2c1e7d1b1e8c1ae81cd411

# appconfig__ssm: SSM UpdateDocument never validates an ApplicationConfiguration document's content against the ApplicationConfigurationSchema it Requires, so a schema-violating version is accepted and becomes $LATEST (1 cause)

> _Note: this issue was identified against the code base at commit `68e0d4ac90beb0a45c2c1e7d1b1e8c1ae81cd411`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDocument

## Description
One net-new root cause under `### appconfig__ssm`, grounded in the failing check appconfig__ssm.application-configuration-document-without-a-schema-rejected. It is NOT the cause already filed as 20261216T193947Z-appconfig-ssm-ssm-createdocument-accepts-an-applicationconfiguration-document.md (that issue owns CreateDocument's missing refusal of a schemaless ApplicationConfiguration document); the check now gets past that create leg and fails one call later, on UpdateDocument, which that issue neither names nor covers.

Cause 1 of 1: SSM UpdateDocument admits a new version of an ApplicationConfiguration document whose content violates the JSON Schema held in the ApplicationConfigurationSchema document the document Requires.
AWS: an ApplicationConfiguration document is created with Requires=[{Name:<schema document>, Version:<n>}] naming an ApplicationConfigurationSchema document (Smithy: CreateDocument.Requires -> DocumentRequiresList, @length min 1; DocumentRequires members Name/Version), and every subsequent version of that document is validated against that schema before it is stored. A version whose content breaks the schema is refused with the modeled error InvalidDocumentContent (Smithy: UpdateDocument errors include InvalidDocumentContent, client error, HTTP 400), and the document's LatestVersion stays at the last conforming version. The refusal message is the schema validator's report wrapped in brackets; its fixed text is the wrapper and the validator sentence, `[message: "numeric instance is lower than the required minimum (minimum: <minimum>, found: <value>)" - parent node: /<member>]`, and its variable parts come from the schema and the request: `<minimum>` is the `minimum` the schema declares, `<value>` the number the submitted content carries, and `/<member>` the JSON pointer of the offending node in that content. For the recorded case (schema `{"properties":{"retries":{"type":"integer","minimum":0}},"required":["retries"]}` and content `{"retries": -1}`) that renders as `[message: "numeric instance is lower than the required minimum (minimum: 0, found: -1)" - parent node: /retries]` — those three numbers/names are the request's and the schema's values filling the template, not part of it. Beyond the numeric-minimum rule, the requirement is general: any content the required schema rejects (wrong type, missing required property, additional property where additionalProperties is false) is refused with InvalidDocumentContent carrying that validator's own report.
Emulator: UpdateDocument(Name=<doc>, Content={"retries": -1}, DocumentVersion="$LATEST", DocumentFormat="JSON") answers HTTP 200 with a full DocumentDescription — Status 'Updating', DocumentType 'ApplicationConfiguration', DocumentVersion '2', LatestVersion '2', DefaultVersion '1', Requires naming the schema document, and `SchemaVersion: ''`. No validation against the required schema happens at all: the content is stored as a new version and becomes $LATEST, and the handler persists an empty SchemaVersion for a document that does declare a schema.
Why: a client authoring AppConfig configuration held in SSM documents relies on SSM to be the gate that rejects a bad configuration revision. Here the bad revision is accepted and promoted to $LATEST, so the authoring error is not reported where it is made; it either surfaces much later as an AppConfig validate/deploy failure or, worse, deploys unvalidated configuration to hosts. Nothing a client can read back (status, version numbers) distinguishes the broken version from a good one, and rollback logic keyed on "the update was refused, LatestVersion is unchanged" takes the wrong branch.
Fix: UpdateDocument's validation in the SSM service — for a document whose Requires names an ApplicationConfigurationSchema document, load that schema document's content and validate the submitted Content against it before any version is minted, returning InvalidDocumentContent with the validator's report when it fails and leaving LatestVersion untouched; the same validation belongs on CreateDocument's conforming-version path. The document record's SchemaVersion must also be derived from the content/required schema instead of being stored empty.
Traces: appconfig__ssm.application-configuration-document-without-a-schema-rejected.

## Evidence
Failing check appconfig__ssm.application-configuration-document-without-a-schema-rejected, at `bad = _refusal(lambda: ssm.update_document(Name=doc, Content=_VIOLATING, DocumentVersion="$LATEST", DocumentFormat="JSON"))`:

Expected (what the check grades, and what AWS answers): a ClientError with Error.Code == 'InvalidDocumentContent' and Error.Message == '[message: "numeric instance is lower than the required minimum (minimum: 0, found: -1)" - parent node: /retries]' (HTTP 400), followed by DescribeDocument reporting LatestVersion == '1'.

Actual: HTTP 200 and
  AssertionError: the call was expected to be refused but returned {'DocumentDescription': {'Hash': '<sha256>', 'HashType': 'Sha256', 'Name': '<document name>', 'Owner': '<account>', 'CreatedDate': <ts>, 'Status': 'Updating', 'DocumentVersion': '2', 'PlatformTypes': [], 'DocumentType': 'ApplicationConfiguration', 'SchemaVersion': '', 'LatestVersion': '2', 'DefaultVersion': '1', 'DocumentFormat': 'JSON', 'Tags': [...], 'Requires': [{'Name': '<schema document>', 'Version': '1'}], 'CloudProviders': ['AWS']}, 'ResponseMetadata': {..., 'HTTPStatusCode': 200, ...}}

The Hash, Name, Owner, CreatedDate and RequestId are per-run values and are not part of the requirement; the requirement is the 400/InvalidDocumentContent refusal, its message template, and LatestVersion remaining '1'. The preceding leg of the same check (CreateDocument of the ApplicationConfiguration document naming the schema in Requires, DocumentVersion '1') succeeded, so the schema document and the requiring document both exist in emulator state when the unvalidated update is accepted.

## Steps to Reproduce
1. ssm:CreateDocument(Name=<schema>, DocumentType='ApplicationConfigurationSchema', DocumentFormat='JSON', Content='{"$schema":"http://json-schema.org/draft-04/schema#","type":"object","properties":{"retries":{"type":"integer","minimum":0}},"required":["retries"],"additionalProperties":false}').
2. ssm:CreateDocument(Name=<doc>, DocumentType='ApplicationConfiguration', DocumentFormat='JSON', Content='{"retries": 3}', Requires=[{'Name': <schema>, 'Version': '1'}]) — succeeds, DocumentVersion '1'.
3. ssm:UpdateDocument(Name=<doc>, DocumentVersion='$LATEST', DocumentFormat='JSON', Content='{"retries": -1}') — content that violates the required schema's `minimum: 0`.
   Observed: HTTP 200, DocumentVersion '2', LatestVersion '2', SchemaVersion ''.
   Expected: HTTP 400 InvalidDocumentContent '[message: "numeric instance is lower than the required minimum (minimum: 0, found: -1)" - parent node: /retries]'.
4. ssm:DescribeDocument(Name=<doc>) — observed LatestVersion '2'; expected '1', the last conforming version.
