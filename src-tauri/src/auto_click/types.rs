use serde::{Deserialize, Serialize};

/// Auto-click configuration for automatic game continuation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoClickConfig {
    pub enabled: bool,
    /// Path to the template image for button detection
    pub template_path: Option<String>,
    /// Check interval in milliseconds
    pub interval_ms: u64,
    /// Matching threshold (0.0 - 1.0)
    pub threshold: f64,
}

impl Default for AutoClickConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            template_path: None,
            interval_ms: 15000,
            threshold: 0.8,
        }
    }
}

/// Auto-click log event for frontend display
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AutoClickEvent {
    Started { interval_ms: u64, threshold: f64 },
    Scanning { scan_count: u64 },
    FoundMatch { scan_count: u64, x: u32, y: u32 },
    NoMatch { scan_count: u64 },
    Clicked,
    Stopped { total_scans: u64 },
    Error { message: String },
}
