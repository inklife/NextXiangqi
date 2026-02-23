use serde::{Deserialize, Serialize};

/// Connection state machine
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkerState {
    /// Idle, not running
    Idle,
    /// Waiting for initial board recognition
    WaitingForBoard,
    /// Waiting for opponent's move
    WaitingForOpponent,
    /// Engine is analyzing
    Analyzing,
    /// Executing a move on the target window
    Moving,
    /// Verifying the move was executed correctly
    Verifying,
    /// Paused by user
    Paused,
    /// Error state
    Error,
}

impl LinkerState {
    pub fn display_name(&self) -> &str {
        match self {
            LinkerState::Idle => "空闲",
            LinkerState::WaitingForBoard => "等待识别棋盘",
            LinkerState::WaitingForOpponent => "等待对手走棋",
            LinkerState::Analyzing => "引擎分析中",
            LinkerState::Moving => "走子中",
            LinkerState::Verifying => "验证走子",
            LinkerState::Paused => "已暂停",
            LinkerState::Error => "错误",
        }
    }
}

/// Which side we are playing
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaySide {
    Red,
    Black,
}
