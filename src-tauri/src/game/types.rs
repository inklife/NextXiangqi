use serde::{Deserialize, Serialize};

use crate::recognizer::types::{Piece, PieceColor};

/// The game state, tracking the current board and move history
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameState {
    /// Current board position (9x10, board[row][col])
    pub board: [[Option<Piece>; 9]; 10],
    /// Current FEN string
    pub fen: String,
    /// List of moves played (in coordinate notation like "h2e2")
    pub moves: Vec<String>,
    /// Whose turn it is
    pub side_to_move: PieceColor,
    /// Move number (full moves, increments after black's move)
    pub move_number: u32,
    /// Halfmove clock: number of halfmoves since last capture (for 50-move rule)
    pub halfmove_clock: u32,
    /// Whether red is at bottom of screen
    pub red_at_bottom: bool,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            board: [[None; 9]; 10],
            fen: "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1"
                .to_string(),
            moves: Vec::new(),
            side_to_move: PieceColor::Red,
            move_number: 1,
            halfmove_clock: 0,
            red_at_bottom: true,
        }
    }
}

impl GameState {
    /// Parse a FEN string into a GameState
    pub fn from_fen(fen: &str) -> Result<Self, String> {
        let parts: Vec<&str> = fen.split_whitespace().collect();
        if parts.is_empty() {
            return Err("空的 FEN 字符串".to_string());
        }

        let board_str = parts[0];
        let mut board = [[None; 9]; 10];
        let rows: Vec<&str> = board_str.split('/').collect();
        if rows.len() != 10 {
            return Err(format!("FEN 行数错误: 期望10，实际{}", rows.len()));
        }

        for (row_idx, row) in rows.iter().enumerate() {
            let mut col = 0;
            for ch in row.chars() {
                if ch.is_ascii_digit() {
                    col += ch.to_digit(10).unwrap() as usize;
                } else if let Some(piece) = Piece::from_fen_char(ch) {
                    if col < 9 {
                        board[row_idx][col] = Some(piece);
                        col += 1;
                    } else {
                        return Err(format!("FEN 列越界: 行{} 列{}", row_idx, col));
                    }
                } else {
                    return Err(format!("无效 FEN 字符: '{}'", ch));
                }
            }
            if col != 9 {
                return Err(format!(
                    "FEN 列数不正确: 行{} 实际列数{}",
                    row_idx, col
                ));
            }
        }

        let side_to_move = if parts.len() > 1 && (parts[1] == "b" || parts[1] == "B") {
            PieceColor::Black
        } else {
            PieceColor::Red
        };

        let halfmove_clock = if parts.len() > 4 {
            parts[4].parse().unwrap_or(0)
        } else {
            0
        };

        let move_number = if parts.len() > 5 {
            parts[5].parse().unwrap_or(1)
        } else {
            1
        };

        Ok(Self {
            board,
            fen: fen.to_string(),
            moves: Vec::new(),
            side_to_move,
            move_number,
            halfmove_clock,
            red_at_bottom: true,
        })
    }

    /// Convert current board state to FEN string
    pub fn to_fen(&self) -> String {
        let mut fen = String::new();

        for (row_idx, row) in self.board.iter().enumerate() {
            let mut empty_count = 0;
            for piece in row.iter() {
                match piece {
                    Some(p) => {
                        if empty_count > 0 {
                            fen.push_str(&empty_count.to_string());
                            empty_count = 0;
                        }
                        fen.push(p.to_fen_char());
                    }
                    None => {
                        empty_count += 1;
                    }
                }
            }
            if empty_count > 0 {
                fen.push_str(&empty_count.to_string());
            }
            if row_idx < 9 {
                fen.push('/');
            }
        }

        fen.push(' ');
        fen.push(match self.side_to_move {
            PieceColor::Red => 'w',
            PieceColor::Black => 'b',
        });
        fen.push_str(" - - ");
        fen.push_str(&self.halfmove_clock.to_string());
        fen.push(' ');
        fen.push_str(&self.move_number.to_string());

        fen
    }

    /// Check if the current board matches another board
    pub fn board_matches(&self, other: &[[Option<Piece>; 9]; 10]) -> bool {
        self.board == *other
    }

    /// Get the number of half-moves played
    pub fn half_move_count(&self) -> usize {
        self.moves.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_initial_position_fen() {
        let fen = "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1";
        let game = GameState::from_fen(fen).unwrap();
        assert_eq!(game.side_to_move, PieceColor::Red);
        assert_eq!(game.move_number, 1);

        // Verify the FEN round-trips
        let generated = game.to_fen();
        assert_eq!(generated, fen);
    }

    #[test]
    fn test_invalid_fen() {
        assert!(GameState::from_fen("").is_err());
        assert!(GameState::from_fen("invalid").is_err());
        assert!(GameState::from_fen("rnbakabnr/9/1c5c1").is_err());
    }
}
