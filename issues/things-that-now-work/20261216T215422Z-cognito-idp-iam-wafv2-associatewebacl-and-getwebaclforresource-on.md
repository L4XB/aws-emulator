Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__iam__wafv2.associate-web-acl-without-the-user-pool-permission-rejected-until-granted cognito-idp__iam__wafv2.get-web-acl-for-resource-without-get-web-acl-rejected-until-granted
Issue-Key: cognito-idp__iam__wafv2.associate-web-acl-without-the-user-pool-permission-rejected-until-granted|_refusal#27|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: cognito-idp__iam__wafv2.get-web-acl-for-resource-without-get-web-acl-rejected-until-granted|_refusal#28|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp__iam__wafv2: AssociateWebACL and GetWebACLForResource on a user pool succeed without the required IAM permissions (2 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateWebACL

## Description
Two net-new root causes: WAFv2 calls that touch a Cognito user pool are not authorized against the caller's IAM policy.

Cause 1 of 2: AssociateWebACL is allowed without the user-pool permission.
AWS: associating a web ACL with a user pool requires the caller to hold both the wafv2 association permission and cognito-idp:AssociateWebACL on the pool; a caller without it is refused with AccessDeniedException (HTTP 403, message naming the user, the action and the resource), and the association is not made. Once the policy is granted the same call succeeds.
Emulator: the call succeeded, answering HTTP 200 with an empty body.
Why: a client validating least-privilege wiring sees an association AWS would refuse, so a missing permission is only discovered in a real account.
Fix: the AssociateWebACL handler's authorization check against the caller's IAM policy for the target user pool.
Traces: cognito-idp__iam__wafv2.associate-web-acl-without-the-user-pool-permission-rejected-until-granted.

Cause 2 of 2: GetWebACLForResource is allowed without wafv2:GetWebACL.
AWS: a caller lacking wafv2:GetWebACL is refused with AccessDeniedException (HTTP 403) and the ACL is not disclosed.
Emulator: the call succeeded and returned the whole WebACL object (Name, Id, ARN, DefaultAction, VisibilityConfig, ...).
Why: the ACL's full configuration is disclosed to an unauthorized caller.
Fix: the GetWebACLForResource handler's authorization check.
Traces: cognito-idp__iam__wafv2.get-web-acl-for-resource-without-get-web-acl-rejected-until-granted.

## Evidence
Cause 1: 'expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}'. Cause 2: 'expected the call to be refused, but it succeeded: {'WebACL': {'Name': 'sim2real-xsvc-waf-lookup-acl-<id>', 'Id': ..., 'ARN': 'arn:aws:wafv2:us-west-2:<account>:regional/webacl/...', 'DefaultAction': {'Block': {}}, ...}}'.

## Steps to Reproduce
1. Create a user pool and a regional WebACL. 2. Create an IAM user/role whose policy omits cognito-idp:AssociateWebACL (resp. wafv2:GetWebACL). 3. Signed as that principal, call wafv2 AssociateWebACL(WebACLArn, ResourceArn=<user pool arn>) and GetWebACLForResource(ResourceArn=<user pool arn>). 4. Observe HTTP 200 instead of AccessDeniedException; granting the permission must be what makes the call succeed.
