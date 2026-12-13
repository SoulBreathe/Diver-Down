//! Lê um arquivo WireGuard `.conf` e gera a configuração do sing-box.

use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rand::RngCore;
use serde_json::{Value, json};

pub(crate) fn ensure_clash_api_secret(cfg: &mut Value) {
    let clash_api = &mut cfg["experimental"]["clash_api"];
    let has_secret = clash_api["secret"]
        .as_str()
        .is_some_and(|secret| !secret.is_empty());
    if !has_secret {
        clash_api["secret"] = json!(generate_clash_api_secret());
    }
}

fn generate_clash_api_secret() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Campos necessários extraídos de um arquivo WireGuard.
/// Campos adicionais e outros peers são ignorados de propósito.
#[derive(Debug, Clone)]
pub struct WireGuardConf {
    pub private_key: String,
    pub address_v4: Option<String>,
    pub address_v6: Option<String>,
    pub dns_servers: Vec<String>,
    pub public_key: String,
    pub pre_shared_key: Option<String>,
    pub endpoint_host: String,
    pub endpoint_port: u16,
}

fn field<'a>(content: &'a str, key: &str) -> Option<&'a str> {
    for line in content.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix(key) {
            if !matches!(rest.chars().next(), Some(' ' | '\t' | '=')) {
                continue;
            }
            let rest = rest.trim_start();
            if let Some(value) = rest.strip_prefix('=') {
                let value = value.trim().trim_matches(['"', '\'']).trim();
                let value = value
                    .split_once(" #")
                    .map(|(value, _)| value.trim())
                    .unwrap_or(value);
                return Some(value);
            }
        }
    }
    None
}

fn validate_key(value: &str, field_name: &str) -> Result<String> {
    let decoded = STANDARD
        .decode(value)
        .with_context(|| format!("{field_name} is not valid Base64"))?;
    if decoded.len() != 32 {
        bail!(
            "{field_name} must decode to exactly 32 bytes (got {} bytes)",
            decoded.len()
        );
    }
    Ok(value.to_string())
}

fn normalize_address(address: &str) -> Result<String> {
    if address.contains('/') {
        return Ok(address.to_string());
    }

    let ip: std::net::IpAddr = address
        .parse()
        .with_context(|| format!("invalid WireGuard address '{address}'"))?;
    let prefix = if ip.is_ipv4() { 32 } else { 128 };
    Ok(format!("{address}/{prefix}"))
}

impl WireGuardConf {
    pub fn parse(content: &str) -> Result<Self> {
        let private_key = validate_key(
            field(content, "PrivateKey").context("missing PrivateKey in .conf")?,
            "PrivateKey",
        )?;
        let address_raw = field(content, "Address").context("missing Address in .conf")?;
        let dns_servers = field(content, "DNS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|server| !server.is_empty())
            .map(str::to_string)
            .collect();
        let public_key = validate_key(
            field(content, "PublicKey").context("missing PublicKey in .conf")?,
            "PublicKey",
        )?;
        // Alguns provedores, incluindo exportações do Kaspersky VPN, usam
        // PresharedKey para adicionar uma chave simétrica ao handshake.
        // Ignorar essa chave faz o túnel falhar mesmo quando as chaves
        // pública/privada e o endpoint estão corretos.
        let pre_shared_key = field(content, "PresharedKey")
            .or_else(|| field(content, "PreSharedKey"))
            .map(|key| validate_key(key, "PresharedKey"))
            .transpose()?;
        let endpoint = field(content, "Endpoint").context("missing Endpoint in .conf")?;

        let parts: Vec<String> = address_raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(normalize_address)
            .collect::<Result<Vec<_>>>()?;
        let address_v4 = parts.iter().find(|p| !p.contains(':')).cloned();
        let address_v6 = parts.iter().find(|p| p.contains(':')).cloned();

        if address_v4.is_none() && address_v6.is_none() {
            bail!("Address field in .conf had no usable IPv4 or IPv6 entry");
        }

        let (host, port) = endpoint
            .rsplit_once(':')
            .context("Endpoint must be in host:port form")?;
        let port: u16 = port.parse().context("Endpoint port was not a number")?;
        let host = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host);
        if host.is_empty() {
            bail!("Endpoint host was empty");
        }

        Ok(Self {
            private_key,
            address_v4,
            address_v6,
            dns_servers,
            public_key,
            pre_shared_key,
            endpoint_host: host.to_string(),
            endpoint_port: port,
        })
    }
}

/// Retorna os nomes de processo do Discord reconhecidos em cada plataforma.
pub fn discord_process_names() -> Vec<&'static str> {
    if cfg!(target_os = "windows") {
        // Vencord e Equicord são mods do Discord e normalmente usam
        // Discord.exe, mas os nomes próprios também são aceitos quando
        // distribuídos como executáveis independentes.
        vec![
            "Discord.exe",
            "Update.exe",
            "DiscordCanary.exe",
            "DiscordPTB.exe",
            "DiscordDevelopment.exe",
            "DiscordPhoenix.exe",
            "discord-phoenix.exe",
            "Vencord.exe",
            "Equicord.exe",
            "Equibop.exe",
            "Vesktop.exe",
        ]
    } else {
        vec![
            "Discord",
            "discord",
            "/usr/share/discord/discord",
            "DiscordCanary",
            "DiscordPTB",
            "DiscordDevelopment",
            "discord-phoenix",
            "DiscordPhoenix",
            "Vencord",
            "vencord",
            "Equicord",
            "equicord",
            "equibop",
            "Equibop",
            "/usr/lib/equibop/equibop",
            "BetterDiscord",
            "betterdiscord",
            "vesktop",
        ]
    }
}

/// Gera o `config.json` do sing-box.
/// Quando informada, a interface vincula o tráfego direto à rota ativa.
pub fn build_singbox_config(
    conf: &WireGuardConf,
    physical_interface: Option<&str>,
) -> Result<Value> {
    let mut endpoint_addresses = Vec::new();
    let mut allowed_ips = Vec::new();
    let dns_server = conf.dns_servers.first().cloned();
    let dns_vpn = dns_server
        .as_ref()
        .map(|server| {
            json!({
                "type": "udp",
                "tag": "dns-vpn",
                "server": server,
                "server_port": 53,
                "detour": "vpn",
            })
        })
        .unwrap_or_else(|| {
            json!({
                "type": "local",
                "tag": "dns-vpn",
                "detour": "direct",
            })
        });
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

    let dns_strategy = if conf.address_v6.is_some() {
        "prefer_ipv4"
    } else {
        "ipv4_only"
    };

    let mut route_exclude_address: Vec<String> = Vec::new();
    if let Ok(endpoint_ip) = conf.endpoint_host.parse::<std::net::IpAddr>() {
        let prefix = if endpoint_ip.is_ipv4() { 32 } else { 128 };
        route_exclude_address.push(format!("{endpoint_ip}/{prefix}"));
    }

    let discord_processes = discord_process_names();

    let mut direct_outbound = json!({
        "type": "direct",
        "tag": "direct",
        "domain_resolver": "dns-direct",
    });
    if let Some(iface) = physical_interface {
        direct_outbound["bind_interface"] = json!(iface);
    }

    let mut peer = json!({
        "address": conf.endpoint_host,
        "port": conf.endpoint_port,
        "public_key": conf.public_key,
        "allowed_ips": allowed_ips,
        "persistent_keepalive_interval": 25,
    });
    // O campo é opcional no WireGuard. Não o serializamos como null porque
    // o sing-box espera uma string quando a propriedade está presente.
    if let Some(key) = &conf.pre_shared_key {
        peer["pre_shared_key"] = json!(key);
    }

    let wireguard_endpoint = json!({
        "type": "wireguard",
        "tag": "vpn",
        "system": false,
        "address": endpoint_addresses,
        "private_key": conf.private_key,
        "mtu": 1408,
        // Mantém o endpoint fora do TUN para evitar um loop de roteamento.
        "detour": "direct",
        "peers": [peer],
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

    let tun_inbound = json!({
        "type": "tun",
        "tag": "tun-in",
        "address": tun_addresses,
        "mtu": 1400,
        "auto_route": true,
        "route_address": tun_route_addresses,
        "interface_name": "diver-down",
        // Mantém o roteamento dividido entre Discord e o restante do sistema.
        "strict_route": false,
        "stack": "system",
        "route_exclude_address": route_exclude_address,
    });

    let config = json!({
        "log": {
            "level": if cfg!(target_os = "linux") {
                std::env::var("DIVER_DOWN_SINGBOX_LOG").unwrap_or_else(|_| "info".to_string())
            } else {
                "warn".to_string()
            },
            "output": "sing-box.log",
            "timestamp": true
        },
        "dns": {
            "servers": [
                {
                                    "type": "udp",
                                    "tag": "dns-direct",
                                    "server": "1.1.1.1",
                                    "server_port": 53,
                                    "detour": "direct"
                                },
                dns_vpn,
            ],
            "rules": [
                { "process_name": discord_processes, "action": "route", "server": "dns-vpn" },
            ],
            "strategy": dns_strategy,
            "final": "dns-direct",
        },
        "endpoints": [wireguard_endpoint],
        "inbounds": [tun_inbound],
        "outbounds": [direct_outbound],
        "route": route,
        "experimental": {
            "clash_api": {
                "external_controller": "127.0.0.1:19090",
                "secret": generate_clash_api_secret()
            }
        }
    });

    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_V4: &str = "\
[Interface]
PrivateKey = cHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHA=
Address = 10.2.0.2/32
DNS = 10.2.0.1

[Peer]
PublicKey = cHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHA=
Endpoint = 185.159.157.1:51820
AllowedIPs = 0.0.0.0/0, ::/0
";

    #[test]
    fn parses_v4_only_conf() {
        let conf = WireGuardConf::parse(SAMPLE_V4).unwrap();
        assert_eq!(conf.address_v4.as_deref(), Some("10.2.0.2/32"));
        assert_eq!(conf.pre_shared_key, None);
        assert_eq!(conf.address_v6, None);
        assert_eq!(conf.dns_servers, vec!["10.2.0.1"]);
        assert_eq!(conf.endpoint_host, "185.159.157.1");
        assert_eq!(conf.endpoint_port, 51820);
    }

    #[test]
    fn builds_ipv4_only_config() {
        let conf = WireGuardConf::parse(SAMPLE_V4).unwrap();
        let cfg = build_singbox_config(&conf, Some("eth0")).unwrap();
        assert_eq!(cfg["dns"]["strategy"], "ipv4_only");
        assert_eq!(cfg["dns"]["servers"][1]["server"], "10.2.0.1");
        assert_eq!(cfg["outbounds"][0]["bind_interface"], "eth0");
        assert_eq!(cfg["inbounds"][0]["route_address"][0], "0.0.0.0/0");
        assert!(cfg["inbounds"][0]["route_address"].get(1).is_none());
    }

    #[test]
    fn uses_direct_ipv4_dns_without_provider_dns() {
        let conf = WireGuardConf::parse(&SAMPLE_V4.replace("DNS = 10.2.0.1\n", "")).unwrap();
        let cfg = build_singbox_config(&conf, None).unwrap();
        assert_eq!(cfg["dns"]["servers"][0]["type"], "udp");
        assert_eq!(cfg["dns"]["servers"][0]["server"], "1.1.1.1");
        assert_eq!(cfg["dns"]["servers"][0]["server_port"], 53);
        assert_eq!(cfg["dns"]["servers"][1]["type"], "local");
        assert!(cfg["outbounds"][0].get("bind_interface").is_none());
    }

    #[test]
    fn adds_prefix_to_kaspersky_address_without_cidr() {
        let conf = WireGuardConf::parse(
            &SAMPLE_V4.replace("Address = 10.2.0.2/32", "Address = 172.21.190.93"),
        )
        .unwrap();
        assert_eq!(conf.address_v4.as_deref(), Some("172.21.190.93/32"));
    }

    #[test]
    fn parses_kaspersky_preshared_key_and_ipv6_endpoint() {
        let conf = WireGuardConf::parse(
            &SAMPLE_V4
                .replace("Endpoint = 185.159.157.1:51820", "Endpoint = [2001:db8::10]:51820")
                .replace("AllowedIPs = 0.0.0.0/0, ::/0", "PresharedKey = cHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHA=\nAllowedIPs = 0.0.0.0/0"),
        )
        .unwrap();
        assert_eq!(conf.endpoint_host, "2001:db8::10");
        assert!(conf.pre_shared_key.is_some());
        let cfg = build_singbox_config(&conf, None).unwrap();
        assert_eq!(
            cfg["endpoints"][0]["peers"][0]["pre_shared_key"],
            "cHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHA="
        );
        assert_eq!(
            cfg["inbounds"][0]["route_exclude_address"][0],
            "2001:db8::10/128"
        );
    }

    #[test]
    fn rejects_bad_conf() {
        assert!(WireGuardConf::parse("not a conf file").is_err());
    }
}
