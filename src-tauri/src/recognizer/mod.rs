pub mod types;

pub use types::*;

use anyhow::{bail, Context};
use image::RgbImage;
use ndarray::Array4;
use ort::session::Session;
use ort::value::Tensor;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::capture::CapturedImage;

/// Target input size for the YOLO model
const MODEL_INPUT_SIZE: u32 = 640;
/// Minimum object confidence score
const CONF_THRESHOLD: f32 = 0.45;
/// IoU threshold for Non-Maximum Suppression
const NMS_IOU_THRESHOLD: f32 = 0.45;
/// Class index for "board"
const BOARD_CLASS_ID: usize = 14;

// ─── Recognizer ───────────────────────────────────────────────────────────────

/// Handles YOLO inference and board-state extraction.
pub struct Recognizer {
    session: Arc<Mutex<Session>>,
    /// Which execution provider is actually in use
    pub provider: String,
}

impl Recognizer {
    /// Load a YOLO ONNX model from `model_path`.
    /// Uses DirectML GPU acceleration if available, falls back to CPU multi-threading.
    pub fn load(model_path: &Path, threads: u16) -> anyhow::Result<Self> {
        let model_name = model_path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown");

        // Try DirectML (GPU) first
        if let Ok(recognizer) = Self::load_with_directml(model_path, model_name) {
            return Ok(recognizer);
        }

        // Fall back to CPU with multi-threading
        Self::load_with_cpu(model_path, threads, model_name)
    }

    /// Load model with DirectML GPU acceleration
    fn load_with_directml(model_path: &Path, model_name: &str) -> anyhow::Result<Self> {
        // Set DirectML as preferred execution provider
        std::env::set_var("ORT_EXECUTION_PROVIDERS", "DML");
        
        ort::init().commit();

        let session = Session::builder()
            .context("创建 DirectML Session builder 失败")?
            .commit_from_file(model_path)
            .context("加载 DirectML 模型失败")?;

        eprintln!("[NextXiangqi] ONNX 模型已加载: {} (DirectML GPU)", model_name);
        Ok(Self {
            session: Arc::new(Mutex::new(session)),
            provider: "DirectML (GPU)".to_string(),
        })
    }

    /// Load model with CPU multi-threading
    fn load_with_cpu(model_path: &Path, threads: u16, model_name: &str) -> anyhow::Result<Self> {
        ort::init().commit();

        let threads = if threads == 0 {
            num_cpus::get().min(16)
        } else {
            threads as usize
        };

        let session = Session::builder()
            .context("创建 CPU Session builder 失败")?
            .with_intra_threads(threads)
            .context("设置线程数失败")?
            .commit_from_file(model_path)
            .context("加载 ONNX 模型失败")?;

        eprintln!("[NextXiangqi] ONNX 模型已加载: {} (CPU, {} threads, GPU 不可用)", model_name, threads);
        Ok(Self {
            session: Arc::new(Mutex::new(session)),
            provider: format!("CPU ({} threads)", threads),
        })
    }

    /// Recognize the chess board from a captured image.
    ///
    /// Returns `None` if no board was found or confidence was too low.
    pub fn recognize(&self, img: &CapturedImage) -> anyhow::Result<Option<BoardRecognition>> {
        // 1. Pre-process
        let rgb = img.to_rgb_image();
        let (input_tensor, scale, pad_x, pad_y) = preprocess(&rgb);

        // 2. Run inference
        let detections = self.run_inference(input_tensor)?;

        // 3. Scale detections back to original image coordinates
        let orig_w = img.width as f32;
        let orig_h = img.height as f32;
        let detections: Vec<Detection> = detections
            .into_iter()
            .map(|mut d| {
                d.x_center = (d.x_center * MODEL_INPUT_SIZE as f32 - pad_x) / scale;
                d.y_center = (d.y_center * MODEL_INPUT_SIZE as f32 - pad_y) / scale;
                d.width = d.width * MODEL_INPUT_SIZE as f32 / scale;
                d.height = d.height * MODEL_INPUT_SIZE as f32 / scale;
                // Clamp to image bounds
                d.x_center = d.x_center.clamp(0.0, orig_w);
                d.y_center = d.y_center.clamp(0.0, orig_h);
                d
            })
            .collect();

        // 4. Find the board bounding box
        let board_det = detections
            .iter()
            .filter(|d| d.class_id == BOARD_CLASS_ID)
            .max_by(|a, b| a.confidence.partial_cmp(&b.confidence).unwrap());

        let board_det = match board_det {
            Some(b) => b,
            None => return Ok(None),
        };

        let board_x = board_det.x_center - board_det.width / 2.0;
        let board_y = board_det.y_center - board_det.height / 2.0;
        let board_w = board_det.width;
        let board_h = board_det.height;

        // 5. Calculate grid spacing (8 columns, 9 rows of intersections = 9 cols × 10 rows)
        // Board has 9 columns (0-8) and 10 rows (0-9)
        let cell_w = board_w / 8.0;
        let cell_h = board_h / 9.0;

        // 6. Map piece detections to grid
        let mut board: [[Option<Piece>; 9]; 10] = [[None; 9]; 10];
        let piece_dets: Vec<&Detection> = detections
            .iter()
            .filter(|d| d.class_id != BOARD_CLASS_ID)
            .collect();

        for det in &piece_dets {
            // Filter pieces clearly outside the board
            let rel_x = det.x_center - board_x;
            let rel_y = det.y_center - board_y;
            if rel_x < -cell_w / 2.0
                || rel_y < -cell_h / 2.0
                || rel_x > board_w + cell_w / 2.0
                || rel_y > board_h + cell_h / 2.0
            {
                continue;
            }

            let col = ((rel_x / cell_w).round() as i32).clamp(0, 8) as usize;
            let row = ((rel_y / cell_h).round() as i32).clamp(0, 9) as usize;

            let piece = class_id_to_piece(det.class_id);
            if let Some(p) = piece {
                // Keep highest confidence detection per cell
                if board[row][col].is_none() {
                    board[row][col] = Some(p);
                }
            }
        }

        // 7. Determine orientation: red_at_bottom if r_jiang is in bottom half
        let red_at_bottom = determine_red_at_bottom(&board);

        // 8. Flip board if red is at top (normalize so that row 0 = black's back rank)
        let board = if red_at_bottom {
            board
        } else {
            flip_board(board)
        };

        // 9. Generate FEN
        let fen = board_to_fen(&board, red_at_bottom);

        Ok(Some(BoardRecognition {
            board,
            red_at_bottom,
            fen,
            board_x,
            board_y,
            board_w,
            board_h,
        }))
    }

    fn run_inference(&self, input: Array4<f32>) -> anyhow::Result<Vec<Detection>> {
        let mut session = self.session.lock().map_err(|e| anyhow::anyhow!("{}", e))?;

        let input_tensor = Tensor::from_array(input)
            .context("创建输入张量失败")?;

        let outputs = session
            .run(ort::inputs![input_tensor])
            .context("ORT 推理失败")?;

        let output_val = &outputs[0];

        let (shape_obj, raw_data) = output_val
            .try_extract_tensor::<f32>()
            .context("提取输出张量失败")?;

        let shape: Vec<usize> = shape_obj.iter().map(|&x| x as usize).collect();
        let raw: Vec<f32> = raw_data.to_vec();

        parse_yolo_output(&raw, &shape)
    }
}

// ─── Pre-processing ───────────────────────────────────────────────────────────

/// Letterbox-resize the image to MODEL_INPUT_SIZE×MODEL_INPUT_SIZE,
/// returning the tensor plus the scale factor and padding offsets (px).
fn preprocess(img: &RgbImage) -> (Array4<f32>, f32, f32, f32) {
    let (orig_w, orig_h) = (img.width() as f32, img.height() as f32);
    let target = MODEL_INPUT_SIZE as f32;

    let scale = (target / orig_w).min(target / orig_h);
    let new_w = (orig_w * scale).round() as u32;
    let new_h = (orig_h * scale).round() as u32;

    let resized = image::imageops::resize(
        img,
        new_w,
        new_h,
        image::imageops::FilterType::Triangle,
    );

    let pad_x = (target - new_w as f32) / 2.0;
    let pad_y = (target - new_h as f32) / 2.0;

    // Build CHW float tensor (normalized 0-1) with grey padding
    let size = MODEL_INPUT_SIZE as usize;
    let mut tensor = Array4::<f32>::from_elem((1, 3, size, size), 0.5_f32);

    for y in 0..new_h as usize {
        for x in 0..new_w as usize {
            let px = resized.get_pixel(x as u32, y as u32);
            let out_x = x + pad_x as usize;
            let out_y = y + pad_y as usize;
            if out_x < size && out_y < size {
                tensor[[0, 0, out_y, out_x]] = px[0] as f32 / 255.0;
                tensor[[0, 1, out_y, out_x]] = px[1] as f32 / 255.0;
                tensor[[0, 2, out_y, out_x]] = px[2] as f32 / 255.0;
            }
        }
    }

    (tensor, scale, pad_x, pad_y)
}

// ─── Output parsing ───────────────────────────────────────────────────────────

/// Parse raw YOLO output into a deduplicated list of `Detection`s (after NMS).
///
/// Supports two common YOLO output shapes:
/// - YOLOv5:  `[1, num_anchors, 5 + num_classes]`  (e.g. [1, 25200, 20])
///            Has objectness score at index 4, class scores at 5..5+C
/// - YOLO11:  `[1, 4 + num_classes, num_anchors]`  (transposed, no objectness)
///            Class scores directly at index 4..4+C
fn parse_yolo_output(raw: &[f32], shape: &[usize]) -> anyhow::Result<Vec<Detection>> {
    if shape.len() < 3 {
        bail!("YOLO 输出形状不正确: {:?}", shape);
    }

    let num_classes = YOLO_CLASSES.len(); // 15
    let fields_v5 = 5 + num_classes; // 20  (YOLOv5: x,y,w,h,obj + classes)
    let fields_v11 = 4 + num_classes; // 19  (YOLO11: x,y,w,h + classes, no obj)

    // Determine layout
    enum YoloFormat { V5, V11 }
    let (num_anchors, format, _stride) = if shape[2] == fields_v5 {
        // YOLOv5 layout: [batch, anchors, 5+C]
        (shape[1], YoloFormat::V5, fields_v5)
    } else if shape[1] == fields_v5 {
        // YOLOv5 transposed: [batch, 5+C, anchors]
        (shape[2], YoloFormat::V5, 1)
    } else if shape[1] == fields_v11 {
        // YOLO11 layout: [batch, 4+C, anchors] (transposed, no objectness)
        (shape[2], YoloFormat::V11, 1)
    } else if shape[2] == fields_v11 {
        // YOLO11 non-transposed: [batch, anchors, 4+C]
        (shape[1], YoloFormat::V11, fields_v11)
    } else {
        bail!(
            "无法识别 YOLO 输出形状: {:?}，期望末尾维度为 {} (YOLOv5) 或 {} (YOLO11)",
            shape,
            fields_v5,
            fields_v11,
        );
    };

    let transposed_v5 = matches!(format, YoloFormat::V5) && shape[1] == fields_v5;
    let transposed_v11 = matches!(format, YoloFormat::V11) && shape[1] == fields_v11;
    let transposed = transposed_v5 || transposed_v11;

    let fields = match format { YoloFormat::V5 => fields_v5, YoloFormat::V11 => fields_v11 };

    let mut candidates: Vec<Detection> = Vec::new();

    for i in 0..num_anchors {
        let get = |field: usize| -> f32 {
            if transposed {
                raw[field * num_anchors + i]
            } else {
                raw[i * fields + field]
            }
        };

        match format {
            YoloFormat::V5 => {
                // YOLOv5: obj_conf at index 4, class scores at 5..5+C
                let obj_conf = get(4);
                if obj_conf < CONF_THRESHOLD {
                    continue;
                }
                let (class_id, class_conf) = (0..num_classes)
                    .map(|c| (c, get(5 + c)))
                    .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                    .unwrap();
                let score = obj_conf * class_conf;
                if score < CONF_THRESHOLD {
                    continue;
                }
                candidates.push(Detection {
                    class_id,
                    class_name: YOLO_CLASSES[class_id].to_string(),
                    confidence: score,
                    x_center: get(0) / MODEL_INPUT_SIZE as f32,
                    y_center: get(1) / MODEL_INPUT_SIZE as f32,
                    width: get(2) / MODEL_INPUT_SIZE as f32,
                    height: get(3) / MODEL_INPUT_SIZE as f32,
                });
            }
            YoloFormat::V11 => {
                // YOLO11: no objectness, class scores directly at 4..4+C
                let (class_id, class_conf) = (0..num_classes)
                    .map(|c| (c, get(4 + c)))
                    .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                    .unwrap();
                if class_conf < CONF_THRESHOLD {
                    continue;
                }
                candidates.push(Detection {
                    class_id,
                    class_name: YOLO_CLASSES[class_id].to_string(),
                    confidence: class_conf,
                    x_center: get(0) / MODEL_INPUT_SIZE as f32,
                    y_center: get(1) / MODEL_INPUT_SIZE as f32,
                    width: get(2) / MODEL_INPUT_SIZE as f32,
                    height: get(3) / MODEL_INPUT_SIZE as f32,
                });
            }
        }
    }

    Ok(nms(candidates))
}

/// Non-Maximum Suppression: per class, keep the highest-confidence box and
/// suppress overlapping boxes (IoU ≥ threshold).
fn nms(mut dets: Vec<Detection>) -> Vec<Detection> {
    dets.sort_by(|a, b| b.confidence.partial_cmp(&a.confidence).unwrap());
    let mut kept: Vec<Detection> = Vec::new();

    while let Some(best) = dets.first().cloned() {
        kept.push(best.clone());
        dets.retain(|d| {
            if d.class_id != best.class_id {
                return true; // Different class, don't suppress
            }
            iou(&best, d) < NMS_IOU_THRESHOLD
        });
        if !dets.is_empty() {
            dets.remove(0);
        } else {
            break;
        }
    }

    kept
}

fn iou(a: &Detection, b: &Detection) -> f32 {
    let ax1 = a.x_center - a.width / 2.0;
    let ay1 = a.y_center - a.height / 2.0;
    let ax2 = a.x_center + a.width / 2.0;
    let ay2 = a.y_center + a.height / 2.0;

    let bx1 = b.x_center - b.width / 2.0;
    let by1 = b.y_center - b.height / 2.0;
    let bx2 = b.x_center + b.width / 2.0;
    let by2 = b.y_center + b.height / 2.0;

    let ix1 = ax1.max(bx1);
    let iy1 = ay1.max(by1);
    let ix2 = ax2.min(bx2);
    let iy2 = ay2.min(by2);

    let inter = (ix2 - ix1).max(0.0) * (iy2 - iy1).max(0.0);
    if inter == 0.0 {
        return 0.0;
    }

    let union = (ax2 - ax1) * (ay2 - ay1) + (bx2 - bx1) * (by2 - by1) - inter;
    inter / union
}

// ─── Board helpers ────────────────────────────────────────────────────────────

fn class_id_to_piece(class_id: usize) -> Option<Piece> {
    use PieceColor::*;
    use PieceKind::*;
    // Matches TCHESS / VinXiangQi model class order
    match class_id {
        0 => Some(Piece::new(Black, Ma)),     // b_ma
        1 => Some(Piece::new(Black, Xiang)),  // b_xiang
        2 => Some(Piece::new(Black, Shi)),    // b_shi
        3 => Some(Piece::new(Black, Jiang)),  // b_jiang
        4 => Some(Piece::new(Black, Che)),    // b_che
        5 => Some(Piece::new(Black, Pao)),    // b_pao
        6 => Some(Piece::new(Black, Bing)),   // b_bing
        7 => Some(Piece::new(Red, Che)),      // r_che
        8 => Some(Piece::new(Red, Ma)),       // r_ma
        9 => Some(Piece::new(Red, Shi)),      // r_shi
        10 => Some(Piece::new(Red, Jiang)),   // r_jiang
        11 => Some(Piece::new(Red, Xiang)),   // r_xiang
        12 => Some(Piece::new(Red, Pao)),     // r_pao
        13 => Some(Piece::new(Red, Bing)),    // r_bing
        14 => None,                           // board
        _ => None,
    }
}

/// Determine orientation by finding where r_jiang (Red King) sits.
/// If it's in the bottom half (row >= 5), red is at the bottom.
fn determine_red_at_bottom(board: &[[Option<Piece>; 9]; 10]) -> bool {
    for row in 0..10 {
        for col in 0..9 {
            if let Some(p) = board[row][col] {
                if p.color == PieceColor::Red && p.kind == PieceKind::Jiang {
                    return row >= 5;
                }
            }
        }
    }
    // Default: assume red at bottom if not found
    true
}

/// Rotate board by 180° (row/col both reversed) to normalize orientation.
///
/// IMPORTANT: piece colours must stay unchanged. Colour belongs to side,
/// not camera orientation. Swapping colours here produces invalid FENs.
fn flip_board(board: [[Option<Piece>; 9]; 10]) -> [[Option<Piece>; 9]; 10] {
    let mut flipped = [[None; 9]; 10];
    for row in 0..10 {
        for col in 0..9 {
            if let Some(p) = board[row][col] {
                flipped[9 - row][8 - col] = Some(p);
            }
        }
    }
    flipped
}

/// Convert board state to a FEN string.
/// Convention: row 0 = black's back rank (top of screen when red is at bottom).
pub fn board_to_fen(board: &[[Option<Piece>; 9]; 10], red_at_bottom: bool) -> String {
    let mut rows: Vec<String> = Vec::new();
    for row in 0..10 {
        let mut s = String::new();
        let mut empty = 0u32;
        for col in 0..9 {
            match board[row][col] {
                None => empty += 1,
                Some(p) => {
                    if empty > 0 {
                        s.push_str(&empty.to_string());
                        empty = 0;
                    }
                    s.push(p.to_fen_char());
                }
            }
        }
        if empty > 0 {
            s.push_str(&empty.to_string());
        }
        rows.push(s);
    }
    let board_str = rows.join("/");
    // Side to move: assume red (w) by default; callers can override
    let side = if red_at_bottom { "w" } else { "b" };
    format!("{} {} - - 0 1", board_str, side)
}

// ─── Confirmation Buffer ──────────────────────────────────────────────────────

/// Stores the last N recognition results and only returns `Some` when
/// `confirm_count` consecutive frames show the same FEN.
pub struct ConfirmBuffer {
    confirm_count: usize,
    history: Vec<String>,
    current_fen: Option<String>,
}

impl ConfirmBuffer {
    pub fn new(confirm_count: usize) -> Self {
        Self {
            confirm_count: confirm_count.max(1),
            history: Vec::new(),
            current_fen: None,
        }
    }

    /// Push a new recognition result. Returns the confirmed FEN if stable.
    pub fn push(&mut self, result: Option<&BoardRecognition>) -> Option<String> {
        let fen = result.map(|r| r.fen.clone()).unwrap_or_default();
        // For stability comparison, use only the board-position part (before the
        // first space). This ignores fluctuating side-to-move / move-count tokens
        // which can differ between frames even when the board is identical.
        let board_part = fen.split_whitespace().next().unwrap_or(&fen).to_string();

        self.history.push(board_part.clone());

        // Keep only the last `confirm_count` entries
        if self.history.len() > self.confirm_count {
            self.history.remove(0);
        }

        if self.history.len() == self.confirm_count
            && self.history.iter().all(|f| *f == board_part)
            && !board_part.is_empty()
        {
            let current_board = self.current_fen
                .as_deref()
                .and_then(|f| f.split_whitespace().next())
                .unwrap_or("");
            if current_board != board_part {
                self.current_fen = Some(fen.clone());
                return Some(fen);
            }
        }

        None
    }

    /// Force-accept a FEN immediately (used after we execute a move).
    pub fn force_accept(&mut self, fen: String) {
        self.history.clear();
        self.current_fen = Some(fen);
    }

    /// Reset current_fen to None so the buffer can re-confirm the current
    /// stable board state. History is preserved so that if the board is already
    /// stable (N identical frames already in buffer), the very next push() will
    /// immediately return Some — enabling fast detection after move execution.
    pub fn reset_current(&mut self) {
        self.current_fen = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirm_buffer_requires_n_frames() {
        let mut buf = ConfirmBuffer::new(3);
        let make = |fen: &str| BoardRecognition {
            board: [[None; 9]; 10],
            red_at_bottom: true,
            fen: fen.to_string(),
            board_x: 0.0, board_y: 0.0, board_w: 0.0, board_h: 0.0,
        };

        let r = make("test_fen");
        assert!(buf.push(Some(&r)).is_none()); // frame 1
        assert!(buf.push(Some(&r)).is_none()); // frame 2
        let confirmed = buf.push(Some(&r));    // frame 3
        assert_eq!(confirmed.as_deref(), Some("test_fen"));
        // Same FEN again should not re-emit
        assert!(buf.push(Some(&r)).is_none());
    }

    #[test]
    fn confirm_buffer_resets_on_change() {
        let mut buf = ConfirmBuffer::new(3);
        let make = |fen: &str| BoardRecognition {
            board: [[None; 9]; 10],
            red_at_bottom: true,
            fen: fen.to_string(),
            board_x: 0.0, board_y: 0.0, board_w: 0.0, board_h: 0.0,
        };

        let a = make("fen_a");
        let b = make("fen_b");
        buf.push(Some(&a));
        buf.push(Some(&a));
        buf.push(Some(&b)); // disrupts the streak — not confirmed yet
        assert!(buf.push(Some(&b)).is_none());
        let confirmed = buf.push(Some(&b));
        assert_eq!(confirmed.as_deref(), Some("fen_b"));
    }

    #[test]
    fn board_to_fen_initial_position() {
        // Parse using game module logic would be ideal, but here we just check
        // that our fen generator doesn't panic on an all-None board.
        let board = [[None; 9]; 10];
        let result = board_to_fen(&board, true);
        assert!(result.starts_with("9/9/9/9/9/9/9/9/9/9"));
    }
}
