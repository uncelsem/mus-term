fn main() {
    // Куда тесты кладут снимки экрана.
    let out = std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| "target".into());
    println!("cargo:rustc-env=CARGO_TARGET_DIR_SHOTS={}/screens", out);
}
