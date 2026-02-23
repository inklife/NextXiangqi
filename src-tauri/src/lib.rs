// Module declarations
pub mod engine;
pub mod capture;
pub mod recognizer;
pub mod linker;
pub mod mouse;
pub mod openbook;
pub mod game;
pub mod config;
pub mod auto_click;
pub mod commands;

use std::path::PathBuf;
use std::sync::Arc;

use simplelog::{CombinedLogger, Config as LogConfig, LevelFilter, WriteLogger};
use tauri::{Manager, Emitter};

use commands::AppState;
use config::save_config;
use engine::types::{EngineConfig, Protocol};
use recognizer::Recognizer;

/// Resolve model path from a filename or relative path like "yolov11.onnx" or "models/yolov11.onnx".
/// Config stores path like "yolov11.onnx" or "models/yolov11.onnx", will search in:
/// - project_root/res/models/ (dev mode, when in target/debug or target/release)
/// - CWD/res/models/ (dev mode fallback)
/// - exe_dir/models/ (production)
/// - resource_dir/models/ (production)
pub fn resolve_model_path_generic(path_str: &str, resource_dir: Option<&PathBuf>) -> Option<PathBuf> {
    log::info!("[resolve_model_path] 开始解析模型路径: {}", path_str);
    
    // Extract filename from path like "models/xxx.onnx" or "xxx.onnx"
    let filename = if path_str.starts_with("models/") {
        path_str.strip_prefix("models/").unwrap()
    } else if path_str.starts_with("models\\") {
        path_str.strip_prefix("models\\").unwrap()
    } else {
        path_str
    };
    
    log::debug!("[resolve_model_path] 提取的文件名: {}", filename);
    
    // Try multiple base directories
    let mut candidates = Vec::new();
    
    // Dev mode: Check if exe is in target/debug or target/release
    if let Ok(exe_path) = std::env::current_exe() {
        log::debug!("[resolve_model_path] 当前 exe 路径: {:?}", exe_path);
        let exe_str = exe_path.to_string_lossy();
        if exe_str.contains("target\\debug") || exe_str.contains("target/debug") ||
           exe_str.contains("target\\release") || exe_str.contains("target/release") {
            log::info!("[resolve_model_path] Dev mode 检测到 (exe 在 target 目录)");
            // Dev mode: use res/models/{filename} from project root
            if let Some(target_debug) = exe_path.parent() {
                if let Some(target_dir) = target_debug.parent() {
                    if let Some(src_tauri) = target_dir.parent() {
                        if let Some(project_root) = src_tauri.parent() {
                            let dev_path = project_root.join("res").join("models").join(filename);
                            log::info!("[resolve_model_path] Dev mode 尝试路径: {:?}", dev_path);
                            if dev_path.exists() {
                                log::info!("[resolve_model_path] ✓ Dev mode 找到模型: {:?}", dev_path);
                                return Some(dev_path);
                            } else {
                                log::warn!("[resolve_model_path] ✗ Dev mode 路径不存在: {:?}", dev_path);
                            }
                            candidates.push(dev_path);
                        }
                    }
                }
            }
        } else {
            log::info!("[resolve_model_path] Production mode (exe 不在 target 目录)");
        }
    }
    
    // Dev mode fallback: CWD/res/models/{filename}
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("res").join("models").join(filename));
    }
    
    // Production: exe_dir/models/{filename}
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            candidates.push(exe_dir.join("models").join(filename));
        }
    }
    
    // Production: resource_dir/models/{filename}
    if let Some(res_dir) = resource_dir {
        candidates.push(res_dir.join("models").join(filename));
    }
    
    // Try as-is if it's an absolute path
    let pb = PathBuf::from(path_str);
    if pb.is_absolute() && pb.exists() {
        log::info!("[resolve_model_path] ✓ 绝对路径存在: {:?}", pb);
        return Some(pb);
    }
    
    // Try all candidates
    log::debug!("[resolve_model_path] 检查 {} 个候选路径", candidates.len());
    for (idx, candidate) in candidates.iter().enumerate() {
        log::debug!("[resolve_model_path] 候选 {}: {:?}", idx + 1, candidate);
        if candidate.exists() {
            log::info!("[resolve_model_path] ✓ 找到模型: {:?}", candidate);
            return Some(candidate.clone());
        }
    }
    
    log::error!("[resolve_model_path] ✗ 所有路径均未找到模型: {}", path_str);
    log::debug!("[resolve_model_path] 尝试过的候选路径: {:?}", candidates);
    None
}

/// Try to find the default model path (for backward compatibility).
fn resolve_model_path(config_path: Option<&str>, resource_dir: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = config_path {
        resolve_model_path_generic(path, resource_dir.as_ref())
    } else {
        // Try default model
        resolve_model_path_generic("yolov11.onnx", resource_dir.as_ref())
    }
}

/// Resolve engine path from a relative path like "engines/xxx.exe".
/// Config stores path like "engines/pikafish-avx2.exe", will search in:
/// - project_root/res/engines/ (dev mode, when in target/debug or target/release)
/// - CWD/res/engines/ (dev mode fallback)
/// - exe_dir/engines/ (production)
/// - resource_dir/engines/ (production)
pub fn resolve_engine_path_generic(path_str: &str, resource_dir: Option<&PathBuf>) -> Option<PathBuf> {
    log::info!("[resolve_engine_path] 开始解析引擎路径: {}", path_str);
    let pb = PathBuf::from(path_str);
    
    // Try multiple base directories
    let mut candidates = Vec::new();
    
    // Dev mode: Check if exe is in target/debug or target/release
    if let Ok(exe_path) = std::env::current_exe() {
        log::debug!("[resolve_engine_path] 当前 exe 路径: {:?}", exe_path);
        let exe_str = exe_path.to_string_lossy();
        if exe_str.contains("target\\debug") || exe_str.contains("target/debug") ||
           exe_str.contains("target\\release") || exe_str.contains("target/release") {
            log::info!("[resolve_engine_path] Dev mode 检测到 (exe 在 target 目录)");
            // Dev mode: use res/{path} from project root
            if let Some(target_debug) = exe_path.parent() {
                if let Some(target_dir) = target_debug.parent() {
                    if let Some(src_tauri) = target_dir.parent() {
                        if let Some(project_root) = src_tauri.parent() {
                            let dev_path = project_root.join("res").join(&pb);
                            log::info!("[resolve_engine_path] Dev mode 尝试路径: {:?}", dev_path);
                            if dev_path.exists() {
                                log::info!("[resolve_engine_path] ✓ Dev mode 找到引擎: {:?}", dev_path);
                                return Some(dev_path);
                            } else {
                                log::warn!("[resolve_engine_path] ✗ Dev mode 路径不存在: {:?}", dev_path);
                            }
                            // Also try as a direct candidate
                            candidates.push(dev_path);
                        }
                    }
                }
            }
        } else {
            log::info!("[resolve_engine_path] Production mode (exe 不在 target 目录)");
        }
    }
    
    // Dev mode fallback: CWD/res/{path}
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("res").join(&pb));
    }
    
    // Production: exe_dir/{path}
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            candidates.push(exe_dir.join(&pb));
        }
    }
    
    // Production: resource_dir/{path}
    if let Some(res_dir) = resource_dir {
        candidates.push(res_dir.join(&pb));
    }
    
    // Try as-is (absolute path or CWD relative, backward compatibility)
    if pb.exists() {
        log::info!("[resolve_engine_path] ✓ 直接路径存在: {:?}", pb);
        return Some(pb);
    }
    
    // Try all candidates
    log::debug!("[resolve_engine_path] 检查 {} 个候选路径", candidates.len());
    for (idx, candidate) in candidates.iter().enumerate() {
        log::debug!("[resolve_engine_path] 候选 {}: {:?}", idx + 1, candidate);
        if candidate.exists() {
            log::info!("[resolve_engine_path] ✓ 找到引擎: {:?}", candidate);
            return Some(candidate.clone());
        }
    }
    
    // Fallback: extract filename and try in standard locations
    if let Some(filename) = pb.file_name().and_then(|n| n.to_str()) {
        // Dev mode: try project_root/res/engines/{filename}
        if let Ok(exe_path) = std::env::current_exe() {
            let exe_str = exe_path.to_string_lossy();
            if exe_str.contains("target\\debug") || exe_str.contains("target/debug") ||
               exe_str.contains("target\\release") || exe_str.contains("target/release") {
                if let Some(target_debug) = exe_path.parent() {
                    if let Some(target_dir) = target_debug.parent() {
                        if let Some(src_tauri) = target_dir.parent() {
                            if let Some(project_root) = src_tauri.parent() {
                                let candidate = project_root.join("res").join("engines").join(filename);
                                if candidate.exists() {
                                    return Some(candidate);
                                }
                            }
                        }
                    }
                }
            }
        }
        
        // Tauri resource directory
        if let Some(res_dir) = resource_dir {
            let candidate = res_dir.join("engines").join(filename);
            if candidate.exists() {
                return Some(candidate);
            }
        }
        
        // Next to the executable
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                let candidate = exe_dir.join("engines").join(filename);
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }
        
        // Current working directory (dev mode fallback)
        if let Ok(cwd) = std::env::current_dir() {
            let candidate = cwd.join("res").join("engines").join(filename);
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    
    log::error!("[resolve_engine_path] ✗ 所有路径均未找到引擎: {}", path_str);
    log::debug!("[resolve_engine_path] 尝试过的候选路径: {:?}", candidates);
    None
}

/// Try to find the bundled pikafish engine.
fn resolve_engine_path(resource_dir: Option<&PathBuf>) -> Option<PathBuf> {
    resolve_engine_path_generic("engines/pikafish-avx2.exe", resource_dir)
}

/// Maximum log file size before cleanup (20MB)
const MAX_LOG_SIZE_BYTES: u64 = 20 * 1024 * 1024;

/// Check log file size and clear it if it exceeds the limit.
/// Returns true if the log was cleared, false otherwise.
fn check_and_clear_log_if_needed(log_path: &PathBuf) -> bool {
    if let Ok(metadata) = std::fs::metadata(log_path) {
        let file_size = metadata.len();
        if file_size > MAX_LOG_SIZE_BYTES {
            eprintln!("[NextXiangqi] 日志文件过大 ({:.2} MB)，正在清空...", file_size as f64 / (1024.0 * 1024.0));
            // Clear the log file by truncating it
            if let Err(e) = std::fs::write(log_path, "") {
                eprintln!("[NextXiangqi] 清空日志文件失败: {}", e);
                return false;
            }
            eprintln!("[NextXiangqi] 日志文件已清空");
            return true;
        }
    }
    false
}

/// Resolve log file path. Prefer executable directory (program directory),
/// then fallback to current working directory.
fn resolve_log_file_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            return exe_dir.join("nextxiangqi.log");
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        return cwd.join("nextxiangqi.log");
    }

    PathBuf::from("nextxiangqi.log")
}

fn init_logging() -> PathBuf {
    let primary = resolve_log_file_path();
    let level = if cfg!(debug_assertions) {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    };

    if let Some(parent) = primary.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    // Check and clear log file if it's too large
    check_and_clear_log_if_needed(&primary);

    let try_init = |path: &PathBuf| -> Result<(), Box<dyn std::error::Error>> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;

        CombinedLogger::init(vec![WriteLogger::new(level, LogConfig::default(), file)])
            .map_err(|e| format!("初始化日志失败: {}", e).into())
    };

    if try_init(&primary).is_ok() {
        return primary;
    }

    let fallback = std::env::temp_dir().join("nextxiangqi.log");
    if let Some(parent) = fallback.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Also check fallback log file
    check_and_clear_log_if_needed(&fallback);
    let _ = try_init(&fallback);
    fallback
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let log_path = init_logging();
    eprintln!("[NextXiangqi] 日志文件: {}", log_path.display());
    log::info!("日志系统已初始化: {}", log_path.display());

    // Initialize config
    let app_config = config::init_config();
    let app_state = AppState::new(app_config);

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .setup(|app| {
            // Load and apply window size from config
            let state: tauri::State<AppState> = app.state();
            let (window_width, window_height) = {
                let config = state.config.blocking_lock();
                (config.ui.window_width, config.ui.window_height)
            };

            // Apply saved window size
            if let (Some(width), Some(height)) = (window_width, window_height) {
                if let Some(window) = app.get_webview_window("main") {
                    let size = tauri::LogicalSize {
                        width,
                        height,
                    };
                    let _ = window.set_size(tauri::Size::Logical(size));
                    log::info!("已应用保存的窗口大小 (逻辑): {}x{}", width, height);
                }
            }

            // Listen for window resize events and save to config
            if let Some(window) = app.get_webview_window("main") {
                let app_handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::Resized(physical_size) = event {
                        let app_handle = app_handle.clone();
                        
                        // 获取窗口以访问 scale_factor
                        if let Some(window) = app_handle.get_webview_window("main") {
                            let scale_factor = window.scale_factor().unwrap_or(1.0);
                            
                            // 转换为逻辑尺寸
                            let width = physical_size.width as f64 / scale_factor;
                            let height = physical_size.height as f64 / scale_factor;
                            
                            // Apply minimum window size constraints (逻辑尺寸)
                            const MIN_WIDTH: f64 = 900.0;
                            const MIN_HEIGHT: f64 = 600.0;
                            let width = width.max(MIN_WIDTH);
                            let height = height.max(MIN_HEIGHT);
                        
                            // Save window size in background
                            tauri::async_runtime::spawn(async move {
                                let state = app_handle.state::<AppState>();
                                let mut config = state.config.lock().await;
                                config.ui.window_width = Some(width);
                                config.ui.window_height = Some(height);
                                let config_clone = config.clone();
                                drop(config); // Release lock before async save
                                
                                if let Err(e) = save_config(&config_clone).await {
                                    log::warn!("保存窗口大小失败: {}", e);
                                }
                            });
                        }
                    }
                });
            }

            // Auto-load YOLO model on startup
            let (config_model_path, onnx_threads) = {
                let config = state.config.blocking_lock();
                (config.model_path.clone(), config.onnx_threads)
            };

            let resource_dir = app.path().resource_dir().ok();

            // Auto-register bundled pikafish engine if no engines configured
            {
                let mut config = state.config.blocking_lock();
                if config.engine.engines.is_empty() {
                    if let Some(engine_path) = resolve_engine_path(resource_dir.as_ref()) {
                        // Store relative path (same format as model path)
                        let engine_cfg = EngineConfig {
                            id: "builtin-pikafish".to_string(),
                            name: "Pikafish (内置)".to_string(),
                            path: "engines/pikafish-avx2.exe".to_string(),
                            protocol: Protocol::UCI,
                            options: std::collections::HashMap::new(),
                        };
                        config.engine.engines.push(engine_cfg);
                        config.engine.active_engine_id = Some("builtin-pikafish".to_string());
                        // Save config async in background
                        let config_clone = config.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = save_config(&config_clone).await;
                        });
                        eprintln!("[NextXiangqi] 已自动注册内置引擎: {}", engine_path.display());
                    }
                } else {
                    // Update built-in engine path if it exists (keep it relative, same format as model)
                    if let Some(engine) = config.engine.engines.iter_mut().find(|e| e.id == "builtin-pikafish") {
                        // Ensure the path is in the correct format
                        let relative_path = "engines/pikafish-avx2.exe";
                        if engine.path != relative_path {
                            engine.path = relative_path.to_string();
                            let config_clone = config.clone();
                            tauri::async_runtime::spawn(async move {
                                let _ = save_config(&config_clone).await;
                            });
                            eprintln!("[NextXiangqi] 已更新内置引擎路径为相对路径: {}", relative_path);
                        }
                    }
                }
            }

            let app_handle = app.handle().clone();

            // Spawn model loading in background so it doesn't block app startup
            tauri::async_runtime::spawn(async move {
                let model_path = resolve_model_path(
                    config_model_path.as_deref(),
                    resource_dir,
                );
                if let Some(path) = model_path {
                    match Recognizer::load(&path, onnx_threads) {
                        Ok(rec) => {
                            let provider_info = rec.provider.clone();
                            let state = app_handle.state::<AppState>();
                            *state.recognizer.lock().await = Some(Arc::new(rec));
                            eprintln!("[NextXiangqi] YOLO模型已自动加载: {} [{}]", path.display(), provider_info);
                            log::info!("YOLO模型已自动加载: {} [{}]", path.display(), provider_info);
                        }
                        Err(e) => {
                            eprintln!("[NextXiangqi] YOLO模型加载失败: {} - {}", path.display(), e);
                            log::error!("YOLO模型加载失败: {} - {}", path.display(), e);
                        }
                    }
                } else {
                    eprintln!("[NextXiangqi] 未找到YOLO模型文件，请手动加载");
                }
            });

            // Auto-start engine on startup
            let app_handle_for_engine = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = app_handle_for_engine.state::<AppState>();
                
                // Get active engine config
                let engine_config = {
                    let config = state.config.lock().await;
                    if let Some(ref engine_id) = config.engine.active_engine_id {
                        config.engine.engines.iter()
                            .find(|e| &e.id == engine_id)
                            .cloned()
                    } else {
                        None
                    }
                };
                
                if let Some(engine_cfg) = engine_config {
                    log::info!("启动时自动加载引擎: {} ({})", engine_cfg.name, engine_cfg.path);
                    
                    // Resolve engine path (supports dev mode and production)
                    let resource_dir = app_handle_for_engine.path().resource_dir().ok();
                    let engine_path = match resolve_engine_path_generic(&engine_cfg.path, resource_dir.as_ref()) {
                        Some(path) => path,
                        None => {
                            let err_msg = format!("找不到引擎文件: {}", engine_cfg.path);
                            eprintln!("[NextXiangqi] {}", err_msg);
                            log::error!("{}", err_msg);
                            return;
                        }
                    };
                    
                    match engine::process::EngineProcess::spawn(engine_path).await {
                        Ok(engine) => {
                            match engine.init().await {
                                Ok(_) => {
                                    // Start event forwarding task
                                    let mut event_rx = engine.subscribe();
                                    let app_clone = app_handle_for_engine.clone();
                                    tokio::spawn(async move {
                                        while let Ok(event) = event_rx.recv().await {
                                            let _ = app_clone.emit("engine-event", &event);
                                        }
                                    });

                                    // Store the engine
                                    {
                                        let mut engine_lock = state.engine.lock().await;
                                        *engine_lock = Some(engine);
                                    }
                                    
                                    eprintln!("[NextXiangqi] 引擎已自动启动: {}", engine_cfg.name);
                                    log::info!("引擎已自动启动: {}", engine_cfg.name);
                                }
                                Err(e) => {
                                    eprintln!("[NextXiangqi] 引擎初始化失败: {}", e);
                                    log::error!("引擎初始化失败: {}", e);
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("[NextXiangqi] 引擎启动失败: {}", e);
                            log::error!("引擎启动失败: {}", e);
                        }
                    }
                } else {
                    log::debug!("未配置活动引擎，跳过自动启动");
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Config
            commands::get_config,
            commands::save_config_cmd,
            commands::update_linker_config,
            // Engine management
            commands::add_engine,
            commands::remove_engine,
            commands::get_engines,
            commands::start_engine,
            commands::stop_engine,
            commands::test_engine,
            commands::engine_set_option,
            commands::engine_new_game,
            commands::engine_go,
            commands::engine_stop,
            commands::engine_go_ponder,
            commands::engine_ponderhit,
            commands::engine_ban_moves,
            commands::get_engine_state,
            // Game
            commands::get_game_state,
            commands::set_position_from_fen,
            commands::get_linker_state,
            // Capture
            commands::list_windows,
            commands::screenshot_window,
            // Recognizer
            commands::load_model,
            commands::get_model_status,
            commands::list_model_files,
            commands::list_engine_files,
            commands::copy_engine_to_local,
            commands::get_engine_path,
            commands::recognize_window,
            // Linker
            commands::start_linker,
            commands::stop_linker,
            commands::pause_linker,
            commands::resume_linker,
            // Auto-click
            commands::start_auto_click,
            commands::stop_auto_click,
            commands::update_auto_click_config,
            // Openbook
            commands::query_cloud_book,
            commands::select_book_move_cmd,
            // Profiles
            commands::get_profiles,
            commands::save_profile,
            commands::load_profile,
            commands::delete_profile,
            // Images
            commands::save_xupan_image,
            commands::list_xupan_images,
            commands::get_xupan_image_path,
            commands::delete_xupan_image,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
