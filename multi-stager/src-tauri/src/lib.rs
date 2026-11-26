// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
use serde::{Deserialize, Serialize};
use serialport::available_ports;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{Emitter, Manager};

const CONFIG_FILE_NAME: &str = "stager-config.json";

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub selected_ports: Vec<String>,
    #[serde(default)]
    pub file_order: Vec<String>,
    pub push_certificate: bool,
    pub push_firmware: bool,
    pub push_personality: bool,
    pub push_ble: bool,
    pub certificate_path: String,
    pub firmware_path: String,
    pub personality_path: String,
    pub ble_path: String,
}

impl AppConfig {
    fn default_config() -> Self {
        Self {
            selected_ports: Vec::new(),
            file_order: vec![
                "certificate".to_string(),
                "firmware".to_string(),
                "personality".to_string(),
                "ble".to_string(),
            ],
            push_certificate: false,
            push_firmware: false,
            push_personality: false,
            push_ble: false,
            certificate_path: String::new(),
            firmware_path: String::new(),
            personality_path: String::new(),
            ble_path: String::new(),
        }
    }
}

fn app_config_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Failed to resolve app data directory: {}", err))?;
    let config_dir = app_data_dir.join("multi-stager");
    fs::create_dir_all(&config_dir)
        .map_err(|err| format!("Failed to create config directory: {}", err))?;
    Ok(config_dir.join(CONFIG_FILE_NAME))
}

fn read_app_config(app: &tauri::AppHandle) -> Result<AppConfig, String> {
    let config_path = app_config_path(app)?;
    if !config_path.exists() {
        return Ok(AppConfig::default_config());
    }

    let json = fs::read_to_string(&config_path)
        .map_err(|err| format!("Failed to read config file {}: {}", config_path.display(), err))?;

    serde_json::from_str(&json)
        .map_err(|err| format!("Failed to deserialize config: {}", err))
}

fn write_app_config(app: &tauri::AppHandle, config: &AppConfig) -> Result<(), String> {
    let config_path = app_config_path(app)?;
    let json = serde_json::to_string_pretty(config)
        .map_err(|err| format!("Failed to serialize config: {}", err))?;

    fs::write(&config_path, json)
        .map_err(|err| format!("Failed to save config {}: {}", config_path.display(), err))?;

    Ok(())
}

#[tauri::command]
fn get_stager_config(app: tauri::AppHandle) -> Result<AppConfig, String> {
    read_app_config(&app)
}

#[tauri::command]
fn save_stager_config(app: tauri::AppHandle, config: AppConfig) -> Result<(), String> {
    write_app_config(&app, &config)
}

#[tauri::command]
fn get_selected_ports(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    Ok(read_app_config(&app)?.selected_ports)
}

#[tauri::command]
fn set_selected_ports(app: tauri::AppHandle, selected_ports: Vec<String>) -> Result<(), String> {
    let mut config = read_app_config(&app)?;
    config.selected_ports = selected_ports;
    write_app_config(&app, &config)
}

#[tauri::command]
fn set_file_order(app: tauri::AppHandle, file_order: Vec<String>) -> Result<(), String> {
    let mut config = read_app_config(&app)?;
    config.file_order = file_order;
    write_app_config(&app, &config)
}

#[tauri::command]
fn set_file_selection(
    app: tauri::AppHandle,
    file_type: String,
    path: String,
    enabled: bool,
) -> Result<(), String> {
    let mut config = read_app_config(&app)?;
    match file_type.as_str() {
        "certificate" => {
            config.certificate_path = path;
            config.push_certificate = enabled;
        }
        "firmware" => {
            config.firmware_path = path;
            config.push_firmware = enabled;
        }
        "personality" => {
            config.personality_path = path;
            config.push_personality = enabled;
        }
        "ble" => {
            config.ble_path = path;
            config.push_ble = enabled;
        }
        _ => return Err(format!("Unknown file selection type: {}", file_type)),
    }

    write_app_config(&app, &config)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SerialDataPayload {
    pub port: String,
    pub data: String,
}

struct SerialPortEntry {
    stop: Arc<AtomicBool>,
    port: Arc<Mutex<Box<dyn serialport::SerialPort>>>,
}

#[derive(Default)]
pub struct SerialPortManager {
    ports: Mutex<HashMap<String, SerialPortEntry>>,
}

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[tauri::command]
fn list_com_ports() -> Result<Vec<String>, String> {
    available_ports()
        .map(|ports| ports.into_iter().map(|port| port.port_name).collect())
        .map_err(|err| format!("Failed to list COM ports: {}", err))
}

#[tauri::command]
fn open_com_port(app: tauri::AppHandle, port_name: String, baud_rate: u32) -> Result<(), String> {
    let manager = app.state::<SerialPortManager>();
    {
        let ports = manager.ports.lock().unwrap();
        if ports.contains_key(&port_name) {
            return Ok(());
        }
    }

    let port = serialport::new(&port_name, baud_rate)
        .data_bits(serialport::DataBits::Eight)
        .stop_bits(serialport::StopBits::One)
        .parity(serialport::Parity::None)
        .timeout(Duration::from_millis(100))
        .open()
        .map_err(|err| format!("Failed to open {}: {}", port_name, err))?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_thread = stop.clone();
    let app_handle = app.clone();
    let port_name_for_thread = port_name.clone();
    let shared_port = Arc::new(Mutex::new(port));
    let shared_port_for_thread = shared_port.clone();

    thread::spawn(move || {
        let mut buffer = [0u8; 1024];
        while !stop_for_thread.load(Ordering::Relaxed) {
            let mut port_guard = shared_port_for_thread.lock().unwrap();
            match port_guard.read(&mut buffer) {
                Ok(bytes_read) => {
                    if bytes_read == 0 {
                        continue;
                    }

                    let data = String::from_utf8_lossy(&buffer[..bytes_read]).to_string();
                    if !data.is_empty() {
                        let payload = SerialDataPayload {
                            port: port_name_for_thread.clone(),
                            data,
                        };

                        let _ = app_handle.emit("serial-data", payload);
                    }
                }
                Err(ref err) if err.kind() == std::io::ErrorKind::TimedOut => continue,
                Err(_) => break,
            }
        }
    });

    let mut ports = manager.ports.lock().unwrap();
    ports.insert(
        port_name,
        SerialPortEntry {
            stop,
            port: shared_port,
        },
    );
    Ok(())
}

#[tauri::command]
fn close_com_port(app: tauri::AppHandle, port_name: String) -> Result<(), String> {
    let manager = app.state::<SerialPortManager>();
    let mut ports = manager.ports.lock().unwrap();

    if let Some(entry) = ports.remove(&port_name) {
        entry.stop.store(true, Ordering::Relaxed);
    }

    Ok(())
}

#[tauri::command]
fn write_to_com_port(app: tauri::AppHandle, port_name: String, data: String) -> Result<(), String> {
    let manager = app.state::<SerialPortManager>();
    let ports = manager.ports.lock().unwrap();

    let entry = ports
        .get(&port_name)
        .ok_or_else(|| format!("Port {} is not open", port_name))?;

    let mut port = entry.port.lock().unwrap();
    port.write_all(data.as_bytes())
        .map_err(|err| format!("Failed to write to {}: {}", port_name, err))?;
    port.flush()
        .map_err(|err| format!("Failed to flush {}: {}", port_name, err))?;

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(SerialPortManager::default())
        .invoke_handler(tauri::generate_handler![
            greet,
            list_com_ports,
            open_com_port,
            close_com_port,
            write_to_com_port,
            get_stager_config,
            save_stager_config,
            get_selected_ports,
            set_selected_ports,
            set_file_order,
            set_file_selection
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
