Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__route53.domain-failover-without-replica-rejected-applies-to-inactive-replica
Issue-Key: cognito-identity-provider|UpdateUserPoolDomain|InvalidParameterException
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp__route53: UpdateUserPoolDomain refuses failover routing to a Region whose replica exists but is INACTIVE

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUserPoolDomain

## Description
Cause 1 of 1: the failover Region check requires an ACTIVE replica instead of an existing one.
AWS: UpdateUserPoolDomain with Routing.Failover {SecondaryRegion, PrimaryRoute53HealthCheckId} is refused with InvalidParameterException 'Region <region> is not active for the user pool' only while the pool has NO replica in that Region. Once CreateUserPoolReplica has provisioned the replica — which settles INACTIVE — the identical call is ACCEPTED, the domain returns to ACTIVE and DescribeUserPoolDomain reads back the Routing.Failover with that SecondaryRegion and health-check id. (The fixed text of the refusal is 'Region ' + the Region from the request + ' is not active for the user pool'.)
Emulator: the same call after the replica settles INACTIVE is still refused with InvalidParameterException 'Region us-east-1 is not active for the user pool', so the domain never carries routing.
Why: multi-Region hosted-UI failover cannot be configured at all — a client must activate the replica first, which is not AWS's rule, and the refusal wrongly reports the Region as absent.
Fix: the UpdateUserPoolDomain Routing validation — gate on the existence of a replica in the secondary Region, not on its ACTIVE/INACTIVE status.
Traces: cognito-idp__route53.domain-failover-without-replica-rejected-applies-to-inactive-replica.

## Evidence
Expected: the refusal ('InvalidParameterException', 'Region <second> is not active for the user pool') only BEFORE the replica exists, then the identical UpdateUserPoolDomain(Domain, UserPoolId, ManagedLoginVersion=2, Routing={'Failover': {'SecondaryRegion': <second>, 'PrimaryRoute53HealthCheckId': <id>}}) succeeding with the replica INACTIVE and DescribeUserPoolDomain reading back that Routing. Actual: botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the UpdateUserPoolDomain operation: Region us-east-1 is not active for the user pool.

## Steps to Reproduce
1. Create a user pool and a prefix domain (ManagedLoginVersion=2), wait ACTIVE. 2. Create a Route 53 CALCULATED health check. 3. UpdateUserPoolDomain with Routing.Failover naming a second Region with no replica — correctly refused. 4. CreateUserPoolReplica in that Region and wait until it settles INACTIVE. 5. Repeat the identical UpdateUserPoolDomain — it is refused again instead of applying the routing.
