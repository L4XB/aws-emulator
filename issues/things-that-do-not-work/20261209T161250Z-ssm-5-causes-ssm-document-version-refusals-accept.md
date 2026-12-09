Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.delete-document-default-version-rejected-until-the-default-moves ssm.deleting-one-document-version-keeps-the-rest-and-never-reissues-its-number ssm.get-document-with-both-version-number-and-version-name-rejected ssm.update-document-based-on-a-superseded-version-rejected ssm.update-document-reusing-a-version-name-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.delete-document-default-version-rejected-until-the-default-moves|run#12|AssertionError|assert got == ("InvalidDocumentOperation",
Issue-Key: ssm.deleting-one-document-version-keeps-the-rest-and-never-reissues-its-number|run#12|AssertionError|assert gone == ("InvalidDocument",
Issue-Key: ssm.get-document-with-both-version-number-and-version-name-rejected|_fails_with#16|AssertionError|raise AssertionError(f"the read was expected to be refused, it returned {reply!r}")
Issue-Key: ssm.update-document-based-on-a-superseded-version-rejected|run#10|AssertionError|assert got == ("InvalidDocumentVersion",
Issue-Key: ssm.update-document-reusing-a-version-name-rejected|run#7|AssertionError|assert got == ("DuplicateDocumentVersionName",
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# ssm: 5 causes — SSM document version refusals accept an illegal selector pair and carry emulator-authored codes and messages

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDocument

## Description
Five net-new causes in the SSM Documents version layer. Each is a client-visible divergence in a status/code/message or in which requests are refused at all. Related open/fixed SSM document issues (e.g. 20261127T234429Z-ssm-document-read-projections-omit-modeled-members-and.md) concern read projections and the seeded catalogue, not these version-selector refusals; none of them covers a cause below.

Cause 1 of 5: GetDocument accepts a request that carries BOTH DocumentVersion and VersionName.
AWS: GetDocument's two version selectors are mutually exclusive. Recorded behavior: the call is refused HTTP 400 with code InvalidParameterCombinationException and message `Either Document Version: <version> or Version Name: <versionName> must be specified but not both` — fixed text `Either Document Version: `, ` or Version Name: `, ` must be specified but not both`; the two variable parts are the DocumentVersion and the VersionName taken from the request. The refusal holds whether the pair agrees (both naming the same version) or crosses (naming two different versions). Smithy: the SSM model declares no InvalidParameterCombinationException shape, so this is recorded behavior only — the code is not in the service model's error list and must be emitted as a client error nonetheless.
Emulator: answers HTTP 200 and serves the version named by the pair (a full GetDocument result with Name/VersionName/DocumentVersion/Content).
Why: a client that sends both selectors by mistake is silently served one of them, so it believes it read the version it did not ask for; the mutual-exclusion contract is unenforceable and a guard written against AWS never fires.
Fix: GetDocument's input validation (the GetDocument op handler in the SSM crate) must reject the selector pair before resolving a version.
Traces: ssm.get-document-with-both-version-number-and-version-name-rejected.

Cause 2 of 5: DeleteDocument's default-version refusal message is emulator-authored.
AWS: deleting the default version of a document that still holds other versions is refused with code InvalidDocumentOperation and the fixed message `Default version of the document can't be deleted.` — the message has NO variable part: it names neither the version nor the document.
Emulator: same code, but message `Version <n> of document <name> is its default version and can't be deleted while the document holds other versions`, interpolating the version number and the document name.
Why: message-matching clients and operator runbooks see text AWS never sends, and the emulator leaks the document name into a message AWS keeps fixed.
Fix: DeleteDocument's refusal construction (the DeleteDocument op handler in the SSM crate).
Traces: ssm.delete-document-default-version-rejected-until-the-default-moves.

Cause 3 of 5: reading a DELETED document version is refused as a version-range error rather than as not-found.
AWS: after DeleteDocument(Name, DocumentVersion=<n>) removes one version while others remain, GetDocument(Name, DocumentVersion=<n>) is refused with code InvalidDocument and message `Document with name <name> with version <n> does not exist.` — fixed text `Document with name `, ` with version `, ` does not exist.`; the variable parts are the document name and version number from the request. Smithy: InvalidDocument is `The specified SSM document doesn't exist`; InvalidDocumentVersion is `The document version isn't valid or doesn't exist` — AWS classifies a deleted version as the document-at-that-version being absent.
Emulator: code InvalidDocumentVersion with message `Document version: <n> is invalid, latest version is <latest>`, treating the hole as an out-of-range version and additionally disclosing the latest version number.
Why: a client branching on InvalidDocument to detect a removed version takes the wrong branch, and the message asserts the version is out of range when it existed and was deleted.
Fix: the document-version lookup used by GetDocument/UpdateDocumentDefaultVersion in the SSM crate must distinguish a deleted (tombstoned) version number from one never minted.
Traces: ssm.deleting-one-document-version-keeps-the-rest-and-never-reissues-its-number.

Cause 4 of 5: UpdateDocument based on a superseded version is refused with the wrong code AND the wrong message.
AWS: UpdateDocument accepts only the latest version as its base. Naming a superseded version is refused with code InvalidDocumentVersion and message `Version provided for document <name> is not latest. Please provide the latest version to update document <name>` — fixed text `Version provided for document `, ` is not latest. Please provide the latest version to update document `; the one variable part is the document name, which appears twice. Note the message does NOT quote the submitted version number.
Emulator: code InvalidDocumentOperation with message `Systems Manager supports updating only the latest version of the document; the latest version of document <name> is <latest>`.
Why: the code is the classification clients branch on, and InvalidDocumentOperation vs InvalidDocumentVersion are different classes in the model (InvalidDocumentOperation documents a sharing conflict); a retry-with-latest handler keyed on InvalidDocumentVersion never runs.
Fix: UpdateDocument's base-version check (the UpdateDocument op handler in the SSM crate) — the error class and its message template.
Traces: ssm.update-document-based-on-a-superseded-version-rejected.

Cause 5 of 5: UpdateDocument's duplicate-VersionName refusal returns the model's prose instead of AWS's message.
AWS: reusing a VersionName an earlier version of the same document already carries is refused with code DuplicateDocumentVersionName and message `Document version name <versionName> has already been used for another version of this document` — fixed text `Document version name `, ` has already been used for another version of this document`; the variable part is the VersionName from the request.
Emulator: correct code, but the message is the Smithy shape documentation verbatim: `The version name has already been used in this document. Specify a different version name, and then try again.` — it names no version.
Why: the message does not tell the caller WHICH name collided, and differs from AWS's wording, so message assertions and log scraping diverge.
Fix: UpdateDocument's VersionName uniqueness check (the UpdateDocument op handler in the SSM crate) must format AWS's message rather than fall back to the error shape's doc string.
Traces: ssm.update-document-reusing-a-version-name-rejected.

## Evidence
Cause 1: GetDocument(Name=<doc>, DocumentVersion='2', VersionName='build-b') answered HTTP 200 with {'DocumentVersion': '2', 'VersionName': 'build-b', 'Status': 'Active', 'Content': ...}; expected ('InvalidParameterCombinationException', 'Either Document Version: 2 or Version Name: build-b must be specified but not both'). The crossed pair (DocumentVersion='1', VersionName='build-b') is equally accepted.
Cause 2: expected ('InvalidDocumentOperation', "Default version of the document can't be deleted."); got ('InvalidDocumentOperation', "Version 1 of document <name> is its default version and can't be deleted while the document holds other versions").
Cause 3: expected ('InvalidDocument', 'Document with name <name> with version 2 does not exist.'); got ('InvalidDocumentVersion', 'Document version: 2 is invalid, latest version is 3').
Cause 4: expected ('InvalidDocumentVersion', 'Version provided for document <name> is not latest. Please provide the latest version to update document <name>'); got ('InvalidDocumentOperation', 'Systems Manager supports updating only the latest version of the document; the latest version of document <name> is 2').
Cause 5: expected ('DuplicateDocumentVersionName', 'Document version name release-1.0 has already been used for another version of this document'); got ('DuplicateDocumentVersionName', 'The version name has already been used in this document. Specify a different version name, and then try again.').

## Steps to Reproduce
1. CreateDocument(Name=D, DocumentType='Command', DocumentFormat='JSON', VersionName='build-a'); wait Active at version 1. UpdateDocument(Name=D, DocumentVersion='$LATEST', VersionName='build-b') -> version 2.
2. GetDocument(Name=D, DocumentVersion='2', VersionName='build-b') and GetDocument(Name=D, DocumentVersion='1', VersionName='build-b') — expect InvalidParameterCombinationException both times (Cause 1).
3. On a two-version document whose default is still version 1, DeleteDocument(Name=D, DocumentVersion='1') — compare the InvalidDocumentOperation message (Cause 2).
4. On a three-version document, DeleteDocument(Name=D, DocumentVersion='2'), then GetDocument(Name=D, DocumentVersion='2') — expect InvalidDocument 'Document with name D with version 2 does not exist.' (Cause 3).
5. On a two-version document, UpdateDocument(Name=D, Content=<new>, DocumentVersion='1') — expect InvalidDocumentVersion with AWS's 'Version provided for document ... is not latest' text (Cause 4).
6. On a document created with VersionName='release-1.0', UpdateDocument(Name=D, Content=<new>, DocumentVersion='$LATEST', VersionName='release-1.0') — compare the DuplicateDocumentVersionName message (Cause 5).
