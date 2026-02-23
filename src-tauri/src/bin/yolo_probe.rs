use std::env;
use std::path::{Path, PathBuf};

use nextxiangqi_lib::capture::CapturedImage;
use nextxiangqi_lib::recognizer::{Piece, Recognizer};

fn usage() {
    eprintln!(
        "用法:\n  cargo run --manifest-path src-tauri/Cargo.toml --bin yolo_probe -- <png路径> [onnx路径]\n\n示例:\n  cargo run --manifest-path src-tauri/Cargo.toml --bin yolo_probe -- D:/board.png\n  cargo run --manifest-path src-tauri/Cargo.toml --bin yolo_probe -- D:/board.png D:/yolov11.onnx"
    );
}

fn resolve_default_model() -> Option<PathBuf> {
    let mut candidates = vec![
        PathBuf::from("res/models/yolov11.onnx"),
        PathBuf::from("models/yolov11.onnx"),
        PathBuf::from("src-tauri/models/yolov11.onnx"),
    ];

    if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
        let md = PathBuf::from(manifest_dir);
        candidates.push(md.join("..").join("res").join("models").join("yolov11.onnx"));
        candidates.push(md.join("models").join("yolov11.onnx"));
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            candidates.push(
                exe_dir
                    .join("..")
                    .join("..")
                    .join("..")
                    .join("res")
                    .join("models")
                    .join("yolov11.onnx"),
            );
            candidates.push(exe_dir.join("models").join("yolov11.onnx"));
        }
    }

    candidates.into_iter().find(|p| p.exists())
}

fn piece_to_char(piece: Option<Piece>) -> char {
    match piece {
        None => '.',
        Some(p) => p.to_fen_char(),
    }
}

fn print_board(board: &[[Option<Piece>; 9]; 10]) {
    println!("board_ascii:");
    for row in board {
        let line: String = row.iter().map(|&p| piece_to_char(p)).collect();
        println!("{}", line);
    }
}

fn image_to_captured(img_path: &Path) -> anyhow::Result<CapturedImage> {
    let dyn_img = image::open(img_path)?;
    let rgba = dyn_img.to_rgba8();
    Ok(CapturedImage {
        width: rgba.width(),
        height: rgba.height(),
        data: rgba.into_raw(),
    })
}

fn main() -> anyhow::Result<()> {
    let mut args = env::args().skip(1);
    let png_path = match args.next() {
        Some(p) => PathBuf::from(p),
        None => {
            usage();
            anyhow::bail!("缺少 png 路径参数");
        }
    };

    let model_path = match args.next() {
        Some(p) => PathBuf::from(p),
        None => resolve_default_model().ok_or_else(|| {
            anyhow::anyhow!(
                "未提供模型路径，且未找到默认模型(res/models/yolov11.onnx)"
            )
        })?,
    };

    if !png_path.exists() {
        anyhow::bail!("PNG 文件不存在: {}", png_path.display());
    }
    if !model_path.exists() {
        anyhow::bail!("ONNX 模型不存在: {}", model_path.display());
    }

    let threads = num_cpus::get().min(16) as u16;
    let recognizer = Recognizer::load(&model_path, threads)?;
    let captured = image_to_captured(&png_path)?;
    let result = recognizer.recognize(&captured)?;

    println!("input_png={}", png_path.display());
    println!("model={}", model_path.display());

    match result {
        None => {
            println!("detected=false");
            println!("message=未识别到棋盘");
        }
        Some(rec) => {
            println!("detected=true");
            println!("fen={}", rec.fen);
            println!("red_at_bottom={}", rec.red_at_bottom);
            println!(
                "my_side_by_yolo={}",
                if rec.red_at_bottom { "Red" } else { "Black" }
            );
            println!(
                "board_bbox={:.1},{:.1},{:.1},{:.1}",
                rec.board_x, rec.board_y, rec.board_w, rec.board_h
            );
            print_board(&rec.board);
        }
    }

    println!("\n按 Enter 键退出...");
    let mut buf = String::new();
    let _ = std::io::stdin().read_line(&mut buf);

    Ok(())
}
