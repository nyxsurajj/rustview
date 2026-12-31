#![windows_subsystem = "windows"]

fn main() {
    rustview::ui::run(std::env::args_os().nth(1).map(Into::into));
}
