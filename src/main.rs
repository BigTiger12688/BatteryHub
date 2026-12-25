#![windows_subsystem = "windows"]

mod desktop;
mod shell_tray;

use batteryhub::{Device, demo, scan};
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};

const HELP: &str = "BatteryHub  •  Wireless peripheral battery monitor

  BatteryHub                 Dashboard + background monitor on Windows
  BatteryHub --history       Open battery history
  BatteryHub --trace         Record local scan timing and status
  BatteryHub --experimental  Try strictly gated unknown HID protocols, off by default
  BatteryHub --tray          Start in the notification area
  BatteryHub --list          List devices once
  BatteryHub --json          Print a JSON array of readings
  BatteryHub --text          Print one line for status bars
  BatteryHub --battery-study  Print local learning and raw/display comparisons (JSON)
  BatteryHub --dump          Show HID and Bluetooth diagnostics
  BatteryHub --report        Review diagnostics and optionally open a support draft
  BatteryHub --watch [secs]  Stream snapshots as newline-delimited JSON
  BatteryHub --demo          Use simulated data, no device or disk access
  BatteryHub --quit          Stop the running monitor
  BatteryHub assist open TASK --json  Local device task tools (assist help for details)
  BatteryHub mcp --stdio     MCP server for user-approved tasks
  BatteryHub profile-lab gamepads|earbuds|dual-mic  Test a complete profile without hardware
  BatteryHub profile-lab --stdin  Replay JSON {profile, packets, expected?} locally
  BatteryHub --version       Print the version

Combine --demo with --json, --text, --list, --watch, --tray or --quit.
Windows settings and history live under %LOCALAPPDATA%\\BatteryHub-Rust.";

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    Desktop(bool),
    List,
    Json,
    Text,
    Study,
    Dump,
    Report,
    Watch(u64),
    Quit,
    History,
    Help,
    Version,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<(Mode, bool), String> {
    let mut demo = false;
    let mut mode = None;
    let mut args = args.into_iter().peekable();
    while let Some(a) = args.next() {
        if a == "--demo" {
            demo = true;
            continue;
        }
        if mode.is_some() {
            return Err(format!("Conflicting argument: {a}"));
        }
        mode = Some(match a.as_str() {
            "--help" | "-h" => Mode::Help,
            "--version" | "-V" => Mode::Version,
            "--list" => Mode::List,
            "--text" => Mode::Text,
            "--json" => Mode::Json,
            "--battery-study" => Mode::Study,
            "--dump" => Mode::Dump,
            "--report" => Mode::Report,
            "--quit" => Mode::Quit,
            "--history" => Mode::History,
            "--tray" => Mode::Desktop(true),
            "--watch" => {
                let s = if args.peek().is_some_and(|a| !a.starts_with("--")) {
                    args.next()
                        .unwrap()
                        .parse::<u64>()
                        .ok()
                        .filter(|t| (5..=3600).contains(t))
                        .ok_or("Expected a 5–3600 second polling interval")?
                } else {
                    60
                };
                Mode::Watch(s)
            }
            _ => return Err(format!("Unknown option: {a}")),
        });
    }
    if demo && matches!(mode, Some(Mode::Dump | Mode::Report | Mode::Study)) {
        return Err("Diagnostics require real hardware".into());
    }
    Ok((mode.unwrap_or(Mode::Desktop(false)), demo))
}

fn format_devices(devices: &[Device], mode: &Mode) -> String {
    match mode {
        Mode::Text => devices
            .iter()
            .filter(|d| d.connected)
            .map(|d| format!("{} {}", d.glyph(), d.display_level()))
            .collect::<Vec<_>>()
            .join("  "),
        Mode::List if devices.is_empty() => {
            "No compatible wireless battery readings found. Try --dump.".into()
        }
        Mode::List => devices
            .iter()
            .map(|d| {
                format!(
                    "{}  {}  [{}]  {}",
                    d.display_level(),
                    d.name,
                    d.via,
                    d.detail
                )
                .trim_end()
                .to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => serde_json::to_string(
            &devices
                .iter()
                .map(Device::external_reading)
                .collect::<Vec<_>>(),
        )
        .expect("serializable device fields"),
    }
}

fn console() {
    use windows_sys::Win32::System::Console::*;
    // Preserve redirection and pipes. A GUI subsystem binary has no console
    // when launched from Explorer, so never allocate a new console.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn run(mode: Mode, simulated: bool) -> io::Result<()> {
    match mode {
        Mode::Desktop(tray) => return desktop::run(simulated, tray, false),
        Mode::History => return desktop::run(simulated, false, true),
        Mode::Quit => return desktop::quit(simulated),
        _ => {}
    }
    if !simulated && !matches!(mode, Mode::Help | Mode::Version | Mode::Study) {
        batteryhub::monitor::Settings::load_current().configure_drivers();
        let _ = batteryhub::update::library::load();
    }
    console();
    let mut out = io::stdout().lock();
    match mode {
        Mode::Study => writeln!(out, "{}", batteryhub::monitor::battery_study()),
        Mode::Help => writeln!(out, "{HELP}"),
        Mode::Version => writeln!(out, "BatteryHub {}", env!("CARGO_PKG_VERSION")),
        Mode::Dump | Mode::Report => {
            let text = batteryhub::diagnostics();
            {
                let file = env::temp_dir().join("BatteryHub-Rust-dump.txt");
                std::fs::write(&file, &text)?;
                if mode == Mode::Report {
                    desktop::request_support(&file)?;
                }
            }
            writeln!(out, "{text}")
        }
        Mode::List | Mode::Json | Mode::Text | Mode::Watch(_) => loop {
            let devices = if simulated { demo() } else { scan() };
            writeln!(out, "{}", format_devices(&devices, &mode))?;
            out.flush()?;
            if let Mode::Watch(t) = mode {
                std::thread::sleep(std::time::Duration::from_secs(t))
            } else {
                break Ok(());
            }
        },
        _ => unreachable!(),
    }
}

fn profile_lab(args: &[String]) -> Result<(), String> {
    use std::io::Read;
    let payload = match args {
        [arg] if arg == "--stdin" => {
            // A profile plus up to 32 sets of eight full-length hex reports.
            const MAX_LAB: usize = 384 * 1024;
            let mut bytes = Vec::new();
            io::stdin()
                .take(MAX_LAB as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() > MAX_LAB {
                return Err("The profile and reports must fit in 384 KiB".into());
            }
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
        }
        [arg] if matches!(arg.as_str(), "gamepads" | "earbuds" | "dual-mic") => {
            serde_json::json!({"example":arg})
        }
        _ => return Err("Usage: BatteryHub profile-lab gamepads|earbuds|dual-mic|--stdin".into()),
    };
    let mut result = batteryhub::hid::custom::command("lab", payload)?;
    if let Some(readings) = result
        .get_mut("readings")
        .and_then(serde_json::Value::as_array_mut)
    {
        for row in readings {
            let device: Device = serde_json::from_value(row.take()).map_err(|e| e.to_string())?;
            *row = device.external_reading();
        }
    }
    writeln!(io::stdout().lock(), "{result}").map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let mut args: Vec<_> = env::args().skip(1).collect();
    #[cfg(not(feature = "ms-store"))]
    if let [mode] = args.as_slice()
        && let Some(code) = desktop::login::command(mode)
    {
        return ExitCode::from(code);
    }
    #[cfg(not(feature = "ms-store"))]
    if matches!(
        args.first().map(String::as_str),
        Some("--setup-ui" | "--remove-ui")
    ) {
        return ExitCode::from(desktop::setup::run(&args).unwrap_or(12));
    }
    if !args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--demo" | "--version" | "--help" | "--quit"))
        && let Err(e) = batteryhub::library_files::verify_startup()
        && !(args
            .iter()
            .all(|arg| matches!(arg.as_str(), "--trace" | "--experimental" | "--history"))
            && desktop::repair_library())
    {
        console();
        eprintln!(
            "BatteryHub: device-library is incomplete or modified. Restore the original directory. ({e})"
        );
        return ExitCode::FAILURE;
    }
    if args.first().is_some_and(|arg| arg == "profile-lab") {
        console();
        if let Err(error) = profile_lab(&args[1..]) {
            eprintln!("BatteryHub: {error}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    if matches!(args.first().map(String::as_str), Some("assist" | "mcp")) {
        console();
        return match batteryhub::assist::cli(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("BatteryHub: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let demo_flag = args.iter().any(|a| a == "--demo");
    batteryhub::set_options(
        !demo_flag && args.iter().any(|a| a == "--trace"),
        !demo_flag && args.iter().any(|a| a == "--experimental"),
    );
    args.retain(|s| s != "--trace" && s != "--experimental");
    let (mode, demo) = match parse(args) {
        Ok(v) => v,
        Err(e) => {
            console();
            eprintln!("{e}\n{HELP}");
            return ExitCode::from(2);
        }
    };
    match run(mode, demo) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            console();
            eprintln!("BatteryHub: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands() {
        let args = |s: &str| parse(s.split_whitespace().map(String::from));
        assert_eq!(args("--demo --watch 15"), Ok((Mode::Watch(15), true)));
        assert!(args("--watch 0").is_err());
        assert!(args("--demo --dump").is_err());
        assert!(args("--list --json").is_err());
        assert!(args("--unrecognized").is_err());
    }
    #[test]
    fn json_contract() {
        let s = format_devices(&demo(), &Mode::Json);
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        for field in [
            "key",
            "name",
            "via",
            "kind",
            "percent",
            "level",
            "detail",
            "charging",
            "asleep",
            "connected",
            "millivolts",
            "graceSec",
        ] {
            assert!(!v[0][field].is_null(), "{field}");
        }
        assert_eq!(serde_json::from_str::<Vec<Device>>(&s).unwrap(), demo());
    }
}
