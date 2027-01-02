// SPDX-License-Identifier: CC0-1.0

//! Amazon API Gateway's published default-quota catalog.

use super::*;

/// Amazon API Gateway's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `apigateway` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// apigateway` reports, which is the "Amazon API Gateway quotas" table of the API
/// Gateway Developer Guide). Every row carries the `L-` code AWS publishes the quota
/// under beside its published name, default value, unit and adjustability, so a
/// client that read a code out of AWS's catalog resolves the same quota here.
///
/// Where the recorded default-quota listing of this service code states WHICH quota a code
/// is published under, that is the binding the row carries: the developer-portal planes
/// (`L-7D4D47CD`, `L-B4D69DB7`, and the authorizers of ONE portal under `L-8F8AAAFE`), the
/// API-key count (`L-1D180A63`) and the stage-variable planes (`L-95BA6EA5`, `L-B2CF62DC`)
/// are published as that listing states, with its adjustability and its sentence, and so
/// are the request-payload size (`L-46624B39`, published in megabytes and as NOT
/// adjustable), the account's client certificates (`L-824C9E42`), the integration timeout
/// in milliseconds (`L-E5AE38E3`), the Regional APIs of a Region (`L-AA0FF27B`, published
/// as NOT adjustable) and the length of a method ARN (`L-5244589D`, published in bytes and
/// as not adjustable, with the sentence it states for the plane). That listing also states
/// the quota published under seven codes this catalog had bound to other planes: the size a
/// resource policy may reach (`L-8B81B02C`, with the sentence it states for the plane), the
/// developer portals of an account (`L-F8BD84D3`), the subnets of a VERSION 2 VPC link
/// (`L-668C9B28`), the payload size of ONE WebSocket message (`L-FD0EB744`, published in
/// kilobytes), the account's REQUEST RATE (`L-8A5B8E43`), the PRIVATE APIs of a Region
/// (`L-A966AB5C`, published as NOT adjustable) and the ProductPages of ONE PortalProduct
/// (`L-154598D1`), each with the sentence and the default it states for the plane, and the
/// subnets of a V2 VPC link are published with the sentence it states for that plane. It
/// states three more such bindings: the CUSTOM DOMAIN NAMES of an account are the quota
/// published under `L-A93447B8` (counted, at the default it states, and ADJUSTABLE as it
/// states that code is), the usage plans of ONE API KEY the quota published under
/// `L-985EB478` (ADJUSTABLE, at the default it states), and the result size of an AWS
/// Lambda AUTHORIZER the quota published under `L-20859C74` (in kilobytes, at the default
/// it states and as NOT adjustable).
///
/// That listing states, for six further codes whose quota it names no plane for, the
/// ADJUSTABILITY the code is published with: `L-E8693075` is published as ADJUSTABLE, and
/// `L-3A613F94`, `L-60AC41CD`, `L-85120D8E`, `L-CDF5615A` and `L-E1465507` as NOT
/// adjustable. Each of those rows below carries that
/// member for its OWN code: adjustability is a member of the row the code publishes, so the
/// code's sourced member holds whichever plane the row carries, and the row is replaced the
/// moment that plane can be sourced.
///
/// It states five more bindings of its own, each naming the plane a code publishes: the
/// resources or routes of ONE REST or WebSocket API are the quota published under
/// `L-01C8A9E0` (at the limit and with the sentence it states for the plane), the TAGS of
/// one stage the quota published under `L-FB4F0270` (likewise, at the adjustability that
/// listing states for the code), the COMBINED header size of one request the quota published
/// under `L-E9EEB922` (in BYTES, at the limit and with the sentence it states for the
/// plane), the DOCUMENTATION size of one ProductRestEndpointPage the quota published under
/// `L-45CC0E8B` (in bytes, at the limit and adjustability it states for the code) and the V2
/// VPC LINKS of an account the quota published under `L-608BDCD4` by the NAME it states for
/// that plane.
///
/// It states four more such bindings, each taking a plane to the code it names and leaving
/// the code that plane came from carrying the plane the binding displaced: the LENGTH of a
/// stage variable's KEY is the quota published under `L-3A613F94` (at the default and with
/// the sentence it states for the plane, the one its value-length half is published with),
/// the new WebSocket connections of an account in BURST capacity the quota published under
/// `L-E1465507` (at the default and with the sentence it states for that plane, over no
/// window of its own), the size of ONE ProductPage body the quota published under
/// `L-CAEF46D2` (in BYTES, at the default it states and with its sentence) and the
/// ProductRestEndpointPages of ONE PortalProduct the quota published under `L-05295E0B`
/// (with the sentence it states for the plane). It states one more: the routes of ONE HTTP
/// API are the quota published under `L-65B5C802`, at the limit it states for that code.
///
/// It states five more bindings, each a plane the recorded listing names the code of: the
/// PortalProducts of ONE portal are the quota published under `L-85120D8E` (at the default
/// and with the sentence it states for the plane, and at that code's stated adjustability),
/// the RoutingRules of ONE domain name the quota published under `L-68B79FF0` (at the
/// default and with the sentence it states for the plane), the account's request rate in
/// BURST capacity the quota published under `L-CDF5615A` (likewise), the V2 VPC LINKS of an
/// account the quota published under `L-608BDCD4` (with the sentence it states for the
/// plane) and the ITERATIONS one mapping template may run the quota published under
/// `L-8E6A5A87` (at the default and with the sentence it states for the plane, a phrase of
/// the quota's own naming the loop construct it counts in).
///
/// It states four more bindings of its own: the account's EDGE-OPTIMIZED APIs are the quota
/// published under `L-B97207D0` (a count, at the default it states for the plane), the URL
/// LENGTH of a REGIONAL API the quota published under `L-A7033131` (counted in the `None` it
/// publishes the length in, at the limit it states), and the COMBINED header size of one
/// request is published as a PAIR, in BYTES and per API type: the HTTP-API half under
/// `L-20D165D9` and the REST-API half under `L-ED2CA6A0`, each at the limit it states for
/// that half. The tags of one API STAGE the first binding displaced are the plane that
/// listing publishes under `L-FB4F0270`, so this catalog publishes no second row for them and
/// the code the edge-optimized plane vacated (`L-E8693075`) carries the Region's WebSocket
/// APIs instead, a plane this catalog had left with no code; the WebSocket idle connection
/// timeout the
/// second displaced names no code that listing states, so this catalog publishes no row for
/// it.
///
/// API Gateway publishes the sentence of a COUNTED plane in the `The maximum number of …`
/// form around that plane's own phrase (the planes it minted later, the account's API keys
/// and client certificates, its request rate, and the Regional and private APIs of a
/// Region), and the sentence of a MEASURED plane — a size, a length or a timeout — as a
/// phrase of the quota's own.
///
/// A row whose own QUOTA is sourced but whose published phrase nothing available here states
/// carries the sentence of its own CLASS as this service words that class — the counted form
/// above around the row's own counted phrase, or `The maximum size of …` around what the row
/// measures, which is the form its sourced size rows (`L-20859C74`, `L-F8A34CAF`) are
/// published in — rather than a wording chosen for the one row, since a row that publishes
/// no sentence at all makes a quota AWS describes look undescribed. Those sentences are
/// marked a choice of this catalog by this paragraph, and each is replaced the moment the
/// sentence its own code publishes can be sourced. Two classes of row carry NO sentence: a
/// row published over a WINDOW or as a DURATION, because this service's sourced rows of
/// those classes each word their own phrase and no class form follows from them, and a row
/// whose PLANE is itself not sourced (the rows marked as carrying a displaced plane below),
/// because a class sentence under a borrowed binding would describe a quota this catalog
/// does not claim the code publishes.
///
/// The codes this listing states no quota for keep the row they have carried, as the module
/// header states. The codes the sourced bindings above vacated carry the planes
/// those bindings displaced, at their own code's adjustability: `L-8C2F9A1D`, the code the
/// burst-rate binding vacated, carries the documentation versions of ONE API that the
/// V2-VPC-link binding displaced, and `L-E8693075`, the code the edge-optimized-API binding
/// vacated, carries the Region's WebSocket APIs. The
/// planes left with no code of
/// their own
/// — the per-API request validators and tag planes the sourced bindings above displaced,
/// the Region's private-API count the `L-A966AB5C` binding shows is the same plane as its
/// own, the per-API integration count and the WebSocket frame size the two bindings above
/// displaced, the per-Region API-key count the
/// recorded listing shows is the same plane as `L-1D180A63`'s, the request-payload size the
/// ProductPage-body binding displaced (the same plane as `L-46624B39`'s), the per-Region
/// client-certificate count (the same plane as `L-824C9E42`'s), the stage-variable NAME
/// length the sourced KEY-length binding shows is the same plane as its own, and the models
/// of ONE API and the base path mappings of ONE domain name the PortalProducts and
/// RoutingRules bindings displaced, and the HTTP-API authorizer count, the WebSocket-API
/// authorizer count, the per-HTTP-API integration count and the account's API-management
/// request rate the five bindings of the paragraph above displaced, and the usage plans of
/// an account the WebSocket-idle-timeout binding displaced — are published
/// under no row,
/// since minting a code for them would assert an identity AWS never assigned.
///
/// That listing states four further bindings, each naming the plane and the published text
/// of a code this catalog had bound to another quota or worded in a class form: the IDLE
/// CONNECTION TIMEOUT of a WebSocket API is the quota published under `L-60AC41CD` (in
/// SECONDS, at the default and with the sentence it states for the plane), the size ONE
/// CACHED RESPONSE may reach the quota published under `L-CC2525B6` (at the default and with
/// the sentence it states for it), the DURATION of one WebSocket API connection the quota
/// published under `L-A6CCE716` (under the name and with the sentence it states for the
/// plane) and the documentation size of one ProductRestEndpointPage (`L-45CC0E8B`), the URL
/// length of a REGIONAL API (`L-A7033131`) and the routes of ONE HTTP API (`L-65B5C802`)
/// each with the SENTENCE it states under that code, which replaces the class wording those
/// three rows had carried. The combined header size of one request the cached-response
/// binding displaced is the same plane as `L-E9EEB922`'s, so this catalog publishes no
/// second row for it.
pub(in crate::state) fn apigateway_quotas() -> Vec<QuotaRow> {
    vec![
        // The resources or routes of ONE REST or WebSocket API, which the recorded listing
        // publishes under THIS code, at the limit and with the sentence it states for the
        // plane. The HTTP-API authorizer count this code had carried names no code that
        // listing states, so this catalog publishes no row for it (see the module header).
        quota("Resources/Routes per REST/WebSocket API", 300.0)
            .code("L-01C8A9E0")
            .describe(&maximum_number_phrase(
                "resources/routes that you can include in a REST or WebSocket API",
            )),
        // The ProductRestEndpointPages ONE PortalProduct may carry, which the recorded
        // listing publishes under THIS code, with the sentence it states for the plane and
        // at the limit this catalog publishes for the sibling page plane of the same parent
        // ([`L-154598D1`]), whose own figure this code's is not stated apart from. The
        // account's edge-optimized APIs this code had carried are published under
        // `L-B97207D0`, the code the recorded listing states for that plane.
        quota("ProductRestEndpointPages per PortalProduct", 40.0)
            .code("L-05295E0B")
            .describe(&maximum_number_phrase(
                "ProductRestEndpointPages per PortalProduct",
            )),
        // The ProductPages ONE PortalProduct may carry, which the recorded listing
        // publishes under THIS code, at its published default and with the sentence it
        // states for the plane. The Region's private APIs this code had carried are the
        // plane that listing publishes under `L-A966AB5C` below, so this catalog publishes
        // no second row for them.
        quota("ProductPages per PortalProduct", 40.0)
            .code("L-154598D1")
            .describe(&maximum_number_phrase("ProductPages per PortalProduct")),
        // The account's API-key plane, which the recorded listing publishes under THIS
        // code and as NOT adjustable; its limit is API Gateway's published default for
        // the API keys of an account in a Region.
        quota("API keys", 10_000.0)
            .code("L-1D180A63")
            .fixed()
            .describe(&maximum_number_phrase(
                "API keys that you can create in this account in the current region",
            )),
        // The result an AWS Lambda AUTHORIZER may return, which the recorded listing
        // publishes under THIS code, in kilobytes, at its published default and as NOT
        // adjustable. The Region's WebSocket APIs this code had carried are carried by
        // `L-E8693075` below, a code whose own quota that listing states none for.
        quota("AWS Lambda authorizer result size", 8.0)
            .code("L-20859C74")
            .unit("Kilobytes")
            .fixed()
            .describe("The maximum size of AWS Lambda authorizer result."),
        // The COMBINED header size of one HTTP-API request, which the recorded listing
        // publishes under THIS code, in BYTES, at the limit it states for the plane and as
        // NOT adjustable — the HTTP-API half of the pair whose REST-API half is published
        // under `L-ED2CA6A0` below. Its sentence is the form this service words a combined
        // header size in (`L-E9EEB922`), with this plane's own API type named in it, and the
        // row carries no window: a SIZE is not published over one.
        quota("Maximum Combined Header Size for HTTP APIs", 10_240.0)
            .code("L-20D165D9")
            .unit("Bytes")
            .fixed()
            .describe("Maximum combined size of all header values for HTTP APIs"),
        quota("Resources per API", 300.0)
            .code("L-24E7E662")
            .describe(&maximum_number_phrase(
                "resources that you can create for an API",
            )),
        quota("Stages per API", 10.0)
            .code("L-379E48B0")
            .describe(&maximum_number_phrase(
                "stages that you can create for an API",
            )),
        // The length a stage variable's KEY may reach, which the recorded listing publishes
        // under THIS code, at its published default, as NOT adjustable and with the
        // sentence it states for the plane — the one the value-length plane
        // ([`L-B2CF62DC`]) is published with, around this plane's own half of the pair. The
        // HTTP-API route count this code had carried is published under `L-65B5C802`, the
        // code this binding vacated.
        quota("Stage Variable Key Length", 64.0)
            .code("L-3A613F94")
            .fixed()
            .describe("Length, in characters, of the key in a stage variable"),
        // The DOCUMENTATION one ProductRestEndpointPage may carry, which the recorded
        // listing publishes under THIS code, in BYTES, at the limit, with the adjustability
        // and with the SENTENCE it states for the code — a counted-size phrase of the plane's
        // own. The per-HTTP-API integration count this code had carried names
        // no code that listing states, so this catalog publishes no row for it.
        quota("Maximum Documentation Size per ProductRestEndpointPage", 32_768.0)
            .code("L-45CC0E8B")
            .unit("Bytes")
            .fixed()
            .describe("The maximum documentation size per ProductRestEndpointPage"),
        // The size of ONE request's payload, which the recorded listing publishes under
        // THIS code, in megabytes, as not adjustable and with the sentence it states for
        // the plane — a phrase of the quota's own rather than a counted-plane voice.
        quota("API Payload Size", 10.0)
            .code("L-46624B39")
            .unit("Megabytes")
            .fixed()
            .describe("Maximum payload size for non WebSocket API."),
        quota("Domain name access associations", 100.0)
            .code("L-4D98A8A5")
            .describe(
                "The maximum number of domain name access associations that you can create \
                 in this account in the current region",
            ),
        // The length a method's ARN may reach, which the recorded listing publishes under
        // THIS code, in bytes and as not adjustable. The per-Region API-key count this
        // code had carried is the plane that listing publishes under `L-1D180A63` above,
        // so this catalog publishes no second row for it.
        quota("Method ARN Length", 1600.0)
            .code("L-5244589D")
            .unit("Bytes")
            .fixed()
            .describe("ARN length of a method with authorization"),
        // The V2 VPC LINKS of an account, which the recorded listing publishes under THIS
        // code, by the NAME and with the sentence it states for the plane and at the limit
        // this plane has been published at. The documentation versions this code had carried
        // are published under `L-8C2F9A1D`, the code the sourced burst-rate binding below
        // vacated.
        quota("VPC links(V2)", 10.0)
            .code("L-608BDCD4")
            .describe(&maximum_number_phrase(
                "V2 VPC links that you can create in this account in the current Region",
            )),
        // The IDLE CONNECTION TIMEOUT of a WebSocket API, which the recorded listing
        // publishes under THIS code: how long a connection may sit idle before the API
        // closes it, counted in the SECONDS that listing states the plane in, at the default
        // and with the sentence it states for it, and as NOT adjustable — the adjustability
        // this code is published with. The usage plans of an account this code had carried
        // name no code that listing states, so this catalog publishes no row for them (see
        // the module header).
        quota("WebSocket Idle Connection Timeout", 600.0)
            .code("L-60AC41CD")
            .unit("Seconds")
            .fixed()
            .describe("WebSocket API idle connection timeout."),
        // The routes ONE HTTP API may carry, which the recorded listing publishes under
        // THIS code at the limit it states for it — the plane the sourced
        // stage-variable-key binding above displaced onto the code it vacated — at the
        // adjustability that listing states for this code, and with the SENTENCE it states
        // under the code — the counted-plane form around the routes an HTTP API may INCLUDE.
        quota("Routes per HTTP API", 300.0)
            .code("L-65B5C802")
            .describe(&maximum_number_phrase(
                "routes that you can include in an HTTP API",
            )),
        // The subnets a VERSION 2 VPC link may reach, which the recorded listing publishes
        // under THIS code at its published default. The per-Region custom-domain-name count
        // this code had carried names no code that listing states, so this catalog
        // publishes no row for it (see the module header).
        quota("Subnets per VPC link(V2)", 10.0)
            .code("L-668C9B28")
            .describe(&maximum_number_phrase(
                "subnets per V2 VPC link in this account in the current Region",
            )),
        // The ROUTING RULES one DOMAIN NAME may carry, which the recorded listing publishes
        // under THIS code, at the limit and with the sentence it states for the plane. The
        // base path mappings of a domain name this code had carried name no code that
        // listing states, so this catalog publishes no row for them (see the module header).
        quota("RoutingRules Per Domain Name", 50.0)
            .code("L-68B79FF0")
            .describe(&maximum_number_phrase(
                "RoutingRules per DomainName that you can create in this account in the \
                 current region",
            )),
        // The developer-portal planes, published as NOT adjustable: the products of an
        // account's portals, and the custom domain names ONE portal may carry.
        quota("PortalProducts per account", 500.0)
            .code("L-7D4D47CD")
            .fixed()
            .describe(&maximum_number_phrase("PortalProducts per account")),
        // The account's client certificates, which the recorded listing publishes under
        // THIS code at its published default and with the sentence it states for the plane.
        quota("Client certificates", 60.0)
            .code("L-824C9E42")
            .describe(&maximum_number_phrase(
                "certificates that you can associate with this account in the current \
                 region",
            )),
        // The PortalProducts ONE developer portal may carry, which the recorded listing
        // publishes under THIS code, at the limit and with the sentence it states for the
        // plane and at the adjustability that listing states for the code. The models of an
        // API this code had carried name no code that listing states, so this catalog
        // publishes no row for them (see the module header).
        quota("PortalProducts per Portal", 200.0)
            .code("L-85120D8E")
            .fixed()
            .describe(&maximum_number_phrase("PortalProducts per Portal")),
        // The account's REQUEST RATE, which the recorded listing publishes under THIS code,
        // at its published default and with the sentence it states for the plane. The
        // per-API request validators this code had carried name no code that listing
        // states, so this catalog publishes no row for them (see the module header).
        quota("Throttle rate", 10_000.0)
            .code("L-8A5B8E43")
            .describe(&maximum_number_phrase(
                "requests per second that your APIs can receive in this account in the \
                 current region",
            )),
        // The size a RESOURCE POLICY may reach, which the recorded listing publishes under
        // THIS code, at the bytes its name states and with the sentence it states for the
        // plane. The account-level request rate this code had carried is the plane that
        // listing publishes under `L-8A5B8E43` above, so this catalog publishes no second
        // row for it.
        quota("Maximum resource policy size in bytes", 8192.0)
            .code("L-8B81B02C")
            .describe(
                "The maximum resource policy size in bytes you can have in this account in \
                 the current region.",
            ),
        // The documentation versions of ONE API, the plane the sourced V2-VPC-link binding
        // displaced, under the code the sourced account burst-rate binding (`L-CDF5615A`
        // below) vacated: the V2 VPC links are the plane the recorded listing publishes
        // under `L-608BDCD4` above. It is not a claim that AWS publishes the
        // documentation-version plane under this code — see the module header — so the row
        // carries no sentence either.
        quota("Documentation versions per API", 200.0).code("L-8C2F9A1D"),
        // The mapping-template ITERATION plane, which the recorded listing publishes under
        // THIS code, at the limit and with the sentence it states for the plane — a phrase
        // of the quota's own, naming the loop construct the iterations are counted in — and
        // at the adjustability this code is published with. The account's edge-optimized
        // APIs this code had carried are published under `L-B97207D0`, the code the recorded
        // listing states for that plane.
        quota("Maximum Iterations In Mapping Template", 1000.0)
            .code("L-8E6A5A87")
            .fixed()
            .describe(
                "Maximum number of iterations in a #foreach ... #end loop in mapping \
                 templates",
            ),
        // The authorizers ONE developer portal may carry, which the recorded listing
        // publishes under THIS code: a count, at the portal planes' adjustability. The
        // resource-policy size this code had carried is left with no code of its own, so
        // this catalog publishes no row for it (see the module header).
        quota("Maximum Authorizers per Portal", 1.0)
            .code("L-8F8AAAFE")
            .fixed()
            .describe(&maximum_number_phrase("authorizer per portal")),
        quota("Stage variables per stage", 100.0)
            .code("L-95BA6EA5")
            .fixed()
            .describe("Stage variables per stage"),
        // The usage plans ONE API KEY may be attached to, which the recorded listing
        // publishes under THIS code, at its published default, as adjustable and with the
        // sentence it states for the plane.
        quota("Usage plans per API key", 10.0)
            .code("L-985EB478")
            .describe(&maximum_number_phrase(
                "usage plans that you can associate with an API key",
            )),
        quota("Mapping template size", 300.0)
            .code("L-9C147DE4")
            .unit("Kilobytes")
            .fixed()
            .describe("The maximum size of a mapping template"),
        quota("WebSocket new connections rate", 500.0)
            .code("L-9ED1E49A")
            .period(1, "SECOND")
            .describe(
                "New connections per second per account (across all WebSocket APIs) per \
                 region",
            ),
        quota("WebSocket messages per second", 500.0)
            .code("L-A4C7274F")
            .period(1, "SECOND"),
        // The longest ONE WebSocket API connection may last, which the recorded listing
        // publishes under THIS code, under the name and with the sentence it states for the
        // plane, in the seconds this catalog has published it in and as NOT adjustable.
        quota("Connection duration for WebSocket API", 7200.0)
            .code("L-A6CCE716")
            .unit("Seconds")
            .fixed()
            .describe("Maximum duration for WebSocket API connection."),
        // The URL length of a REGIONAL API, which the recorded listing publishes under THIS
        // code: a length counted in the `None` that listing publishes it in rather than in a
        // unit of its own, at the limit, with the adjustability and with the SENTENCE it
        // states for the code — which counts the URL's characters. The WebSocket idle
        // connection timeout this code had carried is the plane that listing publishes under
        // `L-60AC41CD` above, so this catalog publishes no second row for it.
        quota("Regional API URL Length", 10_240.0)
            .code("L-A7033131")
            .fixed()
            .describe("Length, in characters, of the URL for a regional API"),
        // The CUSTOM DOMAIN NAMES of an account, which the recorded listing publishes under
        // THIS code: a count, at its published default, at the adjustability that listing
        // states for the code and with the sentence it states for the plane. The WebSocket
        // frame size this code had carried names no code
        // that listing states, so this catalog publishes no row for it (see the module
        // header).
        quota("Custom Domain Names", 120.0)
            .code("L-A93447B8")
            .describe(&maximum_number_phrase(
                "Custom domain names that you can create in this account in the current \
                 region",
            )),
        // The PRIVATE APIs of a Region, which the recorded listing publishes under THIS
        // code, at its published default, as NOT adjustable and with the sentence it states
        // for the plane. The per-API tag plane this code had carried names no code that
        // listing states, so this catalog publishes no row for it (see the module header).
        quota("Private APIs", 600.0)
            .code("L-A966AB5C")
            .fixed()
            .describe(&maximum_number_phrase(
                "private APIs that you can create in this account in the current region",
            )),
        quota("Routes per WebSocket API", 300.0)
            .code("L-A9DBC573")
            .describe(&maximum_number_phrase(
                "routes that you can create for a WebSocket API",
            )),
        // The Regional APIs of a Region, which the recorded listing publishes under THIS
        // code, at its published default and as NOT adjustable.
        quota("Regional APIs", 600.0)
            .code("L-AA0FF27B")
            .fixed()
            .describe(&maximum_number_phrase(
                "regional APIs that you can create in this account in the current region",
            )),
        quota("Stage Variable Value Length", 512.0)
            .code("L-B2CF62DC")
            .fixed()
            .describe("Length, in characters, of the value in a stage variable"),
        quota("Maximum Custom Domain Names per Portal", 1.0)
            .code("L-B4D69DB7")
            .fixed()
            .describe(&maximum_number_phrase(
                "custom domain names per portal",
            )),
        // The account's EDGE-OPTIMIZED APIs, which the recorded listing publishes under THIS
        // code: a count, at the default it states for the plane and at the adjustability this
        // code is published with, with the counted-plane sentence this service words a
        // per-Region API-type plane in — the form its sourced Regional and private API rows
        // (`L-AA0FF27B`, `L-A966AB5C`) are published in. The tags of one API STAGE this code
        // had carried are published under `L-E8693075`, the code this binding vacated.
        quota("Edge-optimized APIs", 120.0)
            .code("L-B97207D0")
            .fixed()
            .describe(&maximum_number_phrase(
                "edge-optimized APIs that you can create in this account in the current \
                 region",
            )),
        // The size ONE ProductPage's body may reach, which the recorded listing publishes
        // under THIS code: in BYTES, at the default it states for the plane, as not
        // adjustable and with the sentence it states for it. The request-payload size this
        // code had carried is the plane that listing publishes under `L-46624B39` above, so
        // this catalog publishes no second row for it.
        quota("Maximum Size per ProductPage body", 32_768.0)
            .code("L-CAEF46D2")
            .unit("Bytes")
            .fixed()
            .describe("The maximum size per ProductPage body"),
        // The size ONE CACHED RESPONSE may reach, which the recorded listing publishes under
        // THIS code: in the bytes this code's row is published in, at the default and with
        // the sentence it states for the plane, and as NOT adjustable. The combined header
        // size of one request this code had carried is the plane that listing publishes under
        // `L-E9EEB922` below, so this catalog publishes no second row for it.
        quota("Maximum Cached Response Size", 1_048_576.0)
            .code("L-CC2525B6")
            .unit("Bytes")
            .fixed()
            .describe("Maximum size of cached response in bytes"),
        // The account's request rate in BURST capacity, which the recorded listing publishes
        // under THIS code: the burst half of the per-second request rate (`L-8A5B8E43`
        // above), at the default and with the sentence it states for the plane, and at the
        // adjustability that listing states for the code. The HTTP-API VPC links this code
        // had carried are published under `L-608BDCD4`, the code this binding vacated.
        quota("Throttle burst rate", 5000.0)
            .code("L-CDF5615A")
            .fixed()
            .describe(&maximum_number_phrase(
                "additional requests per second (RPS) that you can send in one burst in \
                 this account in the current region",
            )),
        quota("Gateway responses per API", 20.0)
            .code("L-E11F7D5D")
            .fixed()
            .describe(&maximum_number_phrase(
                "gateway responses that you can create for an API",
            )),
        // The new WebSocket connections an account may open in BURST capacity, which the
        // recorded listing publishes under THIS code: the burst half of the per-second
        // connection rate above, at the default and with the sentence it states for the
        // plane, over no window of its own and as NOT adjustable. The per-API documentation
        // versions this code had carried are published under `L-608BDCD4`, the code this
        // binding vacated.
        quota("WebSocket new connections burst rate", 500.0)
            .code("L-E1465507")
            .fixed()
            .describe(
                "New connections in burst capacity per account (across all WebSocket APIs) \
                 per region",
            ),
        // The longest an integration may take to answer, which the recorded listing
        // publishes under THIS code, in milliseconds and with the sentence it states for
        // the plane, which names the API types the limit may be raised for.
        quota("Maximum integration timeout in milliseconds", 29_000.0)
            .code("L-E5AE38E3")
            .unit("Milliseconds")
            .describe(
                "The maximum integration timeout (in milliseconds) allowed for your \
                 account in the current region. This limit can only be increased for \
                 Regional and private APIs.",
            ),
        // The WebSocket APIs of a Region, a plane this catalog had left with no code of its
        // own, under the code the sourced edge-optimized-API binding above vacated and at the
        // adjustability the recorded listing states this code is published with: the tags of
        // one API stage that binding displaced are the plane that listing publishes under
        // `L-FB4F0270`, so this catalog publishes no second row for them. It is not a claim
        // that AWS publishes the WebSocket-API plane under this code — see the module header
        // — so it is replaced the moment the quota this code publishes can be sourced; its
        // limit is the one this service publishes for the other API types of a Region
        // (`L-AA0FF27B`, `L-A966AB5C`) and its sentence is that class's counted form.
        quota("WebSocket APIs per account per Region", 600.0)
            .code("L-E8693075")
            .describe(&maximum_number_phrase(
                "WebSocket APIs that you can create in this account in the current region",
            )),
        // The COMBINED size of one request's header values, which the recorded listing
        // publishes under THIS code, in BYTES, at the limit, with the adjustability and with
        // the sentence it states for the plane. The account's API-management request rate
        // this code had carried names no code that listing states, so this catalog publishes
        // no row for it (see the module header), and the row carries no window either: a
        // SIZE is not published over one.
        quota("Maximum Combined Header Size", 10_240.0)
            .code("L-E9EEB922")
            .unit("Bytes")
            .fixed()
            .describe("Maximum combined size of all header values"),
        // The COMBINED header size of one REST-API request, which the recorded listing
        // publishes under THIS code, in BYTES, at the limit it states for the plane and as
        // NOT adjustable: the REST-API half of the pair whose HTTP-API half is published
        // under `L-20D165D9` above, worded in the same form with this plane's own API type
        // named in it.
        quota("Maximum Combined Header Size for REST APIs", 20_480.0)
            .code("L-ED2CA6A0")
            .unit("Bytes")
            .fixed()
            .describe("Maximum combined size of all header values for REST APIs"),
        quota("Maximum Logo Size", 200.0)
            .code("L-F8A34CAF")
            .unit("Kilobytes")
            .fixed()
            .describe("The maximum size of a logo"),
        // The developer PORTALS of an account, which the recorded listing publishes under
        // THIS code at its published default. The per-API integration count this code had
        // carried names no code that listing states, so this catalog publishes no row for
        // it.
        quota("Portals per account", 15.0)
            .code("L-F8BD84D3")
            .describe(&maximum_number_phrase("Portals per account")),
        // The TAGS one stage may carry, which the recorded listing publishes under THIS
        // code, at the limit, with the adjustability and with the sentence it states for the
        // plane. The WebSocket-API authorizer count this code had carried names no code that
        // listing states, so this catalog publishes no row for it.
        quota("Tags Per Stage", 50.0)
            .code("L-FB4F0270")
            .fixed()
            .describe("Maximum tags per stage."),
        // The payload size of ONE WebSocket message, which the recorded listing publishes
        // under THIS code, in kilobytes and as not adjustable.
        quota("WebSocket message payload size", 128.0)
            .code("L-FD0EB744")
            .unit("Kilobytes")
            .fixed()
            .describe("Maximum WebSocket message payload size."),
    ]
}
