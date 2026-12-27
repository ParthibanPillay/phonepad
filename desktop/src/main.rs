#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

#[derive(serde::Serialize)]
struct Address {
    name: String,
    ip: Ipv4Addr,
}

#[derive(serde::Serialize)]
struct Status {
    addresses: Vec<Address>,
    ip: Option<Ipv4Addr>,
    code: String,
    qr: String,
    players: usize,
    error: Option<String>,
    keyboard: bool,
}

/// Private IPv4 addresses a phone could reach, the most likely one first.
fn addresses() -> Vec<Address> {
    // IP of the default route. Nothing is sent.
    let main = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.0.2.1:9")?;
            s.local_addr()
        })
        .ok()
        .map(|a| a.ip());
    let mut list: Vec<Address> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() => Some(Address { name: i.name, ip }),
            _ => None,
        })
        .collect();
    // Virtual interfaces of containers and VMs are never where the phone is.
    let virtual_if = |n: &str| ["docker", "br-", "veth", "virbr", "vmnet", "vEthernet", "VirtualBox"].iter().any(|p| n.starts_with(p));
    list.sort_by_key(|a| (Some(IpAddr::V4(a.ip)) != main, virtual_if(&a.name)));
    list
}

#[tauri::command]
fn status(server: tauri::State<phonepad_core::Server>, ip: Option<Ipv4Addr>) -> Result<Status, String> {
    let addresses = addresses();
    let ip = ip.filter(|ip| addresses.iter().any(|a| a.ip == *ip)).or(addresses.first().map(|a| a.ip));
    let (mut code, mut qr) = (String::new(), String::new());
    if let Some(ip) = ip {
        code = server.code(&ip.to_string());
        qr = qrcode::QrCode::new(&code)
            .map_err(|e| e.to_string())?
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(320, 320)
            .build();
    }
    Ok(Status { addresses, ip, code, qr, players: server.players(), error: server.error(), keyboard: cfg!(target_os = "macos") })
}

fn main() {
    let server = phonepad_core::Server::start().expect("cannot open a network port");
    tauri::Builder::default()
        .manage(server)
        .invoke_handler(tauri::generate_handler![status])
        .run(tauri::generate_context!())
        .expect("cannot start PhonePad");
}
