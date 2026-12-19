#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(drawer::run(std::env::args().collect()));
}
