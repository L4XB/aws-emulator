Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.cache-parameter-group-name-hyphen-rules-rejected elasticache.create-user-group-members-sharing-user-name-rejected elasticache.user-group-two-users-with-one-user-name-rejected elasticache.valkey-user-in-redis-user-group-rejected elasticache.user-groups-small-pages-join-to-the-unpaged-listing elasticache.global-replication-group-describe-reflects-create-and-primary elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected elasticache.memcached-removed-node-endpoint-stops-resolving-rejected
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.cache-parameter-group-name-hyphen-rules-rejected|_refusal#5|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: elasticache.create-user-group-members-sharing-user-name-rejected|run#11|AssertionError|assert msg.startswith(head) and msg.endswith(".") and shared in msg[len(head):], (
Issue-Key: elasticache.user-group-two-users-with-one-user-name-rejected|run#12|AssertionError|assert got == want, f"CreateUserGroup with two 'default' users answered {got!r}, expected {want!r}"
Issue-Key: elasticache.valkey-user-in-redis-user-group-rejected|_code_and_message#9|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: elasticache|DescribeUserGroups|InvalidParameterValue
Issue-Key: elasticache.global-replication-group-describe-reflects-create-and-primary|run#18|AssertionError|assert re.fullmatch(
Issue-Key: elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected|run#12|AssertionError|assert both == (400, "InvalidParameterCombination",
Issue-Key: elasticache.memcached-removed-node-endpoint-stops-resolving-rejected|_wait_for#28|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Commit: 3af908dbdabb8d6365f130de9a8c9dcadd634cc4

# ElastiCache: 7 net-new causes — name/engine validation missing on CreateCacheParameterGroup and user groups, wrong refusal messages, a bogus MaxRecords floor on DescribeUserGroups, a regional Global-datastore ARN, and memcached node endpoints that do not resolve

> _Note: this issue was identified against the code base at commit `3af908dbdabb8d6365f130de9a8c9dcadd634cc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserGroup

## Description
Seven distinct, net-new root causes found replaying the behavioral suite against the ElastiCache emulator. All are in the elasticache service; none is covered by an open issue (the open ElastiCache issues cover endpoint ports, the served cache engine's command families, cluster-mode shard endpoints, slow-log synthesis and reference-data catalogs — none of the causes below). Each cause is numbered and carries its own failing check ids; all seven must be closed before this issue is submitted.

Cause 1 of 7: CreateCacheParameterGroup does not enforce the identifier rules on CacheParameterGroupName.
AWS: Smithy: CreateCacheParameterGroup.CacheParameterGroupName (required String) with modeled error InvalidParameterValueException -> awsQueryError code `InvalidParameterValue`, HTTP 400. Recorded behavior: a name containing two consecutive hyphens, and a name ending in a hyphen, are both refused with HTTP 400, code `InvalidParameterValue` and the fixed message text "The parameter CacheParameterGroupName is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." (that message is entirely fixed text apart from the member name `CacheParameterGroupName`, which comes from the offending request member), and nothing is created — the refused name never appears in DescribeCacheParameterGroups. A name with only single inner hyphens is accepted.
Emulator: both illegal names are accepted with HTTP 200 and a CacheParameterGroup record is created (e.g. a name of the form `<stem>--ab` came back with CacheParameterGroupFamily redis7 and a parametergroup ARN).
Why: a client that relies on AWS refusing a malformed identifier instead gets a persisted parameter group whose name real AWS can never hold; code that asserts on the refusal (or that later copies the name into a cluster) diverges, and the emulator's state is unreachable on AWS.
Fix: input validation of the CreateCacheParameterGroup handler (and any shared identifier validator it should call) in the elasticache crate's ops/create_cache_parameter_group.
Traces: elasticache.cache-parameter-group-name-hyphen-rules-rejected.

Cause 2 of 7: the DuplicateUserName refusal message is the emulator's own prose instead of AWS's.
AWS: Smithy: CreateUserGroup declares DuplicateUserNameFault -> awsQueryError code `DuplicateUserName`, HTTP 400. Recorded behavior: when the named UserIds contain two users sharing one UserName, the message is "User group can't contain users with the same user name. Found conflict for " + <the shared UserName> + "." — the leading sentence is fixed text and only the conflicting user name is taken from the request/state (observed both for a generated shared name and for the name `default`).
Emulator: the HTTP status and the code are right, but the message is "User <user-id> already has the username <user-name>." — it names the user ID rather than stating the group-level conflict, and the fixed text does not match AWS's.
Why: clients and tests that match on the error message (or surface it to an operator) see text AWS never emits, and the message no longer tells them the conflict is group-level.
Fix: the message construction for the DuplicateUserName refusal in the CreateUserGroup handler's validation (and the equivalent path reached by ModifyUserGroup) in the elasticache crate.
Traces: elasticache.create-user-group-members-sharing-user-name-rejected, elasticache.user-group-two-users-with-one-user-name-rejected.

Cause 3 of 7: a Valkey-engine user is accepted into a Redis OSS user group.
AWS: Smithy: CreateUserGroup.Engine (required, EngineType) and ModifyUserGroup.UserIdsToAdd; both declare InvalidParameterValueException -> code `InvalidParameterValue`, HTTP 400. Recorded behavior: adding a user created with Engine=valkey to a user group created with Engine=redis is refused, on create and on modify, with code `InvalidParameterValue` and message "Valkey user <user-id> cannot be added to user group with engine Redis" — fixed text with the offending UserId from the request — and the group is left untouched (the refused CreateUserGroup leaves no group; the refused ModifyUserGroup leaves the existing member list unchanged).
Emulator: CreateUserGroup(Engine=redis, UserIds=[<redis default>, <valkey user>]) answers HTTP 200 with Status 'creating' and both user ids as members.
Why: the engine boundary between Redis OSS and Valkey users is not enforced, so a client builds a user group the real service refuses; the resulting group cannot be reproduced on AWS and any assertion on the refusal fails.
Fix: cross-engine member validation in the CreateUserGroup and ModifyUserGroup handlers (user/group engine compatibility check against stored user state) in the elasticache crate.
Traces: elasticache.valkey-user-in-redis-user-group-rejected.

Cause 4 of 7: DescribeUserGroups refuses a small MaxRecords with a 20–100 floor that this operation does not have.
AWS: Smithy: DescribeUserGroupsMessage.MaxRecords is IntegerOptional with NO range constraint, documented only as "The maximum number of records to include in the response. If more records exist than the specified MaxRecords value, a marker is included in the response..." — unlike the cluster/parameter describes, no minimum of 20 is stated or modeled. Recorded behavior: DescribeUserGroups(MaxRecords=1) is accepted and pages one record at a time, each page followed via Marker, and the concatenated pages equal the unpaged listing.
Emulator: DescribeUserGroups(MaxRecords=1) is refused with code `InvalidParameterValue` and message "Invalid value for max records. Must be between 20 and 100" (botocore raises InvalidParameterValueException), so the paged walk never starts.
Why: a valid request is refused; any client paginating user groups with a page size under 20 (including paginators configured with a small PageSize) gets an error instead of results, and the pagination contract of the operation is unusable.
Fix: the MaxRecords validation of the DescribeUserGroups handler in the elasticache crate — the 20–100 rule must not be applied to this operation's pagination path.
Traces: elasticache.user-groups-small-pages-join-to-the-unpaged-listing.

Cause 5 of 7: the Global datastore ARN carries a region.
AWS: Smithy: CreateGlobalReplicationGroup -> CreateGlobalReplicationGroupResult.GlobalReplicationGroup.ARN (String; no format trait — recorded behavior for the shape). Recorded behavior: a Global replication group is a global resource and its ARN has an EMPTY region field: `arn:<partition>:elasticache::<12-digit account id>:globalreplicationgroup:<GlobalReplicationGroupId>`, where only the partition, account id and the generated group id are variable.
Emulator: CreateGlobalReplicationGroup returns an ARN with the region filled in, of the form `arn:aws:elasticache:<region>:<account>:globalreplicationgroup:<id>`.
Why: a client that parses the ARN (or compares it to one built from the documented global form, or passes it to a tagging/ARN-based API) reads a region segment where AWS leaves none, so ARN equality and ARN parsing both break.
Fix: ARN construction for global replication groups in the CreateGlobalReplicationGroup handler / the shared elasticache ARN builder (the global resource must be serialized with an empty region component) — the same value must come back from DescribeGlobalReplicationGroups.
Traces: elasticache.global-replication-group-describe-reflects-create-and-primary.

Cause 6 of 7: ModifyServerlessCache's InvalidParameterCombination message is the emulator's own prose.
AWS: Smithy: ModifyServerlessCache declares InvalidParameterCombinationException -> awsQueryError code `InvalidParameterCombination`, HTTP 400, and has both RemoveUserGroup (BooleanOptional) and UserGroupId (String). Recorded behavior: naming RemoveUserGroup=true together with UserGroupId is refused as HTTP 400 / `InvalidParameterCombination` with the entirely fixed message "Can't specify user-group-id and remove-user-group at the same time."
Emulator: the status (400) and code (InvalidParameterCombination) are right, but the message is "RemoveUserGroup and UserGroupId cannot both be named: one removes the serverless cache's user group and the other attaches one."
Why: a client matching on the documented message text does not recognise the refusal; the emulator's wording is not text AWS ever returns.
Fix: the refusal message text in the ModifyServerlessCache handler's field-combination validation in the elasticache crate (the same validation also owns the sibling refusals "Serverless cache doesn't have any associated user group." and "Serverless Cache modifications only support modifying one field per request.", which this check asserts next).
Traces: elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected.

Cause 7 of 7: per-node endpoint hostnames of a memcached cluster do not resolve.
AWS: Smithy: DescribeCacheClusters(ShowCacheNodeInfo=true) -> CacheCluster.CacheNodes[].Endpoint.Address, and CacheCluster.ConfigurationEndpoint.Address. Recorded behavior: every node Address a cluster publishes resolves in the VPC to exactly one A record, an address inside that node's own Availability Zone subnet, and the configuration endpoint resolves to node addresses only; after a node is removed by ModifyCacheCluster(NumCacheNodes=1, CacheNodeIdsToRemove=[...]) the removed node's name answers NXDOMAIN and the configuration endpoint answers only the kept node's address.
Emulator: resolving the Address published for node 0001 of an available 2-node memcached cluster, from inside the VPC, answers rcode 2 (SERVFAIL) with no addresses at all, repeatedly — so the baseline A answers are never obtained and the removal half of the behavior cannot even be reached.
Why: a client resolves the node endpoints the control plane just handed it and gets a resolver failure, so no memcached client can connect per-node; addresses are also never checked against their AZ subnet.
Fix: the DNS records served for cache-cluster node endpoints (the name->address publication that accompanies CacheNodes[].Endpoint.Address in the elasticache cluster state/endpoint component), including their removal on node removal.
Traces: elasticache.memcached-removed-node-endpoint-stops-resolving-rejected.

## Evidence
Cause 1 — expected: HTTP 400 InvalidParameterValue "The parameter CacheParameterGroupName is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens."; actual: HTTP 200 with a created CacheParameterGroup — "AssertionError: expected the call to be refused, but it succeeded: {'CacheParameterGroup': {'CacheParameterGroupName': '<stem>--ab', 'CacheParameterGroupFamily': 'redis7', ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}".

Cause 2 — expected code DuplicateUserName with message "User group can't contain users with the same user name. Found conflict for <shared user name>."; actual: "AssertionError: DuplicateUserName message 'User <user-id> already has the username <user-name>.' is not \"User group can't contain users with the same user name. Found conflict for \" + <shared user name> + '.'" and, for the `default` variant, "answered ('DuplicateUserName', 'User <user-id> already has the username default.'), expected ('DuplicateUserName', \"User group can't contain users with the same user name. Found conflict for default.\")".

Cause 3 — expected ('InvalidParameterValue', 'Valkey user <user-id> cannot be added to user group with engine Redis'); actual: "AssertionError: expected a refusal, the call returned {'UserGroupId': '<id>', 'Status': 'creating', 'Engine': 'redis', 'UserIds': ['<redis user>', '<valkey user>'], 'MinimumEngineVersion': '6.0', ... 'HTTPStatusCode': 200}".

Cause 4 — expected: DescribeUserGroups(MaxRecords=1) accepted, pages of at most 1 record joined via Marker; actual: "botocore.errorfactory.InvalidParameterValueException: An error occurred (InvalidParameterValue) when calling the DescribeUserGroups operation: Invalid value for max records. Must be between 20 and 100".

Cause 5 — expected ARN matching ^arn:aws[a-z-]*:elasticache::\d{12}:globalreplicationgroup:<grg-id>$ (empty region field); actual: "AssertionError: CreateGlobalReplicationGroup returned an ARN of unexpected shape: 'arn:aws:elasticache:<region>:<account>:globalreplicationgroup:<grg-id>'" — the region segment is populated.

Cause 6 — expected (400, 'InvalidParameterCombination', "Can't specify user-group-id and remove-user-group at the same time."); actual: "(400, 'InvalidParameterCombination', \"RemoveUserGroup and UserGroupId cannot both be named: one removes the serverless cache's user group and the other attaches one.\")".

Cause 7 — expected: an A answer (rcode 0 NOERROR) with exactly one address, inside the node's AZ subnet, for each published node endpoint; actual: "AssertionError: an A answer for node 0001 not reached in 30s; last read {'id': 10772, 'rcode': 2, 'addresses': set()}" — SERVFAIL and no address for the Address DescribeCacheClusters(ShowCacheNodeInfo=True) published.

## Steps to Reproduce
Run the behavioral suite against the emulator and replay the checks named below (each is self-contained; all use the elasticache client, region/account from the harness).

Cause 1 (cache-parameter-group-name-hyphen-rules-rejected): CreateCacheParameterGroup(CacheParameterGroupName="<stem>--ab", CacheParameterGroupFamily="redis7", Description=...) and again with "<stem>-ab-"; expect HTTP 400 InvalidParameterValue with the identifier message and the name absent from DescribeCacheParameterGroups; the emulator returns 200 and creates the group.

Cause 2 (create-user-group-members-sharing-user-name-rejected, user-group-two-users-with-one-user-name-rejected): CreateUser three users, two of them sharing one UserName (and the `default`-name variant), wait for active, then CreateUserGroup(Engine="redis", UserIds=[all three]); inspect the DuplicateUserName message.

Cause 3 (valkey-user-in-redis-user-group-rejected): CreateUser(Engine="redis", UserName="default", NoPasswordRequired=True) and CreateUser(Engine="valkey", Passwords=[...]); then CreateUserGroup(Engine="redis", UserIds=[redis user, valkey user]) — and, against a redis group that already exists, ModifyUserGroup(UserIdsToAdd=[valkey user]).

Cause 4 (user-groups-small-pages-join-to-the-unpaged-listing): create a `default` user and three user groups, then call DescribeUserGroups(MaxRecords=1) and follow Marker to the end.

Cause 5 (global-replication-group-describe-reflects-create-and-primary): CreateReplicationGroup (redis, cache.m5.large, NumCacheClusters=1, TransitEncryptionEnabled=True) in a cache subnet group, wait available, then CreateGlobalReplicationGroup(GlobalReplicationGroupIdSuffix=..., PrimaryReplicationGroupId=...) and read GlobalReplicationGroup.ARN.

Cause 6 (serverless-cache-modify-conflicting-user-group-fields-rejected): CreateServerlessCache(Engine="valkey", private subnets), wait available, then ModifyServerlessCache(ServerlessCacheName=..., RemoveUserGroup=True, UserGroupId=<any id>) and read the error message.

Cause 7 (memcached-removed-node-endpoint-stops-resolving-rejected): CreateCacheCluster(Engine="memcached", NumCacheNodes=2, AZMode="cross-az", PreferredAvailabilityZones=[...]) in a VPC subnet group, wait available, DescribeCacheClusters(ShowCacheNodeInfo=True), and resolve each CacheNodes[].Endpoint.Address from inside the VPC — the first lookup answers rcode 2 with no addresses.
