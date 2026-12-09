Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cognito-idp.portal-cognito-user-pool-domain-with-a-scheme-rejected apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in
Issue-Key: apigatewayv2__cognito-idp.portal-cognito-user-pool-domain-with-a-scheme-rejected|_refusal#12|AssertionError|raise AssertionError("CreatePortal accepted a user pool domain written as a URL")
Issue-Key: apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in|run#29|AssertionError|assert status == 302, f"an anonymous GET of the portal answered {status!r} (Location {location!r})"
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigatewayv2__cognito-idp: 2 net-new causes — CreatePortal accepts a Cognito user pool domain written as a URL, and a PUBLISHED portal with Cognito authorization serves an anonymous visitor 200 instead of redirecting to the hosted-UI sign-in

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePortal

## Description
Two independent net-new root causes on the apigatewayv2 portal surface with Cognito authorization.

=== Cause 1 of 2: CreatePortal accepts Authorization.CognitoConfig.UserPoolDomain carrying an http(s):// scheme ===
Failing check ids: apigatewayv2__cognito-idp.portal-cognito-user-pool-domain-with-a-scheme-rejected
AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json) models CreatePortal as POST /v2/portals -> 201 with required Authorization : Authorization (CognitoConfig {AppClientId, UserPoolArn, UserPoolDomain — all required, UserPoolDomain @length 20..2048, no @pattern) and errors AccessDeniedException(403), BadRequestException(400), TooManyRequestsException(429). The model does not state the format rule, so: recorded behavior only — UserPoolDomain is a DOMAIN NAME, and a value written as a URL is refused with BadRequestException (400) and the message 'Invalid Cognito user pool domain, do not include http(s)://', which is entirely fixed text (it interpolates nothing from the request). The same value without the scheme ('<prefix>.auth.<region>.amazoncognito.com') is accepted and GetPortal reads CognitoConfig back exactly as given.
Emulator: CreatePortal(Authorization={'CognitoConfig':{'AppClientId':<id>,'UserPoolArn':<arn>,'UserPoolDomain':'https://<prefix>.auth.<region>.amazoncognito.com'}}, ...) SUCCEEDS — a portal is created and returned with a PortalId; no refusal is produced at all.
Why: the stored value is then used to build the hosted-UI authorize/token URLs, so a scheme-prefixed domain yields malformed sign-in URLs ('https://https://...'); AWS refuses it at create time. A client ported from AWS gets a portal that cannot authenticate instead of a 400 naming the mistake, and the mistake is not discovered until publish/visit time.
Fix: the CreatePortal (and UpdatePortal) handler's Authorization.CognitoConfig validation in the apigatewayv2 service crate — reject a UserPoolDomain containing a scheme with BadRequestException and AWS's fixed message, and store nothing.

=== Cause 2 of 2: a PUBLISHED portal with CognitoConfig serves an anonymous GET 200 instead of a 302 to the pool's hosted-UI /authorize ===
Failing check ids: apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in
AWS: recorded behavior only (docs.aws.amazon.com/apigateway/latest/developerguide/apigateway-portals.html): a portal created with Authorization.CognitoConfig and published (PublishStatus PUBLISHED) gates its site. An anonymous GET of the portal's EndpointConfiguration.PortalDefaultDomainName answers HTTP 302 whose Location is the pool's hosted-UI authorize endpoint — scheme https, the host's leftmost label the pool's own domain prefix, path '/authorize' — with exactly the query parameters client_id, redirect_uri, response_type and state: client_id = the configured AppClientId, response_type = 'code', redirect_uri = the portal's own https URL, and state a base64url-encoded JSON object whose redirect_uri is that same portal URL. The host suffix, the portal host and the app client id are per-environment/request values; the 302, the '/authorize' path and that parameter set (and response_type='code') are the requirement.
Emulator: the published portal site answers 200 with no Location header to an anonymous GET — the portal content is served to an unauthenticated visitor and no sign-in redirect is ever produced. (The control plane up to that point matches: CreatePortal/GetPortal store the CognitoConfig, PublishPortal reaches PUBLISHED, and the portal host is reachable, so this is not the published-address gap of open 20261207T080931Z-apigatewayv2-2-net-new-causes-the-published-portal.md.)
Why: the Cognito authorization configured on the portal is inert, so a portal AWS would gate is world-readable in the emulator — an authorization regression a client developed against the emulator cannot see, plus no OAuth2 code flow (the redirect carrying client_id/redirect_uri/state) for a client to follow.
Fix: the apigatewayv2 portal data-plane front door that serves a PUBLISHED portal — before serving content, check the session/authorization of the request and, for a portal whose Authorization is CognitoConfig and an unauthenticated visitor, answer 302 to '<the configured UserPoolDomain>/authorize' with client_id, response_type=code, redirect_uri (the portal's own https URL) and a state carrying that redirect_uri.

## Evidence
Cause 1 — Expected: ('BadRequestException', 'Invalid Cognito user pool domain, do not include http(s)://') from CreatePortal when Authorization.CognitoConfig.UserPoolDomain is 'https://<prefix>.auth.<region>.amazoncognito.com', with no portal created; the same call with '<prefix>.auth.<region>.amazoncognito.com' then succeeds and GetPortal reads back {'AppClientId':<id>,'UserPoolArn':<arn>,'UserPoolDomain':'<prefix>.auth.<region>.amazoncognito.com'}.
Actual (apigatewayv2__cognito-idp.portal-cognito-user-pool-domain-with-a-scheme-rejected): the create returns a PortalId, so the check raises at line 40 — 'AssertionError: CreatePortal accepted a user pool domain written as a URL'. Verdict: mismatch. The pool prefix, region and client id are per-run values; the refusal and its fixed message are the requirement.

Cause 2 — Expected: an anonymous GET of https://<PortalDefaultDomainName> answers 302 with Location https://<pool prefix>.<hosted-ui suffix>/authorize?client_id=<AppClientId>&redirect_uri=<portal https URL>&response_type=code&state=<base64url JSON with redirect_uri=<portal https URL>>.
Actual (apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in): AssertionError at check line 142 — 'an anonymous GET of the portal answered 200 (Location None)'. Verdict: mismatch. The portal host, pool prefix and client id are per-run values; the 302 + '/authorize' + that query parameter set is the requirement.

## Steps to Reproduce
Cause 1:
1. Boot the emulator built from this checkout and replay the behavioral suite (service heading: apigatewayv2__cognito-idp).
2. cognito-idp: CreateUserPool, CreateUserPoolDomain(Domain=<prefix>), CreateUserPoolClient(AllowedOAuthFlows=['code'], AllowedOAuthScopes=['openid'], AllowedOAuthFlowsUserPoolClient=True, CallbackURLs=['https://portal.example.com']).
3. apigatewayv2: CreatePortal(Authorization={'CognitoConfig':{'AppClientId':<client>,'UserPoolArn':<pool arn>,'UserPoolDomain':'https://<prefix>.auth.<region>.amazoncognito.com'}}, EndpointConfiguration={'None':{}}, PortalContent={'DisplayName':<name>,'Theme':{...}}).
4. Observe a 201 with a PortalId; AWS answers 400 BadRequestException 'Invalid Cognito user pool domain, do not include http(s)://'. Then repeat with the scheme stripped and confirm GetPortal echoes the CognitoConfig unchanged.
5. Replay apigatewayv2__cognito-idp.portal-cognito-user-pool-domain-with-a-scheme-rejected.

Cause 2:
1. Same pool/client/domain as above (callback URLs set to the portal's https URL once known).
2. apigatewayv2: CreatePortalProduct + CreatePortal with that CognitoConfig and IncludedPortalProductArns, read EndpointConfiguration.PortalDefaultDomainName, then PublishPortal and poll GetPortal until PublishStatus == 'PUBLISHED'.
3. Issue an anonymous GET (no session cookie, no Authorization header) of https://<PortalDefaultDomainName>, not following redirects.
4. Observe 200 with no Location; AWS answers 302 to the pool's hosted-UI /authorize with client_id, redirect_uri, response_type=code and state.
5. Replay apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in.
