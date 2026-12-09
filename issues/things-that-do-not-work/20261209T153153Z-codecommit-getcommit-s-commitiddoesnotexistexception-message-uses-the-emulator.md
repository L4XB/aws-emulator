Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.unreferenced-merge-names-unwritten-commit-rejected
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.unreferenced-merge-names-unwritten-commit-rejected|run#23|AssertionError|assert message.startswith("Could not retrieve ") and message.endswith(_NEVER_WRITTEN), (
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# CodeCommit: GetCommit's CommitIdDoesNotExistException message uses the emulator's own template instead of AWS's 'Could not retrieve <commitId>'

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCommit

## Description
One net-new root cause in the codecommit crate, grounded in the only failing behavioral check the replay report left unmarked (not ALREADY FILED, not OWNED).

Cause 1 of 1: GetCommit refuses an unknown commit id with the right status and error code but the wrong message template.

AWS: Smithy models GetCommit with input repositoryName (@required, RepositoryName, @length 1-100, pattern ^[\w\.-]+$) and commitId (@required, target ObjectId), and binds CommitIdDoesNotExistException (errorKind client, httpError 400, doc 'The specified commit ID does not exist.'). Recorded behavior: for a 40-hex commit id the repository never held, AWS answers HTTP 400 with code CommitIdDoesNotExistException and a message built only from the request — the fixed text 'Could not retrieve ' followed by the commitId value taken verbatim from the request, i.e. 'Could not retrieve <commitId>'. The fixed part is 'Could not retrieve '; the only variable part is the commitId from the request. The message names no repository, so a client cannot learn the repository name from it.

Emulator: status 400 and code CommitIdDoesNotExistException are correct (the check's code assertion passes), but the message is a different template: 'the commit ID <commitId> does not exist in the repository <repositoryName>'. Replay output for codecommit.unreferenced-merge-names-unwritten-commit-rejected: AssertionError "reading the unwritten commit id after the refused merges gave message 'the commit ID fedcba9876543210fedcba9876543210fedcba98 does not exist in the repository umrg-c19972ce21f2'" at `assert message.startswith("Could not retrieve ") and message.endswith(_NEVER_WRITTEN)`. (The commit id and repository name are per-run values filling the template; the template itself is the requirement.)

Why: a client that matches, logs or asserts on this message — differential clients comparing emulator output with AWS, CLI samples, and CI checks that confirm a commit was never written — diverges on every unknown-commit path. The emulator also discloses the repository name AWS deliberately leaves out of this message, so code written against AWS's shorter, request-only message sees an unexpected shape.

Fix: the message construction for CommitIdDoesNotExistException in the GetCommit handler (services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/get_commit.rs) and the shared commit-lookup helper that builds that rejection, so the message is the fixed text 'Could not retrieve ' plus the request's commitId and nothing else.

Related open issue (does NOT cover this check): 20261022T213415Z-codecommit-putcommentreaction-is-a-501-stub-cmk-disablement.md describes the same template divergence as its Cause 3, but its replay list carries only codecommit.get-commit-unknown-id-rejected; the check below is not on it, so it is recorded here. Fixing that cause likely closes this one too, but this check id must be re-replayed to confirm.

Traces: codecommit.unreferenced-merge-names-unwritten-commit-rejected (the merge-refusal legs of that check — CommitDoesNotExistException code and the 'AWS CodeCommit could not find the commit specifier ...' template on CreateUnreferencedMergeCommit, plus the branch-head and ListBranches reads — all pass; the check fails only on this final GetCommit message).

## Evidence
Check codecommit.unreferenced-merge-names-unwritten-commit-rejected [mismatch]:
- Failing assertion (check_codecommit_unreferenced_merge_names_unwritten_commit_rejected.py:124): `assert message.startswith("Could not retrieve ") and message.endswith(_NEVER_WRITTEN)` where _NEVER_WRITTEN = 'fedcba9876543210fedcba9876543210fedcba98'.
- Expected: HTTP 400, code CommitIdDoesNotExistException, message 'Could not retrieve <commitId>' — fixed text 'Could not retrieve ' + the commitId from the request.
- Actual: HTTP 400, code CommitIdDoesNotExistException (the preceding `assert code == "CommitIdDoesNotExistException"` passes), message 'the commit ID fedcba9876543210fedcba9876543210fedcba98 does not exist in the repository umrg-c19972ce21f2'.
- Only the message template diverges; the repository name in the actual message is a per-run generated name and the commit id is the check's fixed never-written id — neither literal is a requirement, the template is.

## Steps to Reproduce
1. Boot the emulator and point botocore at it (same region/credentials as the harness).
2. R = <unique name>; cc.create_repository(repositoryName=R, repositoryDescription='merge refusal').
3. base = cc.put_file(repositoryName=R, branchName='trunk', filePath='base.txt', fileContent=b'base line\n', commitMessage='base')['commitId'].
4. cc.get_commit(repositoryName=R, commitId='fedcba9876543210fedcba9876543210fedcba98') — any 40-hex id the repository never held.
5. Expect HTTP 400 with Error.Code 'CommitIdDoesNotExistException' and Error.Message exactly 'Could not retrieve fedcba9876543210fedcba9876543210fedcba98' (fixed text + the request's commitId, no repository name).
6. Observe HTTP 400 / 'CommitIdDoesNotExistException' with message 'the commit ID fedcba9876543210fedcba9876543210fedcba98 does not exist in the repository <R>'.
7. Re-replay codecommit.unreferenced-merge-names-unwritten-commit-rejected (and, to confirm the shared helper, codecommit.get-commit-unknown-id-rejected).
