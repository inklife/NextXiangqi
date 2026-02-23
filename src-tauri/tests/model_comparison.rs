/// Compare recognition results between different YOLO models
///
/// Run with:
///   cargo test --test model_comparison -- --nocapture

use std::path::PathBuf;
use nextxiangqi_lib::recognizer::{Recognizer, BoardRecognition};
use nextxiangqi_lib::capture::CapturedImage;

fn get_test_image() -> CapturedImage {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let img_path = base.join("../res/pics/image.png");
    
    let img = image::open(&img_path)
        .expect("Failed to open test image")
        .to_rgba8();
    
    let width = img.width();
    let height = img.height();
    let data = img.into_raw();
    
    CapturedImage { data, width, height }
}

fn print_board_details(result: &BoardRecognition, model_name: &str) {
    println!("\n--- {} Details ---", model_name);
    println!("Red at bottom: {}", result.red_at_bottom);
    println!("Board bbox: x={:.2}, y={:.2}, w={:.2}, h={:.2}", 
        result.board_x, result.board_y, result.board_w, result.board_h);
    println!("FEN: {}", result.fen);
    
    // Print board as ASCII grid with piece positions
    println!("\nBoard layout (row,col):");
    println!("   0   1   2   3   4   5   6   7   8");
    for (row, row_data) in result.board.iter().enumerate() {
        print!("{} ", row);
        for (col, cell) in row_data.iter().enumerate() {
            if let Some(piece) = cell {
                print!(" {} ", piece.to_fen_char());
            } else {
                print!(" . ");
            }
        }
        println!();
    }
    
    // List all pieces with their positions
    println!("\nPiece positions:");
    for (row, row_data) in result.board.iter().enumerate() {
        for (col, cell) in row_data.iter().enumerate() {
            if let Some(piece) = cell {
                println!("  ({},{}) = {} ({}{})", 
                    row, col, 
                    piece.to_fen_char(),
                    match piece.color {
                        nextxiangqi_lib::recognizer::PieceColor::Red => "Red",
                        nextxiangqi_lib::recognizer::PieceColor::Black => "Black",
                    },
                    match piece.kind {
                        nextxiangqi_lib::recognizer::PieceKind::Jiang => " King",
                        nextxiangqi_lib::recognizer::PieceKind::Shi => " Advisor",
                        nextxiangqi_lib::recognizer::PieceKind::Xiang => " Elephant",
                        nextxiangqi_lib::recognizer::PieceKind::Ma => " Horse",
                        nextxiangqi_lib::recognizer::PieceKind::Che => " Rook",
                        nextxiangqi_lib::recognizer::PieceKind::Pao => " Cannon",
                        nextxiangqi_lib::recognizer::PieceKind::Bing => " Pawn",
                    }
                );
            }
        }
    }
}

#[tokio::test]
async fn compare_yolov11_vs_zhongmoxing() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let yolov11_path = base.join("../res/models/yolov11.onnx");
    let zhongmoxing_path = base.join("../res/models/中模型.onnx");
    
    println!("\n=== Loading test image ===");
    let test_img = get_test_image();
    println!("Image size: {}x{}", test_img.width, test_img.height);
    
    // Test YOLOv11
    println!("\n========================================");
    println!("=== Testing YOLOv11 Model ===");
    println!("========================================");
    let recognizer1 = Recognizer::load(&yolov11_path, 0)
        .expect("Failed to load yolov11.onnx");
    println!("Provider: {}", recognizer1.provider);
    
    let result1 = match recognizer1.recognize(&test_img) {
        Ok(Some(result)) => {
            print_board_details(&result, "YOLOv11");
            Some(result)
        }
        Ok(None) => {
            println!("✗ No board detected");
            None
        }
        Err(e) => {
            println!("✗ Recognition error: {}", e);
            None
        }
    };
    
    // Test 中模型
    println!("\n========================================");
    println!("=== Testing 中模型 ===");
    println!("========================================");
    let recognizer2 = Recognizer::load(&zhongmoxing_path, 1)
        .expect("Failed to load 中模型.onnx");
    println!("Provider: {}", recognizer2.provider);
    
    let result2 = match recognizer2.recognize(&test_img) {
        Ok(Some(result)) => {
            print_board_details(&result, "中模型");
            Some(result)
        }
        Ok(None) => {
            println!("✗ No board detected");
            None
        }
        Err(e) => {
            println!("✗ Recognition error: {}", e);
            None
        }
    };
    
    // Compare results
    if let (Some(r1), Some(r2)) = (result1, result2) {
        println!("\n========================================");
        println!("=== Comparison Summary ===");
        println!("========================================");
        
        // Compare board bounding box
        let bbox_diff_x = (r1.board_x - r2.board_x).abs();
        let bbox_diff_y = (r1.board_y - r2.board_y).abs();
        let bbox_diff_w = (r1.board_w - r2.board_w).abs();
        let bbox_diff_h = (r1.board_h - r2.board_h).abs();
        
        println!("\nBoard BBox differences:");
        println!("  Δx: {:.2} pixels", bbox_diff_x);
        println!("  Δy: {:.2} pixels", bbox_diff_y);
        println!("  Δw: {:.2} pixels", bbox_diff_w);
        println!("  Δh: {:.2} pixels", bbox_diff_h);
        
        // Compare piece positions
        let mut differences = 0;
        for row in 0..10 {
            for col in 0..9 {
                let p1 = &r1.board[row][col];
                let p2 = &r2.board[row][col];
                if p1 != p2 {
                    differences += 1;
                    println!("\nDifference at ({},{}):", row, col);
                    println!("  YOLOv11: {:?}", p1);
                    println!("  中模型:  {:?}", p2);
                }
            }
        }
        
        if differences == 0 {
            println!("\n✓ All piece positions match perfectly!");
        } else {
            println!("\n✗ Found {} position differences", differences);
        }
        
        // Compare FEN
        if r1.fen == r2.fen {
            println!("✓ FEN strings match");
        } else {
            println!("✗ FEN strings differ:");
            println!("  YOLOv11: {}", r1.fen);
            println!("  中模型:  {}", r2.fen);
        }
        
        // Compare orientation
        if r1.red_at_bottom == r2.red_at_bottom {
            println!("✓ Orientation (red_at_bottom) matches: {}", r1.red_at_bottom);
        } else {
            println!("✗ Orientation differs:");
            println!("  YOLOv11: {}", r1.red_at_bottom);
            println!("  中模型:  {}", r2.red_at_bottom);
        }
    }
    
    println!("\n=== Test Complete ===\n");
}
