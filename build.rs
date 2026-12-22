fn main() {
    println!("cargo:rerun-if-changed=src/freedoom_log.c");
    cc::Build::new().file("src/freedoom_log.c").compile("audrune_retro_log");
}
