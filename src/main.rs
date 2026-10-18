// Diver Down -- routes only Discord's traffic through a WireGuard VPN,
// leaving the rest of the system on its normal connection. Runs natively
// on both Windows and Linux from one codebase. Named after the JoJo's
// Bizarre Adventure Stand that hides things inside other things -- which
// is a pretty accurate description of what a split tunnel does.
// See README.md for the architecture.

mod config;
mod platform;
mod profiles;
mod singbox;
mod tunnel;

mod gui;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    // `--tunnel-only` is what the autostart entry (Scheduled Task on
    // Windows, systemd service on Linux) runs: no window, just bring the
    // tunnel up using whatever config.json is already on disk.
    if args.iter().any(|a| a == "--tunnel-only") {
        return tunnel::run_headless();
    }

    // TUN creation and route changes need Administrator/root. Relaunch
    // elevated and let the elevated copy do the actual work.
    if !platform::is_elevated() {
        if let Err(e) = platform::relaunch_elevated() {
            // Elevation failures used to just propagate as a process exit
            // code with no visible message when launched from a desktop
            // icon (no attached console). The OS-specific relaunch already
            // logs details (file + desktop notification on Linux); this
            // puts up a small window too so it's never silent regardless of
            // how the app was started.
            return gui::run_elevation_error(e.to_string());
        }
        return Ok(());
    }

    gui::run()
}
