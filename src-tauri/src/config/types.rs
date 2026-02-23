use serde::{Deserialize, Serialize};

use crate::capture::CaptureMode;
use crate::engine::types::EngineConfig;
use crate::mouse::MouseMode;
use crate::openbook::types::{BookConfig, BookStrategy};
use crate::auto_click::AutoClickConfig;

/// Root application configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Path to the YOLO ONNX model file (None = auto-detect)
    #[serde(default)]
    pub model_path: Option<String>,
    /// ONNX inference thread count (0 = auto)
    #[serde(default = "default_onnx_threads")]
    pub onnx_threads: u16,
    /// Linker / connection settings
    pub linker: LinkerConfig,
    /// Engine settings
    pub engine: EngineSettings,
    /// Opening book settings
    pub openbook: OpenBookSettings,
    /// Auto-click settings
    pub auto_click: AutoClickConfig,
    /// Saved profiles
    pub profiles: Vec<Profile>,
    /// UI settings
    pub ui: UiSettings,
}

fn default_onnx_threads() -> u16 {
    // Default to number of CPU cores, or 2 if detection fails
    num_cpus::get().min(16) as u16
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            model_path: None,
            onnx_threads: default_onnx_threads(),
            linker: LinkerConfig::default(),
            engine: EngineSettings::default(),
            openbook: OpenBookSettings::default(),
            auto_click: AutoClickConfig::default(),
            profiles: Vec::new(),
            ui: UiSettings::default(),
        }
    }
}

/// Linker (connection) settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkerConfig {
    /// Screenshot capture mode
    pub capture_mode: CaptureMode,
    /// Mouse simulation mode
    pub mouse_mode: MouseMode,
    /// Delay between two clicks of a move (ms)
    pub click_interval_ms: u64,
    /// Min move delay (ms) — random range lower bound
    pub move_delay_min_ms: u64,
    /// Max move delay (ms) — random range upper bound
    pub move_delay_max_ms: u64,
    /// Number of consecutive identical frames needed to confirm board change
    pub confirm_frames: u32,
    /// DPI scaling factor (1.0 = 100%)
    pub dpi_scale: f64,
    /// Max retry count for failed moves
    pub move_retry_count: u32,
    /// Number of checks before declaring a move as failed
    pub move_fail_check_count: u32,
    /// Scan interval for screenshot and recognition loop (ms)
    pub scan_interval_ms: u64,
    /// Whether to detect and ban repeated moves (anti long-chase)
    pub anti_repetition: bool,
    /// Instant move on checkmate
    pub instant_mate_move: bool,
    /// Last connected window handle (for auto-click)
    #[serde(default)]
    pub last_hwnd: Option<u64>,
}

impl Default for LinkerConfig {
    fn default() -> Self {
        Self {
            capture_mode: CaptureMode::Background,
            mouse_mode: MouseMode::Background,
            click_interval_ms: 2,
            move_delay_min_ms: 0,
            move_delay_max_ms: 0,
            confirm_frames: 2,  // Reduced from 3 to 2 for faster response
            dpi_scale: 1.0,
            move_retry_count: 2,
            move_fail_check_count: 5,
            anti_repetition: true,
            instant_mate_move: true,
            last_hwnd: None,
            scan_interval_ms: 50,
        }
    }
}

/// Engine-related settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSettings {
    /// List of configured engines
    pub engines: Vec<EngineConfig>,
    /// Currently selected engine ID
    pub active_engine_id: Option<String>,
    /// Time control mode
    pub time_control: TimeControl,
    /// Extra delay after engine returns bestmove (ms)
    pub engine_move_delay_ms: u64,
    /// Extra delay when using book move (ms)
    pub book_move_delay_ms: u64,
    /// Enable ponder (background thinking)
    pub ponder_enabled: bool,
    /// MultiPV count
    pub multi_pv: u32,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            engines: Vec::new(),
            active_engine_id: None,
            time_control: TimeControl::MoveTime(500),
            engine_move_delay_ms: 0,
            book_move_delay_ms: 0,
            ponder_enabled: false,
            multi_pv: 1,
        }
    }
}

/// Time control mode for the engine
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TimeControl {
    /// Fixed time per move in milliseconds
    MoveTime(u64),
    /// Fixed depth
    Depth(u32),
    /// Infinite analysis (until stopped)
    Infinite,
}

/// Opening book settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenBookSettings {
    /// Enable opening books
    pub enabled: bool,
    /// List of opening book configurations (ordered by priority)
    pub books: Vec<BookConfig>,
    /// Selection strategy
    pub strategy: BookStrategy,
    /// Number of moves to stay in book before switching to engine
    pub max_book_moves: u32,
    /// Enable cloud database query
    pub cloud_enabled: bool,
    /// Cloud database URL
    pub cloud_url: String,
    /// Cloud book move delay min (ms) - can be 0 for instant moves
    #[serde(default = "default_cloud_delay_min")]
    pub cloud_delay_min_ms: u64,
    /// Cloud book move delay max (ms) - can be 0 for instant moves
    #[serde(default = "default_cloud_delay_max")]
    pub cloud_delay_max_ms: u64,
}

fn default_cloud_delay_min() -> u64 {
    0
}
fn default_cloud_delay_max() -> u64 {
    0
}

impl Default for OpenBookSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            books: Vec::new(),
            strategy: BookStrategy::BestScore,
            max_book_moves: 20,
            cloud_enabled: true,
            cloud_url: "http://www.chessdb.cn/chessdb.php".to_string(),
            cloud_delay_min_ms: 0,
            cloud_delay_max_ms: 0,
        }
    }
}

/// A saved profile (scheme) for quick setup
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub window_title: Option<String>,
    pub window_class: Option<String>,
    pub linker: LinkerConfig,
    /// Engine time control settings
    #[serde(default = "default_time_control")]
    pub time_control: TimeControl,
    /// Auto-click (续盘) configuration
    #[serde(default)]
    pub auto_click: AutoClickConfig,
}

fn default_time_control() -> TimeControl {
    TimeControl::MoveTime(3000)
}

/// UI-related settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiSettings {
    /// Piece style
    pub piece_style: String,
    /// Board style
    pub board_style: String,
    /// Show move arrows
    pub show_arrows: bool,
    /// Show PV visualization
    pub show_pv: bool,
    /// Language (reserved for future i18n)
    pub language: String,
    /// Window width in logical pixels (DPI-independent, None = use default)
    #[serde(default)]
    pub window_width: Option<f64>,
    /// Window height in logical pixels (DPI-independent, None = use default)
    #[serde(default)]
    pub window_height: Option<f64>,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            piece_style: "default".to_string(),
            board_style: "default".to_string(),
            show_arrows: true,
            show_pv: true,
            language: "auto".to_string(),
            window_width: None,
            window_height: None,
        }
    }
}
