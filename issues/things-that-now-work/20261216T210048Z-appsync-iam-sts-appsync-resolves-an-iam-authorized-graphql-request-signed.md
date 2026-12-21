Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__iam__sts.iam-graphql-request-signed-with-temporary-keys-but-no-session-token-rejected
Issue-Key: appsync__iam__sts.iam-graphql-request-signed-with-temporary-keys-but-no-session-token-rejected|run#11|AssertionError|assert "data" not in body or body.get("data") is None, f"the tokenless request resolved {body!r}"
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# appsync resolves an IAM-authorized GraphQL request signed with temporary credentials but carrying no session token, instead of refusing it

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GraphQL

## Description
Cause 1 of 1 — a SigV4 request made with an STS temporary access key id and secret but WITHOUT the X-Amz-Security-Token header is served.
AWS: temporary credentials are only valid when the session token accompanies them; AppSync (like every SigV4 service) refuses a request whose credential scope names a temporary access key id but carries no session token, returning a 403 unauthorized/unrecognized-client error, and executes no resolver. Recorded behavior only (AWS_IAM authorization on the AppSync data plane is not expressed in the Smithy model).
Emulator: the request is authenticated as the role session and the query resolves — the recording shows the data field returned with the caller resolved to arn:aws:sts::<account>:assumed-role/<role>/<session>.
Why: a client (or an attacker) holding only the key id and secret halves of an expired-or-leaked temporary credential is authenticated; the emulator provides no signal that the session token is part of the credential, so code paths that drop the token are never caught.
Fix: the AppSync data-plane request authenticator (the SigV4 credential-resolution step shared with the signer): a credential whose access key id is in the temporary class must require a session token and refuse the request when it is absent.
Traces: appsync__iam__sts.iam-graphql-request-signed-with-temporary-keys-but-no-session-token-rejected

## Evidence
AssertionError: the tokenless request resolved {'data': {'caller': {'accountId': '000000000000', 'userArn': 'arn:aws:sts::000000000000:assumed-role/<role>/<session>'}}} — the check expected a refusal of the tokenless request.

## Steps to Reproduce
1. Create a role with an AppSync-invoking identity policy and AssumeRole into it.
2. Sign a GraphQL POST to the API's /graphql endpoint with SigV4 using only the returned AccessKeyId and SecretAccessKey, omitting the X-Amz-Security-Token header.
3. Observe HTTP 200 with a resolved `data` payload; AWS answers 403 and resolves nothing.
