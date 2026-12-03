//! Print a measured milestone on the CI serial port (only inside the CI virtual machine).
use std::io::Write;

fn main() {
    if !std::path::Path::new("/run/avyx-ci").exists() {
        return;
    }
    let msg = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open("/dev/ttyS1") {
        let _ = writeln!(f, "AVYX_MARK {msg}");
    }
}
