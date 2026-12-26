Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.replication-group-listings-page-size-below-twenty-rejected elasticache.serverless-cache-listing-unissued-token-and-small-page-rejected
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.replication-group-listings-page-size-below-twenty-rejected|run#7|AssertionError|assert got == ("InvalidParameterValue", _MARKER, 400), f"a doubled-hyphen Marker answered {got!r}"
Issue-Key: elasticache.serverless-cache-listing-unissued-token-and-small-page-rejected|run#4|AssertionError|assert got == ("InvalidParameterValue", _TOKEN, 400), f"an unissued NextToken answered {got!r}"
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# elasticache pagination-cursor rejections use a generic "Invalid value X for <Member>." message instead of AWS's identifier-form text (Marker on DescribeReplicationGroups, NextToken on DescribeServerlessCaches)

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicationGroups

## Description
The emulator refuses a malformed/unissued pagination cursor with the right error code and HTTP status but with its own invented message text, so every client that matches on AWS's documented wording sees the wrong refusal. Two net-new causes, both in elasticache, both grounded in failing checks below.

Cause 1 of 2: DescribeReplicationGroups Marker rejection message.
  AWS:      Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9): DescribeReplicationGroups input members MaxRecords (IntegerOptional) and Marker (String); modeled error InvalidParameterValueException with awsQueryError code InvalidParameterValue, httpResponseCode 400; @paginated inputToken=Marker. A Marker that breaks ElastiCache's identifier rules (must begin with a letter; only ASCII letters, digits and hyphens; must not end with a hyphen or contain two consecutive hyphens) is refused HTTP 400 / InvalidParameterValue with the message whose FIXED text is exactly: "The parameter Marker is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." That message has NO variable parts — the offending value is not interpolated; only the member name ("Marker") is fixed to the member being validated. (Recorded behavior confirms code InvalidParameterValue and status 400.)
  Emulator: the same call (MaxRecords=20, Marker="<prefix>--mark-<suffix>", a doubled hyphen) is refused with code InvalidParameterValue and status 400 — both correct — but the message is "Invalid value sim2real--mark-m58817ce5809a for Marker." In that string the only non-variable part is the template "Invalid value <value> for Marker."; "sim2real--mark-m58817ce5809a" is the per-run value the check generated and is NOT part of any requirement. AWS's message interpolates no value at all, so the emulator both omits the required prose and leaks the request value.
  Why:      a client (or an SDK waiter/retry rule) that distinguishes a malformed cursor from other InvalidParameterValue refusals does so by the message, since the code is shared with every other parameter rejection on this operation. Against the emulator such a client cannot tell "your Marker is not identifier-shaped" from "MaxRecords out of range", and tests asserting AWS's wording fail. The listing assertions that follow in the check (Marker is an exclusive position in group-id order) are never reached.
  Fix:      the Marker validation in the DescribeReplicationGroups handler (the shared pagination/identifier validator it calls) must emit AWS's fixed text for the identifier-form violation rather than a generic "Invalid value … for <Member>." formatting of the rejected value.
  Traces:   elasticache.replication-group-listings-page-size-below-twenty-rejected

Cause 2 of 2: DescribeServerlessCaches NextToken rejection message.
  AWS:      Smithy: DescribeServerlessCaches input members MaxResults (IntegerOptional) and NextToken (String); modeled error InvalidParameterValueException with awsQueryError code InvalidParameterValue, httpResponseCode 400; @paginated inputToken=NextToken. A NextToken the service never issued — whether or not it is identifier-shaped — is refused HTTP 400 / InvalidParameterValue with the message whose FIXED text is exactly: "Next Token specified is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." Note the wording differs from the Marker message ("Next Token specified is not a valid identifier." vs "The parameter Marker is not a valid identifier."); again no part of it is taken from the request. Only a token the service itself issued is accepted.
  Emulator: DescribeServerlessCaches(MaxResults=20, NextToken="<prefix>-unissued-<suffix>") is refused with code InvalidParameterValue and status 400 — both correct — but the message is "Invalid value sim2real-unissued-tcb5e10a603f6 for NextToken." Fixed part of that string: the template "Invalid value <value> for NextToken."; the value "sim2real-unissued-tcb5e10a603f6" is this run's generated token and is not a requirement. The emulator also appears to apply only a syntactic check, not an "issued by me" check, so the identifier-shaped unissued token and the doubled-hyphen one both fall into the same generic message.
  Why:      callers resuming a paginated walk with a stale or forged token get a message that no AWS-matching client recognises, and the request value is echoed back into the error, which AWS never does. Downstream assertions in the check (MaxResults 20 and 100 each listing a new serverless cache once, with its ARN) are never graded.
  Fix:      the NextToken validation in the DescribeServerlessCaches handler must reject an unissued/non-identifier token with AWS's fixed text above, and must reject any token it did not issue, not merely one that fails the character rules.
  Traces:   elasticache.serverless-cache-listing-unissued-token-and-small-page-rejected

Neither cause is covered by an open issue: the elasticache issues on file concern endpoints/hosts, data-plane behavior, reference catalogs, user/failover semantics and CloudFormation resource types, none of which touch pagination-cursor validation messages.

## Evidence
Cause 1 — check elasticache.replication-group-listings-page-size-below-twenty-rejected, assertion at check_elasticache_replication_group_listings_page_size_below_twenty_rejected.py:124:
  expected (code, message, status) == ("InvalidParameterValue", "The parameter Marker is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.", 400)
  actual   ('InvalidParameterValue', 'Invalid value sim2real--mark-m58817ce5809a for Marker.', 400)
  AssertionError: a doubled-hyphen Marker answered ('InvalidParameterValue', 'Invalid value sim2real--mark-m58817ce5809a for Marker.', 400)
  (the MaxRecords 19/101 range refusals earlier in the same check passed, so code/status plumbing is fine — only this message diverges)

Cause 2 — check elasticache.serverless-cache-listing-unissued-token-and-small-page-rejected, assertion at check_elasticache_serverless_cache_listing_unissued_token_and_small_page_rejected.py:104:
  expected (code, message, status) == ("InvalidParameterValue", "Next Token specified is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.", 400)
  actual   ('InvalidParameterValue', 'Invalid value sim2real-unissued-tcb5e10a603f6 for NextToken.', 400)
  AssertionError: an unissued NextToken answered ('InvalidParameterValue', 'Invalid value sim2real-unissued-tcb5e10a603f6 for NextToken.', 400)

In both lines the per-run suffixes (m58817ce5809a, tcb5e10a603f6) are generated values, not part of the expected message; the expected messages contain no interpolated values at all.

## Steps to Reproduce
Cause 1:
1. ec = client("elasticache")
2. ec.describe_replication_groups(MaxRecords=20, Marker="sim2real--mark-abc123")  # doubled hyphen => not an identifier
3. Observe the ClientError: Code == "InvalidParameterValue", HTTPStatusCode == 400 (both correct), Message == "Invalid value sim2real--mark-abc123 for Marker."
4. AWS answers Message == "The parameter Marker is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens."

Cause 2:
1. ec.describe_serverless_caches(MaxResults=20, NextToken="sim2real-unissued-abc123")   # identifier-shaped but never issued
2. ec.describe_serverless_caches(MaxResults=20, NextToken="sim2real--unissued-abc123")  # doubled hyphen
3. Both are refused InvalidParameterValue / 400 with Message == "Invalid value <the token> for NextToken."
4. AWS answers Message == "Next Token specified is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." for both.
