// SPDX-License-Identifier: CC0-1.0

fn main() {
    // The overlay model beside the snapshot (`smithy-model/LOCAL-ADDITIONS.md`) is
    // read by `#[smithy_macros::smithy(model = …)]` at compile time, and a proc macro
    // declares no input files of its own, so it is watched here: an edit to the
    // overlay rebuilds this crate exactly as an edit to the snapshot does.
    println!("cargo::rerun-if-changed=smithy-model/local-additions.json");
    emulator_core_build_support::generate("com_amazonaws_networkmonitor_networkmonitor", "smithy-model/com-amazonaws-networkmonitor-networkmonitor.json", "src");
}
