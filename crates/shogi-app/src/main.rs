fn main() {
    #[cfg(not(target_os = "android"))]
    shogi_app::run_app();
}
