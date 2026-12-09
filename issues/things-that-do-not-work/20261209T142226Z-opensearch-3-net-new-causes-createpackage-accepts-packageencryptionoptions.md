Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.dictionary-package-encryption-options-rejected opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused opensearch.list-applications-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.dictionary-package-encryption-options-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused|run#14|AssertionError|assert re.fullmatch(r"F[0-9]+", package_id), f"PackageID has an unexpected shape: {package_id!r}"
Issue-Key: opensearch.list-applications-unissued-next-token-rejected|run#14|AssertionError|assert got == expected, f"an unissued nextToken gave {got!r}, expected {expected!r}"
Issue-Commit: de71afc6a04dccee2df36a0e919437496f95575b

# opensearch: 3 net-new causes — CreatePackage accepts PackageEncryptionOptions on a TXT-DICTIONARY package, mints the wrong PackageID form, and ListApplications miswords its pagination-token refusal

> _Note: this issue was identified against the code base at commit `de71afc6a04dccee2df36a0e919437496f95575b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePackage

## Description
Three net-new opensearch control-plane causes, clustered into one issue because they belong to one service. 3 causes.

Cause 1 of 3: CreatePackage does not refuse PackageEncryptionOptions on a TXT-DICTIONARY package, and creates the package anyway.
AWS: Smithy: CreatePackage models PackageEncryptionOptions (structure {KmsKeyIdentifier, EncryptionEnabled @required boolean}) as an optional input member and declares ValidationException (HTTP 400) among its errors; the model does not say which package types accept it, so the type-conditional gate is recorded behavior only. The recording shows AWS refusing a CreatePackage that names PackageEncryptionOptions with PackageType=TXT-DICTIONARY: HTTP 400, error code ValidationException, message "Operation not allowed. Unsupported option [PackageEncryptionOptions] specified in the request." In that message the fixed text is "Operation not allowed. Unsupported option [" … "] specified in the request." and the only variable part is the member name taken from the request (here PackageEncryptionOptions). The refusal creates nothing: a name-filtered DescribePackages for the refused name lists no package, and the same request WITHOUT that option imports the dictionary and settles AVAILABLE.
Emulator: answers HTTP 200 with PackageDetails {PackageType: 'TXT-DICTIONARY', PackageStatus: 'COPYING', PackageEncryptionOptions: {'EncryptionEnabled': false}, …} — the unsupported option is accepted, echoed back, and a package record is created under the refused name.
Why: a client that sets PackageEncryptionOptions is told the option took effect on a package type that cannot carry it, so it believes a dictionary package is under its own encryption configuration when no such configuration exists; and a caller that handles the refusal (and therefore does no cleanup) is left with a stray package it never agreed to create, which later collides on its own name and counts against the account's package limit.
Fix: the input validation of the CreatePackage handler in the opensearch service crate — gate PackageEncryptionOptions on the package type and refuse with the modeled ValidationException BEFORE any record is written to the package state.
Traces: opensearch.dictionary-package-encryption-options-rejected.

Cause 2 of 3: CreatePackage mints a PackageID in the wrong form for a package the account creates.
AWS: Smithy: PackageID carries @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$, so the model admits two forms and does not say which one a create mints — recorded behavior only. The recording for a TXT-DICTIONARY package created from S3 by CreatePackage shows the F-form: an "F" followed by decimal digits (^F[0-9]+$). The requirement is the FORM, never the digits of one run.
Emulator: returns PackageID 'pkg-d512d4d356d346cfb15bc8d7a151a9de' — the pkg-<hex> form with a dash-stripped UUID.
Why: a client that validates, stores at a fixed width, or routes on the id's form (the F-form is what the console, CLI examples and association APIs show for an account-owned package) rejects or mangles an id this emulator mints, and the ids it mints are not interchangeable with the ids the rest of the package API reports.
Related, NOT a duplicate: open issue 20261209T121148Z-opensearch-epoch-second-timestamps-carry-host-clock-microsecond.md (its cause 3) asks for the pkg- form widened to a 40-character hex digest, from the wire corpus' published/vended catalog rows. This behavioral recording shows that a package the ACCOUNT creates through CreatePackage gets the F-form instead, so the minting rule has to distinguish the two populations rather than widen one; a fixer should reconcile both issues in the same place.
Traces: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused.

Cause 3 of 3: ListApplications refuses an unissued nextToken with the wrong message.
AWS: recorded behavior only (the model declares ValidationException (HTTP 400) for ListApplications and says nothing about the token's encoding). AWS reads the token's first two base64-decoded bytes as a payload-wrapping schema number and refuses with HTTP 400, code ValidationException, message "Pagination token exception in operation 'ListWebApps': invalid payload wrapping schema <N>". The fixed text is "Pagination token exception in operation 'ListWebApps': invalid payload wrapping schema " — including the service's internal operation name 'ListWebApps' rather than the modeled ListApplications — and the one variable part is <N>, the big-endian integer formed from the first two bytes of base64-decode(nextToken) (for the recorded token 'c2ltMnJlYWwtbmV2ZXItaXNzdWVk' that is 29545). The status and code the emulator returns are already right; only the message diverges.
Emulator: message "NextToken is not a pagination token this operation issued. Send the NextToken returned by the previous page, or omit it to start from the first page."
Why: the error message is part of the contract. A client, test or operator runbook that matches AWS's text — or that parses the schema number out of it to tell a corrupt token from a token minted by another operation — sees no match and classifies the refusal as an unknown validation failure instead of a bad page token, so retry/repagination logic that keys on it never fires.
Related, NOT a duplicate: open issue 20261209T121148Z-opensearch-constraint-refusal-message-text-diverges-from-aws.md covers four other validation paths' message text; this pagination-token path is not among them.
Fix: the ListApplications pagination-token validation in the opensearch service crate — derive the schema number from the token's first two decoded bytes and word the ValidationException exactly as AWS does for this error class.
Traces: opensearch.list-applications-unissued-next-token-rejected.

## Evidence
Cause 1: CreatePackage(PackageName=<name>, PackageType='TXT-DICTIONARY', PackageSource={S3BucketName,S3Key}, PackageEncryptionOptions={'EncryptionEnabled': False}) expected to be refused with ('ValidationException', 'Operation not allowed. Unsupported option [PackageEncryptionOptions] specified in the request.'); the emulator answered HTTP 200 with PackageDetails {'PackageID': 'pkg-d6295828d4b6488e9aafa297b5442266', 'PackageType': 'TXT-DICTIONARY', 'PackageStatus': 'COPYING', 'PackageEncryptionOptions': {'EncryptionEnabled': False}} — check failure: "expected the call to be refused, but it succeeded".
Cause 2: AssertionError: PackageID has an unexpected shape: 'pkg-d512d4d356d346cfb15bc8d7a151a9de' (expected ^F[0-9]+$, the form the recording shows for a TXT-DICTIONARY package created by CreatePackage).
Cause 3: an unissued nextToken gave ('ValidationException', 'NextToken is not a pagination token this operation issued. Send the NextToken returned by the previous page, or omit it to start from the first page.'), expected ('ValidationException', "Pagination token exception in operation 'ListWebApps': invalid payload wrapping schema 29545") — 29545 being int.from_bytes(base64.b64decode('c2ltMnJlYWwtbmV2ZXItaXNzdWVk')[:2], 'big') for the token that run sent.

## Steps to Reproduce
Cause 1: put a stopwords file in an S3 bucket, then CreatePackage(PackageType='TXT-DICTIONARY', PackageSource=<that object>, PackageEncryptionOptions={'EncryptionEnabled': False}). Expect HTTP 400 ValidationException 'Operation not allowed. Unsupported option [PackageEncryptionOptions] specified in the request.' and DescribePackages(Filters=[{Name:'PackageName',Value:[<name>]}]) empty; the same request without PackageEncryptionOptions must succeed and settle AVAILABLE. (Replay opensearch.dictionary-package-encryption-options-rejected.)
Cause 2: CreatePackage(PackageType='TXT-DICTIONARY', PackageSource=<S3 object>) and inspect PackageDetails.PackageID — it must match ^F[0-9]+$. (Replay opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused.)
Cause 3: create two applications, ListApplications(maxResults=1), then ListApplications(maxResults=1, nextToken='c2ltMnJlYWwtbmV2ZXItaXNzdWVk') and compare the ValidationException message with AWS's "Pagination token exception in operation 'ListWebApps': invalid payload wrapping schema <first two decoded bytes as a big-endian int>"; the token the previous page issued must still work afterwards. (Replay opensearch.list-applications-unissued-next-token-rejected.)
