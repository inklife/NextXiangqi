use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, mpsc, Mutex};

use super::parser;
use super::types::*;

/// Messages sent to the engine process loop
#[derive(Debug)]
pub enum EngineCommand {
    /// Send a raw string to the engine
    SendRaw(String),
    /// Send UCI/UCCI init and detect protocol
    Init,
    /// Send isready
    IsReady,
    /// Set an option: (name, value)
    SetOption(String, String),
    /// Set position: (fen, moves)
    SetPosition(String, Vec<String>),
    /// Start analysis: go params
    Go(GoParams),
    /// Start pondering: go ponder params
    GoPonder(GoParams),
    /// Ponderhit - opponent played predicted move
    PonderHit,
    /// Stop the current search
    Stop,
    /// Ban moves
    BanMoves(Vec<String>),
    /// Send new game command (clear hash/cache)
    NewGame,
    /// Quit the engine
    Quit,
}

#[derive(Debug, Clone)]
pub struct GoParams {
    pub movetime: Option<u64>,
    pub depth: Option<u32>,
    pub infinite: bool,
}

/// Events emitted by the engine
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EngineEvent {
    Ready {
        protocol: Protocol,
        name: String,
        options: Vec<EngineOption>,
    },
    Info(EngineInfo),
    BestMove {
        bestmove: BestMove,
        elapsed_ms: u64,
    },
    Error {
        message: String,
    },
    Stopped,
}

use serde::{Deserialize, Serialize};

/// Manages a single engine process
pub struct EngineProcess {
    cmd_tx: mpsc::Sender<EngineCommand>,
    /// Broadcast sender — clone or subscribe to receive engine events.
    pub event_tx: broadcast::Sender<EngineEvent>,
    pub state: Arc<Mutex<EngineState>>,
    /// Detected protocol (set after init)
    protocol: Arc<Mutex<Option<Protocol>>>,
}

impl EngineProcess {
    /// Subscribe to engine events (multiple subscribers supported).
    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.event_tx.subscribe()
    }

    /// Spawn a new engine process and return the manager handle.
    pub async fn spawn(engine_path: PathBuf) -> Result<Self, String> {
        let path_str = engine_path.to_string_lossy().to_string();

        // Verify the engine file exists
        if !engine_path.exists() {
            return Err(format!("引擎文件不存在: {}", path_str));
        }

        // Run the engine in its own directory so it can find companion files (e.g. pikafish.nnue)
        let engine_dir = engine_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));

        // On Windows, try direct execution first (cmd wrapper can cause issues with some engines)
        #[cfg(windows)]
        let mut cmd = Command::new(&engine_path);
        
        #[cfg(not(windows))]
        let mut cmd = Command::new(&engine_path);

        cmd.current_dir(&engine_dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        
        // On Windows, use CREATE_NO_WINDOW to hide cmd window
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd.spawn()
            .map_err(|e| format!("无法启动引擎 {}: {}", path_str, e))?;

        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>(64);
        let (event_tx, _) = broadcast::channel::<EngineEvent>(256);
        let state = Arc::new(Mutex::new(EngineState::Starting));
        let protocol = Arc::new(Mutex::new(None));

        let state_clone = state.clone();
        let event_tx_clone = event_tx.clone();
        let protocol_clone = protocol.clone();
        tokio::spawn(async move {
            engine_loop(child, cmd_rx, event_tx_clone, state_clone, protocol_clone).await;
        });

        Ok(Self {
            cmd_tx,
            event_tx,
            state,
            protocol,
        })
    }

    /// Send a command to the engine
    pub async fn send(&self, cmd: EngineCommand) -> Result<(), String> {
        self.cmd_tx
            .send(cmd)
            .await
            .map_err(|e| format!("发送命令失败: {}", e))
    }

    /// Initialize the engine (auto-detect protocol) and wait for ready
    pub async fn init(&self) -> Result<Protocol, String> {
        self.init_with_protocol(None).await
    }

    /// Initialize the engine with a specific protocol (or auto-detect if None)
    /// Returns the detected/used protocol
    pub async fn init_with_protocol(&self, protocol_hint: Option<Protocol>) -> Result<Protocol, String> {
        // Subscribe to events before sending init command
        let mut rx = self.subscribe();
        
        // Send init command (with protocol hint)
        if let Some(protocol) = protocol_hint {
            // Use specified protocol
            let cmd = match protocol {
                Protocol::UCI => "uci",
                Protocol::UCCI => "ucci",
                Protocol::Unknown => "uci", // default to UCI
            };
            self.send(EngineCommand::SendRaw(cmd.to_string())).await?;
            log::info!("使用指定协议初始化引擎: {:?}", protocol);
        } else {
            // Auto-detect: send uci first, if no response, engine_loop will handle
            self.send(EngineCommand::Init).await?;
            log::info!("自动检测引擎协议");
        }
        
        // Wait for Ready event (with timeout)
        let timeout = tokio::time::Duration::from_secs(10);
        match tokio::time::timeout(timeout, async {
            loop {
                match rx.recv().await {
                    Ok(EngineEvent::Ready { protocol, .. }) => {
                        log::info!("引擎初始化成功: 协议={:?}", protocol);
                        return Ok(protocol);
                    }
                    Ok(EngineEvent::Error { message }) => return Err(message),
                    Err(_) => return Err("引擎事件接收失败".to_string()),
                    _ => continue,
                }
            }
        }).await {
            Ok(result) => result,
            Err(_) => Err("引擎初始化超时".to_string()),
        }
    }

    /// Get the current protocol (None if not yet initialized)
    pub async fn get_protocol(&self) -> Option<Protocol> {
        *self.protocol.lock().await
    }

    /// Wait for engine to be ready (send isready and wait for readyok)
    pub async fn wait_ready(&self) -> Result<(), String> {
        // Send isready command
        self.send(EngineCommand::IsReady).await?;
        
        // Wait a bit for readyok response
        // The actual readyok is handled in engine_loop
        let timeout = tokio::time::Duration::from_millis(500);
        tokio::time::sleep(timeout).await;
        Ok(())
    }

    /// Set an option
    pub async fn set_option(&self, name: &str, value: &str) -> Result<(), String> {
        self.send(EngineCommand::SetOption(
            name.to_string(),
            value.to_string(),
        ))
        .await
    }

    /// Set position
    pub async fn set_position(&self, fen: &str, moves: &[String]) -> Result<(), String> {
        self.send(EngineCommand::SetPosition(
            fen.to_string(),
            moves.to_vec(),
        ))
        .await
    }

    /// Start analysis
    pub async fn go(&self, params: GoParams) -> Result<(), String> {
        self.send(EngineCommand::Go(params)).await
    }

    /// Start pondering
    pub async fn go_ponder(&self, params: GoParams) -> Result<(), String> {
        self.send(EngineCommand::GoPonder(params)).await
    }

    /// Ponderhit
    pub async fn ponderhit(&self) -> Result<(), String> {
        self.send(EngineCommand::PonderHit).await
    }

    /// Stop current analysis
    pub async fn stop(&self) -> Result<(), String> {
        self.send(EngineCommand::Stop).await
    }

    /// Ban moves
    pub async fn ban_moves(&self, moves: Vec<String>) -> Result<(), String> {
        self.send(EngineCommand::BanMoves(moves)).await
    }

    /// Send new game command to clear engine cache
    pub async fn new_game(&self) -> Result<(), String> {
        self.send(EngineCommand::NewGame).await
    }

    /// Quit the engine
    pub async fn quit(&self) -> Result<(), String> {
        self.send(EngineCommand::Quit).await
    }

    /// Get current engine state
    pub async fn get_state(&self) -> EngineState {
        *self.state.lock().await
    }
}

/// The main engine communication loop running in a background task
async fn engine_loop(
    mut child: Child,
    mut cmd_rx: mpsc::Receiver<EngineCommand>,
    event_tx: broadcast::Sender<EngineEvent>,
    state: Arc<Mutex<EngineState>>,
    protocol_arc: Arc<Mutex<Option<Protocol>>>,
) {
    let stdin = child.stdin.take().expect("Failed to get stdin");
    let stdout = child.stdout.take().expect("Failed to get stdout");
    
    // Capture stderr for error diagnostics
    let stderr_lines = Arc::new(Mutex::new(Vec::<String>::new()));
    if let Some(stderr) = child.stderr.take() {
        let stderr_lines_clone = stderr_lines.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                log::error!("[engine stderr] {}", line);
                stderr_lines_clone.lock().await.push(line);
            }
        });
    }

    let mut writer = stdin;
    let mut reader = BufReader::new(stdout).lines();

    let mut protocol = Protocol::Unknown;
    let mut engine_name = String::new();
    let mut options: Vec<EngineOption> = Vec::new();
    let mut go_start_time: Option<Instant> = None;

    // Channel for lines read from stdout
    let (line_tx, mut line_rx) = mpsc::channel::<String>(256);

    // Spawn a task to read lines from stdout
    tokio::spawn(async move {
        while let Ok(Some(line)) = reader.next_line().await {
            if line_tx.send(line).await.is_err() {
                break;
            }
        }
    });

    loop {
        tokio::select! {
            // Handle incoming commands
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(EngineCommand::Init) => {
                        // Only send uci (Pikafish is a UCI engine)
                        let _ = write_line(&mut writer, "uci").await;
                    }
                    Some(EngineCommand::IsReady) => {
                        let cmd = protocol.ready_command();
                        let _ = write_line(&mut writer, cmd).await;
                    }
                    Some(EngineCommand::SendRaw(line)) => {
                        let _ = write_line(&mut writer, &line).await;
                    }
                    Some(EngineCommand::SetOption(name, value)) => {
                        let cmd_str = protocol.format_setoption(&name, &value);
                        let _ = write_line(&mut writer, &cmd_str).await;
                    }
                    Some(EngineCommand::SetPosition(fen, moves)) => {
                        let cmd_str = if moves.is_empty() {
                            format!("position fen {}", fen)
                        } else {
                            format!("position fen {} moves {}", fen, moves.join(" "))
                        };
                        let _ = write_line(&mut writer, &cmd_str).await;
                    }
                    Some(EngineCommand::Go(params)) => {
                        let cmd_str = build_go_command(&params, false);
                        go_start_time = Some(Instant::now());
                        *state.lock().await = EngineState::Analyzing;
                        let _ = write_line(&mut writer, &cmd_str).await;
                    }
                    Some(EngineCommand::GoPonder(params)) => {
                        let cmd_str = build_go_command(&params, true);
                        go_start_time = Some(Instant::now());
                        *state.lock().await = EngineState::Pondering;
                        let _ = write_line(&mut writer, &cmd_str).await;
                    }
                    Some(EngineCommand::PonderHit) => {
                        *state.lock().await = EngineState::Analyzing;
                        let _ = write_line(&mut writer, "ponderhit").await;
                    }
                    Some(EngineCommand::Stop) => {
                        let _ = write_line(&mut writer, "stop").await;
                    }
                    Some(EngineCommand::BanMoves(moves)) => {
                        let cmd_str = format!("banmoves {}", moves.join(" "));
                        let _ = write_line(&mut writer, &cmd_str).await;
                    }
                    Some(EngineCommand::NewGame) => {
                        let cmd = protocol.new_game_command();
                        let _ = write_line(&mut writer, cmd).await;
                    }
                    Some(EngineCommand::Quit) => {
                        let _ = write_line(&mut writer, "quit").await;
                        *state.lock().await = EngineState::Stopped;
                        let _ = event_tx.send(EngineEvent::Stopped);
                        break;
                    }
                    None => {
                        // Command channel closed, shutdown
                        let _ = write_line(&mut writer, "quit").await;
                        *state.lock().await = EngineState::Stopped;
                        break;
                    }
                }
            }
            // Handle engine output
            line = line_rx.recv() => {
                match line {
                    Some(line) => {
                        let trimmed = line.trim();
                        log::info!("[engine stdout] {}", trimmed);

                        // Protocol detection
                        if trimmed == "uciok" && protocol == Protocol::Unknown {
                            protocol = Protocol::UCI;
                            *protocol_arc.lock().await = Some(Protocol::UCI);
                            log::info!("检测到引擎协议: UCI");
                        } else if trimmed == "ucciok" && protocol == Protocol::Unknown {
                            protocol = Protocol::UCCI;
                            *protocol_arc.lock().await = Some(Protocol::UCCI);
                            log::info!("检测到引擎协议: UCCI");
                        }

                        // Ready signal
                        if trimmed == "uciok" || trimmed == "ucciok" {
                            *state.lock().await = EngineState::Ready;
                            let _ = event_tx.send(EngineEvent::Ready {
                                    protocol,
                                    name: engine_name.clone(),
                                    options: options.clone(),
                                });
                            continue;
                        }

                        // Ready confirmation (readyok from isready command)
                        if trimmed == "readyok" {
                            // Engine is ready, no event needed
                            continue;
                        }

                        // Parse id name
                        if let Some(name) = parser::parse_id_name(trimmed) {
                            engine_name = name;
                            continue;
                        }

                        // Parse options
                        if let Some(opt) = parser::parse_option_line(trimmed) {
                            options.push(opt);
                            continue;
                        }

                        // Parse info
                        if let Some(info) = parser::parse_info_line(trimmed) {
                            let _ = event_tx.send(EngineEvent::Info(info));
                            continue;
                        }

                        // Parse bestmove
                        if let Some(bestmove) = parser::parse_bestmove_line(trimmed) {
                            let elapsed = go_start_time
                                .map(|t| t.elapsed().as_millis() as u64)
                                .unwrap_or(0);
                            go_start_time = None;
                            *state.lock().await = EngineState::Ready;
                            let _ = event_tx.send(EngineEvent::BestMove {
                                    bestmove,
                                    elapsed_ms: elapsed,
                                });
                            continue;
                        }
                    }
                    None => {
                        // Engine stdout closed - wait for process to exit
                        *state.lock().await = EngineState::Error;
                        
                        // Wait for process to fully exit (with timeout)
                        let exit_status = match tokio::time::timeout(
                            tokio::time::Duration::from_millis(500),
                            child.wait()
                        ).await {
                            Ok(Ok(status)) => {
                                if let Some(code) = status.code() {
                                    format!("引擎进程已退出 (退出码: {})", code)
                                } else {
                                    "引擎进程已退出 (被信号终止)".to_string()
                                }
                            }
                            Ok(Err(e)) => {
                                format!("引擎进程已退出 (获取状态失败: {})", e)
                            }
                            Err(_) => {
                                // Timeout - force kill
                                let _ = child.kill().await;
                                "引擎进程超时未退出，已强制终止".to_string()
                            }
                        };
                        
                        // Collect stderr output
                        let stderr_output = stderr_lines.lock().await;
                        let error_msg = if stderr_output.is_empty() {
                            exit_status
                        } else {
                            format!("{}\nStderr输出: {}", exit_status, stderr_output.join("\n"))
                        };
                        
                        log::error!("引擎崩溃详情: {}", error_msg);
                        let _ = event_tx.send(EngineEvent::Error {
                                message: error_msg,
                            });
                        break;
                    }
                }
            }
        }
    }
}

fn build_go_command(params: &GoParams, ponder: bool) -> String {
    let mut cmd = String::from("go");
    if ponder {
        cmd.push_str(" ponder");
    }
    if let Some(mt) = params.movetime {
        cmd.push_str(&format!(" movetime {}", mt));
    }
    if let Some(d) = params.depth {
        cmd.push_str(&format!(" depth {}", d));
    }
    if params.infinite {
        cmd.push_str(" infinite");
    }
    cmd
}

async fn write_line(
    writer: &mut tokio::process::ChildStdin,
    line: &str,
) -> Result<(), std::io::Error> {
    log::info!("[engine stdin] {}", line);
    writer.write_all(line.as_bytes()).await?;
    writer.write_all(b"\n").await?;
    writer.flush().await?;
    Ok(())
}
