fn main() {
    if std::env::var_os("CARGO_FEATURE_EMBEDDED_DB").is_some() {
        println!("cargo:rerun-if-changed=../../data/chips.toml");
        println!("cargo:rerun-if-changed=../../data/chipgenie.toml");
    }
}
