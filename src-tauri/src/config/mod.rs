pub mod types;

use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::sync::Mutex;

pub use types::*;

static CONFIG: OnceLock<Mutex<AppConfig>> = OnceLock::new();

/// Get the config directory path (same directory as the executable)
pub fn config_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Get the engines directory path (same directory as the executable)
pub fn engines_dir() -> PathBuf {
    config_dir().join("engines")
}

/// Get the config file path
pub fn config_file_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Initialize the global config (load from disk or use defaults)
pub fn init_config() -> AppConfig {
    let path = config_file_path();
    let config = if path.exists() {
        match std::fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(_) => AppConfig::default(),
        }
    } else {
        AppConfig::default()
    };

    let _ = CONFIG.set(Mutex::new(config.clone()));
    config
}

/// Get a reference to the global config mutex
pub fn get_config_lock() -> &'static Mutex<AppConfig> {
    CONFIG.get_or_init(|| Mutex::new(AppConfig::default()))
}

/// Save config to disk
pub async fn save_config(config: &AppConfig) -> Result<(), String> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("无法创建配置目录: {}", e))?;

    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("序列化配置失败: {}", e))?;

    std::fs::write(config_file_path(), json)
        .map_err(|e| format!("写入配置文件失败: {}", e))?;

    Ok(())
}
