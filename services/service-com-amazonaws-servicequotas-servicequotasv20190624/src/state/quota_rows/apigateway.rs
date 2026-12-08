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
/// That listing states, for nine further codes whose quota it names no plane for, the
/// ADJUSTABILITY the code is published with: `L-E8693075` is published as ADJUSTABLE, and
/// `L-3A613F94`, `L-45CC0E8B`, `L-60AC41CD`, `L-85120D8E`, `L-CDF5615A`, `L-E1465507`,
/// `L-E9EEB922` and `L-FB4F0270` as NOT adjustable. Each of those rows below carries that
/// member for its OWN code: adjustability is a member of the row the code publishes, so the
/// code's sourced member holds whichever plane the row carries, and the row is replaced the
/// moment that plane can be sourced.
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
/// header states: `L-01C8A9E0`, the code the Regional-API plane below vacated, carries the
/// HTTP-API authorizer count. The codes the sourced bindings above vacated carry the planes
/// those bindings displaced, at their own code's adjustability: `L-608BDCD4` the
/// documentation versions of ONE API — the code the
/// account's client-certificate plane left when the recorded listing bound that plane to
/// `L-824C9E42` — and `L-8E6A5A87` the account's edge-optimized APIs, the plane the sourced
/// integration-timeout binding (`L-E5AE38E3`) displaced. The planes left with no code of
/// their own
/// — the per-API request validators and tag planes the sourced bindings above displaced,
/// the Region's private-API count the `L-A966AB5C` binding shows is the same plane as its
/// own, the per-API integration count, the WebSocket frame size and the Region's WebSocket
/// API count the two bindings above displaced, the per-Region API-key count the
/// recorded listing shows is the same plane as `L-1D180A63`'s, the request-payload size the
/// ProductPage-body binding displaced (the same plane as `L-46624B39`'s), the per-Region
/// client-certificate count (the same plane as `L-824C9E42`'s) and the stage-variable NAME
/// length the sourced KEY-length binding shows is the same plane as its own — are published
/// under no row,
/// since minting a code for them would assert an identity AWS never assigned.
pub(in crate::state) fn apigateway_quotas() -> Vec<QuotaRow> {
    vec![
        // The quota this code publishes is one nothing available here names, so the row
        // carries the plane it has carried: the HTTP-API authorizer count, which the
        // sourced Regional-API binding below displaced. It is not a claim that AWS
        // publishes that plane under this code — see the module header — and it is
        // replaced the moment that quota can be sourced.
        quota("Authorizers per HTTP API", 10.0).code("L-01C8A9E0"),
        // The ProductRestEndpointPages ONE PortalProduct may carry, which the recorded
        // listing publishes under THIS code, with the sentence it states for the plane and
        // at the limit this catalog publishes for the sibling page plane of the same parent
        // ([`L-154598D1`]), whose own figure this code's is not stated apart from. The
        // account's edge-optimized APIs this code had carried name no code that listing
        // states, so this catalog publishes no row for them (see the module header).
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
        // adjustable. The Region's WebSocket APIs this code had carried name no code that
        // listing states, so this catalog publishes no row for them (see the module
        // header).
        quota("AWS Lambda authorizer result size", 8.0)
            .code("L-20859C74")
            .unit("Kilobytes")
            .fixed()
            .describe("The maximum size of AWS Lambda authorizer result."),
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
        quota("Integrations per HTTP API", 300.0)
            .code("L-45CC0E8B")
            .fixed()
            .describe(&maximum_number_phrase(
                "integrations that you can create for an HTTP API",
            )),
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
        // The documentation versions of ONE API, the plane the sourced ProductPage-body
        // binding below displaced, under the code the account's client certificates
        // vacated: that plane is the one the recorded listing publishes under `L-824C9E42`,
        // so this catalog publishes no second row for it. It is not a claim that AWS
        // publishes the documentation-version plane under this code — see the module header
        // — so the row carries no sentence either.
        quota("Documentation versions per API", 200.0).code("L-608BDCD4"),
        quota("Usage plans per account per Region", 300.0)
            .code("L-60AC41CD")
            .fixed()
            .describe(&maximum_number_phrase(
                "usage plans that you can create in this account in the current region",
            )),
        // The routes ONE HTTP API may carry, which the recorded listing publishes under
        // THIS code at the limit it states for it — the plane the sourced
        // stage-variable-key binding above displaced onto the code it vacated — at the
        // adjustability that listing states for this code, and with the counted-plane
        // sentence this service words for a per-HTTP-API plane.
        quota("Routes per HTTP API", 300.0)
            .code("L-65B5C802")
            .describe(&maximum_number_phrase(
                "routes that you can create for an HTTP API",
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
        quota("Base path mappings per domain name", 200.0)
            .code("L-68B79FF0")
            .describe(&maximum_number_phrase(
                "base path mappings that you can create for a domain name",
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
        quota("Models per API", 300.0)
            .code("L-85120D8E")
            .fixed()
            .describe(&maximum_number_phrase(
                "models that you can create for an API",
            )),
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
        // The account's request rate in BURST capacity: the burst half of the rate plane
        // above, described in the voice this service publishes a burst in — the rate
        // plane's own sentence with the window it caps replaced by the burst capacity it
        // allows, which is how the recorded listing words the WebSocket burst beside its
        // per-second rate.
        quota("Throttle burst rate", 5000.0)
            .code("L-8C2F9A1D")
            .fixed()
            .describe(&maximum_number_phrase(
                "requests in burst capacity that your APIs can receive in this account in \
                 the current region",
            )),
        // The account's EDGE-OPTIMIZED APIs, the plane the sourced integration-timeout
        // binding (`L-E5AE38E3` below) displaced, under the code the sourced
        // ProductRestEndpointPages binding vacated, at the adjustability this code is
        // published with. The integration timeout this code had carried is the plane that
        // listing publishes under `L-E5AE38E3`, so this catalog publishes no second row for
        // it. It is not a claim that AWS publishes the edge-optimized plane under this code
        // — see the module header — so the row carries no sentence either.
        quota("Edge-optimized APIs per account", 120.0)
            .code("L-8E6A5A87")
            .fixed(),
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
        quota("WebSocket connection duration", 7200.0)
            .code("L-A6CCE716")
            .unit("Seconds")
            .fixed(),
        quota("WebSocket idle connection timeout", 600.0)
            .code("L-A7033131")
            .unit("Seconds")
            .fixed(),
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
        quota("Tags per API stage", 50.0)
            .code("L-B97207D0")
            .fixed()
            .describe(&maximum_number_phrase(
                "tags that you can associate with an API stage",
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
        quota("Total combined size of all header values", 10_240.0)
            .code("L-CC2525B6")
            .unit("Bytes")
            .fixed()
            .describe("The maximum size of all header values combined"),
        quota("VPC links per account per Region for HTTP APIs", 10.0)
            .code("L-CDF5615A")
            .fixed()
            .describe(&maximum_number_phrase(
                "VPC links that you can create for HTTP APIs in this account in the \
                 current region",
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
        quota("Iterations in a mapping template loop", 1000.0)
            .code("L-E8693075")
            .describe(&maximum_number_phrase("iterations in a mapping template loop")),
        quota("Rate of API management requests", 10.0)
            .code("L-E9EEB922")
            .period(1, "SECOND")
            .fixed(),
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
        quota("Authorizers per WebSocket API", 10.0)
            .code("L-FB4F0270")
            .fixed()
            .describe(&maximum_number_phrase(
                "authorizers that you can create for a WebSocket API",
            )),
        // The payload size of ONE WebSocket message, which the recorded listing publishes
        // under THIS code, in kilobytes and as not adjustable.
        quota("WebSocket message payload size", 128.0)
            .code("L-FD0EB744")
            .unit("Kilobytes")
            .fixed()
            .describe("Maximum WebSocket message payload size."),
    ]
}
