// Migrations are embedded into the binary at compile time, so rebuild
// whenever one is added or edited.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
