use gtk::glib;

fn main() -> glib::ExitCode {
    // `avyx-settings --fetch-icon-pack FOLDER` (tests only): downloads the optional icon pack into FOLDER, without a window
    let a: Vec<String> = std::env::args().collect();
    if a.len() == 3 && a[1] == "--fetch-icon-pack" && avyx_core::config::is_test() {
        return match avyx_apps::settings::icon_pack::install_mactahoe(std::path::Path::new(&a[2])) {
            Ok(()) => {
                println!("ICONPACK OK");
                glib::ExitCode::SUCCESS
            }
            Err(e) => {
                println!("ICONPACK FAIL {e}");
                glib::ExitCode::FAILURE
            }
        };
    }
    // `avyx-settings --print-icon-theme` (tests only): prints the icon pack that this account uses
    if a.len() == 2 && a[1] == "--print-icon-theme" && avyx_core::config::is_test() {
        println!("{}", avyx_ui::theme::current_icon_theme());
        return glib::ExitCode::SUCCESS;
    }
    avyx_apps::settings::main()
}
