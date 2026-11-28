//! Track changes to compile-time configuration.
fn main() {
    println!("cargo:rerun-if-env-changed=ZCL_DISABLE_DEFAULT_RESPONSE");
}
