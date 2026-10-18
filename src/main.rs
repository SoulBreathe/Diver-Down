//! Diver Down: A Discord-only WireGuard split tunnel.
//! Routes Discord traffic through the VPN while leaving the rest of the
//! system on its normal connection. See README.md for architecture details.

mod config;
mod platform;
mod profiles;
mod singbox;
mod tunnel;

mod gui;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    // Headless mode used by system autostart entries (Scheduled Task / systemd).
    // Brings up the tunnel using the existing config without launching the GUI.
    if args.iter().any(|a| a == "--tunnel-only") {
        return tunnel::run_headless();
    }

    // TUN adapter creation and routing require elevated privileges (Administrator/root).
    // If not elevated, relaunch the process with the necessary permissions.
    if !platform::is_elevated() {
        if let Err(e) = platform::relaunch_elevated() {
            // Display a fallback GUI error if elevation fails, ensuring the error
            // is visible even if the application was launched without a console.
            return gui::run_elevation_error(e.to_string());
        }
        return Ok(());
    }

    gui::run()
}
