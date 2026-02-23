pub mod types;
pub use types::*;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{broadcast, mpsc, Mutex, RwLock};
use tokio::time::sleep;

use crate::capture::capture_window;
use crate::config::types::LinkerConfig;
use crate::engine::process::{EngineEvent, EngineProcess, GoParams};
use crate::engine::types::Score;
use crate::game::types::GameState;
use crate::mouse::click;
use crate::openbook;
use crate::recognizer::{BoardRecognition, ConfirmBuffer, Piece, Recognizer};

// ─── Control messages ─────────────────────────────────────────────────────────

/// Commands sent to the linker loop task via channel.
enum LinkerCmd {
    Stop,
    Pause,
    Resume,
}

// ─── Events emitted to the frontend ──────────────────────────────────────────

/// All events the linker may emit to the frontend.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LinkerEvent {
    /// State machine transitioned to a new state.
    StateChanged { state: LinkerState },
    /// A new confirmed board FEN was detected.
    BoardDetected { fen: String },
    /// Opponent made a move (detected by board diff).
    OpponentMoved { move_str: String },
    /// We are about to execute a move.
    ExecutingMove { move_str: String },
    /// Move was executed / verified successfully.
    MoveExecuted { move_str: String },
    /// An error occurred.
    Error { message: String },
    /// YOLO model was switched.
    ModelSwitched { model_path: String },
}

// ─── LinkerController ─────────────────────────────────────────────────────────

/// Manages the screenshot + recognition + engine + mouse loop.
pub struct LinkerController {
    /// Current state visible to commands.rs
    state: Arc<RwLock<LinkerState>>,
    /// Control channel sender (None when not running).
    cmd_tx: Arc<Mutex<Option<mpsc::Sender<LinkerCmd>>>>,
    /// Last known board state (so we can compare after opponent moves).
    game: Arc<Mutex<GameState>>,
    /// Board pixel geometry from last recognition (needed for coordinate mapping).
    board_geometry: Arc<Mutex<Option<BoardGeometry>>>,
}

/// Pixel geometry of the detected chess board inside the target window.
#[derive(Debug, Clone)]
pub(crate) struct BoardGeometry {
    /// Left edge of board in original image pixels
    pub board_x: f32,
    /// Top edge of board in original image pixels
    pub board_y: f32,
    /// Board width in pixels
    pub board_w: f32,
    /// Board height in pixels
    pub board_h: f32,
    /// Whether red pieces are at the bottom of the screen
    pub red_at_bottom: bool,
}

impl LinkerController {
    pub fn new(game: Arc<Mutex<GameState>>) -> Self {
        Self {
            state: Arc::new(RwLock::new(LinkerState::Idle)),
            cmd_tx: Arc::new(Mutex::new(None)),
            game,
            board_geometry: Arc::new(Mutex::new(None)),
        }
    }

    /// Current linker state (cheap read).
    pub async fn current_state(&self) -> LinkerState {
        *self.state.read().await
    }

    /// Start the linker loop.
    pub async fn start(
        &self,
        app: AppHandle,
        hwnd: u64,
        my_turn_first: bool,
        config: LinkerConfig,
        openbook_config: crate::config::types::OpenBookSettings,
        engine_settings: crate::config::types::EngineSettings,
        recognizer_holder: Arc<Mutex<Option<Arc<Recognizer>>>>,
        engine: Arc<Mutex<Option<EngineProcess>>>,
        engine_restart_limiter: Arc<Mutex<crate::commands::EngineRestartLimiter>>,
    ) -> anyhow::Result<()> {
        // Don't start if already running
        if *self.state.read().await != LinkerState::Idle {
            bail!("连线器已在运行");
        }

        let (cmd_tx, cmd_rx) = mpsc::channel::<LinkerCmd>(16);
        *self.cmd_tx.lock().await = Some(cmd_tx);

        // Spawn the main loop task
        let state_arc = self.state.clone();
        let game_arc = self.game.clone();
        let geo_arc = self.board_geometry.clone();

        tokio::spawn(async move {
            let result = linker_loop(
                app.clone(),
                hwnd,
                my_turn_first,
                config,
                openbook_config,
                engine_settings,
                recognizer_holder,
                engine,
                state_arc.clone(),
                game_arc,
                geo_arc,
                cmd_rx,
                engine_restart_limiter,
            )
            .await;

            // Restore idle state on exit
            *state_arc.write().await = LinkerState::Idle;
            let _ = app.emit(
                "linker-event",
                LinkerEvent::StateChanged {
                    state: LinkerState::Idle,
                },
            );

            if let Err(e) = result {
                let _ = app.emit(
                    "linker-event",
                    LinkerEvent::Error {
                        message: format!("连线器异常退出: {}", e),
                    },
                );
            }
        });

        Ok(())
    }

    /// Stop the linker.
    pub async fn stop(&self) {
        if let Some(tx) = self.cmd_tx.lock().await.as_ref() {
            let _ = tx.send(LinkerCmd::Stop).await;
        }
    }

    /// Pause the linker (keeps recognition loop running but won't move).
    pub async fn pause(&self) {
        if let Some(tx) = self.cmd_tx.lock().await.as_ref() {
            let _ = tx.send(LinkerCmd::Pause).await;
        }
    }

    /// Resume from pause.
    pub async fn resume(&self) {
        if let Some(tx) = self.cmd_tx.lock().await.as_ref() {
            let _ = tx.send(LinkerCmd::Resume).await;
        }
    }
}

// ─── Main loop ────────────────────────────────────────────────────────────────

/// Helper function to restart a crashed engine
async fn restart_engine(
    engine_lock: &Arc<Mutex<Option<EngineProcess>>>,
    app: &AppHandle,
    engine_id: &str,
    engine_path: &std::path::Path,
    protocol_hint: Option<crate::engine::types::Protocol>,
) -> anyhow::Result<crate::engine::types::Protocol> {
    log::info!("尝试重启引擎: {} ({})", engine_id, engine_path.display());
    
    // Clear old engine
    {
        let mut lock = engine_lock.lock().await;
        if let Some(eng) = lock.take() {
            let _ = eng.quit().await;
        }
    }
    
    // Wait a bit before restarting
    tokio::time::sleep(Duration::from_secs(1)).await;
    
    // Spawn new engine
    let engine = EngineProcess::spawn(engine_path.to_path_buf()).await
        .map_err(|e| anyhow::anyhow!("引擎启动失败: {}", e))?;
    let protocol = engine.init_with_protocol(protocol_hint).await
        .map_err(|e| anyhow::anyhow!("引擎初始化失败: {}", e))?;
    
    // Configure engine options and clear cache once after restart
    let _ = engine.set_option("NumaPolicy", "none").await;
    let _ = engine.set_option("Hash", "16").await;
    let _ = engine.set_option("Clear Hash", "").await;
    let _ = engine.wait_ready().await;
    
    // Start event forwarding task
    let mut event_rx = engine.subscribe();
    let app_clone = app.clone();
    tokio::spawn(async move {
        while let Ok(event) = event_rx.recv().await {
            let _ = app_clone.emit("engine-event", &event);
        }
    });
    
    // Store the new engine
    {
        let mut lock = engine_lock.lock().await;
        *lock = Some(engine);
    }
    
    log::info!("引擎重启成功: {} (协议: {:?})", engine_id, protocol);
    let _ = app.emit("linker-event", LinkerEvent::Error { 
        message: format!("引擎已自动重启: {}", engine_id) 
    });
    
    Ok(protocol)
}

/// Helper function to switch to the next available YOLO model
/// Returns true if successfully switched to a different model
async fn switch_to_next_yolo_model(
    app: &AppHandle,
    current_model: Option<String>,
) -> bool {
    use std::path::PathBuf;
    
    log::info!("尝试切换到下一个 YOLO 模型，当前模型: {:?}", current_model);
    
    // Get resource directory for path resolution
    let resource_dir = app.path().resource_dir().ok();
    
    // Try to find models in different possible paths
    let possible_base_paths = vec![
        // Dev mode: from project root
        PathBuf::from("../res/models"),
        // Dev mode: from src-tauri
        PathBuf::from("res/models"),
    ];
    
    // Also try production resource path
    let mut all_base_paths = possible_base_paths.clone();
    if let Some(ref res_dir) = resource_dir {
        all_base_paths.push(res_dir.join("models"));
    }
    
    // Also try exe directory
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            all_base_paths.push(exe_dir.join("models"));
        }
    }
    
    // Find the first valid models directory
    let models_dir = all_base_paths.iter()
        .find(|p| p.exists() && p.is_dir())
        .cloned();
    
    let models_dir = match models_dir {
        Some(dir) => dir,
        None => {
            log::error!("找不到 models 目录");
            return false;
        }
    };
    
    log::info!("找到 models 目录: {:?}", models_dir);
    
    // List all .onnx files (only store filenames)
    let mut available_models: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&models_dir) {
        for entry in entries {
            if let Ok(entry) = entry {
                let path = entry.path();
                if path.is_file() {
                    if let Some(ext) = path.extension() {
                        if ext == "onnx" {
                            if let Some(file_name) = path.file_name() {
                                if let Some(name_str) = file_name.to_str() {
                                    available_models.push(name_str.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    
    available_models.sort();
    
    if available_models.is_empty() {
        log::error!("没有找到可用的 YOLO 模型");
        return false;
    }
    
    if available_models.len() == 1 {
        log::warn!("只有一个可用模型，无法切换");
        return false;
    }
    
    log::info!("可用模型列表: {:?}", available_models);
    
    // Determine next model filename
    let next_model_filename = if let Some(ref current) = current_model {
        // Extract filename from current model path
        // Current model could be stored as "yolov11.onnx", "models/yolov11.onnx", or "res/models/yolov11.onnx"
        let current_filename = if current.starts_with("res/models/") {
            current.strip_prefix("res/models/").unwrap_or(current)
        } else if current.starts_with("models/") {
            current.strip_prefix("models/").unwrap_or(current)
        } else if current.starts_with("models\\") {
            current.strip_prefix("models\\").unwrap_or(current)
        } else if let Some(filename) = std::path::Path::new(current).file_name() {
            filename.to_str().unwrap_or(current)
        } else {
            current.as_str()
        };
        
        log::info!("当前模型文件名: {}", current_filename);
        
        // Find current model index
        if let Some(idx) = available_models.iter().position(|m| m == current_filename) {
            // Get next model (循环到第一个)
            let next_idx = (idx + 1) % available_models.len();
            available_models[next_idx].clone()
        } else {
            // Current model not found in list, use first one
            log::warn!("当前模型未在列表中找到，使用第一个模型");
            available_models[0].clone()
        }
    } else {
        // No current model, use first one
        log::info!("没有当前模型，使用第一个模型");
        available_models[0].clone()
    };
    
    log::info!("切换到模型文件: {} (可用模型: {:?})", next_model_filename, available_models);
    
    // Access AppState to load model
    if let Some(state) = app.try_state::<crate::commands::AppState>() {
        // Use resolve_model_path_generic to find the actual path
        let actual_path = crate::resolve_model_path_generic(&next_model_filename, resource_dir.as_ref());
        
        let actual_path = match actual_path {
            Some(p) => p,
            None => {
                log::error!("找不到模型文件: {}", next_model_filename);
                return false;
            }
        };
        
        log::info!("模型实际路径: {:?}", actual_path);
        
        // Load the model
        let threads = state.config.lock().await.onnx_threads;
        match Recognizer::load(&actual_path, threads) {
            Ok(rec) => {
                let provider_info = rec.provider.clone();
                *state.recognizer.lock().await = Some(Arc::new(rec));
                
                // Save model path in config (store only filename)
                let mut config = state.config.lock().await;
                config.model_path = Some(next_model_filename.clone());
                let _ = crate::config::save_config(&config).await;
                
                log::info!("成功切换到模型: {} [{}]", next_model_filename, provider_info);
                // Notify frontend about model switch
                let _ = app.emit("linker-event", LinkerEvent::ModelSwitched { 
                    model_path: next_model_filename.clone() 
                });
                let _ = app.emit("linker-event", LinkerEvent::Error { 
                    message: format!("已自动切换识别模型: {} [{}]", next_model_filename, provider_info) 
                });
                
                true
            }
            Err(e) => {
                log::error!("加载模型失败: {} - {}", next_model_filename, e);
                false
            }
        }
    } else {
        log::error!("无法获取 AppState");
        false
    }
}

async fn linker_loop(
    app: AppHandle,
    hwnd: u64,
    my_turn_first: bool,
    config: LinkerConfig,
    openbook_config: crate::config::types::OpenBookSettings,
    engine_settings: crate::config::types::EngineSettings,
    recognizer_holder: Arc<Mutex<Option<Arc<Recognizer>>>>,
    engine: Arc<Mutex<Option<EngineProcess>>>,
    state_arc: Arc<RwLock<LinkerState>>,
    game_arc: Arc<Mutex<GameState>>,
    geo_arc: Arc<Mutex<Option<BoardGeometry>>>,
    mut cmd_rx: mpsc::Receiver<LinkerCmd>,
    engine_restart_limiter: Arc<Mutex<crate::commands::EngineRestartLimiter>>,
) -> anyhow::Result<()> {
    let mut confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
    let mut move_history: Vec<String> = Vec::new();
    let mut paused = false;
    
    // Store engine config and protocol for auto-restart
    let mut engine_protocol: Option<crate::engine::types::Protocol> = None;
    let engine_path_for_restart: Option<std::path::PathBuf> = if let Some(ref engine_id) = engine_settings.active_engine_id {
        engine_settings.engines.iter()
            .find(|e| &e.id == engine_id)
            .and_then(|e| {
                // Resolve engine path (supports dev mode and production)
                let resource_dir = app.path().resource_dir().ok();
                crate::resolve_engine_path_generic(&e.path, resource_dir.as_ref())
            })
    } else {
        None
    };
    let engine_id_for_restart = engine_settings.active_engine_id.clone();

    // play_side will be determined from first board recognition (red_at_bottom)
    let mut _play_side: Option<PlaySide> = None;

    // Engine event subscription (active while Analyzing)
    let mut engine_event_rx: Option<broadcast::Receiver<EngineEvent>> = None;
    // Last engine info score (used for instant-mate decision)
    let mut last_score: Option<Score> = None;

    // Move retry tracking
    let mut pending_move: Option<String> = None;
    let mut retry_count: u32 = 0;
    let mut pre_move_fen: Option<String> = None;
    let mut verify_check_count: u32 = 0;
    let mut verify_no_confirm_count: u32 = 0;
    // Expected board FEN after exactly our last move (used in WaitingForOpponent to detect
    // whether the opponent has already responded by the time we enter that state).
    let mut expected_fen_after_my_move: Option<String> = None;
    // Consecutive major-change detections while waiting opponent.
    // This guards against one-frame recognition jitter being misclassified as a new game.
    let mut major_change_streak: u32 = 0;

    // Book move counter (how many moves have been played from opening book)
    let mut book_move_count: u32 = 0;

    // Positions before each of our moves (after opponent moved), for repetition detection
    // Stores board part of FEN only (first field before space)
    let mut positions_before_our_move: Vec<String> = Vec::new();
    
    // MultiPV candidate moves when dealing with repetition
    // Key: multipv index (1, 2, ...), Value: first move of pv
    let mut multipv_candidates: std::collections::HashMap<u32, String> = std::collections::HashMap::new();
    let mut is_multipv_mode: bool = false;
    let mut repetitive_move_to_avoid: Option<String> = None;

    // Periodic board-scan tick counter used during Analyzing (every 20×50ms ≈ 1 s)
    let mut analyze_scan_ticks: u32 = 0;
    // How many consecutive loop iterations WaitingForOpponent got no confirmed FEN
    // (covers overlay/lobby screens that hide the board after a game ends)
    let mut waiting_opp_no_board_ticks: u32 = 0;
    // 新局门卫：连续检测到初始/近初始局面的帧数（防单帧误识别）
    let mut new_game_gate_streak: u32 = 0;
    // 调试用计数器：每 20 帧输出一次详细信息（避免日志刷屏）
    let mut debug_log_tick: u32 = 0;

    // Resolve time control from engine settings
    let go_params = match engine_settings.time_control {
        crate::config::types::TimeControl::MoveTime(ms) => GoParams { movetime: Some(ms), depth: None, infinite: false },
        crate::config::types::TimeControl::Depth(d) => GoParams { movetime: None, depth: Some(d), infinite: false },
        crate::config::types::TimeControl::Infinite => GoParams { movetime: None, depth: None, infinite: true },
    };

    // 重新连线时清空上一局的走法记录，避免引擎收到残留走法
    {
        let mut game = game_arc.lock().await;
        game.moves.clear();
    }

    // Transition to WaitingForBoard
    set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;

    'main: loop {
        // Process any incoming control commands (non-blocking)
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                LinkerCmd::Stop => break 'main,
                LinkerCmd::Pause => {
                    paused = true;
                    set_state(&state_arc, &app, LinkerState::Paused).await;
                }
                LinkerCmd::Resume => {
                    paused = false;
                    let prev_state = *state_arc.read().await;
                    if prev_state == LinkerState::Paused {
                        set_state(&state_arc, &app, LinkerState::WaitingForOpponent).await;
                    }
                }
            }
        }

        if paused {
            sleep(Duration::from_millis(config.scan_interval_ms)).await;
            continue;
        }

        let cur_state = *state_arc.read().await;

        match cur_state {
            // ── Screenshot-based states ────────────────────────────────────
            LinkerState::WaitingForBoard | LinkerState::WaitingForOpponent | LinkerState::Verifying => {
                // Capture
                let img = match capture_window(hwnd, config.capture_mode) {
                    Ok(i) => i,
                    Err(e) => {
                        log::warn!("截图失败: {}", e);
                        sleep(Duration::from_millis(config.scan_interval_ms)).await;
                        continue;
                    }
                };

                // Recognize
                let recognition = {
                    let rec = match recognizer_holder.lock().await.as_ref() {
                        Some(r) => r.clone(),
                        None => {
                            log::warn!("识别器未加载");
                            sleep(Duration::from_millis(config.scan_interval_ms)).await;
                            continue;
                        }
                    };
                    match rec.recognize(&img) {
                        Ok(r) => r,
                        Err(e) => {
                            log::warn!("识别失败: {}", e);
                            sleep(Duration::from_millis(config.scan_interval_ms)).await;
                            continue;
                        }
                    }
                };

                // Push to confirm buffer
                let confirmed_fen = confirm_buf.push(recognition.as_ref());

                // 调试计数器
                debug_log_tick = debug_log_tick.wrapping_add(1);
                let should_debug_log = debug_log_tick % 20 == 0; // 每 20 帧(≈1秒)输出一次

                // 每帧都输出门卫状态，方便排查
                if cur_state != LinkerState::WaitingForBoard && should_debug_log {
                    log::info!(
                        "[FRAME调试] 状态={:?} 识别={} confirmed={} move_history={}步 streak={}",
                        cur_state,
                        if recognition.is_some() { "OK" } else { "NONE" },
                        if confirmed_fen.is_some() { "OK" } else { "NONE" },
                        move_history.len(),
                        new_game_gate_streak
                    );
                }

                // ── 统一新局快速检测门卫 ─────────────────────────────────────────
                // YOLO 是「眼睛」，任何时候都在扫描，无需等 confirm_buf 稳定。
                // 只要连续 2 帧识别到近初始局面，立即触发新局流程。
                //
                // 触发规则：
                //   RedMovedOnce / BlackMovedOnce（任意帧，无论 move_history）
                //     → 已有一方走了第一步，新局肯定开始。
                //
                //   BothInitial + (Verifying 或 有走棋历史)
                //     → 上一局走过棋后又回到双方初始 = 新局。
                //
                //   BothInitial + WaitingForOpponent + 无历史
                //     → 刚连线，等对方走第一步。正常状态，不重置。
                //
                //   当前 WaitingForBoard：已在自己处理，跳过此门卫。
                if cur_state != LinkerState::WaitingForBoard {
                    if let Some(rec_result) = recognition.as_ref() {
                        let fast_initial_state =
                            analyze_initial_state(&rec_result.board, rec_result.red_at_bottom);
                        let state_label = match fast_initial_state {
                            InitialState::BothInitial => "BothInitial",
                            InitialState::RedMovedOnce => "RedMovedOnce",
                            InitialState::BlackMovedOnce => "BlackMovedOnce",
                            InitialState::Other => "Other",
                        };
                        let is_trigger = match fast_initial_state {
                            InitialState::RedMovedOnce | InitialState::BlackMovedOnce => true,
                            InitialState::BothInitial => {
                                cur_state == LinkerState::Verifying || !move_history.is_empty()
                            }
                            InitialState::Other => false,
                        };
                        // 每帧输出门卫判断结果（不管 should_debug_log，阆值变化时必要）
                        if is_trigger || new_game_gate_streak > 0 || should_debug_log {
                            log::info!(
                                "[门卫判断] 状态={:?} InitialState={} is_trigger={} streak={} move_history={} steps red_at_bottom={}",
                                cur_state, state_label, is_trigger, new_game_gate_streak,
                                move_history.len(), rec_result.red_at_bottom
                            );
                        }
                        if is_trigger {
                            new_game_gate_streak += 1;
                        } else {
                            new_game_gate_streak = 0;
                        }
                        // 连续 2 帧确认，防单帧误识别
                        if new_game_gate_streak >= 2 {
                            log::info!(
                                "[新局门卫] {:?} 连续{}帧识别到初始局面，走棋历史={}步，强制重置 → WaitingForBoard",
                                cur_state, new_game_gate_streak, move_history.len()
                            );
                            new_game_gate_streak = 0;
                            // 停止正在进行的引擎分析
                            if engine_event_rx.take().is_some() {
                                let engine_guard = engine.lock().await;
                                if let Some(e) = engine_guard.as_ref() {
                                    let _ = e.stop().await;
                                }
                            }
                            move_history.clear();
                            book_move_count = 0;
                            positions_before_our_move.clear();
                            last_score = None;
                            pending_move = None;
                            retry_count = 0;
                            pre_move_fen = None;
                            verify_check_count = 0;
                            verify_no_confirm_count = 0;
                            expected_fen_after_my_move = None;
                            major_change_streak = 0;
                            waiting_opp_no_board_ticks = 0;
                            {
                                let mut game = game_arc.lock().await;
                                game.moves.clear();
                                // 新局：重置回合数、半回合计数和走子方（会在 WaitingForBoard 重新根据局面确定）
                                game.move_number = 1;
                                game.halfmove_clock = 0;
                                game.side_to_move = crate::recognizer::PieceColor::Red;
                                game.fen = game.to_fen();
                            }
                            confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
                            set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                            continue;
                        }
                    } else {
                        new_game_gate_streak = 0;
                    }
                }

                match cur_state {
                    LinkerState::WaitingForBoard => {
                        if let Some(fen) = confirmed_fen {
                            // 清除 current_fen，使后续帧（或因出错返回WaitingForBoard后）
                            // 能立即重新确认同一棋盘，避免 ConfirmBuffer 认为"没变化"而永远
                            // 返回 None 导致卡死。
                            confirm_buf.reset_current();
                            let rec_result = recognition.as_ref().unwrap();
                            update_game_from_recognition(
                                &game_arc,
                                rec_result,
                                &geo_arc,
                            )
                            .await;

                            // Auto-detect PlaySide from board orientation
                            let detected_side = if rec_result.red_at_bottom {
                                PlaySide::Red
                            } else {
                                PlaySide::Black
                            };
                            _play_side = Some(detected_side);
                            log::info!("自动识别执棋方: {:?} (red_at_bottom={})", detected_side, rec_result.red_at_bottom);

                            // 根据局面判断该谁走——与新局检测逻辑完全一致：
                            //  规则 1: 双方均为初始布局 → 红先
                            //  规则 2: 红方已动一步    → 轮到黑方
                            //  规则 3: 黑方已动一步    → 轮到红方 (让先局)
                            //  规则 4: 双方均非初始    → 按用户选项 my_turn_first
                            let initial_state =
                                analyze_initial_state(&rec_result.board, rec_result.red_at_bottom);
                            let my_turn_now = match initial_state {
                                InitialState::BothInitial => {
                                    log::info!("WaitingForBoard：双方均为初始局面，红先 (red_at_bottom={})", rec_result.red_at_bottom);
                                    rec_result.red_at_bottom   // 我方执红则先走
                                }
                                InitialState::RedMovedOnce => {
                                    log::info!("WaitingForBoard：红方已动一步 → 轮到黑方");
                                    !rec_result.red_at_bottom  // 我方执黑则先走
                                }
                                InitialState::BlackMovedOnce => {
                                    log::info!("WaitingForBoard：黑方已动一步 → 轮到红方");
                                    rec_result.red_at_bottom   // 我方执红则先走
                                }
                                InitialState::Other => {
                                    log::info!("WaitingForBoard：非初始局面，按用户选项 my_turn_first={}", my_turn_first);
                                    my_turn_first
                                }
                            };
                            // 根据先后手决定 side_to_move，并重置回合数和半回合计数
                            {
                                let mut game = game_arc.lock().await;
                                game.move_number = 1;
                                // my_turn_now==true && red_at_bottom==true  → 我方红，红走
                                // my_turn_now==true && red_at_bottom==false → 我方黑，黑走
                                // my_turn_now==false && red_at_bottom==true → 对方黑，黑走
                                // my_turn_now==false && red_at_bottom==false→ 对方红，红走
                                game.side_to_move = if my_turn_now == rec_result.red_at_bottom {
                                    crate::recognizer::PieceColor::Red
                                } else {
                                    crate::recognizer::PieceColor::Black
                                };
                                // 根据初始状态设置半回合计数
                                game.halfmove_clock = match initial_state {
                                    InitialState::BothInitial => 0,
                                    InitialState::RedMovedOnce => 1,
                                    InitialState::BlackMovedOnce => 1,
                                    InitialState::Other => 0,
                                };
                                game.fen = game.to_fen();
                                log::info!("[回合] 开局(WaitingForBoard): 第{}回合 {}走 halfmove={}",
                                    game.move_number,
                                    if game.side_to_move == crate::recognizer::PieceColor::Red { "红方" } else { "黑方" },
                                    game.halfmove_clock);
                            }
                            let next = if my_turn_now {
                                LinkerState::Analyzing
                            } else {
                                LinkerState::WaitingForOpponent
                            };
                            set_state(&state_arc, &app, next).await;
                            let _ = app.emit("linker-event", LinkerEvent::BoardDetected { fen: fen.clone() });

                            if next == LinkerState::Analyzing {
                                // 记录开局时"我方要走之前"的局面（首个局面）
                                let current_board_fen = fen.split_whitespace().next().unwrap_or(&fen).to_string();
                                positions_before_our_move.push(current_board_fen.clone());
                                log::info!("[局面记录] 开局记录第1个'要走之前'局面: {}", &current_board_fen[..current_board_fen.len().min(40)]);
                                
                                last_score = None;
                                // Try cloud book first
                                if let Some(book_mv) = try_cloud_book(&openbook_config, &game_arc, book_move_count).await {
                                    book_move_count += 1;
                                    eprintln!("[NextXiangqi] 云库走法(WaitingForBoard,第{}步): {}", book_move_count, book_mv);
                                    // Execute book move with cloud-specific delay (can be 0)
                                    let delay = random_delay(
                                        openbook_config.cloud_delay_min_ms,
                                        openbook_config.cloud_delay_max_ms,
                                    );
                                    if delay > 0 {
                                        sleep(Duration::from_millis(delay)).await;
                                    }
                                    let geo = geo_arc.lock().await.clone();
                                    if let Some(geo) = geo {
                                        {
                                            let game = game_arc.lock().await;
                                            pre_move_fen = Some(game.fen.clone());
                                        }
                                        pending_move = Some(book_mv.clone());
                                        retry_count = 0;
                                        verify_check_count = 0;
                                        verify_no_confirm_count = 0;
                                        set_state(&state_arc, &app, LinkerState::Moving).await;
                                        let _ = app.emit("linker-event", LinkerEvent::ExecutingMove { move_str: book_mv.clone() });
                                        if let Err(e) = execute_move(
                                            hwnd,
                                            &book_mv,
                                            &geo,
                                            &config,
                                            black_side_flip_row_mapping(&geo, retry_count),
                                        )
                                        .await
                                        {
                                            log::warn!("云库走子失败(WaitingForBoard): {}", e);
                                            set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                            continue;
                                        }
                                        confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
                                        set_state(&state_arc, &app, LinkerState::Verifying).await;
                                        
                                        // Force-accept the expected FEN immediately after move execution
                                        // to skip the confirmation wait in Verifying state
                                        // if let Some(ref expected) = expected_fen_after_my_move {
                                        //     confirm_buf.force_accept(expected.clone());
                                        //     log::info!("[优化] 走子后立即接受预期局面，跳过Verifying等待");
                                        // }
                                    } else {
                                        log::warn!("云库走法获取到棋盘坐标为空(WaitingForBoard)，回落引擎");
                                        match request_engine_move(&engine, &game_arc, &config, &go_params, &mut move_history).await {
                                            Ok(rx) => { 
                                                engine_event_rx = Some(rx);
                                            }
                                            Err(e) => {
                                                log::error!("回落引擎失败(WaitingForBoard): {}", e);
                                                
                                                // 尝试自动启动/重启引擎
                                                if let (Some(ref path), Some(ref id)) = (&engine_path_for_restart, &engine_id_for_restart) {
                                                    // 记录重启并检查是否超过限制（60秒内>2次）
                                                    let should_switch_model = engine_restart_limiter.lock().await.record_restart();
                                                    let current_count = engine_restart_limiter.lock().await.current_count();
                                                    
                                                    if should_switch_model {
                                                        log::error!("60秒内引擎重启{}次已超限，尝试切换 YOLO 识别模型", current_count);
                                                        
                                                        // 先验证当前局面合法性
                                                        let current_fen = {
                                                            let game = game_arc.lock().await;
                                                            game.to_fen()
                                                        };
                                                        log::info!("引擎崩溃局面 FEN: {}", current_fen);
                                                        let (is_valid, err_msg) = openbook::validate_board(&openbook_config.cloud_url, &current_fen).await;
                                                        if !is_valid {
                                                            log::error!("❌ 检测到非法局面！云库返回: {:?}", err_msg);
                                                            log::error!("   这很可能是 YOLO 识别错误导致的无效棋子配置");
                                                        } else if let Some(msg) = err_msg {
                                                            log::warn!("⚠️  局面验证: {}", msg);
                                                        } else {
                                                            log::info!("✅ 局面通过云库合法性检查");
                                                        }
                                                        
                                                        let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                            message: format!("引擎反复启动失败（60秒内{}次），尝试切换识别模型", current_count)
                                                        });
                                                        
                                                        // 尝试切换到下一个 YOLO 模型
                                                        let current_model = {
                                                            let state = app.state::<crate::commands::AppState>();
                                                            let config = state.config.lock().await;
                                                            let model_path = config.model_path.clone();
                                                            drop(config);  // 显式释放锁
                                                            model_path
                                                        };
                                                        
                                                        if switch_to_next_yolo_model(&app, current_model).await {
                                                            log::info!("已切换识别模型，重置引擎重启计数");
                                                            engine_restart_limiter.lock().await.reset();
                                                            sleep(Duration::from_secs(2)).await;
                                                        } else {
                                                            log::error!("切换识别模型失败");
                                                            sleep(Duration::from_secs(10)).await;
                                                        }
                                                    } else {
                                                        log::warn!("引擎未就绪，尝试自动启动 ({} 次/60秒)", current_count);
                                                        match restart_engine(&engine, &app, id, path, engine_protocol).await {
                                                            Ok(protocol) => {
                                                                engine_protocol = Some(protocol);
                                                                sleep(Duration::from_secs(2)).await;
                                                            }
                                                            Err(e) => {
                                                                let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                                    message: format!("引擎启动失败: {}", e) 
                                                                });
                                                                sleep(Duration::from_secs(5)).await;
                                                            }
                                                        }
                                                    }
                                                } else {
                                                    let _ = app.emit("linker-event", LinkerEvent::Error { message: format!("引擎未就绪: {}", e) });
                                                    sleep(Duration::from_secs(5)).await;
                                                }
                                                
                                                set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                            }
                                        }
                                    }
                                } else {
                                    match request_engine_move(&engine, &game_arc, &config, &go_params, &mut move_history).await {
                                        Ok(rx) => { 
                                            engine_event_rx = Some(rx);
                                        }
                                        Err(e) => {
                                            log::error!("请求引擎走法失败: {}", e);
                                            
                                            // 尝试自动启动/重启引擎
                                            if let (Some(ref path), Some(ref id)) = (&engine_path_for_restart, &engine_id_for_restart) {
                                                // 记录重启并检查是否超过限制（60秒内>2次）
                                                let should_switch_model = engine_restart_limiter.lock().await.record_restart();
                                                let current_count = engine_restart_limiter.lock().await.current_count();
                                                
                                                if should_switch_model {
                                                    log::error!("60秒内引擎重启{}次已超限，尝试切换 YOLO 识别模型", current_count);
                                                    
                                                    // 先验证当前局面合法性
                                                    let current_fen = {
                                                        let game = game_arc.lock().await;
                                                        game.to_fen()
                                                    };
                                                    log::info!("引擎崩溃局面 FEN: {}", current_fen);
                                                    let (is_valid, err_msg) = openbook::validate_board(&openbook_config.cloud_url, &current_fen).await;
                                                    if !is_valid {
                                                        log::error!("❌ 检测到非法局面！云库返回: {:?}", err_msg);
                                                        log::error!("   这很可能是 YOLO 识别错误导致的无效棋子配置");
                                                    } else if let Some(msg) = err_msg {
                                                        log::warn!("⚠️  局面验证: {}", msg);
                                                    } else {
                                                        log::info!("✅ 局面通过云库合法性检查");
                                                    }
                                                    
                                                    let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                        message: format!("引擎反复启动失败（60秒内{}次），尝试切换识别模型", current_count)
                                                    });
                                                    
                                                    // 尝试切换到下一个 YOLO 模型
                                                    let current_model = {
                                                        let state = app.state::<crate::commands::AppState>();
                                                        let config = state.config.lock().await;
                                                        let model_path = config.model_path.clone();
                                                        drop(config);  // 显式释放锁
                                                        model_path
                                                    };
                                                    
                                                    if switch_to_next_yolo_model(&app, current_model).await {
                                                        log::info!("已切换识别模型，重置引擎重启计数");
                                                        engine_restart_limiter.lock().await.reset();
                                                        sleep(Duration::from_secs(2)).await;
                                                    } else {
                                                        log::error!("切换识别模型失败");
                                                        sleep(Duration::from_secs(10)).await;
                                                    }
                                                } else {
                                                    log::warn!("引擎未就绪，尝试自动启动 ({} 次/60秒)", current_count);
                                                    
                                                    match restart_engine(&engine, &app, id, path, engine_protocol).await {
                                                        Ok(protocol) => {
                                                            engine_protocol = Some(protocol);
                                                            log::info!("引擎自动启动成功，继续运行");
                                                            sleep(Duration::from_secs(2)).await;
                                                        }
                                                        Err(e) => {
                                                            log::error!("引擎自动启动失败: {}", e);
                                                            let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                                message: format!("引擎启动失败: {}，请手动启动", e) 
                                                            });
                                                            sleep(Duration::from_secs(5)).await;
                                                        }
                                                    }
                                                }
                                            } else {
                                                log::warn!("无法自动启动：引擎配置信息缺失");
                                                let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                    message: format!("引擎未就绪: {}，请手动启动引擎", e) 
                                                });
                                                sleep(Duration::from_secs(5)).await;
                                            }
                                            
                                            set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                        }
                                    }
                                }
                            }
                        } else {
                            sleep(Duration::from_millis(100)).await;
                        }
                    }
                    LinkerState::WaitingForOpponent => {
                        if let Some(fen) = confirmed_fen {
                            let rec_result = recognition.as_ref().unwrap();
                            // Compare new board against the reference position.
                            // Priority: expected_fen_after_my_move (position after only OUR move,
                            // set before executing our move).  Falling back to game.fen only when
                            // expected is unavailable (shouldn't normally happen).
                            //
                            // Using expected_fen_after_my_move is critical: Verifying may update
                            // game.board to a state that already includes the opponent's fast
                            // response, so using game.board would mask the opponent's move.
                            let fen_board = fen.split_whitespace().next().unwrap_or(&fen);

                            // Reference FEN: what we expected the board to look like after our
                            // own move only.
                            let ref_fen: String = if let Some(ref exp) = expected_fen_after_my_move {
                                exp.clone()
                            } else {
                                game_arc.lock().await.fen.clone()
                            };
                            let ref_board_str = ref_fen.split_whitespace().next().unwrap_or(ref_fen.as_str());
                            log::debug!(
                                "WaitingForOpponent 对比: ref_board={} cur_board={}",
                                ref_board_str,
                                fen_board
                            );

                            let (changed, is_new_game, ref_board_for_inference) = if ref_board_str == fen_board {
                                // Board still matches post-our-move state → opponent hasn't moved
                                (false, false, None)
                            } else {
                                // Something changed.  Count differing squares vs the reference
                                // board to distinguish different scenarios.
                                let ref_board = crate::game::types::GameState::from_fen(&ref_fen)
                                    .map(|gs| gs.board)
                                    .unwrap_or(rec_result.board); // fallback: treat as 0 diff
                                let diff = count_board_differences(&ref_board, &rec_result.board);
                                let diff_coords = board_diff_coords(&ref_board, &rec_result.board);
                                
                                // ── 严格的 diff 检测逻辑 ──────────────────────────────────────
                                // 如果我们有准确的 S+1 预期局面（expected_fen_after_my_move）：
                                //   diff = 0: 对手未走（不应该进入这个分支，上面已经是 == 的情况）
                                //   diff = 2: 对手走了一步（正常）
                                //   其他值: 识别错误
                                let is_recognition_error = expected_fen_after_my_move.is_some() 
                                    && diff != 0 && diff != 2;
                                
                                if is_recognition_error {
                                    log::warn!(
                                        "⚠️ [识别异常] WaitingForOpponent 检测到异常 diff={} (期望 0 或 2)，coords={}",
                                        diff,
                                        format_diff_coords(&diff_coords, 12)
                                    );
                                    log::warn!(
                                        "   理论局面(S+1): {}",
                                        &expected_fen_after_my_move.as_ref().unwrap()[..60.min(expected_fen_after_my_move.as_ref().unwrap().len())]
                                    );
                                    log::warn!(
                                        "   识别局面:      {}",
                                        &fen[..60.min(fen.len())]
                                    );
                                } else {
                                    log::info!(
                                        "WaitingForOpponent 检测到变化: diff={} coords={}",
                                        diff,
                                        format_diff_coords(&diff_coords, 12)
                                    );
                                }
                                
                                // 判断是否为新局：
                                // 1. 如果有 expected_fen (S+1)，diff > 4 才是新局
                                // 2. 如果没有 expected_fen，回退到旧逻辑（diff > 4）
                                // 3. 但如果 diff = 1 或 3，当作识别误差，按正常走子处理
                                let (is_new_game, should_skip) = if diff > 4 {
                                    (true, false)
                                } else if diff == 1 {
                                    log::warn!("⚠️ diff=1 (识别误差？)，按对手未走处理，跳过本帧");
                                    (false, true)  // 跳过本帧
                                } else if diff == 3 {
                                    log::warn!("⚠️ diff=3 (识别误差+走子？)，尝试按对手走子处理");
                                    (false, false)  // 当作正常走子
                                } else {
                                    (false, false)
                                };
                                
                                if should_skip {
                                    (false, false, None)  // 返回"无变化"
                                } else {
                                    (true, is_new_game, Some(ref_board))
                                }
                            };
                            if changed {
                                expected_fen_after_my_move = None;

                                if is_new_game {
                                    major_change_streak = major_change_streak.saturating_add(1);
                                    if major_change_streak < 2 {
                                        log::warn!(
                                            "检测到疑似新局(连续={})，等待下一帧确认后再重置",
                                            major_change_streak
                                        );
                                        // 立即重置 confirm_buf，让下一帧能尽快凑够稳定 confirmed_fen。
                                        // 不重置的话 buf 里残留旧局帧，后续 confirmed_fen 长期为 None，
                                        // 而 None 分支会把 major_change_streak 清零，
                                        // 导致 streak 在 0/1 之间无限振荡，永远达不到 2。
                                        confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
                                        sleep(Duration::from_millis(80)).await;
                                        continue;
                                    }
                                    major_change_streak = 0;
                                    // ── 新局/局面重大变化 ─────────────────────────
                                    log::info!("检测到局面重大变化(新局)，重置所有状态");
                                    // 取消正在进行的引擎分析
                                    if engine_event_rx.take().is_some() {
                                        let engine_guard = engine.lock().await;
                                        if let Some(e) = engine_guard.as_ref() {
                                            let _ = e.stop().await;
                                        }
                                    }
                                    // 清空本局状态
                                    move_history.clear();
                                    book_move_count = 0;
                                    positions_before_our_move.clear();
                                    last_score = None;
                                    pending_move = None;
                                    retry_count = 0;
                                    pre_move_fen = None;
                                    verify_check_count = 0;
                                    confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);

                                    update_game_from_recognition(
                                        &game_arc,
                                        rec_result,
                                        &geo_arc,
                                    )
                                    .await;
                                    let _ = app.emit("linker-event", LinkerEvent::BoardDetected { fen: fen.clone() });

                                    // ── 新局先后手判断（始终信任 YOLO 识别结果）──
                                    //  规则 1: 双方均为初始布局 → 红先，忽略用户选项
                                    //  规则 2: 红方已动一步 → 轮到黑方
                                    //  规则 3: 黑方已动一步 → 轮到红方 (让先局)
                                    //  规则 4: 双方均非初始 → 按用户选项 my_turn_first
                                    let initial_state =
                                        analyze_initial_state(&rec_result.board, rec_result.red_at_bottom);
                                    let we_go_first_in_new_game = match initial_state {
                                        InitialState::BothInitial => {
                                            // 规则 1: 完整初始局面 → 红先
                                            log::info!("新局：双方均为初始局面，红先");
                                            rec_result.red_at_bottom   // 我方执红则先走
                                        }
                                        InitialState::RedMovedOnce => {
                                            // 规则 2: 红方已动一步 → 轮到黑方
                                            log::info!("新局：红方已动一步 → 轮到黑方");
                                            !rec_result.red_at_bottom  // 我方执黑则先走
                                        }
                                        InitialState::BlackMovedOnce => {
                                            // 规则 3: 黑方已动一步 → 轮到红方 (让先局)
                                            log::info!("新局：黑方已动一步 → 轮到红方");
                                            rec_result.red_at_bottom   // 我方执红则先走
                                        }
                                        InitialState::Other => {
                                            // 规则 4: 双方均非初始 → 按用户选项
                                            log::info!("新局：双方均非初始，按用户选项 my_turn_first={}", my_turn_first);
                                            my_turn_first
                                        }
                                    };
                                    // 新局：重置回合数和半回合计数，根据先后手设置走子方
                                    {
                                        let mut game = game_arc.lock().await;
                                        game.moves.clear();
                                        game.move_number = 1;
                                        game.side_to_move = if we_go_first_in_new_game == rec_result.red_at_bottom {
                                            crate::recognizer::PieceColor::Red
                                        } else {
                                            crate::recognizer::PieceColor::Black
                                        };
                                        // 根据初始状态设置半回合计数
                                        game.halfmove_clock = match initial_state {
                                            InitialState::BothInitial => 0,
                                            InitialState::RedMovedOnce => 1,
                                            InitialState::BlackMovedOnce => 1,
                                            InitialState::Other => 0,
                                        };
                                        game.fen = game.to_fen();
                                        log::info!("[回合] 新局检测: 第{}回合 {}走 halfmove={}",
                                            game.move_number,
                                            if game.side_to_move == crate::recognizer::PieceColor::Red { "红方" } else { "黑方" },
                                            game.halfmove_clock);
                                    }
                                    if we_go_first_in_new_game {
                                        set_state(&state_arc, &app, LinkerState::Analyzing).await;
                                        last_score = None;
                                        // 先尝试云库
                                        if let Some(book_mv) = try_cloud_book(&openbook_config, &game_arc, book_move_count).await {
                                            book_move_count += 1;
                                            eprintln!("[NextXiangqi] 新局云库走法(第{}步): {}", book_move_count, book_mv);
                                            let delay = random_delay(
                                                openbook_config.cloud_delay_min_ms,
                                                openbook_config.cloud_delay_max_ms,
                                            );
                                            if delay > 0 {
                                                sleep(Duration::from_millis(delay)).await;
                                            }
                                            let geo = geo_arc.lock().await.clone();
                                            if let Some(geo) = geo {
                                                {
                                                    let game = game_arc.lock().await;
                                                    pre_move_fen = Some(game.fen.clone());
                                                }
                                                pending_move = Some(book_mv.clone());
                                                retry_count = 0;
                                                verify_check_count = 0;
                                                verify_no_confirm_count = 0;
                                                set_state(&state_arc, &app, LinkerState::Moving).await;
                                                let _ = app.emit("linker-event", LinkerEvent::ExecutingMove { move_str: book_mv.clone() });
                                                if let Err(e) = execute_move(
                                                    hwnd,
                                                    &book_mv,
                                                    &geo,
                                                    &config,
                                                    black_side_flip_row_mapping(&geo, retry_count),
                                                )
                                                .await
                                                {
                                                    log::warn!("云库走子失败(新局): {}", e);
                                                    set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                                    continue;
                                                }
                                                confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
                                                set_state(&state_arc, &app, LinkerState::Verifying).await;
                                                
                                                // Force-accept expected FEN after cloud move (new game)
                                                // if let Some(ref expected) = expected_fen_after_my_move {
                                                //     confirm_buf.force_accept(expected.clone());
                                                //     log::info!("[优化] 新局云库走子后立即接受预期局面");
                                                // }
                                            } else {
                                                log::warn!("云库走法棋盘坐标为空(新局)，回落引擎");
                                                match request_engine_move(&engine, &game_arc, &config, &go_params, &mut move_history).await {
                                                    Ok(rx) => { 
                                                        engine_event_rx = Some(rx);
                                                    }
                                                    Err(e) => {
                                                        log::error!("回落引擎失败(新局): {}", e);
                                                        
                                                        // 尝试自动启动/重启引擎
                                                        if let (Some(ref path), Some(ref id)) = (&engine_path_for_restart, &engine_id_for_restart) {
                                                            let should_switch_model = engine_restart_limiter.lock().await.record_restart();
                                                            let current_count = engine_restart_limiter.lock().await.current_count();
                                                            
                                                            if should_switch_model {
                                                                log::error!("60秒内引擎重启{}次已超限，尝试切换 YOLO 识别模型", current_count);
                                                                let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                                    message: "引擎反复启动失败，尝试切换识别模型".to_string() 
                                                                });
                                                                
                                                                let current_model = {
                                                                    let state = app.state::<crate::commands::AppState>();
                                                                    let config = state.config.lock().await;
                                                                    let model_path = config.model_path.clone();
                                                                    drop(config);  // 显式释放锁
                                                                    model_path
                                                                };
                                                                
                                                                if switch_to_next_yolo_model(&app, current_model).await {
                                                                    log::info!("已切换识别模型，重置引擎重启计数");
                                                                    engine_restart_limiter.lock().await.reset();
                                                                    sleep(Duration::from_secs(2)).await;
                                                                } else {
                                                                    log::error!("切换识别模型失败");
                                                                    sleep(Duration::from_secs(10)).await;
                                                                }
                                                            } else {
                                                                log::warn!("引擎未就绪，尝试自动启动 ({} 次/60秒)", current_count);
                                                                match restart_engine(&engine, &app, id, path, engine_protocol).await {
                                                                    Ok(protocol) => {
                                                                        engine_protocol = Some(protocol);
                                                                        sleep(Duration::from_secs(2)).await;
                                                                    }
                                                                    Err(e) => {
                                                                        let _ = app.emit("linker-event", LinkerEvent::Error { message: format!("引擎启动失败: {}", e) });
                                                                        sleep(Duration::from_secs(5)).await;
                                                                    }
                                                                }
                                                            }
                                                        } else {
                                                            sleep(Duration::from_secs(5)).await;
                                                        }
                                                        
                                                        set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                                    }
                                                }
                                            }
                                        } else {
                                            match request_engine_move(&engine, &game_arc, &config, &go_params, &mut move_history).await {
                                                Ok(rx) => { 
                                                    engine_event_rx = Some(rx);
                                                }
                                                Err(e) => {
                                                    log::error!("新局请求引擎走法失败: {}", e);
                                                    
                                                    // 尝试自动启动/重启引擎
                                                    if let (Some(ref path), Some(ref id)) = (&engine_path_for_restart, &engine_id_for_restart) {
                                                        let should_switch_model = engine_restart_limiter.lock().await.record_restart();
                                                        let current_count = engine_restart_limiter.lock().await.current_count();
                                                        
                                                        if should_switch_model {
                                                            log::error!("60秒内引擎重启{}次已超限，尝试切换 YOLO 识别模型", current_count);
                                                            
                                                            // 先验证当前局面合法性
                                                            let current_fen = {
                                                                let game = game_arc.lock().await;
                                                                game.to_fen()
                                                            };
                                                            log::info!("引擎崩溃局面 FEN (新局请求引擎): {}", current_fen);
                                                            let (is_valid, err_msg) = openbook::validate_board(&openbook_config.cloud_url, &current_fen).await;
                                                            if !is_valid {
                                                                log::error!("❌ 检测到非法局面！云库返回: {:?}", err_msg);
                                                                log::error!("   这很可能是 YOLO 识别错误导致的无效棋子配置");
                                                            } else if let Some(msg) = err_msg {
                                                                log::warn!("⚠️  局面验证: {}", msg);
                                                            } else {
                                                                log::info!("✅ 局面通过云库合法性检查");
                                                            }
                                                            
                                                            
                                                            // 先验证当前局面合法性
                                                            let current_fen = {
                                                                let game = game_arc.lock().await;
                                                                game.to_fen()
                                                            };
                                                            log::info!("引擎崩溃局面 FEN (新局云库回落): {}", current_fen);
                                                            let (is_valid, err_msg) = openbook::validate_board(&openbook_config.cloud_url, &current_fen).await;
                                                            if !is_valid {
                                                                log::error!("❌ 检测到非法局面！云库返回: {:?}", err_msg);
                                                                log::error!("   这很可能是 YOLO 识别错误导致的无效棋子配置");
                                                            } else if let Some(msg) = err_msg {
                                                                log::warn!("⚠️  局面验证: {}", msg);
                                                            } else {
                                                                log::info!("✅ 局面通过云库合法性检查");
                                                            }
                                                            
                                                            let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                                message: "引擎反复启动失败，尝试切换识别模型".to_string() 
                                                            });
                                                            
                                                            let current_model = {
                                                                let state = app.state::<crate::commands::AppState>();
                                                                let config = state.config.lock().await;
                                                                let model_path = config.model_path.clone();
                                                                drop(config);  // 显式释放锁
                                                                model_path
                                                            };
                                                            
                                                            if switch_to_next_yolo_model(&app, current_model).await {
                                                                log::info!("已切换识别模型，重置引擎重启计数");
                                                                engine_restart_limiter.lock().await.reset();
                                                                sleep(Duration::from_secs(2)).await;
                                                            } else {
                                                                log::error!("切换识别模型失败");
                                                                sleep(Duration::from_secs(10)).await;
                                                            }
                                                        } else {
                                                            log::warn!("引擎未就绪，尝试自动启动 ({} 次/60秒)", current_count);
                                                            
                                                            match restart_engine(&engine, &app, id, path, engine_protocol).await {
                                                                Ok(protocol) => {
                                                                    engine_protocol = Some(protocol);
                                                                    log::info!("引擎自动启动成功，继续运行");
                                                                    sleep(Duration::from_secs(2)).await;
                                                                }
                                                                Err(e) => {
                                                                    log::error!("引擎自动启动失败: {}", e);
                                                                    let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                                        message: format!("引擎启动失败: {}，请手动启动", e) 
                                                                    });
                                                                    sleep(Duration::from_secs(5)).await;
                                                                }
                                                            }
                                                        }
                                                    } else {
                                                        log::warn!("无法自动启动：引擎配置信息缺失");
                                                        let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                            message: format!("引擎未就绪: {}，请手动启动引擎", e) 
                                                        });
                                                        sleep(Duration::from_secs(5)).await;
                                                    }
                                                    
                                                    set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                                }
                                            }
                                        }
                                    } else {
                                        // 非我方回合：等待对方走子
                                        log::info!("新局：非我方回合，等待对手走子");
                                        set_state(&state_arc, &app, LinkerState::WaitingForOpponent).await;
                                    }
                                } else {
                                    major_change_streak = 0;
                                    // ── 正常对手落子 ──────────────────────────────
                                    // 推测对手走法：使用前面已经计算好的 ref_board
                                    log::info!("[正常对手落子] 开始推测走法");
                                    let opponent_move = if let Some(ref_board) = ref_board_for_inference {
                                        infer_move_from_boards(&ref_board, &rec_result.board)
                                    } else {
                                        log::warn!("[警告] ref_board 不可用，无法推测对手走法");
                                        None
                                    };
                                    
                                    update_game_from_recognition(
                                        &game_arc,
                                        rec_result,
                                        &geo_arc,
                                    )
                                    .await;
                                    // 对手刚走完 → 切换走子方；若对手是黑方（我方执红）则回合数 +1
                                    // 同时更新半回合计数（吃子重置，否则 +1）
                                    {
                                        let mut game = game_arc.lock().await;
                                        if rec_result.red_at_bottom {
                                            // 我方执红，对手为黑，黑方刚走完 → 红方走，回合数 +1
                                            game.move_number += 1;
                                            game.side_to_move = crate::recognizer::PieceColor::Red;
                                        } else {
                                            // 我方执黑，对手为红，红方刚走完 → 黑方走
                                            game.side_to_move = crate::recognizer::PieceColor::Black;
                                        }
                                        // 判断对方是否吃子
                                        let is_capture = if let (Some(ref_board), Some(ref mv)) = 
                                            (&ref_board_for_inference, &opponent_move) {
                                            is_capture_move(ref_board, mv)
                                        } else {
                                            false
                                        };
                                        if is_capture {
                                            game.halfmove_clock = 0;
                                            log::info!("[半回合] 对方吃子，重置 halfmove_clock=0");
                                        } else {
                                            game.halfmove_clock += 1;
                                            log::info!("[半回合] 对方未吃子，halfmove_clock={}", game.halfmove_clock);
                                        }
                                        game.fen = game.to_fen();
                                        log::info!("[回合] 对手落子后: 第{}回合 {}走",
                                            game.move_number,
                                            if game.side_to_move == crate::recognizer::PieceColor::Red { "红方" } else { "黑方" });
                                    }
                                    
                                    // 先记录对方走完后、我方要走之前的局面（用于重复检测）
                                    let current_board_fen = fen.split_whitespace().next().unwrap_or(&fen).to_string();
                                    positions_before_our_move.push(current_board_fen.clone());
                                    log::info!("[局面记录] 记录第{}个'要走之前'局面: {}", positions_before_our_move.len(), &current_board_fen[..current_board_fen.len().min(40)]);
                                    
                                    let _ = app.emit("linker-event", LinkerEvent::BoardDetected { fen });
                                    // 发送对手走法事件
                                    if let Some(ref mv) = opponent_move {
                                        log::info!("[发送事件] OpponentMoved: {}", mv);
                                        let _ = app.emit("linker-event", LinkerEvent::OpponentMoved { move_str: mv.clone() });
                                    } else {
                                        log::warn!("[警告] 无法推测对手走法，不发送 OpponentMoved 事件");
                                    }
                                    
                                    set_state(&state_arc, &app, LinkerState::Analyzing).await;
                                    last_score = None;
                                    // Try cloud book first
                                    log::info!("对手落子后 → 尝试云库(book_move_count={})", book_move_count);
                                    if let Some(book_mv) = try_cloud_book(&openbook_config, &game_arc, book_move_count).await {
                                        book_move_count += 1;
                                        eprintln!("[NextXiangqi] 云库走法(第{}步,对手落子后): {}", book_move_count, book_mv);
                                        let delay = random_delay(
                                            openbook_config.cloud_delay_min_ms,
                                            openbook_config.cloud_delay_max_ms,
                                        );
                                        if delay > 0 {
                                            sleep(Duration::from_millis(delay)).await;
                                        }
                                        let geo = geo_arc.lock().await.clone();
                                        log::info!("准备执行云库走法 {} (geo={:?})", book_mv, geo.as_ref().map(|g| (g.board_w, g.board_h)));
                                        if let Some(geo) = geo {
                                            {
                                                let game = game_arc.lock().await;
                                                pre_move_fen = Some(game.fen.clone());
                                            }
                                            pending_move = Some(book_mv.clone());
                                            retry_count = 0;
                                            verify_check_count = 0;
                                            verify_no_confirm_count = 0;
                                            set_state(&state_arc, &app, LinkerState::Moving).await;
                                            let _ = app.emit("linker-event", LinkerEvent::ExecutingMove { move_str: book_mv.clone() });
                                            if let Err(e) = execute_move(
                                                hwnd,
                                                &book_mv,
                                                &geo,
                                                &config,
                                                black_side_flip_row_mapping(&geo, retry_count),
                                            )
                                            .await
                                            {
                                                log::warn!("云库走子失败(WaitingForOpponent): {}", e);
                                                set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                                continue;
                                            }
                                            confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
                                            set_state(&state_arc, &app, LinkerState::Verifying).await;
                                            
                                            // Force-accept expected FEN after cloud move (opponent moved)
                                            // if let Some(ref expected) = expected_fen_after_my_move {
                                            //     confirm_buf.force_accept(expected.clone());
                                            //     log::info!("[优化] 对手落子后云库走子立即接受预期局面");
                                            // }
                                        } else {
                                            log::warn!("云库走法棋盘坐标为空(WaitingForOpponent)，回落引擎");
                                            match request_engine_move(&engine, &game_arc, &config, &go_params, &mut move_history).await {
                                                Ok(rx) => { 
                                                    engine_event_rx = Some(rx);
                                                }
                                                Err(e) => {
                                                    log::error!("回落引擎失败(WaitingForOpponent): {}", e);
                                                    
                                                    // 尝试自动启动/重启引擎
                                                    if let (Some(ref path), Some(ref id)) = (&engine_path_for_restart, &engine_id_for_restart) {
                                                        let should_switch_model = engine_restart_limiter.lock().await.record_restart();
                                                        let current_count = engine_restart_limiter.lock().await.current_count();
                                                        
                                                        if should_switch_model {
                                                            log::error!("60秒内引擎重启{}次已超限，尝试切换 YOLO 识别模型", current_count);
                                                            
                                                            // 先验证当前局面合法性
                                                            let current_fen = {
                                                                let game = game_arc.lock().await;
                                                                game.to_fen()
                                                            };
                                                            log::info!("引擎崩溃局面 FEN (云库回落失败): {}", current_fen);
                                                            let (is_valid, err_msg) = openbook::validate_board(&openbook_config.cloud_url, &current_fen).await;
                                                            if !is_valid {
                                                                log::error!("❌ 检测到非法局面！云库返回: {:?}", err_msg);
                                                                log::error!("   这很可能是 YOLO 识别错误导致的无效棋子配置");
                                                            } else if let Some(msg) = err_msg {
                                                                log::warn!("⚠️  局面验证: {}", msg);
                                                            } else {
                                                                log::info!("✅ 局面通过云库合法性检查");
                                                            }
                                                            
                                                            let _ = app.emit("linker-event", LinkerEvent::Error { message: "引擎反复启动失败，尝试切换识别模型".to_string() });
                                                            
                                                            let current_model = {
                                                                let state = app.state::<crate::commands::AppState>();
                                                                let config = state.config.lock().await;
                                                                let model_path = config.model_path.clone();
                                                                drop(config);  // 显式释放锁
                                                                model_path
                                                            };
                                                            
                                                            if switch_to_next_yolo_model(&app, current_model).await {
                                                                log::info!("已切换识别模型，重置引擎重启计数");
                                                                engine_restart_limiter.lock().await.reset();
                                                                sleep(Duration::from_secs(2)).await;
                                                            } else {
                                                                log::error!("切换识别模型失败");
                                                                sleep(Duration::from_secs(10)).await;
                                                            }
                                                        } else {
                                                            log::warn!("引擎未就绪，尝试自动启动 ({} 次/60秒)", current_count);
                                                            match restart_engine(&engine, &app, id, path, engine_protocol).await {
                                                                Ok(protocol) => {
                                                                    engine_protocol = Some(protocol);
                                                                    sleep(Duration::from_secs(2)).await;
                                                                }
                                                                Err(e) => {
                                                                    let _ = app.emit("linker-event", LinkerEvent::Error { message: format!("引擎启动失败: {}", e) });
                                                                    sleep(Duration::from_secs(5)).await;
                                                                }
                                                            }
                                                        }
                                                    } else {
                                                        let _ = app.emit("linker-event", LinkerEvent::Error { message: format!("引擎未就绪: {}", e) });
                                                        sleep(Duration::from_secs(5)).await;
                                                    }
                                                    
                                                    set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                                }
                                            }
                                        }
                                    } else {
                                        log::info!("云库无走法(book_move_count={})，请求引擎", book_move_count);
                                        match request_engine_move(&engine, &game_arc, &config, &go_params, &mut move_history).await {
                                            Ok(rx) => { 
                                                engine_event_rx = Some(rx);
                                            }
                                            Err(e) => {
                                                log::error!("请求引擎走法失败: {}", e);
                                                
                                                // 尝试自动启动/重启引擎
                                                if let (Some(ref path), Some(ref id)) = (&engine_path_for_restart, &engine_id_for_restart) {
                                                    let should_switch_model = engine_restart_limiter.lock().await.record_restart();
                                                    let current_count = engine_restart_limiter.lock().await.current_count();
                                                    
                                                    if should_switch_model {
                                                        log::error!("60秒内引擎重启{}次已超限，尝试切换 YOLO 识别模型", current_count);
                                                        
                                                        // 先验证当前局面合法性
                                                        let current_fen = {
                                                            let game = game_arc.lock().await;
                                                            game.to_fen()
                                                        };
                                                        log::info!("引擎崩溃局面 FEN (请求引擎出招): {}", current_fen);
                                                        let (is_valid, err_msg) = openbook::validate_board(&openbook_config.cloud_url, &current_fen).await;
                                                        if !is_valid {
                                                            log::error!("❌ 检测到非法局面！云库返回: {:?}", err_msg);
                                                            log::error!("   这很可能是 YOLO 识别错误导致的无效棋子配置");
                                                        } else if let Some(msg) = err_msg {
                                                            log::warn!("⚠️  局面验证: {}", msg);
                                                        } else {
                                                            log::info!("✅ 局面通过云库合法性检查");
                                                        }
                                                        
                                                        let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                            message: "引擎反复启动失败，尝试切换识别模型".to_string() 
                                                        });
                                                        
                                                        let current_model = {
                                                            let state = app.state::<crate::commands::AppState>();
                                                            let config = state.config.lock().await;
                                                            let model_path = config.model_path.clone();
                                                            drop(config);  // 显式释放锁
                                                            model_path
                                                        };
                                                        
                                                        if switch_to_next_yolo_model(&app, current_model).await {
                                                            log::info!("已切换识别模型，重置引擎重启计数");
                                                            engine_restart_limiter.lock().await.reset();
                                                            sleep(Duration::from_secs(2)).await;
                                                        } else {
                                                            log::error!("切换识别模型失败");
                                                            sleep(Duration::from_secs(10)).await;
                                                        }
                                                    } else {
                                                        log::warn!("引擎未就绪，尝试自动启动 ({} 次/60秒)", current_count);
                                                        
                                                        match restart_engine(&engine, &app, id, path, engine_protocol).await {
                                                            Ok(protocol) => {
                                                                engine_protocol = Some(protocol);
                                                                log::info!("引擎自动启动成功，继续运行");
                                                                sleep(Duration::from_secs(2)).await;
                                                            }
                                                            Err(e) => {
                                                                log::error!("引擎自动启动失败: {}", e);
                                                                let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                                    message: format!("引擎启动失败: {}，请手动启动", e) 
                                                                });
                                                                sleep(Duration::from_secs(5)).await;
                                                            }
                                                        }
                                                    }
                                                } else {
                                                    log::warn!("无法自动启动：引擎配置信息缺失");
                                                    let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                        message: format!("引擎未就绪: {}，请手动启动引擎", e) 
                                                    });
                                                    sleep(Duration::from_secs(5)).await;
                                                }
                                                
                                                set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                            }
                                        }
                                    }
                                }
                            } else {
                                major_change_streak = 0;
                                // 棋盘可见但对手尚未落子，重置「无棋盘」计数，正常等待
                                waiting_opp_no_board_ticks = 0;
                                // 使用配置的扫描间隔，不额外延迟
                            }
                        } else {
                            // confirmed_fen=None：若有疑似新局待二次确认（streak>0），
                            // 保留 streak，不要清零；否则正常清零。
                            if major_change_streak == 0 {
                                major_change_streak = 0;
                            }
                            // 累计无法识别棋盘帧数；超时后重置，以便检测新局
                            waiting_opp_no_board_ticks += 1;
                            // ~15 秒（300 × 50ms）仍无棋盘 → 可能结算/大厅界面，重置识别
                            if waiting_opp_no_board_ticks >= 300 {
                                waiting_opp_no_board_ticks = 0;
                                log::warn!("WaitingForOpponent 长时间无法识别棋盘（{}帧），重置至 WaitingForBoard", 300);
                                confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
                                set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                continue;
                            }
                            // 使用配置的扫描间隔，不额外延迟
                        }
                    }
                    LinkerState::Verifying => {
                        if let Some(new_fen) = confirmed_fen {
                            verify_no_confirm_count = 0;
                            let new_board = new_fen.split_whitespace().next().unwrap_or(&new_fen);
                            let rec_result = recognition.as_ref().unwrap();
                            let mut pre_board_diff_coords: Vec<(usize, usize)> = Vec::new();
                            if let Some(pre) = pre_move_fen.as_deref() {
                                if let Ok(pre_state) = crate::game::types::GameState::from_fen(pre) {
                                    pre_board_diff_coords =
                                        board_diff_coords(&pre_state.board, &rec_result.board);
                                }
                            }
                            let board_changed = pre_move_fen.as_deref().map_or(true, |pf| {
                                let pre_board = pf.split_whitespace().next().unwrap_or(pf);
                                pre_board != new_board
                            });
                            if board_changed {
                                log::info!(
                                    "Verifying 棋盘已变化: diff={} coords={}",
                                    pre_board_diff_coords.len(),
                                    format_diff_coords(&pre_board_diff_coords, 12)
                                );
                                // Move confirmed on board
                                let mv = pending_move.take().unwrap_or_default();
                                let pre_move_fen_snapshot = pre_move_fen.clone();
                                // 判断我方是否吃子（在走子前的棋盘上检查目标位置）
                                let is_my_capture = if let Some(ref pre_fen) = pre_move_fen_snapshot {
                                    if let Ok(pre_game) = crate::game::types::GameState::from_fen(pre_fen) {
                                        is_capture_move(&pre_game.board, &mv)
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                };
                                pre_move_fen = None;
                                verify_check_count = 0;
                                retry_count = 0;
                                verify_no_confirm_count = 0;
                                if !mv.is_empty() {
                                    move_history.push(mv.clone());
                                    let mut game = game_arc.lock().await;
                                    game.moves.push(mv.clone());
                                }
                                // ⚠️ 关键修复：expected_fen 必须是理论计算的 S+1，不能用实际识别的 new_fen
                                // 因为在快速扫描下，new_fen 可能已经是 S+2（对手快速响应）
                                expected_fen_after_my_move = pre_move_fen_snapshot
                                    .as_deref()
                                    .and_then(|pre| predict_fen_after_move(pre, &mv));
                                // 如果 predict 失败，宁愿设为 None，让 WaitingForOpponent 用 game.fen 作 fallback
                                
                                if expected_fen_after_my_move.is_none() {
                                    log::warn!("predict_fen_after_move 失败，S+1 预测不可用，WaitingForOpponent 将用 game.fen");
                                }
                                
                                let _ = app.emit(
                                    "linker-event",
                                    LinkerEvent::MoveExecuted { move_str: mv },
                                );
                                
                                // ⚠️ 关键修复：不要在 Verifying 成功后立即更新 game.board 为识别结果
                                // 因为识别结果可能已经包含对手的快速响应（S+2），会导致 game.fen 不是 S+1
                                // 改为：如果 expected_fen_after_my_move 可用，用它更新 game；否则用识别结果
                                let rec_verified = recognition.as_ref().unwrap();
                                
                                // 更新棋盘屏幕坐标（这个必须用识别结果）
                                *geo_arc.lock().await = Some(BoardGeometry {
                                    board_x: rec_verified.board_x,
                                    board_y: rec_verified.board_y,
                                    board_w: rec_verified.board_w,
                                    board_h: rec_verified.board_h,
                                    red_at_bottom: rec_verified.red_at_bottom,
                                });
                                
                                // 更新 game 状态
                                {
                                    let mut game = game_arc.lock().await;
                                    
                                    // 先记录当前方向用于后续逻辑
                                    let is_red_side = rec_verified.red_at_bottom;
                                    
                                    // 如果有准确的 S+1 预测，用它；否则用识别结果
                                    if let Some(ref expected_s1) = expected_fen_after_my_move {
                                        // 用预测的 S+1 更新 game（已包含正确的 side_to_move）
                                        if let Ok(predicted_game) = crate::game::types::GameState::from_fen(expected_s1) {
                                            game.board = predicted_game.board;
                                            game.side_to_move = predicted_game.side_to_move;
                                            // move_number 和 halfmove_clock 手动维护（predict 函数没更新这些）
                                            log::info!("[Verifying成功] 使用预测的 S+1 更新 game.board 和 side_to_move={:?}",
                                                game.side_to_move);
                                        } else {
                                            log::warn!("[Verifying成功] 预测的 S+1 解析失败，使用识别结果");
                                            game.board = rec_verified.board;
                                            // 手动切换 side_to_move
                                            if is_red_side {
                                                game.side_to_move = crate::recognizer::PieceColor::Black;
                                            } else {
                                                game.side_to_move = crate::recognizer::PieceColor::Red;
                                            }
                                        }
                                    } else {
                                        // 没有预测结果，使用识别结果（可能不准确）
                                        log::warn!("[Verifying成功] 无 S+1 预测，使用识别结果（可能包含对手走法）");
                                        game.board = rec_verified.board;
                                        // 手动切换 side_to_move
                                        if is_red_side {
                                            game.side_to_move = crate::recognizer::PieceColor::Black;
                                        } else {
                                            game.side_to_move = crate::recognizer::PieceColor::Red;
                                        }
                                    }
                                    
                                    game.red_at_bottom = rec_verified.red_at_bottom;
                                    
                                    // 更新回合数：若我方是黑方（！red_at_bottom）则回合数 +1
                                    if !is_red_side {
                                        game.move_number += 1;
                                    }
                                    
                                    // 更新半回合计数
                                    if is_my_capture {
                                        game.halfmove_clock = 0;
                                        log::info!("[半回合] 我方吃子，重置 halfmove_clock=0");
                                    } else {
                                        game.halfmove_clock += 1;
                                        log::info!("[半回合] 我方未吃子，halfmove_clock={}", game.halfmove_clock);
                                    }
                                    
                                    // 重新生成 FEN（包含正确的 side_to_move, move_number, halfmove_clock）
                                    game.fen = game.to_fen();
                                    log::info!("[回合] 我方落子后: 第{}回合 {}走",
                                        game.move_number,
                                        if game.side_to_move == crate::recognizer::PieceColor::Red { "红方" } else { "黑方" });
                                }
                                // Reset confirm buffer's "current" marker so WaitingForOpponent
                                // can immediately re-confirm the board. If the opponent already
                                // moved during Verifying, the existing history frames are enough
                                // to detect it on the very next push().
                                confirm_buf.reset_current();
                                set_state(&state_arc, &app, LinkerState::WaitingForOpponent).await;
                            } else {
                                log::warn!(
                                    "Verifying 棋盘未变化: pending_move={:?} diff={} coords={} pre_board={} cur_board={}",
                                    pending_move,
                                    pre_board_diff_coords.len(),
                                    format_diff_coords(&pre_board_diff_coords, 12),
                                    pre_move_fen
                                        .as_deref()
                                        .and_then(|pf| pf.split_whitespace().next())
                                        .unwrap_or("<none>"),
                                    new_board
                                );
                                // Board unchanged this round. Allow ConfirmBuffer to re-confirm
                                // the same stable board in subsequent frames, otherwise it will
                                // only emit once and retry escalation becomes too slow.
                                confirm_buf.reset_current();
                                verify_check_count += 1;
                                if verify_check_count >= config.move_fail_check_count {
                                    verify_check_count = 0;
                                    if retry_count < config.move_retry_count {
                                        retry_count += 1;
                                        log::warn!("走子未确认，第{}次重试", retry_count);
                                        if let Some(ref mv) = pending_move {
                                            let geo = geo_arc.lock().await.clone();
                                            if let Some(geo) = geo {
                                                set_state(&state_arc, &app, LinkerState::Moving).await;
                                                let _ = app.emit(
                                                    "linker-event",
                                                    LinkerEvent::ExecutingMove {
                                                        move_str: mv.clone(),
                                                    },
                                                );
                                                if let Err(e) = execute_move(
                                                    hwnd,
                                                    mv,
                                                    &geo,
                                                    &config,
                                                    black_side_flip_row_mapping(&geo, retry_count),
                                                )
                                                .await
                                                {
                                                    log::warn!("走子重试执行失败: {}", e);
                                                    set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                                } else {
                                                    confirm_buf =
                                                        ConfirmBuffer::new(config.confirm_frames as usize);
                                                    verify_no_confirm_count = 0;
                                                    set_state(&state_arc, &app, LinkerState::Verifying).await;
                                                    
                                                    // Force-accept expected FEN after retry
                                                    // if let Some(ref expected) = expected_fen_after_my_move {
                                                    //     confirm_buf.force_accept(expected.clone());
                                                    //     log::info!("[优化] 重试后立即接受预期局面");
                                                    // }
                                                }
                                            }
                                        }
                                    } else {
                                        // Give up, reset to board detection
                                        log::warn!("走子重试耗尽，重置识别");
                                        pending_move = None;
                                        pre_move_fen = None;
                                        retry_count = 0;
                                        verify_no_confirm_count = 0;
                                        set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                    }
                                } else {
                                    // 使用配置的扫描间隔，不额外延迟
                                }
                            }
                        } else {
                            verify_no_confirm_count += 1;
                            // confirmed_fen may stay None when recognition jitters and never reaches
                            // N stable frames. Escalate periodically to avoid getting stuck in Verifying.
                            let no_confirm_threshold = config
                                .move_fail_check_count
                                .saturating_mul(config.confirm_frames.max(1))
                                .saturating_mul(2)
                                .max(10);

                            if verify_no_confirm_count >= no_confirm_threshold {
                                verify_no_confirm_count = 0;
                                verify_check_count += 1;
                                log::warn!(
                                    "验证阶段长时间无稳定识别，第{}次检查(阈值={})",
                                    verify_check_count,
                                    no_confirm_threshold
                                );

                                if verify_check_count >= config.move_fail_check_count {
                                    verify_check_count = 0;
                                    if retry_count < config.move_retry_count {
                                        retry_count += 1;
                                        log::warn!("走子未确认(无稳定识别)，第{}次重试", retry_count);
                                        if let Some(ref mv) = pending_move {
                                            let geo = geo_arc.lock().await.clone();
                                            if let Some(geo) = geo {
                                                set_state(&state_arc, &app, LinkerState::Moving).await;
                                                let _ = app.emit(
                                                    "linker-event",
                                                    LinkerEvent::ExecutingMove {
                                                        move_str: mv.clone(),
                                                    },
                                                );
                                                if let Err(e) = execute_move(
                                                    hwnd,
                                                    mv,
                                                    &geo,
                                                    &config,
                                                    black_side_flip_row_mapping(&geo, retry_count),
                                                )
                                                .await
                                                {
                                                    log::warn!("走子重试执行失败(无稳定识别): {}", e);
                                                    set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                                } else {
                                                    confirm_buf =
                                                        ConfirmBuffer::new(config.confirm_frames as usize);
                                                    set_state(&state_arc, &app, LinkerState::Verifying).await;
                                                }
                                            }
                                        }
                                    } else {
                                        log::warn!("走子重试耗尽(无稳定识别)，重置识别");
                                        pending_move = None;
                                        pre_move_fen = None;
                                        retry_count = 0;
                                        set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                    }
                                }
                            }

                            // 使用配置的扫描间隔，不额外延迟
                        }
                    }
                    _ => unreachable!(),
                }
            }

            // ── Engine analysis state ──────────────────────────────────────
            LinkerState::Analyzing => {
                if let Some(ref mut rx) = engine_event_rx {
                    // Wait for engine event with a short timeout to allow control commands
                    let recv_result =
                        tokio::time::timeout(Duration::from_millis(50), rx.recv()).await;

                    match recv_result {
                        Ok(Ok(EngineEvent::Info(info))) => {
                            // Track latest score for instant-mate detection
                            if info.score.is_some() {
                                last_score = info.score.clone();
                            }
                            
                            // If in MultiPV mode, collect candidate moves from each pv
                            if is_multipv_mode {
                                if let (Some(multipv_idx), Some(first_move)) = (info.multipv, info.pv.first()) {
                                    multipv_candidates.insert(multipv_idx, first_move.clone());
                                    log::debug!("[MultiPV] 收集候选走法 multipv={} move={}", multipv_idx, first_move);
                                }
                            }
                        }
                        Ok(Ok(EngineEvent::BestMove { bestmove, .. })) => {
                            engine_event_rx = None;
                            let mut mv = bestmove.bestmove.clone();
                            
                            // ── MultiPV 模式下选择非重复走法 ──────────────────────────────────────────────────
                            let just_exited_multipv = if is_multipv_mode {
                                is_multipv_mode = false;
                                
                                // 从收集到的候选走法中选择一个非重复的
                                let avoid_move = repetitive_move_to_avoid.as_deref().unwrap_or("");
                                let mut selected_move: Option<String> = None;
                                
                                // 按 multipv 索引排序，优先选择第二个方案
                                let mut sorted_candidates: Vec<_> = multipv_candidates.iter().collect();
                                sorted_candidates.sort_by_key(|(idx, _)| *idx);
                                
                                for (idx, candidate_mv) in sorted_candidates.iter() {
                                    if candidate_mv.as_str() != avoid_move {
                                        selected_move = Some(candidate_mv.to_string());
                                        log::info!("[MultiPV] 选择第{}个方案: {} (避免 {})", idx, candidate_mv, avoid_move);
                                        break;
                                    }
                                }
                                
                                // 如果所有方案都一样（极端情况），使用第二个方案
                                if selected_move.is_none() && sorted_candidates.len() >= 2 {
                                    selected_move = Some(sorted_candidates[1].1.clone());
                                    log::warn!("[MultiPV] 所有方案相同，强制选择第2个: {}", selected_move.as_ref().unwrap());
                                }
                                
                                if let Some(chosen) = selected_move {
                                    mv = chosen;
                                } else {
                                    log::error!("[MultiPV] 未收集到候选走法，使用默认 bestmove");
                                }
                                
                                // 清理 MultiPV 状态
                                multipv_candidates.clear();
                                repetitive_move_to_avoid = None;
                                
                                // 重置 MultiPV 为 1
                                let engine_guard = engine.lock().await;
                                if let Some(e) = engine_guard.as_ref() {
                                    let _ = e.set_option("MultiPV", "1").await;
                                }
                                drop(engine_guard);
                                
                                true  // 标记刚从 MultiPV 出来，跳过后续循环检测
                            } else {
                                false
                            };

                            // ── 局面重复检测与强制变招 ────────────────────────────────────────────────────────────────────
                            // 如果刚从 MultiPV 返回，已经选择了替代方案，跳过循环检测直接执行
                            if !just_exited_multipv {
                                // 检查"要走之前"的局面列表，比较 S 和 S+2（隔一位，因为中间是对方走）
                                // 需要至少 3 个记录：S, S+1(对方走完), S+2(又轮到我)
                                let should_use_multipv = if positions_before_our_move.len() >= 3 {
                                    let len = positions_before_our_move.len();
                                    let current_pos = &positions_before_our_move[len - 1];  // S+2 (当前)
                                    let two_moves_ago = &positions_before_our_move[len - 3]; // S (两轮前)
                                    
                                    log::debug!(
                                        "[重复检测] 检查局面重复(隔位): len={}, current(S+2)={}, two_ago(S)={}, 相同={}",
                                        len,
                                        &current_pos[..current_pos.len().min(30)],
                                        &two_moves_ago[..two_moves_ago.len().min(30)],
                                        current_pos == two_moves_ago
                                    );
                                    
                                    if current_pos == two_moves_ago {
                                        // 当前"要走之前"的局面与两轮前相同，说明在循环
                                        log::warn!(
                                            "[重复检测] 检测到循环：S+2({}) == S({}), 本次推荐走法 {} 可能继续循环，启用 MultiPV 变招",
                                            &current_pos[..current_pos.len().min(40)],
                                            &two_moves_ago[..two_moves_ago.len().min(40)],
                                            mv
                                        );
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                };

                                if should_use_multipv {
                                    // 使用 MultiPV=2 重新请求引擎，让它给出两个方案
                                    is_multipv_mode = true;
                                    repetitive_move_to_avoid = Some(mv.clone());
                                    multipv_candidates.clear();
                                    
                                    let engine_guard = engine.lock().await;
                                    if let Some(e) = engine_guard.as_ref() {
                                        let _ = e.set_option("MultiPV", "2").await;
                                    }
                                    drop(engine_guard);
                                    
                                    match request_engine_move(&engine, &game_arc, &config, &go_params, &mut move_history).await {
                                        Ok(rx) => {
                                            engine_event_rx = Some(rx);
                                            log::info!("[重复检测] 已设置 MultiPV=2，重新请求引擎给出多个方案");
                                            continue;
                                        }
                                        Err(e) => {
                                            log::error!("[重复检测] 重新请求引擎失败: {}，将继续使用原走法", e);
                                            is_multipv_mode = false;
                                            multipv_candidates.clear();
                                            repetitive_move_to_avoid = None;
                                        }
                                    }
                                }
                            }

                            // Instant mate check: skip delay if we have a winning mate score
                            let is_instant_mate = config.instant_mate_move
                                && last_score.as_ref().map_or(false, |s| s.is_mate_winning());

                            if !is_instant_mate {
                                let delay = random_delay(
                                    config.move_delay_min_ms,
                                    config.move_delay_max_ms,
                                );
                                sleep(Duration::from_millis(delay)).await;
                            }

                            // Execute the move
                            let geo = geo_arc.lock().await.clone();
                            if let Some(geo) = geo {
                                // Save pre-move FEN for verification
                                {
                                    let game = game_arc.lock().await;
                                    pre_move_fen = Some(game.fen.clone());
                                }
                                pending_move = Some(mv.clone());
                                retry_count = 0;
                                verify_check_count = 0;
                                verify_no_confirm_count = 0;
                                set_state(&state_arc, &app, LinkerState::Moving).await;
                                let _ = app.emit(
                                    "linker-event",
                                    LinkerEvent::ExecutingMove { move_str: mv.clone() },
                                );

                                if let Err(e) = execute_move(
                                    hwnd,
                                    &mv,
                                    &geo,
                                    &config,
                                    black_side_flip_row_mapping(&geo, retry_count),
                                )
                                .await
                                {
                                    log::warn!("走子失败(Analyzing): {}", e);
                                    confirm_buf.reset_current();
                                    set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                    continue;
                                }

                                // Reset confirm buffer and transition to verifying
                                confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
                                set_state(&state_arc, &app, LinkerState::Verifying).await;
                                
                                // Force-accept expected FEN after engine move
                                // if let Some(ref expected) = expected_fen_after_my_move {
                                //     confirm_buf.force_accept(expected.clone());
                                //     log::info!("[优化] 引擎走子后立即接受预期局面");
                                // }
                            } else {
                                // No geometry — reset
                                log::warn!("无棋盘坐标信息，无法走子，重置识别");
                                confirm_buf.reset_current();
                                set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                            }
                        }
                        Ok(Ok(EngineEvent::Error { message })) => {
                            log::warn!("引擎错误: {}", message);
                            engine_event_rx = None;
                            
                            // 尝试自动重启引擎
                            if let (Some(ref path), Some(ref id)) = (&engine_path_for_restart, &engine_id_for_restart) {
                                let should_switch_model = engine_restart_limiter.lock().await.record_restart();
                                let current_count = engine_restart_limiter.lock().await.current_count();
                                
                                if should_switch_model {
                                    log::error!("60秒内引擎重启{}次已超限，尝试切换 YOLO 识别模型", current_count);
                                    let _ = app.emit("linker-event", LinkerEvent::Error { 
                                        message: "引擎反复崩溃，尝试切换识别模型".to_string() 
                                    });
                                    
                                    let current_model = {
                                        let state = app.state::<crate::commands::AppState>();
                                        let config = state.config.lock().await;
                                        let model_path = config.model_path.clone();
                                        drop(config);  // 显式释放锁
                                        model_path
                                    };
                                    
                                    if switch_to_next_yolo_model(&app, current_model).await {
                                        log::info!("已切换识别模型，重置引擎重启计数");
                                        engine_restart_limiter.lock().await.reset();
                                        sleep(Duration::from_secs(2)).await;
                                    } else {
                                        log::error!("切换识别模型失败");
                                        sleep(Duration::from_secs(10)).await;
                                    }
                                } else {
                                    log::warn!("引擎错误，尝试自动重启 ({} 次/60秒)", current_count);
                                    
                                    match restart_engine(&engine, &app, id, path, engine_protocol).await {
                                        Ok(protocol) => {
                                            engine_protocol = Some(protocol);
                                            sleep(Duration::from_secs(2)).await;
                                        }
                                        Err(e) => {
                                            log::error!("引擎自动重启失败: {}", e);
                                            let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                message: format!("引擎重启失败: {}，请手动重启", e) 
                                            });
                                            sleep(Duration::from_secs(5)).await;
                                        }
                                    }
                                }
                            } else {
                                log::warn!("无法自动重启：引擎配置信息缺失");
                                let _ = app.emit("linker-event", LinkerEvent::Error { 
                                    message: "引擎错误，请手动重启引擎".to_string() 
                                });
                                sleep(Duration::from_secs(5)).await;
                            }
                            
                            confirm_buf.reset_current();
                            set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                        }
                        Ok(Err(broadcast::error::RecvError::Closed)) => {
                            engine_event_rx = None;
                            log::warn!("引擎事件通道已关闭，可能引擎崩溃");
                            
                            // 尝试自动重启引擎
                            if let (Some(ref path), Some(ref id)) = (&engine_path_for_restart, &engine_id_for_restart) {
                                let should_switch_model = engine_restart_limiter.lock().await.record_restart();
                                let current_count = engine_restart_limiter.lock().await.current_count();
                                
                                if should_switch_model {
                                    log::error!("60秒内引擎重启{}次已超限，尝试切换 YOLO 识别模型", current_count);
                                    let _ = app.emit("linker-event", LinkerEvent::Error { 
                                        message: "引擎反复崩溃，尝试切换识别模型".to_string() 
                                    });
                                    
                                    let current_model = {
                                        let state = app.state::<crate::commands::AppState>();
                                        let config = state.config.lock().await;
                                        let model_path = config.model_path.clone();
                                        drop(config);  // 显式释放锁
                                        model_path
                                    };
                                    
                                    if switch_to_next_yolo_model(&app, current_model).await {
                                        log::info!("已切换识别模型，重置引擎重启计数");
                                        engine_restart_limiter.lock().await.reset();
                                        sleep(Duration::from_secs(2)).await;
                                    } else {
                                        log::error!("切换识别模型失败");
                                        sleep(Duration::from_secs(10)).await;
                                    }
                                } else {
                                    log::warn!("引擎进程退出，尝试自动重启 ({} 次/60秒)", current_count);
                                    
                                    match restart_engine(&engine, &app, id, path, engine_protocol).await {
                                        Ok(protocol) => {
                                            engine_protocol = Some(protocol);
                                            sleep(Duration::from_secs(2)).await;
                                        }
                                        Err(e) => {
                                            log::error!("引擎自动重启失败: {}", e);
                                            let _ = app.emit("linker-event", LinkerEvent::Error { 
                                                message: format!("引擎重启失败: {}，请手动重启", e) 
                                            });
                                            sleep(Duration::from_secs(5)).await;
                                        }
                                    }
                                }
                            } else {
                                log::warn!("无法自动重启：引擎配置信息缺失");
                                let _ = app.emit("linker-event", LinkerEvent::Error { 
                                    message: "引擎进程退出，请手动重启引擎".to_string() 
                                });
                                sleep(Duration::from_secs(5)).await;
                            }
                            
                            confirm_buf.reset_current();
                            set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                        }
                        Ok(Err(broadcast::error::RecvError::Lagged(_))) => {
                            // Missed some events (lagged), just continue
                        }
                        Err(_) => {
                            // Timeout — loop to check control commands.
                            // 每 20 tick（~1 秒）做一次后台截图扫描，检测游戏是否已结束/新局已开始。
                            // 这样即使引擎在无限思考，棋盘发生重大变化时也能及时响应。
                            analyze_scan_ticks += 1;
                            if analyze_scan_ticks >= 20 {
                                analyze_scan_ticks = 0;
                                if let Ok(img) = capture_window(hwnd, config.capture_mode) {
                                    let recognition_result = {
                                        let rec_opt = recognizer_holder.lock().await;
                                        if let Some(rec) = rec_opt.as_ref() {
                                            rec.recognize(&img)
                                        } else {
                                            Ok(None)
                                        }
                                    };
                                    if let Ok(Some(rec)) = recognition_result {
                                        let diff = {
                                            let game = game_arc.lock().await;
                                            count_board_differences(&game.board, &rec.board)
                                        };
                                        
                                        // Analyzing 状态下棋盘理论上不应该变化（我方回合）
                                        if diff > 0 {
                                            if diff > 4 {
                                                log::info!(
                                                    "Analyzing 期间检测到局面重大变化(diff={})，中断引擎 → WaitingForBoard",
                                                    diff
                                                );
                                                // 停止引擎
                                                if engine_event_rx.take().is_some() {
                                                    let engine_guard = engine.lock().await;
                                                    if let Some(e) = engine_guard.as_ref() {
                                                        let _ = e.stop().await;
                                                    }
                                                }
                                                // 清除本局状态，等走到 WaitingForBoard 后重新识别新局
                                                confirm_buf = ConfirmBuffer::new(config.confirm_frames as usize);
                                                waiting_opp_no_board_ticks = 0;
                                                set_state(&state_arc, &app, LinkerState::WaitingForBoard).await;
                                                continue;
                                            } else {
                                                // diff 在 1-4 之间：可能是识别误差或对手撤回
                                                log::warn!(
                                                    "⚠️ [Analyzing异常] 检测到轻微棋盘变化 diff={} (期望0)，可能是识别误差或对手操作",
                                                    diff
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Ok(Ok(_)) => {}
                    }
                } else {
                    // No engine subscription — shouldn't normally happen
                    sleep(Duration::from_millis(100)).await;
                }
            }

            // ── Moving: transient intermediate state ──────────────────────
            LinkerState::Moving => {
                // Moving is handled synchronously within the Analyzing branch above
                sleep(Duration::from_millis(50)).await;
            }

            _ => {
                // Fast scan mode for critical states waiting for board changes
                // WaitingForOpponent: detecting opponent's move
                // Verifying: confirming our move execution
                // Use minimal delay (5ms) to quickly gather confirm_frames
                let delay_ms = match cur_state {
                    LinkerState::WaitingForOpponent | LinkerState::Verifying => {
                        // Fast confirm mode: minimal delay to quickly detect changes
                        5
                    }
                    _ => config.scan_interval_ms,
                };
                sleep(Duration::from_millis(delay_ms)).await;
            }
        }
    }

    Ok(())
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

/// Fast continuous recognition until board is stable.
/// Returns the confirmed FEN as soon as N consecutive recognitions match, 
/// without waiting for scan_interval between attempts.
/// This mimics the "isSame(board1, board2)" pattern from the reference implementation.
async fn fast_confirm_board(
    hwnd: u64,
    recognizer_holder: &Arc<Mutex<Option<Arc<Recognizer>>>>,
    capture_mode: crate::capture::types::CaptureMode,
    confirm_count: usize,
    max_attempts: usize,
) -> Option<BoardRecognition> {
    let mut history: Vec<String> = Vec::new();
    let mut last_result: Option<BoardRecognition> = None;

    for attempt in 0..max_attempts {
        // Capture and recognize without delay (not async operations)
        let img = match capture_window(hwnd, capture_mode) {
            Ok(img) => img,
            Err(e) => {
                log::warn!("fast_confirm_board: capture failed (attempt {}): {}", attempt, e);
                sleep(Duration::from_millis(5)).await; // Brief pause on error
                continue;
            }
        };

        let result = {
            let rec = match recognizer_holder.lock().await.as_ref() {
                Some(r) => r.clone(),
                None => {
                    log::warn!("fast_confirm_board: recognizer not loaded (attempt {})", attempt);
                    sleep(Duration::from_millis(5)).await;
                    continue;
                }
            };
            match rec.recognize(&img) {
                Ok(opt) => opt,
                Err(e) => {
                    log::warn!("fast_confirm_board: recognize failed (attempt {}): {}", attempt, e);
                    sleep(Duration::from_millis(5)).await;
                    continue;
                }
            }
        };

        if result.is_none() {
            history.clear();
            sleep(Duration::from_millis(5)).await;
            continue;
        }

        let rec = result.unwrap();
        let board_part = rec.fen.split_whitespace().next().unwrap_or("").to_string();
        
        if board_part.is_empty() {
            history.clear();
            sleep(Duration::from_millis(5)).await;
            continue;
        }

        history.push(board_part.clone());
        last_result = Some(rec);

        // Keep only the last confirm_count entries
        if history.len() > confirm_count {
            history.remove(0);
        }

        // Check if all entries match
        if history.len() == confirm_count && history.iter().all(|f| *f == board_part) {
            log::info!("fast_confirm_board: confirmed after {} attempts", attempt + 1);
            return last_result;
        }

        // Optional: tiny delay between attempts to avoid excessive CPU
        // but keep it minimal (5ms vs the normal 30-200ms scan_interval)
        if attempt < max_attempts - 1 {
            sleep(Duration::from_millis(5)).await;
        }
    }

    log::warn!("fast_confirm_board: no stable board after {} attempts", max_attempts);
    None
}

async fn set_state(arc: &Arc<RwLock<LinkerState>>, app: &AppHandle, new: LinkerState) {
    *arc.write().await = new;
    let _ = app.emit("linker-event", LinkerEvent::StateChanged { state: new });
}

/// Returns true if it is currently our side's turn to move.
#[allow(dead_code)]
async fn play_side_to_move(game_arc: &Arc<Mutex<GameState>>, play_side: PlaySide) -> bool {
    use crate::recognizer::PieceColor;
    let game = game_arc.lock().await;
    match play_side {
        PlaySide::Red => game.side_to_move == PieceColor::Red,
        PlaySide::Black => game.side_to_move == PieceColor::Black,
    }
}

/// Update the shared game state from a fresh board recognition.
/// 仅更新棋盘布局和屏幕坐标；side_to_move / move_number / fen 由各调用点负责更新。
async fn update_game_from_recognition(
    game_arc: &Arc<Mutex<GameState>>,
    rec: &BoardRecognition,
    geo_arc: &Arc<Mutex<Option<BoardGeometry>>>,
) {
    let mut game = game_arc.lock().await;
    game.board = rec.board;
    game.red_at_bottom = rec.red_at_bottom;
    // NOTE：side_to_move / move_number / fen 在调用本函数后，由调用方按对局语义显式设置。

    // 保存棋盘屏幕坐标
    *geo_arc.lock().await = Some(BoardGeometry {
        board_x: rec.board_x,
        board_y: rec.board_y,
        board_w: rec.board_w,
        board_h: rec.board_h,
        red_at_bottom: rec.red_at_bottom,
    });
}

/// Send `position` + `go` to the engine. Returns a broadcast receiver to await BestMove.
async fn request_engine_move(
    engine_lock: &Arc<Mutex<Option<EngineProcess>>>,
    game_arc: &Arc<Mutex<GameState>>,
    config: &LinkerConfig,
    go_params: &GoParams,
    move_history: &mut Vec<String>,
) -> anyhow::Result<broadcast::Receiver<EngineEvent>> {
    let engine_guard = engine_lock.lock().await;
    let engine = match engine_guard.as_ref() {
        Some(e) => e,
        None => bail!("引擎未启动"),
    };

    // Subscribe BEFORE sending go (to not miss bestmove response)
    let rx = engine.subscribe();

    let fen = game_arc.lock().await.fen.clone();

    engine
        .set_position(&fen, &[])
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    // Check for repeated moves and send banmoves if needed
    let ban = detect_repetition(move_history);
    if !ban.is_empty() && config.anti_repetition {
        let _ = engine.ban_moves(ban).await;
    }

    engine.go(go_params.clone()).await.map_err(|e| anyhow::anyhow!(e))?;

    Ok(rx)
}

/// Try to get a move from the cloud opening book.
/// Returns Some(uci_move_string) if a book move is found, None otherwise.
async fn try_cloud_book(
    openbook_config: &crate::config::types::OpenBookSettings,
    game_arc: &Arc<Mutex<GameState>>,
    book_move_count: u32,
) -> Option<String> {
    if !openbook_config.cloud_enabled {
        return None;
    }
    if book_move_count >= openbook_config.max_book_moves {
        log::info!("已达到云库最大使用步数 ({}), 切换引擎", openbook_config.max_book_moves);
        return None;
    }

    let fen = game_arc.lock().await.fen.clone();
    match openbook::query_cloud(&openbook_config.cloud_url, &fen).await {
        Ok(moves) if !moves.is_empty() => {
            if let Some(chosen) = openbook::select_book_move(&moves, openbook_config.strategy) {
                log::info!("云库命中: {} (score={:?}, wr={:?})", chosen.mv, chosen.score, chosen.win_rate);
                Some(chosen.mv.clone())
            } else {
                None
            }
        }
        Ok(_) => {
            log::info!("云库无走法, 回退到引擎");
            None
        }
        Err(e) => {
            log::warn!("云库查询失败: {}, 回退到引擎", e);
            None
        }
    }
}

/// Count how many squares differ between two board states.
/// A normal single move changes exactly 2 squares (from and to).
/// More than 2 differences indicates a new game or non-incremental position change.
fn count_board_differences(
    old_board: &[[Option<Piece>; 9]; 10],
    new_board: &[[Option<Piece>; 9]; 10],
) -> usize {
    let mut count = 0;
    for row in 0..10 {
        for col in 0..9 {
            if old_board[row][col] != new_board[row][col] {
                count += 1;
            }
        }
    }
    count
}

fn board_diff_coords(
    old_board: &[[Option<Piece>; 9]; 10],
    new_board: &[[Option<Piece>; 9]; 10],
) -> Vec<(usize, usize)> {
    let mut diffs = Vec::new();
    for row in 0..10 {
        for col in 0..9 {
            if old_board[row][col] != new_board[row][col] {
                diffs.push((row, col));
            }
        }
    }
    diffs
}

fn format_diff_coords(diffs: &[(usize, usize)], max_show: usize) -> String {
    if diffs.is_empty() {
        return "[]".to_string();
    }
    let shown: Vec<String> = diffs
        .iter()
        .take(max_show)
        .map(|(r, c)| format!("({}, {})", r, c))
        .collect();
    if diffs.len() > max_show {
        format!("[{} ... +{}]", shown.join(", "), diffs.len() - max_show)
    } else {
        format!("[{}]", shown.join(", "))
    }
}

/// Convert grid position (row, col) to UCI move notation.
/// row/col are in UCI convention: row 0-9, col 0-8.
fn grid_to_uci(row: usize, col: usize) -> String {
    let file = (b'a' + col as u8) as char;
    format!("{}{}", file, row)
}

/// Infer opponent's move from board differences.
/// Returns UCI move string if exactly 2 squares changed (normal move).
fn infer_move_from_boards(
    old_board: &[[Option<Piece>; 9]; 10],
    new_board: &[[Option<Piece>; 9]; 10],
) -> Option<String> {
    let diff_coords = board_diff_coords(old_board, new_board);
    
    if diff_coords.len() != 2 {
        log::debug!("[推测对手走法] 变化格数={} 不等于2，无法推测", diff_coords.len());
        return None;
    }
    
    // Find which square lost a piece (from) and which gained a piece (to)
    let (r0, c0) = diff_coords[0];
    let (r1, c1) = diff_coords[1];
    
    let old_0 = old_board[r0][c0];
    let new_0 = new_board[r0][c0];
    let old_1 = old_board[r1][c1];
    let new_1 = new_board[r1][c1];
    
    // from square: had piece, now empty (or changed)
    // to square: was empty (or had opponent piece), now has piece
    let (from_row, from_col, to_row, to_col) = 
        if old_0.is_some() && new_0.is_none() {
            // Square 0 lost piece → square 1 gained it
            (r0, c0, r1, c1)
        } else if old_1.is_some() && new_1.is_none() {
            // Square 1 lost piece → square 0 gained it
            (r1, c1, r0, c0)
        } else {
            log::debug!("[推测对手走法] 无法确定from/to: ({},{})={:?}->{:?}, ({},{})={:?}->{:?}",
                r0, c0, old_0, new_0, r1, c1, old_1, new_1);
            return None;
        };
    
    // Convert board indices back to UCI row indexing
    // board[board_idx] stores FEN rank (9 - board_idx)
    // UCI row = FEN rank
    let from_uci_row = 9 - from_row;
    let to_uci_row = 9 - to_row;
    
    let move_str = format!(
        "{}{}",
        grid_to_uci(from_uci_row, from_col),
        grid_to_uci(to_uci_row, to_col)
    );
    
    log::info!("[✓ 推测对手走法] {} (board {} → {})", 
        &move_str,
        format!("({},{})", from_row, from_col),
        format!("({},{})", to_row, to_col)
    );
    
    Some(move_str)
}

/// Check if a move is a capture.
/// Returns true if the destination square has a piece (will be captured).
fn is_capture_move(board: &[[Option<Piece>; 9]; 10], mv: &str) -> bool {
    let ((_, _), (to_row, to_col)) = match uci_move_to_grid(mv) {
        Some(coords) => coords,
        None => return false,
    };
    
    // Convert UCI row to board index
    let to_board = 9 - to_row;
    
    // Check if destination has a piece
    board[to_board][to_col].is_some()
}

/// Predict position after applying one UCI move on top of a pre-move FEN.
/// Used to keep a stable S+1 reference so WaitingForOpponent can detect
/// opponent fast replies (S+2) immediately.
fn predict_fen_after_move(pre_fen: &str, mv: &str) -> Option<String> {
    let mut game = crate::game::types::GameState::from_fen(pre_fen).ok()?;
    let ((from_row, from_col), (to_row, to_col)) = uci_move_to_grid(mv)?;

    // board[row_idx] stores FEN rank 0 at index 0.
    // FEN rank 0 corresponds to UCI rank 9 (black's back rank in standard notation).
    // Therefore: board_idx = 9 - uci_rank.
    let from_board = 9 - from_row;
    let to_board = 9 - to_row;

    let moving = game.board[from_board][from_col]?;
    let is_capture = game.board[to_board][to_col].is_some();
    
    game.board[from_board][from_col] = None;
    game.board[to_board][to_col] = Some(moving);

    // 切换走子方
    game.side_to_move = match moving.color {
        crate::recognizer::PieceColor::Red => crate::recognizer::PieceColor::Black,
        crate::recognizer::PieceColor::Black => crate::recognizer::PieceColor::Red,
    };
    
    // 更新回合数：黑方走完后回合数 +1
    if moving.color == crate::recognizer::PieceColor::Black {
        game.move_number += 1;
    }
    
    // 更新半回合计数：吃子归零，否则 +1
    if is_capture {
        game.halfmove_clock = 0;
    } else {
        game.halfmove_clock += 1;
    }

    Some(game.to_fen())
}

enum InitialState {
    BothInitial,
    RedMovedOnce,
    BlackMovedOnce,
    Other,
}

/// Analyze the board to determine if it's in the initial state, or if exactly one move has been made.
/// Returns `InitialState`.
///
/// The check is done piece-by-piece against the standard starting position,
/// accounting for `red_at_bottom` orientation.
fn analyze_initial_state(
    board: &[[Option<Piece>; 9]; 10],
    red_at_bottom: bool,
) -> InitialState {
    use crate::recognizer::PieceColor;
    // recognize 返回的 board 始终以图像坐标存储（行0=图像顶部=黑方主力，行9=底部=红方主力），
    // 与 red_at_bottom 无关。之前对 red_at_bottom=false 用 RNBAKABNR 开头是错误的，
    // 会导致全程 diffs=33，analyze_initial_state 永远返回 Other，新局门卫永远不触发。
    let _ = red_at_bottom; // orientation只影响谁先走，不影响 raw board FEN
    let initial_fen = "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w";
    let initial_board = match crate::game::types::GameState::from_fen(initial_fen) {
        Ok(gs) => gs.board,
        Err(_) => return InitialState::Other,
    };

    let mut diffs = Vec::new();
    for row in 0..10 {
        for col in 0..9 {
            if board[row][col] != initial_board[row][col] {
                diffs.push((row, col));
            }
        }
    }

    if diffs.is_empty() {
        return InitialState::BothInitial;
    }

    log::info!(
        "[analyze_initial_state] diffs={} diff_coords={}",
        diffs.len(),
        diffs.iter().take(8).map(|(r,c)| format!("({},{})", r, c)).collect::<Vec<_>>().join(",")
    );

    if diffs.len() == 2 {
        let (r1, c1) = diffs[0];
        let (r2, c2) = diffs[1];
        
        let p1_init = initial_board[r1][c1];
        let p1_curr = board[r1][c1];
        let p2_init = initial_board[r2][c2];
        let p2_curr = board[r2][c2];

        let mut moved_piece = None;
        
        if p1_curr.is_none() && p2_curr == p1_init {
            moved_piece = p1_init;
        } else if p2_curr.is_none() && p1_curr == p2_init {
            moved_piece = p2_init;
        }
        
        if let Some(p) = moved_piece {
            return match p.color {
                PieceColor::Red => InitialState::RedMovedOnce,
                PieceColor::Black => InitialState::BlackMovedOnce,
            };
        }
    }

    InitialState::Other
}

/// Random move delay within [min, max] milliseconds using nanosecond entropy.
fn random_delay(min: u64, max: u64) -> u64 {
    if min >= max {
        return min;
    }
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() as u64;
    min + (nanos % (max - min))
}

/// Detect repeated move sequences that indicate a draw-by-repetition cycle.
/// Returns moves to ban if a cycle is found.
fn detect_repetition(history: &[String]) -> Vec<String> {
    if history.len() < 8 {
        return vec![];
    }
    let n = history.len();
    let recent = &history[n - 8..];
    if recent[0] == recent[4]
        && recent[1] == recent[5]
        && recent[2] == recent[6]
        && recent[3] == recent[7]
    {
        return vec![recent[0].clone(), recent[2].clone()];
    }
    vec![]
}

fn black_side_flip_row_mapping(geo: &BoardGeometry, retry_count: u32) -> bool {
    if geo.red_at_bottom {
        return false;
    }
    retry_count % 2 == 1
}

// ─── Move coordinate mapping ──────────────────────────────────────────────────

/// Convert a UCI move string (e.g. "h2e2") to two (col, row) grid positions.
/// UCI convention: file a-i (col 0-8), rank 0-9 (row 0-9 from black's side up).
pub fn uci_move_to_grid(mv: &str) -> Option<((usize, usize), (usize, usize))> {
    if mv.len() < 4 {
        return None;
    }
    let chars: Vec<char> = mv.chars().collect();
    let from_col = (chars[0] as u8).checked_sub(b'a')? as usize;
    let from_row = chars[1].to_digit(10)? as usize;
    let to_col = (chars[2] as u8).checked_sub(b'a')? as usize;
    let to_row = chars[3].to_digit(10)? as usize;
    if from_col > 8 || from_row > 9 || to_col > 8 || to_row > 9 {
        return None;
    }
    Some(((from_row, from_col), (to_row, to_col)))
}

/// Convert a grid position (row, col) to window client pixel coordinates,
/// given the board bounding box and DPI scale.
pub(crate) fn grid_to_pixel(
    row: usize,
    col: usize,
    geo: &BoardGeometry,
    dpi_scale: f64,
    black_side_flip_row_mapping: bool,
) -> (i32, i32) {
    let cell_w = geo.board_w / 8.0;
    let cell_h = geo.board_h / 9.0;

    // If red is at bottom, row 0 (bottom in UCCI) maps to the bottom of the screen (highest Y).
    let eff_row = if geo.red_at_bottom {
        9 - row
    } else if black_side_flip_row_mapping {
        9 - row
    } else {
        row
    };
    let eff_col = if geo.red_at_bottom { col } else { 8 - col };

    let px = (geo.board_x + eff_col as f32 * cell_w) / dpi_scale as f32;
    let py = (geo.board_y + eff_row as f32 * cell_h) / dpi_scale as f32;
    (px as i32, py as i32)
}

/// Execute a UCI move (two clicks on the target window).
pub(crate) async fn execute_move(
    hwnd: u64,
    mv: &str,
    geo: &BoardGeometry,
    config: &LinkerConfig,
    black_side_flip_row_mapping: bool,
) -> anyhow::Result<()> {
    let ((from_row, from_col), (to_row, to_col)) =
        uci_move_to_grid(mv).context("无效的走法格式")?;

    let (x1, y1) = grid_to_pixel(
        from_row,
        from_col,
        geo,
        config.dpi_scale,
        black_side_flip_row_mapping,
    );
    let (x2, y2) = grid_to_pixel(
        to_row,
        to_col,
        geo,
        config.dpi_scale,
        black_side_flip_row_mapping,
    );

    log::info!(
        "执行走子 {}: from=({},{})->({},{}), pixel=({},{})->({},{}) red_at_bottom={} flip_row={}",
        mv,
        from_row,
        from_col,
        to_row,
        to_col,
        x1,
        y1,
        x2,
        y2,
        geo.red_at_bottom,
        black_side_flip_row_mapping
    );

    click(hwnd, x1, y1, config.mouse_mode).await?;
    sleep(Duration::from_millis(config.click_interval_ms)).await;
    click(hwnd, x2, y2, config.mouse_mode).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uci_move_parsing() {
        let result = uci_move_to_grid("h2e2");
        assert_eq!(result, Some(((2, 7), (2, 4))));
    }

    #[test]
    fn uci_move_parsing_invalid() {
        assert!(uci_move_to_grid("xx").is_none());
        assert!(uci_move_to_grid("z0a0").is_none());
    }

    #[test]
    fn repetition_detection_triggers() {
        let history = vec![
            "h2e2".to_string(),
            "h9e9".to_string(),
            "e2h2".to_string(),
            "e9h9".to_string(),
            "h2e2".to_string(),
            "h9e9".to_string(),
            "e2h2".to_string(),
            "e9h9".to_string(),
        ];
        let banned = detect_repetition(&history);
        assert!(!banned.is_empty());
    }

    #[test]
    fn repetition_detection_no_trigger() {
        let history = vec!["h2e2".to_string(), "h9e9".to_string()];
        assert!(detect_repetition(&history).is_empty());
    }

    #[test]
    fn grid_to_pixel_calculation() {
        let geo = BoardGeometry {
            board_x: 100.0,
            board_y: 50.0,
            board_w: 400.0,
            board_h: 450.0,
            red_at_bottom: true,
        };
        let (x, y) = grid_to_pixel(0, 0, &geo, 1.0, false);
        assert_eq!(x, 100);
        assert_eq!(y, 500);
        let (x, y) = grid_to_pixel(9, 8, &geo, 1.0, false);
        assert_eq!(x, 500);
        assert_eq!(y, 50);
    }

    #[test]
    fn black_side_flip_strategy() {
        let geo_black = BoardGeometry {
            board_x: 0.0,
            board_y: 0.0,
            board_w: 80.0,
            board_h: 90.0,
            red_at_bottom: false,
        };
        assert!(!black_side_flip_row_mapping(&geo_black, 0));
        assert!(black_side_flip_row_mapping(&geo_black, 1));
        assert!(!black_side_flip_row_mapping(&geo_black, 2));

        let geo_red = BoardGeometry { red_at_bottom: true, ..geo_black };
        assert!(!black_side_flip_row_mapping(&geo_red, 0));
        assert!(!black_side_flip_row_mapping(&geo_red, 1));
    }

    #[test]
    fn black_side_row_mapping_direction() {
        let geo = BoardGeometry {
            board_x: 0.0,
            board_y: 0.0,
            board_w: 80.0,
            board_h: 90.0,
            red_at_bottom: false,
        };

        // Black-side default mapping: row decreases => y decreases (move upward on screen).
        let (_, y_from_default) = grid_to_pixel(6, 6, &geo, 1.0, false);
        let (_, y_to_default) = grid_to_pixel(5, 6, &geo, 1.0, false);
        assert!(y_to_default < y_from_default);

        // Flipped-row mapping does the opposite (used only on retry probing).
        let (_, y_from_flipped) = grid_to_pixel(6, 6, &geo, 1.0, true);
        let (_, y_to_flipped) = grid_to_pixel(5, 6, &geo, 1.0, true);
        assert!(y_to_flipped > y_from_flipped);
    }

    #[test]
    fn random_delay_in_range() {
        for _ in 0..20 {
            let d = random_delay(200, 500);
            assert!(d >= 200 && d < 500, "delay {} out of [200,500)", d);
        }
    }

    #[test]
    fn random_delay_equal_bounds() {
        assert_eq!(random_delay(300, 300), 300);
    }
}
