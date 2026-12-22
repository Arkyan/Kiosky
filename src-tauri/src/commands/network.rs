//! Réseau, fichier hosts et SSH.

use crate::commands::{blocking, config_dir};
use crate::settings::AppState;
use crate::{network, ssh};
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn get_network() -> Result<Vec<network::Adapter>, String> {
    blocking(|| Ok(network::adapters())).await
}

#[tauri::command]
pub async fn get_public_ip() -> Result<network::PublicIp, String> {
    Ok(network::public_ip().await)
}

#[tauri::command]
pub async fn dns_lookup(host: String) -> Result<network::DnsAnswer, String> {
    blocking(move || network::resolve(&host)).await
}

#[tauri::command]
pub async fn flush_dns() -> Result<(), String> {
    blocking(network::flush_dns).await
}

#[tauri::command]
pub async fn run_speedtest(app: AppHandle) -> Result<Option<network::SpeedResult>, String> {
    network::speedtest(move |p| {
        let _ = app.emit_to("main", "speedtest-progress", p);
    })
    .await
}

#[tauri::command]
pub fn stop_speedtest() {
    network::stop_speedtest();
}

#[tauri::command]
pub async fn get_hosts(state: State<'_, AppState>) -> Result<network::HostsState, String> {
    let dir = config_dir(&state);
    blocking(move || network::hosts(&dir)).await
}

#[tauri::command]
pub async fn save_hosts(state: State<'_, AppState>, lines: Vec<network::HostLine>, stamp: String) -> Result<(), String> {
    let dir = config_dir(&state);
    blocking(move || network::save_hosts(&dir, &lines, &stamp)).await
}

#[tauri::command]
pub async fn undo_hosts(state: State<'_, AppState>) -> Result<(), String> {
    let dir = config_dir(&state);
    blocking(move || network::undo_hosts(&dir)).await
}

#[tauri::command]
pub async fn get_ssh(state: State<'_, AppState>) -> Result<ssh::SshState, String> {
    let dir = config_dir(&state);
    blocking(move || ssh::state(&dir)).await
}

#[tauri::command]
pub async fn save_ssh(state: State<'_, AppState>, blocks: Vec<ssh::SshBlock>, stamp: String) -> Result<(), String> {
    let dir = config_dir(&state);
    blocking(move || ssh::save(&dir, &blocks, &stamp)).await
}

#[tauri::command]
pub async fn undo_ssh(state: State<'_, AppState>) -> Result<(), String> {
    let dir = config_dir(&state);
    blocking(move || ssh::undo(&dir)).await
}

#[tauri::command]
pub async fn ssh_connect(alias: String, vscode: bool) -> Result<(), String> {
    blocking(move || ssh::connect(&alias, vscode)).await
}

#[tauri::command]
pub async fn ssh_open_project(host: String, path: String, vscode: bool) -> Result<(), String> {
    blocking(move || ssh::open_project(&host, &path, vscode)).await
}

#[tauri::command]
pub async fn ssh_keygen(name: String, comment: String, passphrase: bool) -> Result<(), String> {
    blocking(move || ssh::keygen(&name, &comment, passphrase)).await
}

#[tauri::command]
pub async fn ssh_send_key(key: String, alias: String) -> Result<(), String> {
    blocking(move || ssh::send_key(&key, &alias)).await
}

#[tauri::command]
pub async fn ssh_forget(alias: String) -> Result<String, String> {
    blocking(move || ssh::forget(&alias)).await
}

#[tauri::command]
pub async fn ssh_tunnel_start(tunnel: ssh::Tunnel) -> Result<(), String> {
    blocking(move || ssh::tunnel_start(&tunnel)).await
}

#[tauri::command]
pub async fn ssh_tunnel_stop(id: String) -> Result<(), String> {
    blocking(move || {
        ssh::tunnel_stop(&id);
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn ssh_tunnels_running() -> Vec<String> {
    ssh::tunnels_running()
}
