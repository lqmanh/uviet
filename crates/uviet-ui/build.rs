fn main() {
    let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    rune_i18n::codegen::generate(&dir, &out_dir).expect("generating the i18n catalog");
}
