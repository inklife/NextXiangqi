use serde::{Deserialize, Serialize};

/// Mouse simulation mode
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseMode {
    /// Background mouse (PostMessage)
    Background,
    /// Foreground mouse (SetCursorPos + mouse_event)
    Foreground,
}

/// A screen coordinate
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScreenPoint {
    pub x: i32,
    pub y: i32,
}
