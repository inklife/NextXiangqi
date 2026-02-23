// Auto-click module for automatic game continuation
pub mod types;

pub use types::*;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use image::{DynamicImage, GrayImage, ImageReader};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, Mutex};
use tokio::time::sleep;

use crate::capture::{capture_window, CaptureMode};
use crate::mouse::{click, MouseMode};

// ─── Controller ───────────────────────────────────────────────────────────────

pub struct AutoClickController {
    stop_tx: Arc<Mutex<Option<mpsc::Sender<()>>>>,
}

impl AutoClickController {
    pub fn new() -> Self {
        Self {
            stop_tx: Arc::new(Mutex::new(None)),
        }
    }

    /// Start the auto-click monitoring loop (independent thread).
    /// This thread will periodically check config and scan for rematch button.
    /// If config is disabled or template not found, it will sleep and retry.
    pub async fn start_monitor(
        &self,
        app: AppHandle,
        config_arc: Arc<Mutex<crate::config::types::AppConfig>>,
        pics_dir: PathBuf,
    ) -> anyhow::Result<()> {
        // Check if already running
        {
            let lock = self.stop_tx.lock().await;
            if lock.is_some() {
                log::warn!("[自动续盘监控] 已在运行中，跳过启动");
                return Ok(());
            }
        }

        let (stop_tx, mut stop_rx) = mpsc::channel::<()>(1);
        *self.stop_tx.lock().await = Some(stop_tx);

        tokio::spawn(async move {
            log::info!("[自动续盘监控] 线程已启动");
            let _ = app.emit("autoclick-event", &AutoClickEvent::Started {
                interval_ms: 0,
                threshold: 0.0,
            });

            let mut scan_count = 0u64;
            let mut current_hwnd: Option<u64> = None;
            const IDLE_SLEEP_SECS: u64 = 5;
            const MIN_INTERVAL_MS: u64 = 1000;

            // Pre-load template outside the loop for better performance
            let mut cached_template: Option<(PathBuf, GrayImage)> = None;

            loop {
                // Check for stop signal
                if stop_rx.try_recv().is_ok() {
                    log::info!("[自动续盘监控] 线程已停止，共扫描 {} 次", scan_count);
                    let _ = app.emit("autoclick-event", &AutoClickEvent::Stopped {
                        total_scans: scan_count,
                    });
                    break;
                }

                // Read current config
                let (enabled, mut interval_ms, threshold, hwnd_option) = {
                    let cfg = config_arc.lock().await;
                    let hwnd = cfg.linker.last_hwnd;
                    (
                        cfg.auto_click.enabled,
                        cfg.auto_click.interval_ms,
                        cfg.auto_click.threshold,
                        hwnd,
                    )
                };

                // Enforce minimum interval (1000ms) to prevent excessive scanning
                if interval_ms < MIN_INTERVAL_MS {
                    log::warn!("[自动续盘监控] 配置的间隔 {}ms 过小，使用最小间隔 {}ms", 
                        interval_ms, MIN_INTERVAL_MS);
                    interval_ms = MIN_INTERVAL_MS;
                }

                log::debug!("[自动续盘监控] ━━━ 循环开始 ━━━ enabled={}, interval_ms={}, threshold={}", enabled, interval_ms, threshold);

                // If disabled, sleep and retry
                if !enabled {
                    log::debug!("[自动续盘监控] 未启用，等待 {} 秒后重试", IDLE_SLEEP_SECS);
                    sleep(Duration::from_secs(IDLE_SLEEP_SECS)).await;
                    continue;
                }

                let hwnd = match hwnd_option {
                    Some(h) => {
                        if current_hwnd != Some(h) {
                            log::info!("[自动续盘监控] 使用窗口 HWND: {}", h);
                            current_hwnd = Some(h);
                        }
                        h
                    }
                    None => {
                        log::debug!("[自动续盘监控] 未连线，等待 {} 秒后重试", IDLE_SLEEP_SECS);
                        sleep(Duration::from_secs(IDLE_SLEEP_SECS)).await;
                        continue;
                    }
                };

                // Try to load/refresh template if needed
                let template = match &cached_template {
                    Some((path, img)) if path.exists() => {
                        log::trace!("[自动续盘监控] 使用缓存的模板: {:?}", path);
                        img.clone()
                    }
                    _ => {
                        // Need to find and load template
                        log::debug!("[自动续盘监控] 查找续盘模板图片...");
                        let template_path = match find_xupan_template(&pics_dir).await {
                            Some(p) => {
                                log::info!("[自动续盘监控] 找到模板图片: {:?}", p);
                                p
                            }
                            None => {
                                log::warn!("[自动续盘监控] 未找到续盘模板图片，等待 {} 秒后重试", IDLE_SLEEP_SECS);
                                sleep(Duration::from_secs(IDLE_SLEEP_SECS)).await;
                                continue;
                            }
                        };

                        log::debug!("[自动续盘监控] 加载模板图片: {:?}", template_path);
                        match (|| -> anyhow::Result<GrayImage> {
                            let img = ImageReader::open(&template_path)?.decode()?;
                            Ok(img.to_luma8())
                        })() {
                            Ok(t) => {
                                log::info!("[自动续盘监控] 模板加载成功，尺寸: {}x{}", t.width(), t.height());
                                cached_template = Some((template_path.clone(), t.clone()));
                                t
                            }
                            Err(e) => {
                                log::warn!("[自动续盘监控] 模板加载失败: {}, 等待 {} 秒后重试", e, IDLE_SLEEP_SECS);
                                cached_template = None;
                                sleep(Duration::from_secs(IDLE_SLEEP_SECS)).await;
                                continue;
                            }
                        }
                    }
                };

                scan_count += 1;
                log::info!("[自动续盘监控] ▶ 第 {} 次扫描 (hwnd={}, threshold={}, interval={}ms)", 
                    scan_count, hwnd, threshold, interval_ms);
                let _ = app.emit("autoclick-event", &AutoClickEvent::Scanning { scan_count });

                // Capture window
                log::debug!("[自动续盘监控] 开始截图...");
                let img = match capture_window(hwnd, CaptureMode::Background) {
                    Ok(i) => {
                        log::debug!("[自动续盘监控] 截图成功，尺寸: {}x{}", i.width, i.height);
                        i
                    }
                    Err(e) => {
                        log::warn!("[自动续盘监控] 截图失败: {}", e);
                        let _ = app.emit("autoclick-event", &AutoClickEvent::Error {
                            message: format!("截图失败: {}", e),
                        });
                        log::debug!("[自动续盘监控] 等待 {}ms 后重试", interval_ms);
                        sleep(Duration::from_millis(interval_ms)).await;
                        continue;
                    }
                };

                log::debug!("[自动续盘监控] 转换图片为灰度图...");
                let gray = img.to_rgb_image();
                let gray = DynamicImage::ImageRgb8(gray).to_luma8();
                log::debug!("[自动续盘监控] 灰度图尺寸: {}x{}", gray.width(), gray.height());

                // Template matching
                log::debug!("[自动续盘监控] 开始模板匹配 (模板尺寸: {}x{}, 阈值: {})", 
                    template.width(), template.height(), threshold);
                let (match_result, best_score) = template_match(&gray, &template, threshold as f32);
                match match_result {
                    Some((cx, cy)) => {
                        log::info!("[自动续盘监控] ✓ 第 {} 次扫描：找到按钮位置 ({}, {})，相似度: {:.4} (阈值: {})", 
                            scan_count, cx, cy, best_score, threshold);
                        let _ = app.emit("autoclick-event", &AutoClickEvent::FoundMatch {
                            scan_count,
                            x: cx,
                            y: cy,
                        });

                        log::info!("[自动续盘监控] 执行点击: hwnd={}, x={}, y={}", hwnd, cx, cy);
                        let _ = click(hwnd, cx as i32, cy as i32, MouseMode::Background).await;

                        log::info!("[自动续盘监控] ✓ 已点击续盘按钮，等待 3 秒冷却");
                        let _ = app.emit("autoclick-event", &AutoClickEvent::Clicked);

                        // Wait longer after clicking before next check
                        sleep(Duration::from_secs(3)).await;
                    }
                    None => {
                        log::info!("[自动续盘监控] ✗ 第 {} 次扫描：未找到匹配按钮，最佳相似度: {:.4} (低于阈值 {})", 
                            scan_count, best_score, threshold);
                        let _ = app.emit("autoclick-event", &AutoClickEvent::NoMatch { scan_count });
                    }
                }

                log::debug!("[自动续盘监控] 本轮扫描完成，等待 {}ms 后继续", interval_ms);
                sleep(Duration::from_millis(interval_ms)).await;
            }
        });

        Ok(())
    }

    /// Start the auto-click loop (legacy method, kept for compatibility).
    /// `hwnd` — target window handle, `config` — current auto-click config.
    /// `template_path` — path to the template image (from xupan images).
    pub async fn start(&self, app: AppHandle, hwnd: u64, config: AutoClickConfig, template_path: PathBuf) -> anyhow::Result<()> {
        if !template_path.exists() {
            anyhow::bail!("模板图片不存在: {}，请先粘贴截图", template_path.display());
        }

        // Load template image
        let template = ImageReader::open(&template_path)
            .context("读取模板图片失败")?
            .decode()
            .context("解码模板图片失败")?
            .to_luma8();

        let (stop_tx, mut stop_rx) = mpsc::channel::<()>(1);
        *self.stop_tx.lock().await = Some(stop_tx);

        tokio::spawn(async move {
            log::info!("[自动续盘] 已启动，检测间隔: {}ms，匹配阈值: {}", config.interval_ms, config.threshold);
            let _ = app.emit("autoclick-event", &AutoClickEvent::Started { 
                interval_ms: config.interval_ms, 
                threshold: config.threshold 
            });
            
            let mut scan_count = 0u64;
            
            loop {
                // Check for stop signal
                if stop_rx.try_recv().is_ok() {
                    log::info!("[自动续盘] 已停止，共扫描 {} 次", scan_count);
                    let _ = app.emit("autoclick-event", &AutoClickEvent::Stopped { 
                        total_scans: scan_count 
                    });
                    break;
                }

                scan_count += 1;
                log::debug!("[自动续盘] 第 {} 次扫描...", scan_count);
                let _ = app.emit("autoclick-event", &AutoClickEvent::Scanning { scan_count });

                // Capture window
                let img = match capture_window(hwnd, CaptureMode::Background) {
                    Ok(i) => i,
                    Err(e) => {
                        log::warn!("[自动续盘] 截图失败: {}", e);
                        let _ = app.emit("autoclick-event", &AutoClickEvent::Error { 
                            message: format!("截图失败: {}", e) 
                        });
                        sleep(Duration::from_millis(config.interval_ms)).await;
                        continue;
                    }
                };

                let gray = img.to_rgb_image();
                let gray = DynamicImage::ImageRgb8(gray).to_luma8();

                // Template matching
                let (match_result, best_score) = template_match(&gray, &template, config.threshold as f32);
                match match_result {
                    Some((cx, cy)) => {
                        log::info!("[自动续盘] ✓ 第 {} 次扫描：找到按钮位置 ({}, {})，相似度: {:.4}", scan_count, cx, cy, best_score);
                        let _ = app.emit("autoclick-event", &AutoClickEvent::FoundMatch { 
                            scan_count, 
                            x: cx, 
                            y: cy 
                        });
                        
                        let _ = click(hwnd, cx as i32, cy as i32, MouseMode::Background).await;
                        
                        log::info!("[自动续盘] 已点击续盘按钮");
                        let _ = app.emit("autoclick-event", &AutoClickEvent::Clicked);
                        
                        // Wait longer after clicking before next check
                        sleep(Duration::from_secs(3)).await;
                    }
                    None => {
                        log::debug!("[自动续盘] ✗ 第 {} 次扫描：未找到匹配按钮，最佳相似度: {:.4}", scan_count, best_score);
                        let _ = app.emit("autoclick-event", &AutoClickEvent::NoMatch { scan_count });
                    }
                }

                sleep(Duration::from_millis(config.interval_ms)).await;
            }
        });

        Ok(())
    }

    pub async fn stop(&self) {
        if let Some(tx) = self.stop_tx.lock().await.as_ref() {
            let _ = tx.send(()).await;
        }
        *self.stop_tx.lock().await = None;
    }
}

// ─── Helper Functions ─────────────────────────────────────────────────────────

/// Find the first xupan template image in the pics directory.
async fn find_xupan_template(pics_dir: &PathBuf) -> Option<PathBuf> {
    if !pics_dir.exists() {
        return None;
    }

    let mut entries = tokio::fs::read_dir(pics_dir).await.ok()?;

    while let Some(entry) = entries.next_entry().await.ok()? {
        if let Ok(file_name) = entry.file_name().into_string() {
            if file_name.starts_with("xupan_")
                && (file_name.ends_with(".png")
                    || file_name.ends_with(".jpg")
                    || file_name.ends_with(".jpeg"))
            {
                return Some(entry.path());
            }
        }
    }

    None
}

// ─── Template matching (多尺度 + SSD 优化) ────────────────────────────────────

/// 手写 SSD 算法（比 imageproc 的 NCC 快很多），返回 (x, y, ssd, max_pixel_diff)
// fn template_match_ssd(source: &GrayImage, template: &GrayImage) -> (u32, u32, f32, u8) {
//     let (sw, sh) = source.dimensions();
//     let (tw, th) = template.dimensions();
    
//     let mut best_ssd = f32::INFINITY;
//     let mut best_x = 0u32;
//     let mut best_y = 0u32;
//     let mut best_max_diff = 255u8;
    
//     for y in 0..=(sh - th) {
//         for x in 0..=(sw - tw) {
//             let mut ssd = 0.0f32;
//             let mut max_diff = 0u8;
            
//             for ty in 0..th {
//                 for tx in 0..tw {
//                     let s_val = source.get_pixel(x + tx, y + ty).0[0];
//                     let t_val = template.get_pixel(tx, ty).0[0];
//                     let diff = (s_val as i32 - t_val as i32).abs() as u8;
//                     max_diff = max_diff.max(diff);
//                     ssd += (diff as i32 * diff as i32) as f32;
//                 }
//             }
            
//             if ssd < best_ssd {
//                 best_ssd = ssd;
//                 best_x = x;
//                 best_y = y;
//                 best_max_diff = max_diff;
//             }
//         }
//     }
    
//     (best_x, best_y, best_ssd, best_max_diff)
// }

/// 计算两个相同尺寸图像的归一化互相关系数 (NCC)
// fn compute_ncc(img1: &GrayImage, img2: &GrayImage) -> f32 {
//     assert_eq!(img1.dimensions(), img2.dimensions(), "图像尺寸必须相同");
    
//     let pixels1: Vec<f32> = img1.pixels().map(|p| p.0[0] as f32).collect();
//     let pixels2: Vec<f32> = img2.pixels().map(|p| p.0[0] as f32).collect();
    
//     let n = pixels1.len() as f32;
//     let mean1 = pixels1.iter().sum::<f32>() / n;
//     let mean2 = pixels2.iter().sum::<f32>() / n;
    
//     let std1 = (pixels1.iter().map(|v| (v - mean1).powi(2)).sum::<f32>() / n).sqrt();
//     let std2 = (pixels2.iter().map(|v| (v - mean2).powi(2)).sum::<f32>() / n).sqrt();
    
//     if std1 < 1e-6 || std2 < 1e-6 {
//         return 0.0; // 避免除零，空白图像返回0
//     }
    
//     let mut cross = 0.0f32;
//     for i in 0..pixels1.len() {
//         cross += (pixels1[i] - mean1) * (pixels2[i] - mean2);
//     }
    
//     (cross / n) / (std1 * std2)
// }

/// Find the best match position for `template` inside `source` using
/// multi-scale matching with NCC algorithm (pure correlation-based matching).
/// Returns the centre pixel (x, y) and best score if it exceeds `threshold`.
pub fn template_match(
    source: &GrayImage,
    template: &GrayImage,
    threshold: f32,
) -> (Option<(u32, u32)>, f32) {
    use image::imageops::FilterType;
    use imageproc::template_matching::{match_template, MatchTemplateMethod};
    
    let (sw, sh) = source.dimensions();
    let (tw, th) = template.dimensions();

    if tw > sw || th > sh {
        log::warn!("[template_match] 模板尺寸 {}x{} 大于源图尺寸 {}x{}", tw, th, sw, sh);
        return (None, 0.0);
    }

    // 只搜索下半部分（续盘按钮通常在下方）
    let search_start_y = (sh as f32 * 0.5) as u32;
    let search_height = sh - search_start_y;
    let search_source = image::imageops::crop_imm(source, 0, search_start_y, sw, search_height).to_image();
    
    log::info!("[template_match] 多尺度 NCC 匹配开始");
    log::debug!("  源图: {}x{}, 搜索区域: 从第{}行开始，高度{}px", sw, sh, search_start_y, search_height);
    log::debug!("  模板: {}x{}", tw, th);
    
    // 第一步：缩小到 1/3 进行 NCC 粗定位
    let scale = 3;
    let small_source = image::imageops::resize(
        &search_source,
        search_source.width() / scale,
        search_source.height() / scale,
        FilterType::Nearest
    );
    let small_template = image::imageops::resize(
        template,
        template.width() / scale,
        template.height() / scale,
        FilterType::Nearest
    );
    
    log::debug!("  第一阶段：缩小{}倍 NCC 粗定位", scale);
    log::debug!("    缩小后源图: {}x{}, 模板: {}x{}", 
        small_source.width(), small_source.height(),
        small_template.width(), small_template.height());
    
    // 使用 NCC 在缩小图上找粗略位置
    let small_result = match_template(&small_source, &small_template, MatchTemplateMethod::CrossCorrelationNormalized);
    
    let mut rough_score = f32::NEG_INFINITY;
    let mut rough_x = 0u32;
    let mut rough_y = 0u32;
    
    // 从左下角往右上角遍历（优先匹配下方区域）
    let (result_w, result_h) = small_result.dimensions();
    for y in (0..result_h).rev() {  // 从下往上
        for x in 0..result_w {       // 从左往右
            let score = small_result.get_pixel(x, y).0[0];
            if score > rough_score {
                rough_score = score;
                rough_x = x;
                rough_y = y;
            }
        }
    }
    
    log::debug!("    粗定位完成: 位置({}, {}), NCC={:.4}", rough_x, rough_y, rough_score);
    
    // 第二步：在原图对应区域用 NCC 精确匹配
    let rough_x_full = rough_x * scale;
    let rough_y_full = rough_y * scale;
    
    // 定义精确搜索范围（扩展 20 像素边界）
    let margin = 20u32;
    let precise_x_start = rough_x_full.saturating_sub(margin);
    let precise_y_start = rough_y_full.saturating_sub(margin);
    let precise_x_end = (rough_x_full + tw + margin).min(search_source.width());
    let precise_y_end = (rough_y_full + th + margin).min(search_source.height());
    
    let precise_width = precise_x_end - precise_x_start;
    let precise_height = precise_y_end - precise_y_start;
    
    if precise_width < tw || precise_height < th {
        log::warn!("  ❌ 精确搜索区域太小，无法继续");
        return (None, rough_score);
    }
    
    let precise_source = image::imageops::crop_imm(
        &search_source,
        precise_x_start,
        precise_y_start,
        precise_width,
        precise_height
    ).to_image();
    
    log::debug!("  第二阶段：原图精确 NCC 匹配");
    log::debug!("    搜索区域: {}x{} at ({}, {})", 
        precise_width, precise_height, precise_x_start, precise_y_start);
    
    let precise_result = match_template(&precise_source, template, MatchTemplateMethod::CrossCorrelationNormalized);
    
    // 找到最佳匹配位置（从左下角往右上角遍历）
    let mut best_score = f32::NEG_INFINITY;
    let mut best_x = 0u32;
    let mut best_y = 0u32;
    
    let (result_w, result_h) = precise_result.dimensions();
    for y in (0..result_h).rev() {  // 从下往上
        for x in 0..result_w {       // 从左往右
            let score = precise_result.get_pixel(x, y).0[0];
            if score > best_score {
                best_score = score;
                best_x = x;
                best_y = y;
            }
        }
    }
    
    // 转换回原图坐标系（中心点）
    let final_x = precise_x_start + best_x;
    let final_y = precise_y_start + best_y;
    let center_x = final_x + tw / 2;
    let center_y = final_y + search_start_y + th / 2;
    
    log::debug!("    精确匹配完成: NCC={:.4}, 左上角({}, {}), 中心点({}, {})", 
        best_score, final_x, final_y + search_start_y, center_x, center_y);
    
    // NCC 初步检查
    if best_score < threshold {
        log::info!("[template_match] ✗ NCC未达阈值: {:.4} < {:.4}", best_score, threshold);
        return (None, best_score);
    }
    
    // 提取匹配区域进行二次验证（防止误匹配）
    let matched_region = image::imageops::crop_imm(
        &search_source,
        final_x,
        final_y,
        tw,
        th
    ).to_image();
    
    // 计算模板统计信息
    let template_pixels: Vec<f32> = template.pixels().map(|p| p.0[0] as f32).collect();
    let t_mean = template_pixels.iter().sum::<f32>() / template_pixels.len() as f32;
    let t_variance = template_pixels.iter().map(|v| (v - t_mean).powi(2)).sum::<f32>() / template_pixels.len() as f32;
    let t_std = t_variance.sqrt();
    
    // 计算匹配区域统计信息
    let matched_pixels: Vec<f32> = matched_region.pixels().map(|p| p.0[0] as f32).collect();
    let m_mean = matched_pixels.iter().sum::<f32>() / matched_pixels.len() as f32;
    let m_variance = matched_pixels.iter().map(|v| (v - m_mean).powi(2)).sum::<f32>() / matched_pixels.len() as f32;
    let m_std = m_variance.sqrt();
    
    // 计算 SSIM 对比度分量（关键验证指标）
    let c2 = (0.03f32 * 255.0f32).powi(2);
    let ssim_contrast = (2.0 * t_std * m_std + c2) / (t_variance + m_variance + c2);
    
    // 计算均值差（亮度一致性）
    let mean_diff = (t_mean - m_mean).abs();
    
    log::info!("[template_match] 搜索完成: NCC={:.4}, SSIM对比度={:.4}, 均值差={:.2}", 
        best_score, ssim_contrast, mean_diff);
    log::debug!("  模板: 均值={:.1}, 标准差={:.1}", t_mean, t_std);
    log::debug!("  匹配: 均值={:.1}, 标准差={:.1}", m_mean, m_std);

    // 二次验证：SSIM 对比度（检测细节/对比度一致性）
    const MIN_SSIM_CONTRAST: f32 = 0.79;   // SSIM 对比度最低阈值
    const HIGH_SSIM_CONTRAST: f32 = 0.91;  // 高可信度 SSIM 阈值
    const MAX_MEAN_DIFF: f32 = 91.0;       // 亮度差异容忍度
    const MIN_NCC_FOR_MID_SSIM: f32 = 0.9984; // 中等 SSIM 时要求的最低 NCC
    
    // 首先检查基本条件
    if ssim_contrast < MIN_SSIM_CONTRAST {
        log::info!("  ✗ SSIM对比度过低: {:.4} < {:.2}（匹配区域缺少细节）", ssim_contrast, MIN_SSIM_CONTRAST);
        return (None, best_score);
    }
    
    if mean_diff > MAX_MEAN_DIFF {
        log::info!("  ✗ 亮度差异过大: {:.2} > {:.2}（亮度不一致）", mean_diff, MAX_MEAN_DIFF);
        return (None, best_score);
    }
    
    // 检查 SSIM 对比度分级验证
    if ssim_contrast >= MIN_SSIM_CONTRAST && ssim_contrast < HIGH_SSIM_CONTRAST {
        // 中等可信度区间：需要额外的 NCC 验证
        if best_score < MIN_NCC_FOR_MID_SSIM {
            log::info!("  ✗ SSIM中等区间 [{:.2}, {:.2})，NCC不足: {:.4} < {:.4}", 
                MIN_SSIM_CONTRAST, HIGH_SSIM_CONTRAST, best_score, MIN_NCC_FOR_MID_SSIM);
            return (None, best_score);
        }
        log::info!("  ✓ 匹配成功 (中等SSIM): NCC={:.4} ✓, SSIM对比度={:.4}", best_score, ssim_contrast);
        return (Some((center_x, center_y)), best_score);
    }
    
    // 高可信度：SSIM >= 0.91，直接通过
    log::info!("  ✓ 匹配成功 (高SSIM): NCC={:.4}, SSIM对比度={:.4} ✓", best_score, ssim_contrast);
    (Some((center_x, center_y)), best_score)
}

/// 单尺度匹配（保留用于对比）
// #[allow(dead_code)]
// pub fn template_match_single_scale(
//     source: &GrayImage,
//     template: &GrayImage,
//     threshold: f32,
//     search_from_ratio: f32,
// ) -> (Option<(u32, u32)>, f32) {
//     use imageproc::template_matching::{match_template, MatchTemplateMethod};
    
//     let (sw, sh) = source.dimensions();
//     let (tw, th) = template.dimensions();

//     if tw > sw || th > sh {
//         log::warn!("[template_match] 模板尺寸 {}x{} 大于源图尺寸 {}x{}", tw, th, sw, sh);
//         return (None, 0.0);
//     }

//     // 计算搜索起始位置
//     let search_start_y = ((sh as f32) * search_from_ratio.clamp(0.0, 1.0)) as u32;
//     let search_height = sh - search_start_y;
    
//     log::trace!("[template_match] 使用 imageproc (TM_CCOEFF_NORMED), 搜索区域: 从第{}行开始，高度{}px", 
//         search_start_y, search_height);
    
//     // 如果需要限制搜索区域，裁剪源图像
//     let search_source = if search_start_y > 0 {
//         image::imageops::crop_imm(source, 0, search_start_y, sw, search_height).to_image()
//     } else {
//         source.clone()
//     };
    
//     // 使用归一化的相关系数方法
//     let result_image = match_template(&search_source, template, MatchTemplateMethod::CrossCorrelationNormalized);
    
//     // 查找最大值位置
//     let mut best_score = f32::NEG_INFINITY;
//     let mut best_x = 0u32;
//     let mut best_y = 0u32;
    
//     for (x, y, pixel) in result_image.enumerate_pixels() {
//         let score = pixel.0[0];
//         if score > best_score {
//             best_score = score;
//             best_x = x;
//             best_y = y;
//         }
//     }
    
//     // 转换为原图坐标系的中心点坐标
//     let center_x = best_x + tw / 2;
//     let center_y = best_y + search_start_y + th / 2;
    
//     log::debug!("[template_match] 搜索完成，最佳相似度: {:.4} (阈值: {:.4}), 左上角: ({}, {}), 中心点: ({}, {})", 
//         best_score, threshold, best_x, best_y + search_start_y, center_x, center_y);

//     if best_score >= threshold {
//         (Some((center_x, center_y)), best_score)
//     } else {
//         (None, best_score)
//     }
// }

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma};

    #[test]
    fn template_match_exact() {
        // Create a 10x10 source with a bright patch at (3,3)
        let mut source = GrayImage::from_pixel(10, 10, Luma([100u8]));
        for y in 3..6u32 {
            for x in 3..6u32 {
                source.put_pixel(x, y, Luma([200u8]));
            }
        }
        // Template is exactly the bright patch
        let template = GrayImage::from_pixel(3, 3, Luma([200u8]));

        let (result, score) = template_match(&source, &template, 0.9);
        // Should find the bright patch (centre ≈ (4,4))
        assert!(result.is_some(), "Should find exact template");
        assert!(score > 0.9, "Score should be high for exact match");
    }

    #[test]
    fn test_real_xupan_image() {
        use std::path::PathBuf;
        
        // 构建图片路径（从项目根目录）
        let mut base_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        base_dir.pop(); // 返回到项目根目录
        
        let template_path = base_dir.join("res/pics/xupan_default_1.png");
        let screenshot_path = base_dir.join("res/pics/2026-02-23_022959_123.png");
        
        println!("模板路径: {:?}", template_path);
        println!("截图路径: {:?}", screenshot_path);
        println!("==> 测试无按钮场景，期望：匹配失败\n");
        
        // 加载图片（先加载为 RGBA）
        let template_rgba = image::open(&template_path)
            .expect("无法加载模板图片");
        let screenshot_rgba = image::open(&screenshot_path)
            .expect("无法加载截图");
        
        println!("模板原始格式: {:?}", template_rgba.color());
        println!("截图原始格式: {:?}", screenshot_rgba.color());
        
        // 转换为灰度
        let template_img = template_rgba.to_luma8();
        let screenshot_img = screenshot_rgba.to_luma8();
        
        println!("模板尺寸: {}x{}", template_img.width(), template_img.height());
        println!("截图尺寸: {}x{}", screenshot_img.width(), screenshot_img.height());
        
        // 输出模板的像素样本
        print!("模板左上角 5x5 像素: ");
        for y in 0..5.min(template_img.height()) {
            print!("\n  ");
            for x in 0..5.min(template_img.width()) {
                print!("{:3} ", template_img.get_pixel(x, y).0[0]);
            }
        }
        println!();
        
        // 输出截图的左上角像素样本
        print!("截图左上角 5x5 像素: ");
        for y in 0..5.min(screenshot_img.height()) {
            print!("\n  ");
            for x in 0..5.min(screenshot_img.width()) {
                print!("{:3} ", screenshot_img.get_pixel(x, y).0[0]);
            }
        }
        println!("\n");
        
        // 计算模板的统计信息
        let template_pixels: Vec<f32> = template_img.pixels()
            .map(|p| p.0[0] as f32)
            .collect();
        let t_mean = template_pixels.iter().sum::<f32>() / template_pixels.len() as f32;
        let t_std = (template_pixels.iter()
            .map(|v| (v - t_mean).powi(2))
            .sum::<f32>() / template_pixels.len() as f32)
            .sqrt();
        println!("模板统计: 均值={:.2}, 标准差={:.2}, 最小值={}, 最大值={}", 
            t_mean, t_std,
            template_pixels.iter().cloned().fold(f32::INFINITY, f32::min) as u8,
            template_pixels.iter().cloned().fold(f32::NEG_INFINITY, f32::max) as u8);
        
        // 测试不同阈值
        for threshold in [0.6, 0.7, 0.8, 0.85, 0.9, 0.95] {
            let (result, score) = template_match(&screenshot_img, &template_img, threshold);
            println!("阈值 {:.2}: 相似度 {:.4}, 匹配结果: {:?}", threshold, score, result);
        }
        
        // 使用默认阈值 0.8 进行断言
        let (result, score) = template_match(&screenshot_img, &template_img, 0.8);
        println!("\n最终测试 (阈值 0.8): 相似度 {:.4}, 位置 {:?}", score, result);
        
        // 测试无按钮场景，期望结果是 None（不匹配）
        assert!(result.is_none(), "无按钮场景应该返回 None，但得到: {:?}", result);
        println!("✓ 测试通过：无按钮场景正确识别为无匹配");
    }
    
    #[test]
    fn test_real_xupan_image_with_button() {
        use std::path::PathBuf;
        
        // 构建图片路径
        let mut base_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        base_dir.pop();
        
        let template_path = base_dir.join("res/pics/xupan_default_1.png");
        let screenshot_path = base_dir.join("res/pics/2026-02-23_014052_250.png");
        
        println!("模板路径: {:?}", template_path);
        println!("截图路径: {:?}", screenshot_path);
        println!("==> 测试有按钮场景，期望：匹配成功\n");
        
        // 加载图片
        let template_rgba = image::open(&template_path).expect("无法加载模板图片");
        let screenshot_rgba = image::open(&screenshot_path).expect("无法加载截图");
        
        let template_img = template_rgba.to_luma8();
        let screenshot_img = screenshot_rgba.to_luma8();
        
        println!("模板尺寸: {}x{}", template_img.width(), template_img.height());
        println!("截图尺寸: {}x{}", screenshot_img.width(), screenshot_img.height());
        
        // 使用默认阈值 0.8 进行测试
        let (result, score) = template_match(&screenshot_img, &template_img, 0.8);
        println!("\n最终测试 (阈值 0.8): 相似度 {:.4}, 位置 {:?}", score, result);
        
        // 测试有按钮场景，期望找到匹配位置
        assert!(result.is_some(), "有按钮场景应该找到匹配位置");
        if let Some((x, y)) = result {
            println!("✓ 测试通过：有按钮场景成功找到位置 ({}, {})", x, y);
        }
    }
    
    #[test]
    fn test_visualize_matches() {
        use std::path::PathBuf;
        use image::Rgba;
        
        // 构建图片路径
        let mut base_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        base_dir.pop();
        
        let template_path = base_dir.join("res/pics/xupan_default_1.png");
        let screenshots = vec![
            ("有按钮", "2026-02-23_014052_250.png"),
            ("无按钮", "2026-02-23_022959_123.png"),
        ];
        
        // 加载模板
        let template_rgba = image::open(&template_path).expect("无法加载模板");
        let template_gray = template_rgba.to_luma8();
        
        println!("\n========== 开始可视化测试 ==========");
        println!("模板: {:?}", template_path);
        println!("模板尺寸: {}x{}\n", template_gray.width(), template_gray.height());
        
        // 计算模板统计信息
        let template_pixels: Vec<f32> = template_gray.pixels().map(|p| p.0[0] as f32).collect();
        let t_mean = template_pixels.iter().sum::<f32>() / template_pixels.len() as f32;
        let t_variance = template_pixels.iter().map(|v| (v - t_mean).powi(2)).sum::<f32>() / template_pixels.len() as f32;
        let t_std = t_variance.sqrt();
        
        println!("模板统计: 均值={:.2}, 标准差={:.2}, 方差={:.2}\n", t_mean, t_std, t_variance);
        
        for (desc, filename) in screenshots {
            let screenshot_path = base_dir.join(format!("res/pics/{}", filename));
            println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
            println!("测试场景: {}", desc);
            println!("截图: {:?}", screenshot_path);
            
            // 加载截图
            let screenshot_rgba = image::open(&screenshot_path).expect("无法加载截图");
            let screenshot_gray = screenshot_rgba.to_luma8();
            
            // 执行匹配
            let threshold = 0.8;
            let (match_result, ncc_score) = template_match(&screenshot_gray, &template_gray, threshold);
            
            println!("\n匹配结果:");
            println!("  NCC 相似度: {:.4}", ncc_score);
            println!("  匹配位置: {:?}", match_result);
            
            // 创建输出图像（RGB，用于绘制）
            let mut output = screenshot_rgba.to_rgba8();
            
            if let Some((cx, cy)) = match_result {
                let tw = template_gray.width();
                let th = template_gray.height();
                
                // 计算左上角坐标
                let left = cx.saturating_sub(tw / 2);
                let top = cy.saturating_sub(th / 2);
                
                println!("  匹配区域: 左上角({}, {}), 尺寸: {}x{}", left, top, tw, th);
                
                // 提取匹配区域进行多算法验证
                if left + tw <= screenshot_gray.width() && top + th <= screenshot_gray.height() {
                    let matched_region = image::imageops::crop_imm(
                        &screenshot_gray,
                        left,
                        top,
                        tw,
                        th
                    ).to_image();
                    
                    println!("\n  多算法验证匹配区域:");
                    
                    // 1. SSD (Sum of Squared Differences)
                    let mut ssd = 0.0f32;
                    let mut max_diff = 0u8;
                    for y in 0..th {
                        for x in 0..tw {
                            let t_val = template_gray.get_pixel(x, y).0[0];
                            let m_val = matched_region.get_pixel(x, y).0[0];
                            let diff = (t_val as i32 - m_val as i32).abs() as u8;
                            max_diff = max_diff.max(diff);
                            ssd += (diff as i32 * diff as i32) as f32;
                        }
                    }
                    let avg_pixel_error = (ssd / (tw * th) as f32).sqrt();
                    println!("    [SSD] 总和={:.0}, 平均像素误差={:.2}, 最大单像素差={}", ssd, avg_pixel_error, max_diff);
                    
                    // 2. MAE (Mean Absolute Error)
                    let mut mae = 0.0f32;
                    for y in 0..th {
                        for x in 0..tw {
                            let t_val = template_gray.get_pixel(x, y).0[0] as f32;
                            let m_val = matched_region.get_pixel(x, y).0[0] as f32;
                            mae += (t_val - m_val).abs();
                        }
                    }
                    mae /= (tw * th) as f32;
                    println!("    [MAE] 平均绝对误差={:.2}", mae);
                    
                    // 3. 统计信息对比
                    let matched_pixels: Vec<f32> = matched_region.pixels().map(|p| p.0[0] as f32).collect();
                    let m_mean = matched_pixels.iter().sum::<f32>() / matched_pixels.len() as f32;
                    let m_variance = matched_pixels.iter().map(|v| (v - m_mean).powi(2)).sum::<f32>() / matched_pixels.len() as f32;
                    let m_std = m_variance.sqrt();
                    
                    let mean_diff = (t_mean - m_mean).abs();
                    let std_diff = (t_std - m_std).abs();
                    let variance_diff = (t_variance - m_variance).abs();
                    
                    println!("    [统计] 匹配区域: 均值={:.2}, 标准差={:.2}, 方差={:.2}", m_mean, m_std, m_variance);
                    println!("    [统计] 差异: 均值差={:.2}, 标准差差={:.2}, 方差差={:.2}", mean_diff, std_diff, variance_diff);
                    
                    // 4. 像素直方图相似度（卡方距离）
                    let mut t_hist = vec![0u32; 256];
                    let mut m_hist = vec![0u32; 256];
                    for p in template_pixels.iter() {
                        t_hist[*p as usize] += 1;
                    }
                    for p in matched_pixels.iter() {
                        m_hist[*p as usize] += 1;
                    }
                    
                    let mut chi_square = 0.0f32;
                    for i in 0..256 {
                        if t_hist[i] + m_hist[i] > 0 {
                            let diff = t_hist[i] as f32 - m_hist[i] as f32;
                            let sum = (t_hist[i] + m_hist[i]) as f32;
                            chi_square += (diff * diff) / sum;
                        }
                    }
                    println!("    [直方图] 卡方距离={:.2}", chi_square);
                    
                    // 5. 结构相似性（简化版SSIM的亮度和对比度分量）
                    let c1 = (0.01f32 * 255.0f32).powi(2);
                    let c2 = (0.03f32 * 255.0f32).powi(2);
                    
                    let luminance = (2.0 * t_mean * m_mean + c1) / (t_mean * t_mean + m_mean * m_mean + c1);
                    let contrast = (2.0 * t_std * m_std + c2) / (t_variance + m_variance + c2);
                    
                    println!("    [SSIM分量] 亮度={:.4}, 对比度={:.4}", luminance, contrast);
                    
                    // 综合判断建议
                    println!("\n  综合分析:");
                    let is_good = avg_pixel_error < 5.0 && mean_diff < 10.0 && std_diff < 10.0;
                    if is_good {
                        println!("    ✓ 各项指标优秀，匹配可信度高");
                    } else {
                        println!("    ⚠ 存在较大差异，可能是误匹配");
                        println!("      建议阈值: 平均像素误差 < 5.0, 均值差 < 10.0, 标准差差 < 10.0");
                    }
                }
                
                // 将模板贴到匹配位置（覆盖）
                let template_rgba8 = template_rgba.to_rgba8();
                for y in 0..th {
                    for x in 0..tw {
                        let src_x = left + x;
                        let src_y = top + y;
                        
                        if src_x < output.width() && src_y < output.height() {
                            let template_pixel = template_rgba8.get_pixel(x, y);
                            output.put_pixel(src_x, src_y, *template_pixel);
                        }
                    }
                }
                
                // 绘制红色边框
                let border_color = Rgba([255, 0, 0, 255]);
                for x in left..left + tw {
                    if x < output.width() {
                        if top < output.height() {
                            output.put_pixel(x, top, border_color);
                        }
                        if top + th - 1 < output.height() {
                            output.put_pixel(x, top + th - 1, border_color);
                        }
                    }
                }
                for y in top..top + th {
                    if y < output.height() {
                        if left < output.width() {
                            output.put_pixel(left, y, border_color);
                        }
                        if left + tw - 1 < output.width() {
                            output.put_pixel(left + tw - 1, y, border_color);
                        }
                    }
                }
            }
            
            // 保存结果图片
            let output_filename = format!("match_result_{}.png", filename.replace(".png", ""));
            let output_path = base_dir.join(format!("res/pics/{}", output_filename));
            output.save(&output_path).expect("保存图片失败");
            
            println!("\n  ✓ 结果已保存: {:?}\n", output_path);
        }
        
        println!("========== 可视化测试完成 ==========");
    }
}
