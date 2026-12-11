Issue-Source: trace-sweep-divergence
Issue-Trace: api-repository-lifecycle-with-policy-and-tags
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: api-repository-lifecycle-with-policy-and-tags
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|DescribeRepositories|2xx->2xx|$.repositories[*]
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 3e867866af13ca549dba1d9044d715d163d0423b

# ecr: DescribeRepositories serves Repository.repositoryUri with the emulator address as authority and the registry labels demoted to a path segment

> _Note: this issue was identified against the code base at commit `3e867866af13ca549dba1d9044d715d163d0423b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
1 net-new root cause from the wire replay of simparity-wire-aws-v1. This is the ONLY divergence cluster in the whole ECR wire corpus that the replay report does not mark as owned by an open issue: it is keyed on the whole `$.repositories[0]` object (divergence_key `service=ecr|DescribeRepositories|status=200->200|keys=$.repositories[0]`), so it carries a replay key that none of the existing repositoryUri issues hold, and no open issue can be used to close it.

Prior art, named so a fixer sees the lineage and does not re-break it or assume this is already covered: 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md (which DOES own the sibling clusters keyed on `$.repository.repositoryUri` and `$.repositories[0].repositoryUri`), 20261211T001422Z-ec2-ecr-ecs-repositoryuri-carries-an-extra-registryid.md, 20261208T105120Z-ecr-ecs-iam-describerepositories-serves-repositoryuri-as-the.md, 20261208T134304Z-ecr-ecs-logs-createrepository-s-repositoryuri-is-the--r3.md, 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md. Those are the same published value; none of them carries the replay key below, which is why this is filed rather than deferred to them. A fix that satisfies them must also make THIS step pass.

Cause 1 of 1: Repository.repositoryUri read back by DescribeRepositories is not the registry DNS authority followed by the repository name. The emulator writes its own listening address as the authority and demotes the registry's identifying labels to the first path segment, so the value has two path segments instead of one and names a host that is not an ECR registry endpoint.

AWS: Smithy (com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921): DescribeRepositories -> DescribeRepositoriesResponse.repositories: RepositoryList of Repository; Repository$repositoryUri targets Url and is documented "The URI for the repository. You can use this URI for container image push and pull operations." AWS publishes it as <registryId>.dkr.ecr.<region>.<dnsSuffix>/<repositoryName> -- ONE authority, then a path that is EXACTLY the repository name. The fixed parts of that template are the '.dkr.ecr.' labels and the partition DNS suffix inside the authority, and the single-segment path; registryId, region and repositoryName are values taken from the account/region of the call and from the repository being described. The property every client depends on is that repositoryUri.split('/', 1) yields (registry authority, repositoryName), i.e. repositoryUri.split('/', 1)[1] == repositoryName, which must agree with the sibling Repository$repositoryName (RepositoryName, length 2..256, pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$) and with the repository component of Repository$repositoryArn. DescribeRepositories is a pure read: it must report the SAME value AWS published at create time, not re-derive it from the serving socket.

Emulator: DescribeRepositories answers 200 and the repository object matches AWS on every member except repositoryUri, where it serves '<emulator host:port>/<registryId>.dkr.ecr.<region>/<repositoryName>'. The registry labels appear as a leading PATH segment and the authority is the emulator's data listener address; the partition DNS suffix is absent entirely. The step's recorded value was '127.0.0.1:37183/000000000000.dkr.ecr.us-west-2/sim2real-probe-ecr-ecr-repo-d36f360b' where AWS recorded '000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-probe-ecr-ecr-repo-d36f360b' -- the host:port, the account id, the region and the repository name there are per-run values; the defect is the shape: emulator address used as authority plus an extra path segment. (The step also differs in Repository$createdAt, which is a per-run clock reading and is NOT part of this finding or any requirement.)

Why: a client that reads an ECR image URI the way AWS documents takes the repository as everything after the first '/'. Against this emulator that yields '<registryId>.dkr.ecr.<region>/<repositoryName>', a string that still satisfies the RepositoryName pattern and so is not refused as malformed -- it is refused as absent, with RepositoryNotFoundException (HTTP 400) from ListImages/DescribeImages/BatchGetImage for a repository the client was just handed the URI of. In the other direction, a client that parses the registry id and Region out of the authority finds the emulator's host:port there instead, and a `docker push`/`pull` against the published URI targets a path the registry does not serve. Because DescribeRepositories is the read-back path, a round trip (create, then describe) cannot be used to recover the correct URI either.

Fix: the shared ECR repositoryUri composition behind the Repository serializer, not the DescribeRepositories handler alone -- the registry identity must be carried in the authority (as the <registryId>.dkr.ecr.<region>.<dnsSuffix> labels) and the path after the first '/' must be exactly the repository name, while the announced authority must remain one the emulator is reached on, the property the prior fixed issues established. Both have to hold simultaneously; DescribeRepositories must then report that stored value verbatim rather than recomposing it from the live listening socket.

Traces: api-repository-lifecycle-with-policy-and-tags#task#2 (DescribeRepositories, 200 vs 200, `$.repositories[0]`).

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator built from this checkout: 103 fixtures replayed, 778 steps, 704 passed, 74 mismatched, score 90.5%, bootstrap_signal false (emulator_up: /__admin/health answered 200 and the data listener accepts). 38 divergence clusters, of which 37 are reported `owned_by` an open issue; this is the one that is not.

Fixture / step: api-repository-lifecycle-with-policy-and-tags # task#2
Operation: ecr DescribeRepositories
Verdict: mismatch. Expected HTTP 200, got HTTP 200 (status agrees; the body diverges).
divergence_key: service=ecr|DescribeRepositories|status=200->200|keys=$.repositories[0]
owned_by: [] (no open issue carries this replay key)
affected_count: 1

Replay detail, verbatim:
  $.repositories[0]: missing (expected {'createdAt': 1786088368.123, 'encryptionConfiguration': {'encryptionType': 'AES256'}, 'imageScanningConfiguration': {'scanOnPush': False}, 'imageTagMutability': 'MUTABLE', 'registryId': '000000000000', 'repositoryArn': 'arn:aws:ecr:us-west-2:000000000000:repository/sim2real-probe-ecr-ecr-repo-d36f360b', 'repositoryName': 'sim2real-probe-ecr-ecr-repo-d36f360b', 'repositoryUri': '000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-probe-ecr-ecr-repo-d36f360b'}, got {'repositoryArn': 'arn:aws:ecr:us-west-2:000000000000:repository/sim2real-probe-ecr-ecr-repo-d36f360b', 'registryId': '000000000000', 'repositoryName': 'sim2real-probe-ecr-ecr-repo-d36f360b', 'repositoryUri': '127.0.0.1:37183/000000000000.dkr.ecr.us-west-2/sim2real-probe-ecr-ecr-repo-d36f360b', 'createdAt': 1796977416.049, 'imageTagMutability': 'MUTABLE', 'imageScanningConfiguration': {'scanOnPush': False}, 'encryptionConfiguration': {'encryptionType': 'AES256'}})

Member-by-member: repositoryArn, registryId, repositoryName, imageTagMutability, imageScanningConfiguration.scanOnPush and encryptionConfiguration.encryptionType all AGREE. The single substantive divergence is repositoryUri.

Expected (AWS): repositoryUri = <registryId>.dkr.ecr.<region>.<dnsSuffix>/<repositoryName> -- one authority carrying the '.dkr.ecr.' labels and the partition DNS suffix, then a single path segment that is exactly repositoryName. Therefore repositoryUri.split('/', 1)[1] == repositoryName == the repository component of repositoryArn.

Actual (emulator): repositoryUri = <emulator host:port>/<registryId>.dkr.ecr.<region>/<repositoryName> -- the emulator's data-listener address as authority, the registry labels demoted to the first of TWO path segments, and no partition DNS suffix. Therefore repositoryUri.split('/', 1)[1] == '<registryId>.dkr.ecr.<region>/<repositoryName>', which is not the repositoryName the same response reports.

Fixed vs variable: the requirement is the shape -- registry DNS authority (the '.dkr.ecr.' labels plus the partition DNS suffix) followed by a single-segment path equal to the repository name. The recorded host:port 127.0.0.1:37183, the account id 000000000000, the region us-west-2 and the repository name sim2real-probe-ecr-ecr-repo-d36f360b are per-run values from the environment and the request, not part of the requirement.

Not part of this finding: Repository$createdAt also differs between the recording (1786088368.123) and the replay (1796977416.049). That is a per-run clock reading and is explicitly excluded as a divergence.

## Steps to Reproduce
1. Point an AWS SDK/CLI client at the emulator in us-west-2 and call ecr:CreateRepository with a fresh repositoryName (the fixture uses the sim2real-probe-ecr-ecr-repo-* form).
2. Call ecr:DescribeRepositories(repositoryNames=[<that name>]) and read repositories[0].
   -> AWS: 200, repositories[0].repositoryUri == '<registryId>.dkr.ecr.us-west-2.amazonaws.com/<repositoryName>' (exactly one '/').
   -> Emulator: 200, repositories[0].repositoryUri == '<emulator host:port>/<registryId>.dkr.ecr.us-west-2/<repositoryName>' (two '/', emulator address in the authority, no partition DNS suffix).
3. Do what every consumer of an ECR image URI does -- derive the repository from it: name = repositoryUri.split('/', 1)[1].
   -> AWS: name == repositories[0].repositoryName, and it agrees with the repository component of repositories[0].repositoryArn.
   -> Emulator: name == '<registryId>.dkr.ecr.us-west-2/<repositoryName>', which disagrees with both.
4. Call ecr:ListImages(repositoryName=name) with that derived name.
   -> AWS: 200 with imageIds (an empty list for an empty repository).
   -> Emulator: HTTP 400 RepositoryNotFoundException for a repository that exists.
5. Re-replay to confirm the fix: fixture api-repository-lifecycle-with-policy-and-tags, step task#2 (ecr DescribeRepositories). The whole `$.repositories[0]` object must match the recording apart from the per-run createdAt timestamp -- i.e. repositoryUri must be the registry DNS authority followed by the bare repository name, while still naming a host the emulator answers on.
