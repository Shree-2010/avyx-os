//! avyx-secret: keeps API keys, tokens and passwords of the user's own programs in the login keyring (the Secret Service, GNOME Keyring),
//! so they are not in files, not in the shell history and not on command lines.
//!
//!   avyx-secret set NAME            ask for the value (typed without echo, or read from standard input) and store it
//!   avyx-secret get NAME [--show]   print the value (refused on a terminal unless --show, so it is not left on the screen by accident)
//!   avyx-secret list                names only, never values
//!   avyx-secret delete NAME
//!   avyx-secret run NAME[=ENVVAR]... -- COMMAND [ARGS]
//!                                   start COMMAND with the secrets in ITS environment only (ENVVAR defaults to NAME in capitals)
//!   avyx-secret check               exit 0 when the keyring answers
//!
//! The keyring is encrypted with the login password, and it is only as safe as the computer: a program that runs as the same user can ask
//! for the same secrets once the keyring is unlocked. It stops accidents (a key in a script, in a repository, in the history, in a backup of
//! the home folder), not malware that runs as you. The tool talks to the keyring through `secret-tool` (package libsecret-tools).
use std::io::{IsTerminal, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

const SERVICE: &str = "avyx-secret";

fn usage() -> ! {
    eprintln!(
        "avyx-secret: keep API keys and passwords in the login keyring\n\n  avyx-secret set NAME\n  avyx-secret get NAME [--show]\n  avyx-secret list\n  avyx-secret delete NAME\n  avyx-secret run NAME[=ENVVAR]... -- COMMAND [ARGS]\n  avyx-secret check\n\nNAME: letters, digits, '.', '_' and '-' (up to 64). The value is read without echo, never taken from the command line."
    );
    std::process::exit(2);
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn valid_env(n: &str) -> bool {
    let mut cs = n.chars();
    match cs.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The environment variable that a secret NAME is given to a program as: capitals, everything that is not a letter or digit becomes `_`.
fn default_env(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    if s.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        s.insert(0, '_');
    }
    s
}

fn tool() -> Command {
    Command::new("secret-tool")
}

fn store(name: &str, value: &str) -> Result<(), String> {
    let mut child = tool()
        .args(["store", "--label", &format!("AVYX secret: {name}"), "service", SERVICE, "name", name])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("secret-tool could not be started ({e}); the package libsecret-tools is needed"))?;
    child.stdin.take().ok_or("no input pipe")?.write_all(value.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("the keyring refused: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

fn lookup(name: &str) -> Result<String, String> {
    let out = tool()
        .args(["lookup", "service", SERVICE, "name", name])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("secret-tool could not be started ({e}); the package libsecret-tools is needed"))?;
    if !out.status.success() || out.stdout.is_empty() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(if why.trim().is_empty() { format!("no secret named {name}") } else { format!("no secret named {name} ({})", why.trim()) });
    }
    String::from_utf8(out.stdout).map_err(|_| "the stored value is not text".to_string())
}

fn names() -> Result<Vec<String>, String> {
    // `secret-tool search` prints every attribute of the items and also their values; only the names are kept here and nothing else is printed
    let out = tool()
        .args(["search", "--all", "service", SERVICE])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("secret-tool could not be started ({e}); the package libsecret-tools is needed"))?;
    // libsecret prints the label, the value and the dates on standard output and the attributes on standard error; both streams are read for the
    // attribute lines and nothing else of them is kept or shown
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let mut v: Vec<String> = text.lines().filter_map(|l| l.trim().strip_prefix("attribute.name = ").map(|s| s.trim().to_string())).collect();
    v.sort();
    v.dedup();
    if v.is_empty() && !out.status.success() && !out.stderr.is_empty() {
        // no item found is a normal answer (status 1, no message); anything else is an error worth showing
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(v)
}

fn delete(name: &str) -> Result<(), String> {
    let out = tool().args(["clear", "service", SERVICE, "name", name]).stdin(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// The value of a new secret: typed without echo on a terminal, otherwise everything on standard input (one trailing newline removed).
fn read_value(name: &str) -> Result<String, String> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        eprint!("Value for {name} (typed without echo): ");
        let _ = std::io::stderr().flush();
        let _ = Command::new("stty").arg("-echo").status();
        let mut line = String::new();
        let r = stdin.read_line(&mut line);
        let _ = Command::new("stty").arg("echo").status();
        eprintln!();
        r.map_err(|e| e.to_string())?;
        Ok(line.trim_end_matches(['\n', '\r']).to_string())
    } else {
        let mut s = String::new();
        stdin.lock().read_to_string(&mut s).map_err(|e| e.to_string())?;
        if s.ends_with('\n') {
            s.pop();
            if s.ends_with('\r') {
                s.pop();
            }
        }
        Ok(s)
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("avyx-secret: {msg}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(|s| s.as_str()) else { usage() };
    match cmd {
        "set" => {
            let [_, name] = args.as_slice() else { usage() };
            if !valid_name(name) {
                fail("the name may only hold letters, digits, '.', '_' and '-' (up to 64 characters)");
            }
            let v = read_value(name).unwrap_or_else(|e| fail(&e));
            if v.is_empty() {
                fail("an empty value was not stored");
            }
            store(name, &v).unwrap_or_else(|e| fail(&e));
            eprintln!("avyx-secret: stored {name} in the login keyring");
        }
        "get" => {
            let (name, show) = match args.as_slice() {
                [_, n] => (n, false),
                [_, n, f] if f == "--show" => (n, true),
                _ => usage(),
            };
            if !valid_name(name) {
                fail("not a valid name");
            }
            if std::io::stdout().is_terminal() && !show {
                fail("the value would be printed on the screen; use --show if that is what you want, or pipe the output into the program that needs it");
            }
            let v = lookup(name).unwrap_or_else(|e| fail(&e));
            print!("{v}");
            if std::io::stdout().is_terminal() {
                println!();
            }
        }
        "list" => {
            for n in names().unwrap_or_else(|e| fail(&e)) {
                println!("{n}");
            }
        }
        "delete" => {
            let [_, name] = args.as_slice() else { usage() };
            if !valid_name(name) {
                fail("not a valid name");
            }
            delete(name).unwrap_or_else(|e| fail(&e));
            eprintln!("avyx-secret: removed {name}");
        }
        "check" => match names() {
            Ok(_) => println!("avyx-secret: the keyring answers"),
            Err(e) => fail(&e),
        },
        "run" => {
            let Some(sep) = args.iter().position(|a| a == "--") else { usage() };
            let specs = &args[1..sep];
            let prog = &args[sep + 1..];
            if specs.is_empty() || prog.is_empty() {
                usage();
            }
            let mut c = Command::new(&prog[0]);
            c.args(&prog[1..]);
            for spec in specs {
                let (name, var) = match spec.split_once('=') {
                    Some((n, v)) => (n, v.to_string()),
                    None => (spec.as_str(), default_env(spec)),
                };
                if !valid_name(name) {
                    fail(&format!("not a valid name: {name}"));
                }
                if !valid_env(&var) {
                    fail(&format!("not a valid environment variable name: {var}"));
                }
                let v = lookup(name).unwrap_or_else(|e| fail(&e));
                c.env(var, v);
            }
            // the program replaces this one: the secrets exist only in its environment
            let e = c.exec();
            fail(&format!("could not start {}: {e}", prog[0]));
        }
        _ => usage(),
    }
}
