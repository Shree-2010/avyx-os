//! AVYX Store: installs and removes a curated list of Debian applications with the system package manager.
fn main() -> gtk::glib::ExitCode {
    avyx_apps::store::main()
}
