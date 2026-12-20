Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync.resolver-util-unauthorized-denies-field-but-serves-sibling
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync.resolver-util-unauthorized-denies-field-but-serves-sibling|run#30|AssertionError|assert err.get("message") == "Not Authorized to access secret on type String", (
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 30761eab92fabab3e307731e777817cda2f3d588

# appsync: util.unauthorized() denial message names the parent type instead of the field's declared type

> _Note: this issue was identified against the code base at commit `30761eab92fabab3e307731e777817cda2f3d588`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResolver

## Description
Cause 1 of 1: A UNIT APPSYNC_JS resolver whose request() calls util.unauthorized() denies only its own field inside an HTTP 200 GraphQL response. Every other part of that denial is already correct in the emulator (HTTP 200, data object present, denied field nulled, response() skipped, sibling field resolved, exactly one error, errorType 'Unauthorized', path ['secret']) — only the error's `message` text diverges.

AWS: recorded behavior only (the AppSync data plane is not in the Smithy control-plane model; CreateResolver merely carries the runtime/code that raises the denial, and util.unauthorized() has no modeled error shape). The recording shows AWS wording the per-field denial as the fixed text `Not Authorized to access ` + <fieldName> + ` on type ` + <typeName>, where the trailing type is the field's DECLARED (return) type as written in the SDL. For the recorded schema `type Query { secret: String open: String }`, denying Query.secret therefore yields `Not Authorized to access secret on type String`. Both variable parts come from the request and the API's stored schema: the field name from the selected field, the type name from that field's declared type in the SDL — nothing in the message is a per-run value.

Emulator: returns `Not Authorized to access secret on type Query` — the fixed text is right, but the type slot is filled with the field's PARENT type (the operation root type `Query`) rather than the field's declared type (`String`). The HTTP status (200), errorType ('Unauthorized') and path (['secret']) all match; only this substitution is wrong.

Why: a client that classifies or matches AppSync authorization failures on the error message — log scrapers, test assertions, and UI copy that re-renders AWS's text — sees a different type name than AWS produces for the same schema and the same denial. Any consumer keying on the exact message, or deriving the denied field's type from it, misreads the emulator's response; for fields declared on a non-root parent type the two slots can also coincide, which hides the bug until a root-level field is denied.

Fix: the GraphQL data-plane field-resolution path, in the formatter that builds the Unauthorized GraphQL error when a resolver's request handler calls util.unauthorized(). It must interpolate the resolved field's declared type name from the API's stored schema into the `on type <...>` slot, not the parent/root type of the selection set. No other part of the error (status, errorType, path, response()-skipping) needs to change.

Traces: appsync.resolver-util-unauthorized-denies-field-but-serves-sibling.

## Evidence
Check: appsync.resolver-util-unauthorized-denies-field-but-serves-sibling [mismatch]

Schema under test:
  schema { query: Query }
  type Query { secret: String  open: String }
Resolvers: Query.secret -> APPSYNC_JS 1.0.0 on a NONE data source whose request() calls util.unauthorized(); Query.open -> returns 'open-ok'.
Request: POST <GRAPHQL uri> with x-api-key, body {"query": "query { secret open }"}.

Expected (AWS, as recorded):
  HTTP 200
  data = {"secret": null, "open": "open-ok"}
  errors = [ { errorType: "Unauthorized", path: ["secret"],
               message: "Not Authorized to access secret on type String" } ]

Actual (emulator):
  HTTP 200, data and errors shaped correctly, errorType "Unauthorized", path ["secret"],
  message: "Not Authorized to access secret on type Query"

Assertion that fired:
  assert err.get("message") == "Not Authorized to access secret on type String"
  AssertionError: unexpected denial message 'Not Authorized to access secret on type Query'

Message anatomy — fixed text: "Not Authorized to access " and " on type ". Variable parts: the field name taken from the request's selection ('secret'), and the field's declared type taken from the API's stored SDL ('String'). The emulator substitutes the parent type ('Query') for the second slot.

## Steps to Reproduce
1. CreateGraphqlApi with authenticationType=API_KEY; capture graphqlApi.uris.GRAPHQL.
2. StartSchemaCreation with definition:
     schema { query: Query }
     type Query { secret: String  open: String }
   and poll GetSchemaCreationStatus until SUCCESS/ACTIVE.
3. CreateDataSource type=NONE.
4. CreateResolver apiId=<api>, typeName=Query, fieldName=secret, kind=UNIT, dataSourceName=<ds>, runtime={name: APPSYNC_JS, runtimeVersion: 1.0.0}, code:
     import { util } from '@aws-appsync/utils';
     export function request(ctx) { util.unauthorized(); }
     export function response(ctx) { return 'leaked'; }
5. CreateResolver for fieldName=open returning {payload:'open-ok'} from request() and ctx.result from response().
6. CreateApiKey and POST to the GRAPHQL uri with header x-api-key: <key> and body {"query": "query { secret open }"}.
7. Inspect errors[0].message: AWS returns "Not Authorized to access secret on type String" (the field's declared type); the emulator returns "Not Authorized to access secret on type Query" (the parent type).
