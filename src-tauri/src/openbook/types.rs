use serde::{Deserialize, Serialize};

/// Opening book format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookFormat {
    BH,
    PF,
    XQB,
    OBK,
    CloudDB,
}

/// Opening book selection strategy
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookStrategy {
    /// Highest score
    BestScore,
    /// Highest win rate
    BestWinRate,
    /// Random among positive scores
    RandomPositive,
    /// Completely random
    FullRandom,
}

/// A single opening book move recommendation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookMove {
    pub mv: String,
    pub score: Option<i32>,
    pub win_rate: Option<f64>,
    pub draw_rate: Option<f64>,
    pub note: Option<String>,
}

/// Opening book configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookConfig {
    pub enabled: bool,
    pub path: String,
    pub format: BookFormat,
    pub priority: u32,
}
