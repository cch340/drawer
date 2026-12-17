#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(cropmark::run(std::env::args().collect()));
}
