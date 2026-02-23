use serde::{Deserialize, Serialize};

/// Piece color
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PieceColor {
    Red,
    Black,
}

/// Piece type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PieceKind {
    Jiang, // 将/帅
    Shi,   // 士/仕
    Xiang, // 象/相
    Ma,    // 马
    Che,   // 车
    Pao,   // 炮
    Bing,  // 兵/卒
}

/// A chess piece with color and type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub color: PieceColor,
    pub kind: PieceKind,
}

impl Piece {
    pub fn new(color: PieceColor, kind: PieceKind) -> Self {
        Self { color, kind }
    }

    /// Get the FEN character for this piece
    pub fn to_fen_char(&self) -> char {
        let c = match self.kind {
            PieceKind::Jiang => 'k',
            PieceKind::Shi => 'a',
            PieceKind::Xiang => 'b',
            PieceKind::Ma => 'n',
            PieceKind::Che => 'r',
            PieceKind::Pao => 'c',
            PieceKind::Bing => 'p',
        };
        match self.color {
            PieceColor::Red => c.to_ascii_uppercase(),
            PieceColor::Black => c,
        }
    }

    /// Parse a piece from FEN character
    pub fn from_fen_char(c: char) -> Option<Self> {
        let color = if c.is_uppercase() {
            PieceColor::Red
        } else {
            PieceColor::Black
        };
        let kind = match c.to_ascii_lowercase() {
            'k' => PieceKind::Jiang,
            'a' => PieceKind::Shi,
            'b' => PieceKind::Xiang,
            'n' => PieceKind::Ma,
            'r' => PieceKind::Che,
            'c' => PieceKind::Pao,
            'p' => PieceKind::Bing,
            _ => return None,
        };
        Some(Piece { color, kind })
    }

    /// Get the Chinese name of this piece
    pub fn chinese_name(&self) -> &str {
        match (self.color, self.kind) {
            (PieceColor::Red, PieceKind::Jiang) => "帅",
            (PieceColor::Red, PieceKind::Shi) => "仕",
            (PieceColor::Red, PieceKind::Xiang) => "相",
            (PieceColor::Red, PieceKind::Ma) => "马",
            (PieceColor::Red, PieceKind::Che) => "车",
            (PieceColor::Red, PieceKind::Pao) => "炮",
            (PieceColor::Red, PieceKind::Bing) => "兵",
            (PieceColor::Black, PieceKind::Jiang) => "将",
            (PieceColor::Black, PieceKind::Shi) => "士",
            (PieceColor::Black, PieceKind::Xiang) => "象",
            (PieceColor::Black, PieceKind::Ma) => "马",
            (PieceColor::Black, PieceKind::Che) => "车",
            (PieceColor::Black, PieceKind::Pao) => "炮",
            (PieceColor::Black, PieceKind::Bing) => "卒",
        }
    }
}

/// YOLO detection class labels (matches TCHESS / VinXiangQi model order)
pub const YOLO_CLASSES: &[&str] = &[
    "b_ma",    // 0
    "b_xiang", // 1
    "b_shi",   // 2
    "b_jiang", // 3
    "b_che",   // 4
    "b_pao",   // 5
    "b_bing",  // 6
    "r_che",   // 7
    "r_ma",    // 8
    "r_shi",   // 9
    "r_jiang", // 10
    "r_xiang", // 11
    "r_pao",   // 12
    "r_bing",  // 13
    "board",   // 14
];

/// A single detection result from YOLO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Detection {
    pub class_id: usize,
    pub class_name: String,
    pub confidence: f32,
    pub x_center: f32,
    pub y_center: f32,
    pub width: f32,
    pub height: f32,
}

/// Board recognition result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardRecognition {
    /// 9x10 board, board[row][col], row 0 is top (black side by default)
    pub board: [[Option<Piece>; 9]; 10],
    /// Whether the red side is at the bottom of the screen
    pub red_at_bottom: bool,
    /// FEN string
    pub fen: String,
    /// Board bounding box in original image pixels (left edge)
    #[serde(default)]
    pub board_x: f32,
    /// Board bounding box in original image pixels (top edge)
    #[serde(default)]
    pub board_y: f32,
    /// Board width in pixels
    #[serde(default)]
    pub board_w: f32,
    /// Board height in pixels
    #[serde(default)]
    pub board_h: f32,
}
