// SPDX-License-Identifier: CC0-1.0

/// This service's own Smithy model: the file this crate is generated from, and the one
/// `service` reads its `@sensitive` members out of.
const MODEL: &str =
    "smithy-model/com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice.json";

fn main() {
    emulator_core_build_support::generate(
        "com_amazonaws_bedrockagentruntime_amazonbedrockagentruntimeservice",
        MODEL,
        "src",
    );
    // The copy the crate embeds carries the model's WIRE FACTS: the entries that are prose
    // for a human reader of the API, and the ones that are test material for a code
    // generator, have no reader here, and embedding them would put megabytes of text no
    // served request consults into every binary this crate is linked into. The copy is
    // carried compressed, and inflated on the first read.
    smithy_model_embed::embed_wire_facts_compressed(std::path::Path::new(MODEL));
}
