Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-get-blob-missing-blob-id-rejected
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-get-blob-missing-blob-id-rejected codecommit-file-folder-blob-content-operations
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetBlob|4xx->4xx|$.message
Issue-Key: codecommit|ListFileCommitHistory|2xx->2xx|$.revisionDag[*]
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 198835c1db3a2caec405ed9eb9f59dc14289ed5b

# CodeCommit response bodies diverge: unstable commit date and extra GetBlob error message

> _Note: this issue was identified against the code base at commit `198835c1db3a2caec405ed9eb9f59dc14289ed5b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlob

## Description
Two net-new wire divergences on codecommit response bodies. Both are serialization/state-fidelity faults in the response the emulator writes, not in the status code: the status and error type are already correct in both cases. They are bundled because they share a service and both must be closed before this issue is resolved. 2 causes.

Cause 1 of 2: GetBlob's missing-blobId refusal carries a `message` member AWS does not send, with non-AWS wording (fixture codecommit-get-blob-missing-blob-id-rejected, step task#4).
AWS: Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413): GetBlob input member `blobId` targets ObjectId and is @required; the operation models BlobIdRequiredException (errorKind client, httpError 400). BlobIdRequiredException has a single OPTIONAL member `message` ("Any message associated with the exception"); the shape's own documentation sentence for this error class is "A blob ID is required, but was not specified." The recorded response for a GetBlob call that omits blobId is HTTP 400 with `__type` = BlobIdRequiredException and NO `message` member at all in the JSON body. There is no variable part in this error class: the refusal is produced purely by the absence of a required input member, so nothing from the request or from state is interpolated into it.
Emulator: returns the right status (400) and the right `__type` (BlobIdRequiredException), but adds a member the recorded response does not have: `"message": "blobId is required."` (replay detail: `$.message: unexpected_present (expected None, got 'blobId is required.')`). That string is also not AWS's sentence for this error class — AWS words it "A blob ID is required, but was not specified.", all of which is fixed text — so the member is both extra and, were it emitted, wrong.
Why: a client that surfaces or asserts on the error body sees a human-readable reason where AWS gives none, and SDK-level comparisons/goldens of the error body diverge. Clients and test suites that key off the error message text get an AWS-unlike sentence ("blobId is required." vs AWS's "A blob ID is required, but was not specified."), so error-message matching logic written against AWS does not fire against the emulator.
Fix: GetBlob's input validation / error serializer for the codecommit crate — the BlobIdRequiredException path must serialize the body exactly as recorded (`__type` only, no `message` member); if a message is ever emitted for this error class it must be AWS's fixed sentence, not an ad-hoc field-name string.
Traces: codecommit-get-blob-missing-blob-id-rejected#task#4.

Cause 2 of 2: ListFileCommitHistory reports a commit date that is not the date the same commit reported earlier in the run (fixture codecommit-file-folder-blob-content-operations, step task#9).
AWS: Smithy: ListFileCommitHistory output member `revisionDag` (@required, list of FileVersion); FileVersion carries `commit` (Commit), `blobId`, `path`, `revisionChildren`. Commit carries `author`/`committer` as UserInfo, whose `date` member is documented as "The date when the specified commit was commited, in timestamp format with GMT offset" — i.e. a fixed per-commit property of the commit object, identical in every operation that returns that commit (GetCommit, GetCommitHistory-style reads, ListFileCommitHistory). A commit's date is immutable once the commit exists: the value belongs to the commit record, so re-reading the same commitId must yield the same date string. The fixture therefore binds the date from the earlier response for that commit and re-asserts it here (expected `author.date`/`committer.date` = the captured `{{commit2_date}}` for commitId f4c8c8a9…).
Emulator: returns 200 with the right element shape — commitId, treeId, parents, message, blobId, path and revisionChildren all match — but the `author.date` and `committer.date` of the revisionDag entry do not equal the date that commit carried in the earlier step, so the whole `$.revisionDag[0]` element mismatches (replay detail: `$.revisionDag[0]: missing (expected {...'date': '{{commit2_date}}'...}, got {...'date': '<epoch> +0000'...})`). The format ("<unix-seconds> <±hhmm>") is AWS-shaped; the VALUE is not the stored one. Hypothesis: the commit's date is not persisted on the commit record and is (re)derived when the history entry is serialized, so each read of the same commit can present a different instant.
Why: a client cannot correlate commit metadata across operations — file-history entries disagree with GetCommit/CreateCommit for the same commitId, so ordering, caching, and "has this commit changed?" checks keyed on author/committer date behave wrongly, and any consumer that treats a commit as immutable sees it mutate between reads.
Fix: the codecommit commit state/record (store the author/committer date when the commit is created) and the Commit serializer shared by ListFileCommitHistory, so every operation returning that commitId emits the same stored date string in timestamp-with-GMT-offset form. The literal epoch in the replay output is one run's clock value and is not the requirement; the requirement is that the value is the commit's own stored date.
Traces: codecommit-file-folder-blob-content-operations#task#9.

Neither cause is covered by the open codecommit issues that the replay marks as owners of other clusters (…-codecommit-approval-rule-template-validation-errors-use-wrong.md, …-codecommit-pull-request-and-batch-operations-return-the.md, …-codecommit-batchgetrepositories-announces-loopback-clone-urls-instead-of.md): those carry replay keys for the approval-rule-template message texts, the pull-request/batch result bodies and the clone-URL host respectively, and none carries a key for GetBlob's error body or for ListFileCommitHistory's revisionDag.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 844 steps, 810 passed, 34 mismatched, score 96.0%). The two unowned clusters:

Cause 1 — fixture codecommit-get-blob-missing-blob-id-rejected, step task#4, operation GetBlob, verdict mismatch, expected_status 400, actual_status 400:
  detail: $.message: unexpected_present (expected None, got 'blobId is required.')
  Expected body: HTTP 400, __type = BlobIdRequiredException, NO message member.
  Actual body:   HTTP 400, __type = BlobIdRequiredException, message = "blobId is required." (AWS's sentence for this error class is "A blob ID is required, but was not specified.", entirely fixed text).
  divergence_key: service=codecommit|GetBlob|status=400->400|keys=$.message

Cause 2 — fixture codecommit-file-folder-blob-content-operations, step task#9, operation ListFileCommitHistory, verdict mismatch, expected_status 200, actual_status 200:
  detail: $.revisionDag[0]: missing (expected {'blobId': 'a068def323c4ff9b39c29215807e7e754cbb2a8a', 'commit': {'commitId': 'f4c8c8a9b8b8c6445e805a38fa889022a08e5ef1', 'treeId': '64cb8d5c528c09ea4b302424ee4f1c8e75d7c0aa', 'parents': ['1783efd35377c45706b26fa1d90826c1d35ef0f4'], 'message': 'add docs/sub/notes.txt', 'author': {'name': 'emulator', 'email': 'emulator', 'date': '{{commit2_date}}'}, 'committer': {... 'date': '{{commit2_date}}'}, 'additionalData': ''}, 'path': 'docs/sub/notes.txt', 'revisionChildren': []}, got the same element with author.date = committer.date = '<epoch-seconds> +0000' instead of the date bound from the earlier response for commitId f4c8c8a9…)
  Every other field of the element (commitId, treeId, parents, message, additionalData, blobId, path, revisionChildren) matched; only the commit date did.
  divergence_key: service=codecommit|ListFileCommitHistory|status=200->200|keys=$.revisionDag[0]

Model evidence (smithy_query on services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json):
  GetBlob: blobId @required (ObjectId); errors include BlobIdRequiredException (client, httpError 400). BlobIdRequiredException: optional member `message` ("Any message associated with the exception"), shape doc "A blob ID is required, but was not specified."
  ListFileCommitHistory: output revisionDag @required (RevisionDag of FileVersion); FileVersion.commit -> Commit; Commit.author/committer -> UserInfo; UserInfo.date doc "The date when the specified commit was commited, in timestamp format with GMT offset."

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1) and look at the two unowned codecommit clusters.

Cause 1 (GetBlob error body):
3. Create a repository, then call codecommit GetBlob with a valid repositoryName and the required blobId member omitted (fixture codecommit-get-blob-missing-blob-id-rejected, step task#4).
4. Observe HTTP 400 with __type = BlobIdRequiredException AND an extra "message": "blobId is required." member. Expected: the recorded body, which has no `message` member at all.

Cause 2 (commit date stability):
5. Create a repository and two commits, the second adding docs/sub/notes.txt (fixture codecommit-file-folder-blob-content-operations); note the author/committer date the emulator reports for that second commit when it is first read.
6. Call ListFileCommitHistory for repositoryName + filePath docs/sub/notes.txt (step task#9) and compare revisionDag[0].commit.author.date / .committer.date against the date recorded for the same commitId in step 5.
7. Observe the dates differ even though commitId, treeId, parents and message are identical. Expected: the same commit's stored date, in timestamp-with-GMT-offset form, on every read.
