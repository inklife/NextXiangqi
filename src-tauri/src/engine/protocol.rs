use super::types::Protocol;

/// Helper functions for protocol-specific command formatting
impl Protocol {
    /// Get the ready check command for this protocol
    pub fn ready_command(&self) -> &str {
        match self {
            Protocol::UCI => "isready",
            Protocol::UCCI => "isready",
            Protocol::Unknown => "isready",
        }
    }

    /// Get the new game command for this protocol
    pub fn new_game_command(&self) -> &str {
        match self {
            Protocol::UCI => "ucinewgame",
            Protocol::UCCI => "ucinewgame",
            Protocol::Unknown => "ucinewgame",
        }
    }

    /// Format a setoption command
    pub fn format_setoption(&self, name: &str, value: &str) -> String {
        let value = value.trim();
        match self {
            Protocol::UCCI => {
                // UCCI uses: setoption <name> <value>
                if value.is_empty() {
                    format!("setoption {}", name)
                } else {
                    format!("setoption {} {}", name, value)
                }
            }
            _ => {
                // UCI uses: setoption name <name> value <value>
                if value.is_empty() {
                    format!("setoption name {}", name)
                } else {
                    format!("setoption name {} value {}", name, value)
                }
            }
        }
    }

    /// Display name
    pub fn display_name(&self) -> &str {
        match self {
            Protocol::UCI => "UCI",
            Protocol::UCCI => "UCCI",
            Protocol::Unknown => "未知",
        }
    }
}
