Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: e85739eb88a31d5b7deee444b02111c17bda8164

# The 2009-04-15 claim gate reads Version RAW while the serve gate beside it reads it the crate's normalising way, so a request stating this API's version padded with blanks is not claimed by it

_Filed: 2027-01-01T18:15:39Z_
_Operation: GetExport | Class: validation_

> _Note: this issue was identified against the code base at commit `e85739eb88a31d5b7deee444b02111c17bda8164`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate serves the Amazon SimpleDB 2009-04-15 query API beside the three modelled export operations, and `addresses_query_api` is the gate that decides whether a request naming NO service (the conforming Signature-Version-2 client on loopback, per the module header) is this API's. Its own doc states the rule as "such a request is this API's only when it states this API POSITIVELY: its own `Version`, or an `Action` this API publishes". The gate reads that `Version` with `QueryParameters::value` — the RAW decoded field — while (a) the serve gate in the same file reads the same field with `QueryParameters::stated` (trimmed, empty = not stated), (b) the sibling reader one function below, `named_action`, reads `Action` with `stated`, and (c) `QueryParameters::stated`'s own doc names the API version as one of the parameters that reading is FOR.

Consequence inside this crate's own rules: a request to the root path that names no service and carries `Version= 2009-04-15 ` (blank-padded, e.g. a version picked out of a config value with a trailing newline) DOES state this API's version by the reading the serve path and the test suite use — `answer()` accepts the padded value as this API's version, and tests/all/empty_parameter_fields_state_nothing.rs pins that row as SERVED — but `addresses_query_api` compares the raw ` 2009-04-15 ` against `API_VERSION`, finds no match, and falls through to the action branch. If the request's `Action` is also one this API does not publish (a misspelling) or is absent, the gate answers false and the request is not claimed by this API at all, so it is never answered in this API's own error document — whereas the very same request with the unpadded version is claimed and answered `InvalidAction` / `MissingAction` in that document, which the file states is what such a request is owed ("an action neither of them has is this API's own `InvalidAction` to state, and an action it names NONE of is this API's own `MissingAction`"). An empty `Version=` behaves the same way: stated-as-nothing by the serve gate, compared as a value by the claim gate.

This is the remainder of a partially applied normalisation: the serve gate now reads the version through `stated`, the claim gate still reads it through `value`, so one field is read two ways inside one module. (Filed against GetExport because the (StartDomainExport, validation) pair already carries the earlier finding about the SERVE-path version gate, which is a different function; nothing about this one is a re-file of that one's evidence.)

## Evidence

The claim gate reads the version RAW — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:158-170:

    pub fn addresses_query_api(req: &RtRequest) -> bool {
        if !addresses_the_root_path(req) {
            return false;
        }
        if !::service_common::query_wire_form::names_no_service(req) {
            return true;
        }
        let parameters = QueryParameters::of(req);
        if parameters.value(VERSION_PARAMETER) == Some(API_VERSION) {
            return true;
        }
        named_action(&parameters).is_some_and(|action| published_action(action).is_some())
    }

The rule that gate states for itself, sdb_query_api.rs:152-156:

    /// [`crate::service::EmulatedService::can_handle`]), and that form is shared by every AWS
    /// Query API, so such a request is this API's only when it states this API POSITIVELY: its
    /// own `Version`, or an `Action` this API publishes ([`published_action`]).

The SAME field, read the normalising way by the serve gate in the same file, sdb_query_api.rs:284-288:

        if let Some(version) = parameters.stated(VERSION_PARAMETER) {
            if version != API_VERSION {
                return Err(envelope::no_such_version(version));
            }
        }

and the sibling reader immediately below the claim gate, sdb_query_api.rs:189-191:

    fn named_action(parameters: &QueryParameters) -> Option<&str> {
        parameters.stated(ACTION_PARAMETER)
    }

The reading rule this crate states for exactly this parameter — src/service/sdb_query_api/parameters.rs:76-90:

    /// What the request STATED under `name`, trimmed, or `None` when it stated nothing —
    /// because it carried no such parameter, or carried it with no characters
    /// ([`states_nothing`]).
    ///
    /// This is the reading for every parameter whose PRESENCE a decision is taken on: the
    /// action a request calls, the API version it names, the credential it presents, the
    /// page it asks for.
    pub fn stated(&self, name: &str) -> Option<&str> {
        self.value(name)
            .map(str::trim)
            .filter(|value| !states_nothing(value))
    }

and why that is supposed to be the ONE reading, parameters.rs:168-171:

    /// request stated nothing under, and is read exactly as one the request did not carry. The
    /// one statement of that rule for this wire: every reader that asks whether the request
    /// stated a parameter asks it here, so no two of them can disagree about what a request
    /// carrying an empty field presented.

That `value` really hands back the padded text, parameters.rs:69-74:

    pub fn value(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_str())

Test coverage: the SERVE reading of a padded version is pinned — tests/all/empty_parameter_fields_state_nothing.rs:544-548 carries the row

        (
            "the version this API publishes, padded with blanks",
            " 2009-04-15 ",
            None,
        ),

whose `None` means "served with HTTP 200" (same file, :576-583). Nothing pins the CLAIM reading: `rg 'addresses_query_api|names_no_service' services/service-com-amazonaws-simpledbv2-simpledbv2/tests` finds no match, and `" 2009-04-15 "` appears only at empty_parameter_fields_state_nothing.rs:546, so the claim gate's raw comparison fails no test today.

## Steps to Reproduce

1. Stand up the emulator and address the sdb endpoint's root path the way a conforming Signature Version 2 client does: a request that names no service in any routing tier (loopback host, no SigV4 Authorization header), so `query_wire_form::names_no_service(req)` is true and the claim falls through to the Version/Action branches of `addresses_query_api` (src/service/sdb_query_api.rs:158-170).
2. POST the form body `Action=ListDomain&Version=%202009-04-15%20&DomainName=a-domain` — the version this API publishes, padded with blanks, and an `Action` this API does not publish (a misspelling of `ListDomains`).
3. Expected per this crate's own rules: the request states this API positively by its `Version` (sdb_query_api.rs:152-156), because a padded version is read as the version this API publishes everywhere else on this wire (parameters.rs:76-90, and the serve gate at sdb_query_api.rs:284), so the request is claimed and answered in this API's own error document with 400 `<Code>InvalidAction</Code>` / `The action ListDomain is not valid for this web service.` (envelope.rs:109-115).
4. Actual: `parameters.value(VERSION_PARAMETER)` is `Some(" 2009-04-15 ")`, which is not `Some("2009-04-15")`, and `published_action("ListDomain")` is `None`, so `addresses_query_api` answers false — this API does not claim the request and `override_operation` names no operation for it, so the answer is not this API's error document at all.
5. Contrast: send the identical body with `Version=2009-04-15` unpadded. The claim gate matches on the raw comparison, the request is claimed, and the 400 `InvalidAction` document is answered — the only difference between the two requests is whitespace this wire trims everywhere else.
6. Same divergence with `Action=&Version=%202009-04-15%20` (no action stated): unpadded gives this API's 400 `MissingAction` (envelope.rs:99-105), padded gives no answer of this API's at all.
