use std::env;
use std::path::{Path, PathBuf};
use std::time::Instant;
use anyhow::Context;

use nextxiangqi_lib::capture::CapturedImage;

use ort::session::Session;
use ort::value::Tensor;
use ndarray::Array4;
use image::imageops;

const WARMUP_RUNS: usize = 3;
const BENCHMARK_RUNS: usize = 20;

fn usage() {
    eprintln!(
        "用法:\n  cargo run --bin benchmark -- <png路径> [onnx路径]\n\n示例:\n  cargo run --bin benchmark -- res/test.png\n  cargo run --bin benchmark -- D:/board.png res/models/小模型.onnx"
    );
}

fn resolve_default_model() -> Option<PathBuf> {
    let mut candidates = vec![
        PathBuf::from("res/models/yolov11.onnx"),
        PathBuf::from("res/models/小模型.onnx"),
        PathBuf::from("models/yolov11.onnx"),
    ];

    if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
        let md = PathBuf::from(manifest_dir);
        candidates.push(md.join("..").join("res").join("models").join("yolov11.onnx"));
        candidates.push(md.join("..").join("res").join("models").join("小模型.onnx"));
    }

    candidates.into_iter().find(|p| p.exists())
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

// 从 recognizer/mod.rs 复制的预处理函数
fn preprocess(img: &image::RgbImage) -> (Array4<f32>, f32, f32, f32) {
    const INPUT_SIZE: u32 = 640;
    let (w, h) = img.dimensions();
    let scale = (INPUT_SIZE as f32) / w.max(h) as f32;
    let new_w = (w as f32 * scale) as u32;
    let new_h = (h as f32 * scale) as u32;

    let resized = imageops::resize(img, new_w, new_h, imageops::FilterType::Triangle);

    let pad_x = ((INPUT_SIZE - new_w) / 2) as f32;
    let pad_y = ((INPUT_SIZE - new_h) / 2) as f32;

    let mut input = Array4::<f32>::from_elem((1, 3, INPUT_SIZE as usize, INPUT_SIZE as usize), 0.5f32);

    for y in 0..new_h {
        for x in 0..new_w {
            let pixel = resized.get_pixel(x, y);
            let dest_x = (x as f32 + pad_x) as usize;
            let dest_y = (y as f32 + pad_y) as usize;
            input[[0, 0, dest_y, dest_x]] = pixel[0] as f32 / 255.0;
            input[[0, 1, dest_y, dest_x]] = pixel[1] as f32 / 255.0;
            input[[0, 2, dest_y, dest_x]] = pixel[2] as f32 / 255.0;
        }
    }

    (input, scale, pad_x, pad_y)
}

// 简单的后处理，只是运行模型
fn simple_inference(session: &mut Session, input: Array4<f32>) -> anyhow::Result<()> {
    let input_tensor = Tensor::from_array(input)
        .context("创建输入张量失败")?;
    let _outputs = session.run(ort::inputs![input_tensor])
        .context("ORT 推理失败")?;
    Ok(())
}

struct BenchmarkResult {
    load_time_ms: f64,
    warmup_avg_ms: f64,
    inference_avg_ms: f64,
    inference_min_ms: f64,
    inference_max_ms: f64,
    provider_name: String,
}

impl BenchmarkResult {
    fn print(&self) {
        println!("╔═══════════════════════════════════════════════╗");
        println!("║  {} 性能测试结果", self.provider_name);
        println!("╠═══════════════════════════════════════════════╣");
        println!("║  模型加载时间:     {:>8.2} ms", self.load_time_ms);
        println!("║  预热平均时间:     {:>8.2} ms ({} 次)", self.warmup_avg_ms, WARMUP_RUNS);
        println!("║  推理平均时间:     {:>8.2} ms ({} 次)", self.inference_avg_ms, BENCHMARK_RUNS);
        println!("║  推理最快时间:     {:>8.2} ms", self.inference_min_ms);
        println!("║  推理最慢时间:     {:>8.2} ms", self.inference_max_ms);
        println!("╚═══════════════════════════════════════════════╝");
        println!();
    }
}

fn benchmark_cpu(model_path: &Path, captured: &CapturedImage, threads: usize) -> anyhow::Result<BenchmarkResult> {
    println!("🔧 开始 CPU 基准测试 ({} 线程)...", threads);
    
    // 加载模型
    let load_start = Instant::now();
    ort::init().commit();
    let mut session = Session::builder()
        .context("创建 Session builder 失败")?
        .with_intra_threads(threads)
        .context("设置线程数失败")?
        .commit_from_file(model_path)
        .context("加载 ONNX 模型失败")?;
    let load_time = load_start.elapsed();
    
    // 预处理
    let rgb = captured.to_rgb_image();
    let (input_tensor, _, _, _) = preprocess(&rgb);
    
    // 预热
    print!("  预热中");
    let mut warmup_times = Vec::new();
    for _ in 0..WARMUP_RUNS {
        let start = Instant::now();
        simple_inference(&mut session, input_tensor.clone())?;
        warmup_times.push(start.elapsed().as_secs_f64() * 1000.0);
        print!(".");
    }
    println!(" 完成");
    
    // 正式测试
    print!("  推理测试中");
    let mut inference_times = Vec::new();
    for _ in 0..BENCHMARK_RUNS {
        let start = Instant::now();
        simple_inference(&mut session, input_tensor.clone())?;
        inference_times.push(start.elapsed().as_secs_f64() * 1000.0);
        print!(".");
    }
    println!(" 完成");
    
    let warmup_avg = warmup_times.iter().sum::<f64>() / warmup_times.len() as f64;
    let inference_avg = inference_times.iter().sum::<f64>() / inference_times.len() as f64;
    let inference_min = inference_times.iter().cloned().fold(f64::INFINITY, f64::min);
    let inference_max = inference_times.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    
    Ok(BenchmarkResult {
        load_time_ms: load_time.as_secs_f64() * 1000.0,
        warmup_avg_ms: warmup_avg,
        inference_avg_ms: inference_avg,
        inference_min_ms: inference_min,
        inference_max_ms: inference_max,
        provider_name: format!("CPU ({} threads)", threads),
    })
}

fn benchmark_directml(model_path: &Path, captured: &CapturedImage) -> anyhow::Result<BenchmarkResult> {
    println!("🎮 开始 DirectML (GPU) 基准测试...");
    
    // 加载模型 - DirectML 通过设置环境变量来启用
    let load_start = Instant::now();
    
    // 设置 DirectML 作为首选执行提供者
    std::env::set_var("ORT_EXECUTION_PROVIDERS", "DML");
    
    ort::init().commit();
    
    let mut session = Session::builder()
        .context("创建 Session builder 失败")?
        .commit_from_file(model_path)
        .context("加载 ONNX 模型失败（DirectML 可能不可用）")?;
    let load_time = load_start.elapsed();
    
    // 预处理
    let rgb = captured.to_rgb_image();
    let (input_tensor, _, _, _) = preprocess(&rgb);
    
    // 预热
    print!("  预热中");
    let mut warmup_times = Vec::new();
    for _ in 0..WARMUP_RUNS {
        let start = Instant::now();
        simple_inference(&mut session, input_tensor.clone())?;
        warmup_times.push(start.elapsed().as_secs_f64() * 1000.0);
        print!(".");
    }
    println!(" 完成");
    
    // 正式测试
    print!("  推理测试中");
    let mut inference_times = Vec::new();
    for _ in 0..BENCHMARK_RUNS {
        let start = Instant::now();
        simple_inference(&mut session, input_tensor.clone())?;
        inference_times.push(start.elapsed().as_secs_f64() * 1000.0);
        print!(".");
    }
    println!(" 完成");
    
    let warmup_avg = warmup_times.iter().sum::<f64>() / warmup_times.len() as f64;
    let inference_avg = inference_times.iter().sum::<f64>() / inference_times.len() as f64;
    let inference_min = inference_times.iter().cloned().fold(f64::INFINITY, f64::min);
    let inference_max = inference_times.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    
    Ok(BenchmarkResult {
        load_time_ms: load_time.as_secs_f64() * 1000.0,
        warmup_avg_ms: warmup_avg,
        inference_avg_ms: inference_avg,
        inference_min_ms: inference_min,
        inference_max_ms: inference_max,
        provider_name: "DirectML (GPU)".to_string(),
    })
}

fn print_comparison(cpu_result: &BenchmarkResult, gpu_result: &BenchmarkResult) {
    println!("╔═══════════════════════════════════════════════════════════╗");
    println!("║                    📊 性能对比                             ║");
    println!("╠═══════════════════════════════════════════════════════════╣");
    
    let speedup_load = cpu_result.load_time_ms / gpu_result.load_time_ms;
    let speedup_inference = cpu_result.inference_avg_ms / gpu_result.inference_avg_ms;
    
    println!("║  指标                CPU              GPU         比率     ║");
    println!("╟───────────────────────────────────────────────────────────╢");
    println!("║  加载时间      {:>8.2} ms    {:>8.2} ms    {:>5.2}x  ║", 
             cpu_result.load_time_ms, gpu_result.load_time_ms, speedup_load);
    println!("║  推理时间      {:>8.2} ms    {:>8.2} ms    {:>5.2}x  ║", 
             cpu_result.inference_avg_ms, gpu_result.inference_avg_ms, speedup_inference);
    println!("╠═══════════════════════════════════════════════════════════╣");
    
    if speedup_inference > 1.0 {
        let percentage = (speedup_inference - 1.0) * 100.0;
        println!("║  GPU 比 CPU 快 {:.1}%                                   ║", percentage);
    } else {
        let percentage = (1.0 - speedup_inference) * 100.0;
        println!("║  CPU 比 GPU 快 {:.1}%                                   ║", percentage);
    }
    
    println!("╚═══════════════════════════════════════════════════════════╝");
    println!();
    
    println!("💡 结论:");
    if speedup_inference > 1.2 {
        println!("   GPU (DirectML) 明显更快，建议使用 GPU 加速");
    } else if speedup_inference > 1.05 {
        println!("   GPU 略快，但优势不明显");
    } else if speedup_inference > 0.95 {
        println!("   CPU 和 GPU 性能相近");
    } else {
        println!("   CPU 多线程更快，建议继续使用 CPU");
        println!("   (可能原因：小模型、集成显卡、数据传输开销)");
    }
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
            anyhow::anyhow!("未提供模型路径，且未找到默认模型")
        })?,
    };

    if !png_path.exists() {
        anyhow::bail!("PNG 文件不存在: {}", png_path.display());
    }
    if !model_path.exists() {
        anyhow::bail!("ONNX 模型不存在: {}", model_path.display());
    }

    let captured = image_to_captured(&png_path)?;
    let threads = num_cpus::get().min(16);

    println!("═══════════════════════════════════════════════════════════");
    println!("  🚀 YOLO 推理性能基准测试");
    println!("═══════════════════════════════════════════════════════════");
    println!("  测试图像: {}", png_path.display());
    println!("  ONNX模型: {}", model_path.display());
    println!("  图像尺寸: {}x{}", captured.width, captured.height);
    println!("  CPU 线程: {}", threads);
    println!("═══════════════════════════════════════════════════════════");
    println!();

    // 运行 CPU 测试
    let cpu_result = benchmark_cpu(&model_path, &captured, threads)?;
    cpu_result.print();

    // 运行 GPU 测试
    let gpu_result = match benchmark_directml(&model_path, &captured) {
        Ok(result) => {
            result.print();
            Some(result)
        }
        Err(e) => {
            println!("❌ DirectML 测试失败: {}", e);
            println!("   可能原因：");
            println!("   - 系统不支持 DirectML");
            println!("   - 没有兼容的 GPU");
            println!("   - DirectML 运行时未安装");
            println!();
            None
        }
    };

    // 对比结果
    if let Some(gpu_result) = gpu_result {
        print_comparison(&cpu_result, &gpu_result);
    }

    // 暂停以便查看结果
    println!();
    println!("═══════════════════════════════════════════════════════════");
    println!("按 Enter 键退出...");
    let mut input = String::new();
    let _ = std::io::stdin().read_line(&mut input);

    Ok(())
}
