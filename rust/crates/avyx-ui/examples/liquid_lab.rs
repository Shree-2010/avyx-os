//! The picture lab of AVYX Liquid: draws the controls (slider at rest and in motion, switch, progress bar, ripples, colours)
//! offscreen, without a display, into PNG files. `cargo run -p avyx-ui --example liquid_lab -- <folder>`
fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("cannot create {out}: {e}");
        std::process::exit(1);
    }
    let sheets: [(bool, i32); 4] = [(true, 211), (false, 211), (true, 160), (false, 300)];
    let mut failed = false;
    for (light, hue) in sheets {
        let name = format!("{out}/liquid-{}-{hue}.png", if light { "light" } else { "dark" });
        match avyx_ui::liquid::lab_sheet(&name, light, hue, 0.6) {
            Ok(()) => println!("wrote {name}"),
            Err(e) => {
                eprintln!("{name}: {e}");
                failed = true;
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
