/// Tauri IPC command handlers
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex;

use crate::auto_click::AutoClickController;
use crate::capture::{self, CaptureMode, WindowInfo};
use crate::config::{self, AppConfig};
use crate::engine::process::{EngineProcess, GoParams};
use crate::engine::types::{EngineConfig, EngineState, Protocol};
use crate::game::types::GameState;
use crate::linker::{LinkerController, LinkerState};
use crate::openbook;
use crate::openbook::types::BookMove;
use crate::recognizer::Recognizer;

/// Engine restart rate limiter (60-second window)
#[derive(Debug)]
pub struct EngineRestartLimiter {
    restart_times: Vec<std::time::Instant>,
    window_duration: std::time::Duration,
    max_restarts: usize,
}

impl EngineRestartLimiter {
    pub fn new() -> Self {
        Self {
            restart_times: Vec::new(),
            window_duration: std::time::Duration::from_secs(60),
            max_restarts: 2,
        }
    }

    /// Record a restart and return true if limit exceeded
    pub fn record_restart(&mut self) -> bool {
        let now = std::time::Instant::now();
        // Remove old entries outside the window
        self.restart_times.retain(|&t| now.duration_since(t) < self.window_duration);
        // Add current restart
        self.restart_times.push(now);
        // Check if exceeded limit
        self.restart_times.len() > self.max_restarts
    }

    /// Get current restart count in window
    pub fn current_count(&mut self) -> usize {
        let now = std::time::Instant::now();
        self.restart_times.retain(|&t| now.duration_since(t) < self.window_duration);
        self.restart_times.len()
    }

    /// Reset restart history (e.g., after switching YOLO model)
    pub fn reset(&mut self) {
        self.restart_times.clear();
    }
}

/// Shared application state
pub struct AppState {
    pub config: Arc<Mutex<AppConfig>>,
    /// Engine process - Arc so linker can also hold a reference.
    pub engine: Arc<Mutex<Option<EngineProcess>>>,
    /// Game state - Arc so linker can also hold a reference.
    pub game: Arc<Mutex<GameState>>,
    /// Linker controller (state machine + main loop).
    pub linker: LinkerController,
    /// Loaded ONNX recognizer (None until model path is set).
    pub recognizer: Arc<Mutex<Option<Arc<Recognizer>>>>,
    /// Auto-click controller for automatic game continuation.
    pub auto_click: AutoClickController,
    /// Engine restart rate limiter (shared across linker sessions).
    pub engine_restart_limiter: Arc<Mutex<EngineRestartLimiter>>,
}

impl AppState {
    pub fn new(config: AppConfig) -> Self {
        let game = Arc::new(Mutex::new(GameState::default()));
        let linker = LinkerController::new(game.clone());
        Self {
            config: Arc::new(Mutex::new(config)),
            engine: Arc::new(Mutex::new(None)),
            game,
            linker,
            recognizer: Arc::new(Mutex::new(None)),
            auto_click: AutoClickController::new(),
            engine_restart_limiter: Arc::new(Mutex::new(EngineRestartLimiter::new())),
        }
    }
}

// ===== Config Commands =====

#[tauri::command]
pub async fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    let config = state.config.lock().await;
    Ok(config.clone())
}

#[tauri::command]
pub async fn save_config_cmd(
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<(), String> {
    config::save_config(&config).await?;
    let mut current = state.config.lock().await;
    *current = config;
    Ok(())
}

#[tauri::command]
pub async fn update_linker_config(
    state: State<'_, AppState>,
    linker: config::types::LinkerConfig,
) -> Result<(), String> {
    let mut config = state.config.lock().await;
    config.linker = linker;
    config::save_config(&config).await?;
    Ok(())
}

// ===== Engine Commands =====

#[tauri::command]
pub async fn add_engine(
    state: State<'_, AppState>,
    name: String,
    path: String,
) -> Result<EngineConfig, String> {
    let id = uuid_simple();
    // Strip surrounding whitespace and quotes that Windows users sometimes paste
    let clean_path = path.trim().trim_matches('"').trim_matches('\'').trim();
    
    // Store path in the same format as model_path (res/engines/)
    let store_path = clean_path.to_string();
    
    let engine_config = EngineConfig {
        id: id.clone(),
        name,
        path: store_path,
        protocol: Protocol::Unknown,
        options: HashMap::new(),
    };

    let mut config = state.config.lock().await;
    config.engine.engines.push(engine_config.clone());
    config::save_config(&config).await?;

    Ok(engine_config)
}

#[tauri::command]
pub async fn remove_engine(
    state: State<'_, AppState>,
    engine_id: String,
) -> Result<(), String> {
    let mut config = state.config.lock().await;
    config.engine.engines.retain(|e| e.id != engine_id);
    if config.engine.active_engine_id.as_deref() == Some(&engine_id) {
        config.engine.active_engine_id = None;
    }
    config::save_config(&config).await?;
    Ok(())
}

#[tauri::command]
pub async fn get_engines(
    state: State<'_, AppState>,
) -> Result<Vec<EngineConfig>, String> {
    let config = state.config.lock().await;
    Ok(config.engine.engines.clone())
}

#[tauri::command]
pub async fn start_engine(
    app: AppHandle,
    state: State<'_, AppState>,
    engine_id: String,
) -> Result<(), String> {
    // Stop existing engine if any
    {
        let mut engine_lock = state.engine.lock().await;
        if let Some(engine) = engine_lock.take() {
            let _ = engine.quit().await;
        }
    }

    // Find the engine config and resolve the path
    let engine_path = {
        let config = state.config.lock().await;
        let engine_cfg = config
            .engine
            .engines
            .iter()
            .find(|e| e.id == engine_id)
            .ok_or_else(|| format!("未找到引擎 {}", engine_id))?;
        
        // Get resource directory for path resolution
        let resource_dir = app.path().resource_dir().ok();
        
        // Resolve the engine path (supports relative paths and filenames)
        crate::resolve_engine_path_generic(&engine_cfg.path, resource_dir.as_ref())
            .ok_or_else(|| format!("找不到引擎文件: {}", engine_cfg.path))?
    };

    // Spawn the engine process
    let engine = EngineProcess::spawn(engine_path).await?;
    engine.init().await?;

    // Start event forwarding task
    let mut event_rx = engine.subscribe();
    let app_clone = app.clone();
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

    // Update active engine ID
    {
        let mut config = state.config.lock().await;
        config.engine.active_engine_id = Some(engine_id);
        let _ = config::save_config(&config).await;
    }

    Ok(())
}

#[tauri::command]
pub async fn stop_engine(state: State<'_, AppState>) -> Result<(), String> {
    let mut engine_lock = state.engine.lock().await;
    if let Some(engine) = engine_lock.take() {
        engine.quit().await?;
    }
    Ok(())
}

/// Test if an engine can be started and run a simple position
#[tauri::command]
pub async fn test_engine(
    _state: State<'_, AppState>,
    engine_path: String,
) -> Result<String, String> {
    use crate::engine::process::{EngineProcess, EngineEvent, GoParams};
    
    log::info!("开始测试引擎: {}", engine_path);
    
    // Try to spawn the engine
    let engine = EngineProcess::spawn(std::path::PathBuf::from(&engine_path))
        .await
        .map_err(|e| format!("引擎启动失败: {}", e))?;
    
    log::info!("引擎进程已启动");
    
    // Try to initialize
    let protocol = engine.init().await
        .map_err(|e| format!("引擎初始化失败: {}", e))?;
    
    log::info!("引擎初始化成功，协议: {:?}", protocol);
    
    // Wait for ready
    engine.wait_ready().await
        .map_err(|e| format!("引擎准备失败: {}", e))?;
    
    log::info!("引擎已准备就绪");
    
    // Set a simple starting position
    engine.set_position(
        "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1",
        &[]
    ).await
    .map_err(|e| format!("设置局面失败: {}", e))?;
    
    log::info!("局面设置成功");
    
    // Subscribe to events
    let mut rx = engine.subscribe();
    
    // Ask engine to analyze briefly
    engine.go(GoParams {
        movetime: Some(100),
        depth: None,
        infinite: false,
    }).await
    .map_err(|e| format!("启动分析失败: {}", e))?;
    
    log::info!("等待引擎响应...");
    
    // Wait for bestmove or error
    let timeout = tokio::time::Duration::from_secs(5);
    match tokio::time::timeout(timeout, async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::BestMove { bestmove, .. }) => {
                    return Ok(format!("测试成功！引擎返回走法: {}", bestmove.bestmove));
                }
                Ok(EngineEvent::Error { message }) => {
                    return Err(format!("引擎错误: {}", message));
                }
                Ok(_) => continue,
                Err(_) => return Err("引擎事件通道关闭".to_string()),
            }
        }
    }).await {
        Ok(result) => {
            let _ = engine.quit().await;
            result
        }
        Err(_) => {
            let _ = engine.quit().await;
            Err("引擎响应超时".to_string())
        }
    }
}

#[tauri::command]
pub async fn engine_set_option(
    state: State<'_, AppState>,
    name: String,
    value: String,
) -> Result<(), String> {
    let engine_lock = state.engine.lock().await;
    let engine = engine_lock.as_ref().ok_or("引擎未启动")?;
    engine.set_option(&name, &value).await
}

#[tauri::command]
pub async fn engine_new_game(state: State<'_, AppState>) -> Result<(), String> {
    let engine_lock = state.engine.lock().await;
    let engine = engine_lock.as_ref().ok_or("引擎未启动")?;
    engine.new_game().await
}

#[tauri::command]
pub async fn engine_go(
    state: State<'_, AppState>,
    fen: String,
    moves: Vec<String>,
    movetime: Option<u64>,
    depth: Option<u32>,
) -> Result<(), String> {
    let engine_lock = state.engine.lock().await;
    let engine = engine_lock.as_ref().ok_or("引擎未启动")?;

    engine
        .set_position(&fen, &moves)
        .await?;

    engine
        .go(GoParams {
            movetime,
            depth,
            infinite: movetime.is_none() && depth.is_none(),
        })
        .await
}

#[tauri::command]
pub async fn engine_stop(state: State<'_, AppState>) -> Result<(), String> {
    let engine_lock = state.engine.lock().await;
    if let Some(engine) = engine_lock.as_ref() {
        engine.stop().await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn engine_go_ponder(
    state: State<'_, AppState>,
    fen: String,
    moves: Vec<String>,
    movetime: Option<u64>,
    depth: Option<u32>,
) -> Result<(), String> {
    let engine_lock = state.engine.lock().await;
    let engine = engine_lock.as_ref().ok_or("引擎未启动")?;

    engine.set_position(&fen, &moves).await?;

    engine
        .go_ponder(GoParams {
            movetime,
            depth,
            infinite: movetime.is_none() && depth.is_none(),
        })
        .await
}

#[tauri::command]
pub async fn engine_ponderhit(state: State<'_, AppState>) -> Result<(), String> {
    let engine_lock = state.engine.lock().await;
    let engine = engine_lock.as_ref().ok_or("引擎未启动")?;
    engine.ponderhit().await
}

#[tauri::command]
pub async fn engine_ban_moves(
    state: State<'_, AppState>,
    moves: Vec<String>,
) -> Result<(), String> {
    let engine_lock = state.engine.lock().await;
    let engine = engine_lock.as_ref().ok_or("引擎未启动")?;
    engine.ban_moves(moves).await
}

#[tauri::command]
pub async fn get_engine_state(state: State<'_, AppState>) -> Result<EngineState, String> {
    let engine_lock = state.engine.lock().await;
    match engine_lock.as_ref() {
        Some(engine) => Ok(engine.get_state().await),
        None => Ok(EngineState::Stopped),
    }
}

// ===== Game Commands =====

#[tauri::command]
pub async fn get_game_state(state: State<'_, AppState>) -> Result<GameState, String> {
    let game = state.game.lock().await;
    Ok(game.clone())
}

#[tauri::command]
pub async fn set_position_from_fen(
    state: State<'_, AppState>,
    fen: String,
) -> Result<GameState, String> {
    let new_game = GameState::from_fen(&fen)?;
    let mut game = state.game.lock().await;
    *game = new_game.clone();
    Ok(new_game)
}

#[tauri::command]
pub async fn get_linker_state(state: State<'_, AppState>) -> Result<LinkerState, String> {
    Ok(state.linker.current_state().await)
}

// ===== Capture Commands =====

/// List all visible windows.
#[tauri::command]
pub async fn list_windows(_state: State<'_, AppState>) -> Result<Vec<WindowInfo>, String> {
    Ok(capture::enumerate_windows())
}

/// Take a screenshot of the specified window and return it as a base64-encoded PNG.
#[tauri::command]
pub async fn screenshot_window(
    _state: State<'_, AppState>,
    hwnd: u64,
    mode: CaptureMode,
) -> Result<String, String> {
    let img = capture::capture_window(hwnd, mode).map_err(|e| e.to_string())?;

    // Encode as PNG bytes then base64
    let dyn_img = image::DynamicImage::ImageRgba8(img.to_rgba_image());
    let mut buf = Vec::new();
    dyn_img
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;

    Ok(base64_encode(&buf))
}

// ===== Recognizer Commands =====

/// Load (or reload) the ONNX model.
/// Accepts either a filename like "yolov11.onnx" or a path like "models/yolov11.onnx".
#[tauri::command]
pub async fn load_model(
    app: AppHandle,
    state: State<'_, AppState>,
    model_path: String,
) -> Result<(), String> {
    log::info!("[load_model] 请求加载模型: {}", model_path);
    
    // Use resolve_model_path_generic to find the actual file
    let resource_dir = app.path().resource_dir().ok();
    let actual_path = crate::resolve_model_path_generic(&model_path, resource_dir.as_ref())
        .ok_or_else(|| {
            log::error!("[load_model] 找不到模型文件: {}", model_path);
            format!("模型文件不存在: {}", model_path)
        })?;
    
    eprintln!("[load_model] Loading model from: {:?}", actual_path);
    log::info!("[load_model] 实际路径: {:?}", actual_path);
    
    let threads = state.config.lock().await.onnx_threads;
    let rec = Recognizer::load(&actual_path, threads).map_err(|e| e.to_string())?;
    let provider_info = rec.provider.clone();
    eprintln!("[load_model] Model loaded successfully with {}", provider_info);
    log::info!("YOLO 模型已加载: {} [{}]", model_path, provider_info);
    *state.recognizer.lock().await = Some(Arc::new(rec));

    // Save model path in config (store only filename, not full path)
    // Extract filename from path like "models/xxx.onnx" or just "xxx.onnx"
    let filename_to_save = if model_path.starts_with("models/") || model_path.starts_with("models\\") {
        model_path.strip_prefix("models/")
            .or_else(|| model_path.strip_prefix("models\\"))
            .unwrap_or(&model_path)
            .to_string()
    } else {
        model_path.clone()
    };
    
    let mut config = state.config.lock().await;
    config.model_path = Some(filename_to_save.clone());
    let _ = config::save_config(&config).await;
    log::info!("[load_model] 保存到配置的路径: {}", filename_to_save);

    Ok(())
}

/// Check whether a YOLO model is currently loaded and return the configured path + provider.
#[tauri::command]
pub async fn get_model_status(
    state: State<'_, AppState>,
) -> Result<(bool, Option<String>, Option<String>), String> {
    let rec_lock = state.recognizer.lock().await;
    let (loaded, provider) = match rec_lock.as_ref() {
        Some(rec) => (true, Some(rec.provider.clone())),
        None => (false, None),
    };
    drop(rec_lock);
    let path = state.config.lock().await.model_path.clone();
    Ok((loaded, path, provider))
}

/// List all .onnx model files in the res/models/ directory.
#[tauri::command]
pub async fn list_model_files(app: AppHandle) -> Result<Vec<String>, String> {
    // Try multiple possible paths (dev vs production)
    let mut possible_paths = vec![
        // Development: from src-tauri/ working directory
        PathBuf::from("../res/models"),
        // Alternative dev path
        PathBuf::from("res/models"),
    ];
    
    // Production: from resource dir
    if let Ok(resource_dir) = app.path().resource_dir() {
        possible_paths.push(resource_dir.join("models"));
    }
    
    let mut models_dir: Option<PathBuf> = None;
    for path in possible_paths {
        eprintln!("[list_model_files] Checking path: {:?}", path);
        if path.exists() && path.is_dir() {
            eprintln!("[list_model_files] Found valid directory: {:?}", path);
            models_dir = Some(path);
            break;
        }
    }
    
    let models_dir = match models_dir {
        Some(dir) => dir,
        None => {
            eprintln!("[list_model_files] No valid models directory found");
            return Ok(Vec::new());
        }
    };
    
    let mut models = Vec::new();
    
    match std::fs::read_dir(&models_dir) {
        Ok(entries) => {
            for entry in entries {
                if let Ok(entry) = entry {
                    let path = entry.path();
                    if path.is_file() {
                        if let Some(ext) = path.extension() {
                            if ext == "onnx" {
                                if let Some(file_name) = path.file_name() {
                                    if let Some(name_str) = file_name.to_str() {
                                        eprintln!("[list_model_files] Found model: {}", name_str);
                                        models.push(name_str.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("[list_model_files] Failed to read directory: {}", e);
            return Err(format!("Failed to read models directory: {}", e));
        }
    }
    
    models.sort();
    eprintln!("[list_model_files] Returning {} models", models.len());
    Ok(models)
}

/// List all engine executable files in the res/engines/ directory.
#[tauri::command]
pub async fn list_engine_files(app: AppHandle) -> Result<Vec<String>, String> {
    // Try multiple possible paths (dev vs production)
    let mut possible_paths = vec![
        // Development: from src-tauri/ working directory
        PathBuf::from("../res/engines"),
        // Alternative dev path
        PathBuf::from("res/engines"),
    ];
    
    // Production: from resource dir
    if let Ok(resource_dir) = app.path().resource_dir() {
        possible_paths.push(resource_dir.join("engines"));
    }

    // Also check next to executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            possible_paths.push(exe_dir.join("engines"));
        }
    }
    
    let mut engines_dir: Option<PathBuf> = None;
    for path in possible_paths {
        eprintln!("[list_engine_files] Checking path: {:?}", path);
        if path.exists() && path.is_dir() {
            eprintln!("[list_engine_files] Found valid directory: {:?}", path);
            engines_dir = Some(path);
            break;
        }
    }
    
    let engines_dir = match engines_dir {
        Some(dir) => dir,
        None => {
            eprintln!("[list_engine_files] No valid engines directory found");
            return Ok(Vec::new());
        }
    };
    
    let mut engines = Vec::new();
    
    match std::fs::read_dir(&engines_dir) {
        Ok(entries) => {
            for entry in entries {
                if let Ok(entry) = entry {
                    let path = entry.path();
                    if path.is_file() {
                        if let Some(ext) = path.extension() {
                            // Support .exe on Windows and binaries without extension on Unix
                            if ext == "exe" || cfg!(unix) {
                                if let Some(file_name) = path.file_name() {
                                    if let Some(name_str) = file_name.to_str() {
                                        eprintln!("[list_engine_files] Found engine: {}", name_str);
                                        engines.push(name_str.to_string());
                                    }
                                }
                            }
                        } else if cfg!(unix) {
                            // On Unix, also check files without extension (might be executable)
                            if let Some(file_name) = path.file_name() {
                                if let Some(name_str) = file_name.to_str() {
                                    eprintln!("[list_engine_files] Found engine: {}", name_str);
                                    engines.push(name_str.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("[list_engine_files] Failed to read directory: {}", e);
            return Err(format!("Failed to read engines directory: {}", e));
        }
    }
    
    engines.sort();
    eprintln!("[list_engine_files] Returning {} engines", engines.len());
    Ok(engines)
}

/// Copy an engine file (and associated .nnue files) to the engines directory.
/// Returns the new path where the engine was copied.
#[tauri::command]
pub async fn copy_engine_to_local(source_path: String) -> Result<String, String> {
    use std::fs;
    
    let source = PathBuf::from(&source_path);
    
    // Validate source file exists
    if !source.exists() {
        return Err(format!("引擎文件不存在: {}", source_path));
    }
    if !source.is_file() {
        return Err(format!("不是有效的文件: {}", source_path));
    }
    
    // Get engines directory (same level as executable, like config file)
    let engines_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("engines")))
        .unwrap_or_else(|| PathBuf::from("./engines"));
    
    // Create engines directory if it doesn't exist
    fs::create_dir_all(&engines_dir)
        .map_err(|e| format!("无法创建引擎目录: {}", e))?;
    
    // Get the filename
    let filename = source.file_name()
        .ok_or_else(|| "无法获取文件名".to_string())?;
    
    let dest = engines_dir.join(filename);
    
    // Copy the engine file
    eprintln!("[copy_engine_to_local] Copying {} to {:?}", source_path, dest);
    fs::copy(&source, &dest)
        .map_err(|e| format!("复制引擎文件失败: {}", e))?;
    
    // Look for .nnue files in the same directory as the source
    if let Some(source_dir) = source.parent() {
        match fs::read_dir(source_dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        if let Some(ext) = path.extension() {
                            if ext.eq_ignore_ascii_case("nnue") {
                                if let Some(nnue_filename) = path.file_name() {
                                    let nnue_dest = engines_dir.join(nnue_filename);
                                    eprintln!("[copy_engine_to_local] Copying NNUE file: {:?} to {:?}", path, nnue_dest);
                                    if let Err(e) = fs::copy(&path, &nnue_dest) {
                                        eprintln!("[copy_engine_to_local] Warning: Failed to copy NNUE file: {}", e);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("[copy_engine_to_local] Warning: Failed to read source directory for NNUE files: {}", e);
            }
        }
    }
    
    // Return relative path in the same format as model_path (engines/)
    let filename = dest.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "无法获取文件名".to_string())?;
    
    Ok(format!("engines/{}", filename))
}

/// Get the relative path for an engine file (for storing in config).
#[tauri::command]
pub async fn get_engine_path(filename: String) -> Result<String, String> {
    let engines_dir = crate::config::engines_dir();
    let engine_path = engines_dir.join(&filename);
    
    if !engine_path.exists() {
        return Err(format!("引擎文件不存在: {}", filename));
    }
    
    // Return relative path in the same format as model_path (engines/)
    Ok(format!("engines/{}", filename))
}

/// Run a one-shot recognition on a window and return the detected FEN.
#[tauri::command]
pub async fn recognize_window(
    state: State<'_, AppState>,
    hwnd: u64,
    mode: CaptureMode,
) -> Result<Option<crate::recognizer::BoardRecognition>, String> {
    let rec_lock = state.recognizer.lock().await;
    let rec = rec_lock.as_ref().ok_or("识别器未加载，请先设置模型路径")?;

    let img = capture::capture_window(hwnd, mode).map_err(|e| e.to_string())?;
    rec.recognize(&img).map_err(|e| e.to_string())
}

// ===== Linker Commands =====

/// Start the linker loop.
#[tauri::command]
pub async fn start_linker(
    app: AppHandle,
    state: State<'_, AppState>,
    hwnd: u64,
    my_turn_first: bool,
) -> Result<(), String> {
    // Check recognizer is loaded
    {
        let rec_lock = state.recognizer.lock().await;
        if rec_lock.is_none() {
            return Err("识别器未加载，请先设置模型路径".to_string());
        }
    }

    // Auto-start the active engine if not already running
    {
        let engine_running = state.engine.lock().await.is_some();
        if !engine_running {
            let config = state.config.lock().await;
            let engine_id = config.engine.active_engine_id.clone()
                .or_else(|| config.engine.engines.first().map(|e| e.id.clone()));
            if let Some(eid) = engine_id {
                let engine_cfg = config.engine.engines.iter().find(|e| e.id == eid).cloned();
                drop(config);
                if let Some(ecfg) = engine_cfg {
                    // Strip surrounding quotes that may have been stored accidentally
                    let raw_path = ecfg.path.trim().trim_matches('"').trim_matches('\'').trim().to_string();
                    let engine_path = PathBuf::from(&raw_path);
                    if engine_path.exists() {
                        match EngineProcess::spawn(engine_path).await {
                            Ok(engine) => {
                                // Subscribe BEFORE init() so we never miss the Ready event
                                let mut ready_rx = engine.subscribe();
                                let _ = engine.init().await;
                                // Forward engine events to frontend
                                let mut fwd_rx = engine.subscribe();
                                let app_fwd = app.clone();
                                tokio::spawn(async move {
                                    while let Ok(event) = fwd_rx.recv().await {
                                        let _ = app_fwd.emit("engine-event", &event);
                                    }
                                });
                                *state.engine.lock().await = Some(engine);
                                eprintln!("[NextXiangqi] 连线器已自动启动引擎: {}", ecfg.name);
                                // Wait for engine Ready event (max 5 s)
                                let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
                                loop {
                                    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                                    if remaining.is_zero() {
                                        eprintln!("[NextXiangqi] 等待引擎就绪超时，继续启动连线");
                                        break;
                                    }
                                    match tokio::time::timeout(remaining, ready_rx.recv()).await {
                                        Ok(Ok(crate::engine::process::EngineEvent::Ready { .. })) => {
                                            eprintln!("[NextXiangqi] 引擎已就绪");
                                            break;
                                        }
                                        Ok(Ok(_)) => {}
                                        _ => break,
                                    }
                                }
                            }
                            Err(e) => {
                                eprintln!("[NextXiangqi] 自动启动引擎失败: {}", e);
                            }
                        }
                    }
                }
            }
        }
    }

    let config = {
        let cfg = state.config.lock().await;
        cfg.clone()
    };

    // Save hwnd to config for auto-click
    {
        let mut cfg = state.config.lock().await;
        cfg.linker.last_hwnd = Some(hwnd);
        let _ = crate::config::save_config(&cfg).await;
    }

    // Start auto-click monitor thread if not already running
    if let Ok(pics_dir) = resolve_pics_dir(&app) {
        let _ = state.auto_click.start_monitor(
            app.clone(),
            state.config.clone(),
            pics_dir,
        ).await;
    }

    state
        .linker
        .start(
            app, 
            hwnd, 
            my_turn_first, 
            config.linker, 
            config.openbook, 
            config.engine, 
            state.recognizer.clone(), 
            state.engine.clone(),
            state.engine_restart_limiter.clone(),
        )
        .await
        .map_err(|e| e.to_string())
}

/// Stop the linker loop.
#[tauri::command]
pub async fn stop_linker(state: State<'_, AppState>) -> Result<(), String> {
    state.linker.stop().await;
    // 同时停止自动续盘监控线程
    state.auto_click.stop().await;
    Ok(())
}

/// Pause the linker loop.
#[tauri::command]
pub async fn pause_linker(state: State<'_, AppState>) -> Result<(), String> {
    state.linker.pause().await;
    Ok(())
}

/// Resume the linker loop.
#[tauri::command]
pub async fn resume_linker(state: State<'_, AppState>) -> Result<(), String> {
    state.linker.resume().await;
    Ok(())
}

// ===== Auto-click Commands =====

/// Start the auto-click loop.
#[tauri::command]
pub async fn start_auto_click(
    app: AppHandle,
    state: State<'_, AppState>,
    hwnd: u64,
) -> Result<(), String> {
    let config = {
        let cfg = state.config.lock().await;
        cfg.auto_click.clone()
    };
    if !config.enabled {
        return Err("自动续盘未启用".to_string());
    }
    
    // Get the first xupan image as template
    let pics_dir = resolve_pics_dir(&app)?;
    let mut template_path: Option<PathBuf> = None;
    
    if pics_dir.exists() {
        let mut entries = tokio::fs::read_dir(&pics_dir).await
            .map_err(|e| format!("Failed to read pics directory: {}", e))?;
        
        while let Some(entry) = entries.next_entry().await
            .map_err(|e| format!("Failed to read directory entry: {}", e))? {
            
            if let Ok(file_name) = entry.file_name().into_string() {
                if file_name.starts_with("xupan_") && 
                   (file_name.ends_with(".png") || file_name.ends_with(".jpg") || file_name.ends_with(".jpeg")) {
                    template_path = Some(pics_dir.join(&file_name));
                    log::info!("[start_auto_click] Using template: {:?}", file_name);
                    break;
                }
            }
        }
    }
    
    let template_path = template_path
        .ok_or_else(|| "未找到续盘模板图片，请先粘贴截图 (Ctrl+V)".to_string())?;
    
    state
        .auto_click
        .start(app, hwnd, config, template_path)
        .await
        .map_err(|e| e.to_string())
}

/// Stop the auto-click loop.
#[tauri::command]
pub async fn stop_auto_click(state: State<'_, AppState>) -> Result<(), String> {
    state.auto_click.stop().await;
    Ok(())
}

/// Update auto-click configuration and save.
#[tauri::command]
pub async fn update_auto_click_config(
    state: State<'_, AppState>,
    config: crate::auto_click::AutoClickConfig,
) -> Result<(), String> {
    let mut cfg = state.config.lock().await;
    cfg.auto_click = config;
    crate::config::save_config(&cfg)
        .await
        .map_err(|e| e.to_string())
}

// ===== Openbook Commands =====

/// Query the cloud opening database for book moves.
#[tauri::command]
pub async fn query_cloud_book(
    state: State<'_, AppState>,
    fen: String,
) -> Result<Vec<BookMove>, String> {
    let (enabled, url) = {
        let cfg = state.config.lock().await;
        (cfg.openbook.cloud_enabled, cfg.openbook.cloud_url.clone())
    };
    if !enabled {
        return Ok(vec![]);
    }
    openbook::query_cloud(&url, &fen)
        .await
        .map_err(|e| e.to_string())
}

/// Select a book move using the configured strategy.
#[tauri::command]
pub async fn select_book_move_cmd(
    state: State<'_, AppState>,
    moves: Vec<BookMove>,
) -> Result<Option<BookMove>, String> {
    let strategy = {
        let cfg = state.config.lock().await;
        cfg.openbook.strategy
    };
    Ok(openbook::select_book_move(&moves, strategy).cloned())
}

// ===== Profile Commands =====

/// Get all saved profiles.
#[tauri::command]
pub async fn get_profiles(
    state: State<'_, AppState>,
) -> Result<Vec<crate::config::types::Profile>, String> {
    let cfg = state.config.lock().await;
    Ok(cfg.profiles.clone())
}

/// Save the current linker config as a named profile.
#[tauri::command]
pub async fn save_profile(
    state: State<'_, AppState>,
    name: String,
    window_title: Option<String>,
    window_class: Option<String>,
) -> Result<crate::config::types::Profile, String> {
    let mut cfg = state.config.lock().await;
    let profile = crate::config::types::Profile {
        id: uuid_simple(),
        name,
        window_title,
        window_class,
        linker: cfg.linker.clone(),
        time_control: cfg.engine.time_control.clone(),
        auto_click: cfg.auto_click.clone(),
    };
    cfg.profiles.push(profile.clone());
    crate::config::save_config(&cfg)
        .await
        .map_err(|e| e.to_string())?;
    Ok(profile)
}

/// Load a profile and apply its linker config.
#[tauri::command]
pub async fn load_profile(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<(), String> {
    let mut cfg = state.config.lock().await;
    let profile = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| format!("方案 {} 不存在", profile_id))?
        .clone();
    cfg.linker = profile.linker;
    cfg.engine.time_control = profile.time_control;
    cfg.auto_click = profile.auto_click;
    crate::config::save_config(&cfg)
        .await
        .map_err(|e| e.to_string())
}

/// Delete a profile by ID.
#[tauri::command]
pub async fn delete_profile(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<(), String> {
    let mut cfg = state.config.lock().await;
    cfg.profiles.retain(|p| p.id != profile_id);
    crate::config::save_config(&cfg)
        .await
        .map_err(|e| e.to_string())
}

// ===== Image Commands =====

/// Resolve the `pics` directory for both dev and production.
/// - **Dev mode**: Use project root's `res/pics` (for Vite dev server compatibility)
/// - **Production**: Use exe directory's `pics` (user-writable location)
fn resolve_pics_dir(_app: &AppHandle) -> Result<PathBuf, String> {
    // Check if exe is in target/debug or target/release (dev mode)
    if let Ok(exe_path) = std::env::current_exe() {
        let exe_str = exe_path.to_string_lossy();
        if exe_str.contains("target\\debug") || exe_str.contains("target/debug") ||
           exe_str.contains("target\\release") || exe_str.contains("target/release") {
            // Dev mode: use res/pics for Vite dev server
            if let Some(target_debug) = exe_path.parent() {
                if let Some(target_dir) = target_debug.parent() {
                    if let Some(src_tauri) = target_dir.parent() {
                        if let Some(project_root) = src_tauri.parent() {
                            let dev_pics = project_root.join("res").join("pics");
                            log::info!("[resolve_pics_dir] Dev mode (target dir), using: {:?}", dev_pics);
                            return Ok(dev_pics);
                        }
                    }
                }
            }
        }
    }
    
    // Alternative check: look for Cargo.toml in various parent directories (dev mode)
    if let Ok(cwd) = std::env::current_dir() {
        for up_levels in 1..=3 {
            let mut check_path = cwd.clone();
            for _ in 0..up_levels {
                check_path = match check_path.parent() {
                    Some(p) => p.to_path_buf(),
                    None => break,
                };
            }
            
            let cargo_toml = check_path.join("Cargo.toml");
            if cargo_toml.exists() {
                let dev_pics = check_path.join("res").join("pics");
                log::info!("[resolve_pics_dir] Dev mode (Cargo.toml found), using: {:?}", dev_pics);
                return Ok(dev_pics);
            }
        }
    }
    
    // Production: use exe_dir/pics (user-writable, not in read-only app bundle)
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let prod_pics = exe_dir.join("pics");
            log::info!("[resolve_pics_dir] Production mode (exe dir), using: {:?}", prod_pics);
            return Ok(prod_pics);
        }
    }
    
    // Fallback
    Err("Cannot determine pics directory".to_string())
}

#[tauri::command]
pub async fn save_xupan_image(
    app: AppHandle,
    image_data: Vec<u8>,
    profile_name: String,
    format: String,
) -> Result<String, String> {
    let pics_dir = resolve_pics_dir(&app)?;
    
    // Create directory if it doesn't exist
    tokio::fs::create_dir_all(&pics_dir).await
        .map_err(|e| format!("Failed to create pics directory: {}", e))?;
    
    log::info!("[save_xupan_image] Saving to directory: {:?}", pics_dir);
    
    // Sanitize profile name for filename
    let safe_profile_name = profile_name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect::<String>();
    
    // Find the next available number
    let mut number = 1;
    let ext = if format.to_lowercase() == "jpeg" { 
        "jpg".to_string() 
    } else { 
        format.to_lowercase() 
    };
    
    loop {
        let filename = format!("xupan_{}_{}.{}", safe_profile_name, number, ext);
        let filepath = pics_dir.join(&filename);
        
        if !filepath.exists() {
            // Write the image data
            tokio::fs::write(&filepath, &image_data).await
                .map_err(|e| format!("Failed to write image file: {}", e))?;
            
            log::info!("[save_xupan_image] Image saved: {:?}", filepath);
            return Ok(filename);
        }
        
        number += 1;
        
        // Prevent infinite loop
        if number > 1000 {
            return Err("Too many images for this profile".to_string());
        }
    }
}

#[tauri::command]
pub async fn list_xupan_images(
    app: AppHandle,
    profile_name: String,
) -> Result<Vec<String>, String> {
    let pics_dir = resolve_pics_dir(&app)?;
    
    if !pics_dir.exists() {
        return Ok(Vec::new());
    }
    
    // Sanitize profile name
    let safe_profile_name = profile_name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect::<String>();
    
    let prefix = format!("xupan_{}_", safe_profile_name);
    
    let mut images = Vec::new();
    let mut entries = tokio::fs::read_dir(&pics_dir).await
        .map_err(|e| format!("Failed to read pics directory: {}", e))?;
    
    while let Some(entry) = entries.next_entry().await
        .map_err(|e| format!("Failed to read directory entry: {}", e))? {
        
        if let Ok(file_name) = entry.file_name().into_string() {
            if file_name.starts_with(&prefix) && 
               (file_name.ends_with(".png") || 
                file_name.ends_with(".jpg") || 
                file_name.ends_with(".jpeg")) {
                images.push(file_name);
            }
        }
    }
    
    // Sort by number
    images.sort();
    
    Ok(images)
}

#[tauri::command]
pub async fn get_xupan_image_path(
    app: AppHandle,
    filename: String,
) -> Result<String, String> {
    let pics_dir = resolve_pics_dir(&app)?;
    let filepath = pics_dir.join(&filename);
    
    if !filepath.exists() {
        return Err(format!("Image file not found: {}", filename));
    }
    
    Ok(filepath.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn delete_xupan_image(
    app: AppHandle,
    filename: String,
) -> Result<(), String> {
    let pics_dir = resolve_pics_dir(&app)?;
    
    let filepath = pics_dir.join(&filename);
    
    // Security check: ensure filename starts with "xupan_"
    if !filename.starts_with("xupan_") {
        return Err("Invalid filename".to_string());
    }
    
    tokio::fs::remove_file(filepath).await
        .map_err(|e| format!("Failed to delete image: {}", e))?;
    
    Ok(())
}

// ===== Helper Functions =====

fn uuid_simple() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{:x}", ts)
}

/// Simple base64 encoder (no external dep needed - manual implementation).
fn base64_encode(data: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let combined = (b0 << 16) | (b1 << 8) | b2;
        out.push(CHARS[((combined >> 18) & 0x3F) as usize] as char);
        out.push(CHARS[((combined >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { CHARS[((combined >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { CHARS[(combined & 0x3F) as usize] as char } else { '=' });
    }
    out
}

