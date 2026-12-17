#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(clipmark::run(std::env::args().collect()));
}
