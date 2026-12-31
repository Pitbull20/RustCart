fn main() {
    // Without this, a new migration would not make it into an already built binary.
    println!("cargo:rerun-if-changed=migrations");
}
