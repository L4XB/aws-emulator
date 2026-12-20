Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-repository-lifecycle-and-metadata
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-repository-lifecycle-and-metadata
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|BatchGetRepositories|2xx->2xx|$.repositories[*].cloneUrlHttp
Issue-Key: codecommit|BatchGetRepositories|2xx->2xx|$.repositories[*].cloneUrlSsh
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: e9538ab649b9494bda28f73ad2269627f064be70

# CodeCommit BatchGetRepositories publishes cloneUrlHttp/cloneUrlSsh built from the emulator listener address instead of the region-templated CodeCommit git endpoint

> _Note: this issue was identified against the code base at commit `e9538ab649b9494bda28f73ad2269627f064be70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetRepositories

## Description
ONE root cause, in how the codecommit service renders the cloneUrlHttp / cloneUrlSsh members of RepositoryMetadata for BatchGetRepositories.

=== Cause 1 of 1: RepositoryMetadata.cloneUrlHttp / cloneUrlSsh are serialized from the emulator's own data-listener address rather than from CodeCommit's git endpoint template ===
AWS: Smithy com-amazonaws-codecommit-codecommit-20150413 models BatchGetRepositories -> BatchGetRepositoriesOutput.repositories (RepositoryMetadataList) whose RepositoryMetadata carries cloneUrlHttp and cloneUrlSsh as plain strings; the model does not state their format, so this is recorded behavior for the value itself. The recording shows that for every repository CodeCommit publishes exactly two URLs built from one fixed template: 'https://git-codecommit.<region>.amazonaws.com/v1/repos/<repositoryName>' for cloneUrlHttp and 'ssh://git-codecommit.<region>.amazonaws.com/v1/repos/<repositoryName>' for cloneUrlSsh. The fixed parts of that template are the scheme, the 'git-codecommit.' host prefix, the '.amazonaws.com' suffix, the '/v1/repos/' path prefix and the absence of an explicit port; the variable parts are the region of the endpoint being called and the repositoryName from the request. Both members use the same host for the same repository, and the same two values appear for a repository whether it is read through GetRepository or through BatchGetRepositories.
Emulator: BatchGetRepositories returns both URLs with the host and port of the emulator's local data listener in place of the CodeCommit git host, i.e. 'https://<emulator-host>:<emulator-port>/v1/repos/<repositoryName>' and 'ssh://<emulator-host>:<emulator-port>/v1/repos/<repositoryName>'. Everything after the authority (the '/v1/repos/<repositoryName>' path) already matches; only the authority is substituted, and the ssh URL additionally carries an explicit port that CodeCommit's ssh URL never has. The concrete host/port of a run (the replay observed a loopback address and an ephemeral port) are per-environment values and are NOT the requirement — the requirement is the template above, with the region as its only host-side variable.
Why: cloneUrlHttp/cloneUrlSsh are the fields a client hands to git. A caller that lists repositories with BatchGetRepositories and clones or pushes to the published URL, renders it in a UI, stores it in a manifest, or asserts that the batch read agrees with GetRepository and with the repository's ARN region, gets an authority AWS never emits: the region is unrecoverable from the URL, the ssh form gains a port, and any comparison against the documented 'git-codecommit.<region>.amazonaws.com' form fails. Because the substitution is done per response, two reads of the same repository from different listeners also disagree with each other.
Fix: the RepositoryMetadata serialization/projection used by the codecommit service's BatchGetRepositories handler — the clone URLs must be formatted from the service's endpoint/region for the repository record (the same source GetRepository uses) instead of from the address of the socket serving the request, and the ssh form must be emitted without a port.
Traces: codecommit-repository-lifecycle-and-metadata#task#10 (BatchGetRepositories over two repositories; all four URL members diverge, repositories[0] and repositories[1], cloneUrlHttp and cloneUrlSsh).

Note on existing issues: no open issue carries this replay key. Open issues 20261025T040000Z-codecommit-announced-clone-url-is-served-with-an-untrusted-certificate.md, 20261124T051640Z-codecommit-credential-helper-git-transport-the-announced-cloneurlhttp.md and 20261204T022059Z-codecommit-git-smart-http-push-to-the-announced.md are about the TLS certificate and auth challenge presented AT the announced clone URL, not about which authority the CodeCommit API publishes. Open issue 20261109T165809Z-cloudformation-codecommit-3-net-new-causes-aws-codecommit.md is about CloudFormation's GetAtt CloneUrlHttp/CloneUrlSsh disagreeing with the codecommit API; it does not cover the codecommit API's own BatchGetRepositories output and does not carry this fixture step.

## Evidence
Fixture codecommit-repository-lifecycle-and-metadata, step task#10 (BatchGetRepositories), verdict mismatch, HTTP status 200 expected and 200 observed — the divergence is entirely in the body:
  $.repositories[0].cloneUrlHttp: expected 'https://git-codecommit.us-west-2.amazonaws.com/v1/repos/<repo2-name>', got 'https://127.0.0.1:37549/v1/repos/<repo2-name>'
  $.repositories[0].cloneUrlSsh:  expected 'ssh://git-codecommit.us-west-2.amazonaws.com/v1/repos/<repo2-name>', got 'ssh://127.0.0.1:37549/v1/repos/<repo2-name>'
  $.repositories[1].cloneUrlHttp: expected 'https://git-codecommit.us-west-2.amazonaws.com/v1/repos/<renamed-repo-name>', got 'https://127.0.0.1:37549/v1/repos/<renamed-repo-name>'
  $.repositories[1].cloneUrlSsh:  expected 'ssh://git-codecommit.us-west-2.amazonaws.com/v1/repos/<renamed-repo-name>', got 'ssh://127.0.0.1:37549/v1/repos/<renamed-repo-name>'
The repository names, the loopback host and the ephemeral port 37549 are per-run values; the asserted requirement is the authority form 'git-codecommit.<region>.amazonaws.com' with no port, and the path '/v1/repos/<repositoryName>' which already matches. No other member of RepositoryMetadata diverged in this step (repositoryId, repositoryName, Arn, accountId, description and the dates all matched), so the fault is isolated to the two clone-URL members.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at its data listener with region us-west-2.
2. CreateRepository twice (any two valid names), optionally renaming one with UpdateRepositoryName, as fixture codecommit-repository-lifecycle-and-metadata does.
3. Call BatchGetRepositories with both repository names.
4. Inspect repositories[*].cloneUrlHttp and repositories[*].cloneUrlSsh — expect 'https://git-codecommit.us-west-2.amazonaws.com/v1/repos/<name>' and 'ssh://git-codecommit.us-west-2.amazonaws.com/v1/repos/<name>'; observe both authorities replaced by the emulator's own host:port, with the ssh URL carrying a port.
5. Re-replay codecommit-repository-lifecycle-and-metadata step task#10 to confirm a fix.
