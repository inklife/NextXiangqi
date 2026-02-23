use serde::{Deserialize, Serialize};

/// Engine protocol type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Protocol {
    UCI,
    UCCI,
    Unknown,
}

/// Engine option type as reported by the engine
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EngineOptionType {
    Check { default: bool },
    Spin { default: i64, min: i64, max: i64 },
    Combo { default: String, options: Vec<String> },
    Button,
    String { default: String },
}

/// A single engine option definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineOption {
    pub name: String,
    pub option_type: EngineOptionType,
}

/// Score from the engine
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Score {
    Cp(i32),
    Mate(i32),
}

impl Score {
    pub fn display(&self) -> String {
        match self {
            Score::Cp(cp) => format!("{:.2}", *cp as f64 / 100.0),
            Score::Mate(m) => {
                if *m > 0 {
                    format!("杀棋 {}", m)
                } else {
                    format!("被杀 {}", m)
                }
            }
        }
    }

    pub fn is_mate_winning(&self) -> bool {
        matches!(self, Score::Mate(m) if *m > 0)
    }
}

/// Info line parsed from engine output
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineInfo {
    pub depth: Option<u32>,
    pub seldepth: Option<u32>,
    pub score: Option<Score>,
    pub time: Option<u64>,
    pub nodes: Option<u64>,
    pub nps: Option<u64>,
    pub pv: Vec<String>,
    pub multipv: Option<u32>,
}

impl Default for EngineInfo {
    fn default() -> Self {
        Self {
            depth: None,
            seldepth: None,
            score: None,
            time: None,
            nodes: None,
            nps: None,
            pv: Vec::new(),
            multipv: None,
        }
    }
}

/// Best move result from the engine
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BestMove {
    pub bestmove: String,
    pub ponder: Option<String>,
}

/// Engine state
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineState {
    Stopped,
    Starting,
    Ready,
    Analyzing,
    Pondering,
    Error,
}

/// Saved engine configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineConfig {
    pub id: String,
    pub name: String,
    pub path: String,
    pub protocol: Protocol,
    pub options: std::collections::HashMap<String, String>,
}
