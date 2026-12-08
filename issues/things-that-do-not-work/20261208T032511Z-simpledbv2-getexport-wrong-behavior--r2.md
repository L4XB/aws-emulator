Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: c161a4b8df3efec2e54bfb22381dd5d126d70008

# A request on a modelled /v2/* route whose parameters name a 2009-04-15 Action is served by the query API, against the crate's own stated rule

_Filed: 2026-12-08T03:25:11Z_
_Operation: GetExport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c161a4b8df3efec2e54bfb22381dd5d126d70008`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`EmulatedService::override_operation` hands every request that `sdb_query_api::addresses_query_api` accepts to the unmodelled 2009-04-15 query surface, and that acceptance test is PATH-AGNOSTIC as soon as the request's parameters carry `Version=2009-04-15`: `addressed_here = path.is_empty() || path == "/" || version == Some(API_VERSION)`. Because `override_operation`'s `Some(op)` wins over the generated routing table, a request addressed to a modelled route (`POST /v2/GetExport`, `/v2/ListExports`, `/v2/StartDomainExport`) is taken away from that modelled operation and served as a 2009-04-15 action whenever the request's parameters name an `Action` plus that `Version`.

Two ways a request on a modelled route reaches that state:

1. A form-encoded body: `POST /v2/GetExport` with `content-type: application/x-www-form-urlencoded` and body `Action=DeleteDomain&Version=2009-04-15&DomainName=orders` is served as `DeleteDomain` — it DESTROYS the domain and its items and answers HTTP 200 with a `<DeleteDomainResponse xmlns="http://sdb.amazonaws.com/doc/2009-04-15/">` document, instead of the modelled operation's JSON answer (here, the framework's `ValidationException` for the absent `@required` `exportArn`).

2. An EMPTY body plus a query string: `QueryParameters::of` reads the query string whenever the body is empty, so `POST /v2/GetExport?Action=DeleteDomain&Version=2009-04-15&DomainName=orders` with no body is claimed and served the same way.

The crate states the opposite rule in two places. Its own test states "a request on the modelled `/v2/*` path is served by the modelled operation even when its body would name an `Action`", and the module doc justifies the path-agnostic claim with "A modelled request can match neither: its body is a JSON document, which carries no form field at all" — a justification that does not hold, because the parameter reader falls back to the URI query string for an empty body (and a modelled route is reached by any body a client sends, not only a JSON one). The code therefore follows the module doc's "whatever path they reach the endpoint on" sentence and breaks the test's "the two APIs stay apart" rule, in the direction that lets a modelled, `@readonly` route perform an unmodelled destructive write.

The modelled surface is shadowed: the three export operations can be bypassed on their own routes, and the answer a client gets for `POST /v2/GetExport` is a text/xml 2009-04-15 document that no restJson1 client can parse.

## Evidence

The rule the crate states — services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/simpledb_query_api.rs:1231-1233:
```
/// The two APIs on this endpoint stay apart: a request on the modelled `/v2/*` path is
/// served by the modelled operation even when its body would name an `Action`, and a
/// request on `"/"` naming no action is not claimed by this surface at all.
```
The same claim, with its justification — src/service/sdb_query_api.rs:126-129:
```
/// ... The ROOT PATH is where the AWS Query API lives,
/// and the modelled operations are bound under `/v2/`, so an `Action` on `"/"` is this
/// API's. `Version=2009-04-15` is the API's own identifier, which its requests carry
/// whatever path they reach the endpoint on, so a request stating it is this API's too. A
/// modelled request can match neither: its body is a JSON document, which carries no form
/// field at all.
```
The code that breaks it — src/service/sdb_query_api.rs:140-155 (note the path is only one of three alternatives):
```
pub fn addresses_query_api(req: &RtRequest) -> bool {
    let parameters = QueryParameters::of(req);
    let Some(action) = named_action(&parameters) else { return false; };
    let version = parameters.value(VERSION_PARAMETER);
    let path = ::service_common::uri_path(req.uri());
    let addressed_here = path.is_empty() || path == "/" || version == Some(API_VERSION);
    if !addressed_here { return false; }
    if !::service_common::query_wire_form::names_no_service(req) { return true; }
    version == Some(API_VERSION) || published_action(action).is_some()
}
```
The parameter reader that makes the "its body is a JSON document" justification false — src/service/sdb_query_api/parameters.rs:36-53:
```
    pub fn of(req: &RtRequest) -> Self {
        let body = req.body().bytes().unwrap_or_default();
        if !body.is_empty() {
            return Self { fields: ::aws_smithy_schema_server::parse_form_urlencoded(body) };
        }
        let query = req.uri().split_once('?').map_or("", |(_, query)| query) ...
        Self { fields: ::aws_smithy_schema_server::parse_form_urlencoded(query.as_bytes()) }
    }
```
(`::service_common::uri_path` strips the query string — services/common/src/lib.rs:1834 `after_authority.split(['?', '#']).next()` — so the path stays `/v2/GetExport` while the `Version` is read out of that same query string.)
The seam whose `Some` overrides the modelled route — src/service.rs:172-177:
```
        if sdb_query_api::addresses_query_api(req) {
            if sdb_query_api::signature_version_2::owns_authentication_of(req) {
                return Some(&self.sdb_query_api_signature_version_2);
            }
            return Some(&self.sdb_query_api);
        }
        None
```
and its own contract, src/service.rs:24-25: "The default returns `None`, so every request resolves through the generated routing table. Return `Some(op)` to route one yourself."
Test coverage: the only case for the rule posts a JSON body, so the "body would name an `Action`" half is never exercised — tests/all/simpledb_query_api.rs:1239 `let listed = ok_call(&router, "ListExports", &json!({})).await;`, where `ok_call` sends `content-type: application/json` with a JSON body (tests/all/domain_export_lifecycle.rs:156-171). No case sends a form body or a query string to a `/v2/*` route.

## Steps to Reproduce

1. Start the assembled router and create a domain through the 2009-04-15 API: POST "/" with content-type application/x-www-form-urlencoded and body `Action=CreateDomain&Version=2009-04-15&DomainName=orders`, SigV4-signed for the `sdb` signing name.
2. Send a request addressed to the modelled read route: POST /v2/GetExport, content-type application/x-www-form-urlencoded, body `Action=DeleteDomain&Version=2009-04-15&DomainName=orders`, same SigV4 credential scope.
3. Observe HTTP 200 and a `<DeleteDomainResponse xmlns="http://sdb.amazonaws.com/doc/2009-04-15/">` document — not the modelled GetExport answer (which, with no `exportArn`, is the framework's 400 ValidationException).
4. Call POST /v2/StartDomainExport with `{"domainName":"orders","s3Bucket":"some-bucket"}` and observe NoSuchDomainException: the domain and its items really were deleted through a modelled `/v2/*` route.
5. Empty-body variant: POST /v2/GetExport?Action=DeleteDomain&Version=2009-04-15&DomainName=orders with no body at all — `QueryParameters::of` falls back to the query string and the same 2009-04-15 DeleteDomain is served.
6. Compare with the rule the crate states in tests/all/simpledb_query_api.rs:1231-1233 and with the module doc's justification in src/service/sdb_query_api.rs:128-129.
