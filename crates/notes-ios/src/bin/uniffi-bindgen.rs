//! Writes the Swift side of `notes_ios` (`apple/generate_bindings.bash` runs it).
fn main() {
    uniffi::uniffi_bindgen_main();
}
