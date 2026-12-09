Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-delete-domain-policy-parameter-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-delete-domain-policy-parameter-bounds codeartifact-get-domain-policy-parameter-bounds codeartifact-get-repository-permissions-policy-name-bounds codeartifact-list-repositories-parameter-bounds codeartifact-associated-package-group-name-bound-and-absent-domain codeartifact-get-package-version-readme-request-validation codeartifact-update-package-group-field-bounds
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|DeleteDomainPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|GetDomainPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|GetRepositoryPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|ListRepositories|4xx->4xx|$.message
Issue-Key: codeartifact|GetAssociatedPackageGroup|4xx->4xx|$.message
Issue-Key: codeartifact|GetPackageVersionReadme|4xx->4xx|$.message
Issue-Key: codeartifact|UpdatePackageGroup|4xx->4xx|$.message
Issue-Commit: c77974b65db1f43df6da3b09963fe0a64796a729

# CodeArtifact ValidationException messages diverge from AWS wording

> _Note: this issue was identified against the code base at commit `c77974b65db1f43df6da3b09963fe0a64796a729`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDomainPermissionsPolicy

## Description
The emulator returns the right status (400) and the right error type (ValidationException) for constraint violations, but builds the `message` differently from AWS in three ways that are all properties of the shared validation-message builder: the order in which multiple constraint failures are listed, the member name used to name the offending input, and the rendering of the offending value. The message text of an error is a requirement, so each of these is a defect.

Message template (AWS): fixed text "<N> validation error[s] detected: " followed by the per-error clauses joined with "; "; each clause is fixed text "Value '<value>' at '<member>' failed to satisfy constraint: " plus one of the fixed constraint texts "Member must satisfy regular expression pattern: <pattern>", "Member must have length greater than or equal to <min>", "Member must have length less than or equal to <max>". Variable parts are only <N>, <value> (verbatim from the request, untruncated), <member>, <pattern> and the bound; the recorded domain/repository/package names and the 'p'/'d' filler strings in the traces are request values filling that template, not part of it.

Cause 1 of 7 -- multiple-failure ORDER, DeleteDomainPermissionsPolicy:
  AWS: when one member violates both its pattern and its length bound, the PATTERN clause is listed first and the LENGTH clause second: "2 validation errors detected: Value '<v>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\\-]{0,48}[a-z0-9]; Value '<v>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50". Smithy: DomainName @length min 2 max 50, @pattern ^[a-z][a-z0-9\\-]{0,48}[a-z0-9]$; error ValidationException (httpError 400).
  Emulator: emits the LENGTH clause first and the pattern clause second (same two clauses, swapped).
  Why: a client or test that matches on the message prefix (the first clause names the constraint AWS considers primary) mis-detects which constraint failed.
  Fix: the ordering in the shared request-validation message builder (emit pattern before length when a member fails both).
  Traces: codeartifact-delete-domain-policy-parameter-bounds#task#1.

Cause 2 of 7 -- same ORDER defect on the lower length bound, GetDomainPermissionsPolicy:
  AWS: "2 validation errors detected: Value 'q' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\\-]{0,48}[a-z0-9]; Value 'q' at 'domain' failed to satisfy constraint: Member must have length greater than or equal to 2" (Smithy: DomainName @length min 2).
  Emulator: length clause first, pattern clause second.
  Why / Fix: as cause 1.
  Traces: codeartifact-get-domain-policy-parameter-bounds#task#1 (cluster also covers task#3).

Cause 3 of 7 -- same ORDER defect for RepositoryName, GetRepositoryPermissionsPolicy:
  AWS: "2 validation errors detected: Value 'r' at 'repository' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9][A-Za-z0-9._\\-]{1,99}; Value 'r' at 'repository' failed to satisfy constraint: Member must have length greater than or equal to 2" (Smithy: RepositoryName @length min 2 max 100, @pattern ^[A-Za-z0-9][A-Za-z0-9._\\-]{1,99}$).
  Emulator: length clause first.
  Why / Fix: as cause 1.
  Traces: codeartifact-get-repository-permissions-policy-name-bounds#task#3 (cluster also covers task#4, task#5).

Cause 4 of 7 -- same ORDER defect for repositoryPrefix, ListRepositories:
  AWS: "2 validation errors detected: Value 's' at 'repositoryPrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9][A-Za-z0-9._\\-]{1,99}; Value 's' at 'repositoryPrefix' failed to satisfy constraint: Member must have length greater than or equal to 2".
  Emulator: length clause first.
  Why / Fix: as cause 1. (The open issue 20261209T153048Z-codeartifact-listrepositories-stub.md covers ListRepositories being an unimplemented scaffold; it does not carry this replay key and the replay shows the operation answering 400, so this message defect is filed separately.)
  Traces: codeartifact-list-repositories-parameter-bounds#task#4.

Cause 5 of 7 -- wrong MEMBER NAME for PackageName, GetAssociatedPackageGroup:
  AWS: names the offending member 'packageName' even though the modeled input member and query parameter are both `package`: "1 validation error detected: Value '<v>' at 'packageName' failed to satisfy constraint: Member must have length less than or equal to 255". Smithy: GetAssociatedPackageGroup.package -> PackageName @length min 1 max 255, httpQuery "package"; the 'packageName' spelling is recorded behavior only.
  Emulator: names it 'package' (the model member name), so the message reads "... at 'package' failed to satisfy constraint: ...".
  Why: a client that parses the member name out of the message to map the failure back onto its request field gets a name AWS never emits.
  Fix: the validation-message builder's member-name mapping for PackageName inputs.
  Traces: codeartifact-associated-package-group-name-bound-and-absent-domain#task#3.

Cause 6 of 7 -- same MEMBER NAME defect, GetPackageVersionReadme:
  AWS: "1 validation error detected: Value '<v>' at 'packageName' failed to satisfy constraint: Member must have length less than or equal to 255" (Smithy: GetPackageVersionReadme.package -> PackageName @length max 255).
  Emulator: "... at 'package' ...".
  Why / Fix: as cause 5.
  Traces: codeartifact-get-package-version-readme-request-validation#task#4.

Cause 7 of 7 -- offending VALUE truncated, UpdatePackageGroup:
  AWS: quotes the offending value in full, however long it is: "1 validation error detected: Value '<the complete 1001-character description>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1000". Smithy: UpdatePackageGroup.description -> Description @length min 0 max 1000.
  Emulator: truncates the quoted value and appends an elision marker of its own invention, "...ddd... [1001 bytes]", before closing the quote.
  Why: the message no longer contains the rejected value, so a client that logs or echoes it loses the input that failed, and any equality check on the AWS message text fails.
  Fix: the validation-message builder's value rendering (quote the request value verbatim, no truncation marker).
  Traces: codeartifact-update-package-group-field-bounds#task#1 (cluster also covers task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1 -- 7 mismatch clusters, every one status 400 -> 400 with only $.message diverging:
1. codeartifact-delete-domain-policy-parameter-bounds#task#1 DeleteDomainPermissionsPolicy
   expected: "2 validation errors detected: Value '<domain>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\\-]{0,48}[a-z0-9]; Value '<domain>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50"
   actual:   same two clauses with the length clause first and the pattern clause second.
2. codeartifact-get-domain-policy-parameter-bounds#task#1 GetDomainPermissionsPolicy -- expected pattern clause then "Member must have length greater than or equal to 2"; actual length clause first.
3. codeartifact-get-repository-permissions-policy-name-bounds#task#3 GetRepositoryPermissionsPolicy -- expected pattern clause ([A-Za-z0-9][A-Za-z0-9._\\-]{1,99}) then "length greater than or equal to 2"; actual reversed.
4. codeartifact-list-repositories-parameter-bounds#task#4 ListRepositories -- same reversal on 'repositoryPrefix'.
5. codeartifact-associated-package-group-name-bound-and-absent-domain#task#3 GetAssociatedPackageGroup -- expected "... at 'packageName' failed to satisfy constraint: Member must have length less than or equal to 255"; actual "... at 'package' ...".
6. codeartifact-get-package-version-readme-request-validation#task#4 GetPackageVersionReadme -- expected "... at 'packageName' ..."; actual "... at 'package' ...".
7. codeartifact-update-package-group-field-bounds#task#1 UpdatePackageGroup -- expected the full offending description quoted; actual quoted value cut short and suffixed "... [1001 bytes]".

## Steps to Reproduce
1. Call DeleteDomainPermissionsPolicy with a domain value that breaks both the DomainName pattern and its 50-character maximum (fixture codeartifact-delete-domain-policy-parameter-bounds step task#1): the 400 body lists the length clause before the pattern clause.
2. Repeat with GetDomainPermissionsPolicy (domain='q'), GetRepositoryPermissionsPolicy (repository='r') and ListRepositories (repositoryPrefix='s') -- fixtures codeartifact-get-domain-policy-parameter-bounds#task#1, codeartifact-get-repository-permissions-policy-name-bounds#task#3, codeartifact-list-repositories-parameter-bounds#task#4.
3. Call GetAssociatedPackageGroup / GetPackageVersionReadme with a package name longer than 255 characters (codeartifact-associated-package-group-name-bound-and-absent-domain#task#3, codeartifact-get-package-version-readme-request-validation#task#4): the message names 'package' instead of 'packageName'.
4. Call UpdatePackageGroup with a 1001-character description (codeartifact-update-package-group-field-bounds#task#1): the quoted value is truncated and carries a "[1001 bytes]" marker.
