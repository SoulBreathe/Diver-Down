//! Parses a WireGuard `.conf` export and generates a sing-box `config.json`
//! to create the Discord-only split tunnel.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

/// Essential fields extracted from a WireGuard `.conf` file.
/// Additional fields (e.g., other peers, PresharedKey) are intentionally ignored.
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

/// Returns a list of known Discord process names for the current platform,
/// including official clients (Stable, PTB, Canary) and popular alternatives
/// (Vesktop, Equibop). These are used by sing-box to identify and route traffic.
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

/// Builds the sing-box `config.json` configuration.
/// If provided, `physical_interface` forces the direct outbound traffic to use
/// the specified network adapter. If `None`, it relies on the OS's default routing.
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

    // Prevent the TUN interface from capturing IPv6 traffic if no IPv6 address is available.
    let dns_strategy = if conf.address_v6.is_some() {
        "prefer_ipv4"
    } else {
        "ipv4_only"
    };

    // Exclude the VPN server's IP from the TUN routes to prevent routing loops.
    let mut route_exclude_address: Vec<String> = Vec::new();
    if conf.endpoint_host.parse::<std::net::Ipv4Addr>().is_ok() {
        route_exclude_address.push(format!("{}/32", conf.endpoint_host));
    }

    let discord_processes = discord_process_names();

    // Route all non-Discord traffic directly to the physical interface, bypassing the TUN.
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
        // Route the WireGuard endpoint through the 'direct' outbound to avoid bind errors
        // on networks without IPv6 support.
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
        // Restrict logging to warnings to avoid spamming the log with every system connection.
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
                // Disabled to maintain split-tunnel behavior.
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
