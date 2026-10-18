//! Parses a WireGuard `.conf` export and turns it into the sing-box
//! `config.json` that actually creates the split tunnel.
//!
//! This is a straight port of `Build-ConfigFromConf` from the original
//! PowerShell tool, with the same reasoning behind each field (kept in the
//! comments below) -- only the Discord process names and a couple of
//! platform-specific knobs change between Windows and Linux.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

/// The fields we need out of a WireGuard `.conf` file. Everything else in
/// the file (other peers, PresharedKey, etc.) is intentionally ignored, same
/// as the original tool.
#[derive(Debug, Clone)]
pub struct WireGuardConf {
    pub private_key: String,
    pub address_v4: Option<String>,
    pub address_v6: Option<String>,
    pub public_key: String,
    pub endpoint_host: String,
    pub endpoint_port: u16,
}

fn field<'a>(content: &'a str, key: &str) -> Option<&'a str> {
    for line in content.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix(key) {
            let rest = rest.trim_start();
            if let Some(value) = rest.strip_prefix('=') {
                return Some(value.trim());
            }
        }
    }
    None
}

impl WireGuardConf {
    pub fn parse(content: &str) -> Result<Self> {
        let private_key = field(content, "PrivateKey")
            .context("missing PrivateKey in .conf")?
            .to_string();
        let address_raw = field(content, "Address").context("missing Address in .conf")?;
        let public_key = field(content, "PublicKey")
            .context("missing PublicKey in .conf")?
            .to_string();
        let endpoint = field(content, "Endpoint").context("missing Endpoint in .conf")?;

        let parts: Vec<&str> = address_raw
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        let address_v4 = parts
            .iter()
            .find(|p| !p.contains(':'))
            .map(|s| s.to_string());
        let address_v6 = parts
            .iter()
            .find(|p| p.contains(':'))
            .map(|s| s.to_string());

        if address_v4.is_none() && address_v6.is_none() {
            bail!("Address field in .conf had no usable IPv4 or IPv6 entry");
        }

        let (host, port) = endpoint
            .rsplit_once(':')
            .context("Endpoint must be in host:port form")?;
        let port: u16 = port.parse().context("Endpoint port was not a number")?;

        Ok(Self {
            private_key,
            address_v4,
            address_v6,
            public_key,
            endpoint_host: host.to_string(),
            endpoint_port: port,
        })
    }
}

/// Discord's process names as sing-box's `process_name` route rule needs to
/// see them on each platform. Windows keeps the launcher binary alongside
/// the main one, same as the original tool; Linux ships Discord under a
/// handful of names depending on the channel/packaging (stable/ptb/canary,
/// Flatpak, Snap). Also covers Equibop and Vesktop, the popular
/// Vencord/Equicord-bundled alternative Electron clients (same underlying
/// Discord protocol/traffic, just a different binary name) -- `equibop`/
/// `vesktop` on Linux (confirmed against their official packaging docs),
/// `Equibop.exe`/`Vesktop.exe` on Windows (electron-builder's default of
/// naming the installed executable after `productName`, same convention
/// `Discord.exe` itself follows). If a client shows up under a different
/// name on your system, check with `ps aux | grep -i <name>` on Linux or
/// Task Manager's "Details" tab on Windows and add it here.
pub fn discord_process_names() -> Vec<&'static str> {
    if cfg!(target_os = "windows") {
        vec!["Discord.exe", "Update.exe", "Equibop.exe", "Vesktop.exe"]
    } else {
        vec![
            "Discord",
            "DiscordCanary",
            "DiscordPTB",
            "DiscordDevelopment",
            "equibop",
            "vesktop",
        ]
    }
}

/// Builds the full sing-box `config.json` object. `physical_interface` is
/// the name of the adapter currently carrying the default route (see
/// `platform::default_interface`); it may be `None` if it couldn't be
/// determined yet, in which case the direct outbound dials without an
/// explicit bind and relies on the OS's own routing instead.
pub fn build_singbox_config(
    conf: &WireGuardConf,
    physical_interface: Option<&str>,
) -> Result<Value> {
    let mut endpoint_addresses = Vec::new();
    let mut allowed_ips = Vec::new();
    let mut tun_addresses = vec!["172.19.0.1/30".to_string()];
    let mut tun_route_addresses = vec!["0.0.0.0/0".to_string()];

    if let Some(v4) = &conf.address_v4 {
        endpoint_addresses.push(v4.clone());
        allowed_ips.push("0.0.0.0/0".to_string());
    }
    if let Some(v6) = &conf.address_v6 {
        endpoint_addresses.push(v6.clone());
        allowed_ips.push("::/0".to_string());
        tun_addresses.push("fdfe:dcba:9876::1/126".to_string());
        tun_route_addresses.push("::/0".to_string());
    }

    // Without a v6 address the TUN must not capture v6 at all -- traffic it
    // swallows but can't forward is worse than traffic it never touches.
    let dns_strategy = if conf.address_v6.is_some() {
        "prefer_ipv4"
    } else {
        "ipv4_only"
    };

    // If the VPN server is a literal IP, exclude it from the TUN's captured
    // routes too, as a second line of defense alongside interface binding.
    let mut route_exclude_address: Vec<String> = Vec::new();
    if conf.endpoint_host.parse::<std::net::Ipv4Addr>().is_ok() {
        route_exclude_address.push(format!("{}/32", conf.endpoint_host));
    }

    let discord_processes = discord_process_names();

    // auto_route makes the TUN the OS's default route for everything, so the
    // "direct" outbound (all non-Discord traffic) must explicitly escape
    // back out through the real adapter, or every non-Discord connection on
    // the whole machine loops into the TUN with nowhere to go.
    let mut direct_outbound = json!({
        "type": "direct",
        "tag": "direct",
        "domain_resolver": "dns-direct",
    });
    if let Some(iface) = physical_interface {
        direct_outbound["bind_interface"] = json!(iface);
    }

    let wireguard_endpoint = json!({
        "type": "wireguard",
        "tag": "vpn",
        "system": false,
        "address": endpoint_addresses,
        "private_key": conf.private_key,
        "mtu": 1408,
        // Detours through "direct" instead of dialing for itself: a
        // WireGuard endpoint bound to an interface fails on some setups
        // when that adapter has IPv6 disabled (SagerNet/sing-box#2900).
        "detour": "direct",
        "peers": [
            {
                "address": conf.endpoint_host,
                "port": conf.endpoint_port,
                "public_key": conf.public_key,
                "allowed_ips": allowed_ips,
                "persistent_keepalive_interval": 25,
            }
        ],
    });

    let route = json!({
        "default_domain_resolver": "dns-direct",
        "rules": [
            { "action": "sniff" },
            { "protocol": "dns", "action": "hijack-dns" },
            { "process_name": discord_processes, "action": "route", "outbound": "vpn" },
        ],
        "final": "direct",
    });

    let config = json!({
        // "warn", never "info": at info level sing-box logs a line per
        // connection, and the TUN sees every connection the machine makes.
        "log": { "level": "warn", "output": "sing-box.log", "timestamp": true },
        "dns": {
            "servers": [
                { "type": "udp", "tag": "dns-direct", "server": "1.1.1.1", "server_port": 53, "detour": "direct" },
                { "type": "udp", "tag": "dns-vpn", "server": "1.1.1.1", "server_port": 53, "detour": "vpn" },
            ],
            "rules": [
                { "process_name": discord_processes, "action": "route", "server": "dns-vpn" },
            ],
            "strategy": dns_strategy,
            "final": "dns-direct",
        },
        "endpoints": [wireguard_endpoint],
        "inbounds": [
            {
                "type": "tun",
                "tag": "tun-in",
                "address": tun_addresses,
                "mtu": 1400,
                "auto_route": true,
                "route_address": tun_route_addresses,
                // Deliberately false: this is a split tunnel on purpose.
                "strict_route": false,
                "stack": "system",
                "route_exclude_address": route_exclude_address,
            }
        ],
        "outbounds": [direct_outbound],
        "route": route,
    });

    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_V4: &str = "\
[Interface]
PrivateKey = cGFkZGluZ3BhZGRpbmdwYWRkaW5ncGFkZGluZ3BhZGQ9
Address = 10.2.0.2/32
DNS = 10.2.0.1

[Peer]
PublicKey = cGFkZGluZ3BhZGRpbmdwYWRkaW5ncGFkZGluZ3BhZGQ9
Endpoint = 185.159.157.1:51820
AllowedIPs = 0.0.0.0/0, ::/0
";

    #[test]
    fn parses_v4_only_conf() {
        let conf = WireGuardConf::parse(SAMPLE_V4).unwrap();
        assert_eq!(conf.address_v4.as_deref(), Some("10.2.0.2/32"));
        assert_eq!(conf.address_v6, None);
        assert_eq!(conf.endpoint_host, "185.159.157.1");
        assert_eq!(conf.endpoint_port, 51820);
    }

    #[test]
    fn builds_ipv4_only_config() {
        let conf = WireGuardConf::parse(SAMPLE_V4).unwrap();
        let cfg = build_singbox_config(&conf, Some("eth0")).unwrap();
        assert_eq!(cfg["dns"]["strategy"], "ipv4_only");
        assert_eq!(cfg["outbounds"][0]["bind_interface"], "eth0");
        assert_eq!(cfg["inbounds"][0]["route_address"][0], "0.0.0.0/0");
        assert!(cfg["inbounds"][0]["route_address"].get(1).is_none());
    }

    #[test]
    fn rejects_bad_conf() {
        assert!(WireGuardConf::parse("not a conf file").is_err());
    }
}
