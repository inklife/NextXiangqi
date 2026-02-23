// 分析去遮罩策略的等效阈值
// 验证 x=0.75 经过去遮罩后相当于降低到什么阈值

#[test]
fn analyze_ssim_threshold_equivalence() {
    println!("\n========== SSIM 去遮罩等效阈值分析 ==========\n");
    
    let c2 = (0.03f32 * 255.0f32).powi(2);  // ≈ 58.5
    
    println!("假设遮罩模型: m_std = alpha * t_std, m_mean = alpha * t_mean + (1-alpha) * overlay_color\n");
    
    // 测试不同的 t_std 值（模板标准差）
    for t_std in [10.0, 20.0, 30.0, 40.0, 50.0] {
        let t_variance = t_std * t_std;
        
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("模板标准差 t_std = {:.1}", t_std);
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        
        // 从 x = 0.75 反推 alpha
        // x = (2 * alpha * t_std^2 + c2) / ((1 + alpha^2) * t_std^2 + c2)
        // 求解方程找到对应的 alpha
        
        let x = 0.75f32;
        let a = t_variance - x * t_variance;
        let b = -2.0 * t_variance;
        let c = t_variance + c2 - x * (t_variance + c2);
        
        // 求解二次方程: a*alpha^2 + b*alpha + c = 0
        let discriminant = b * b - 4.0 * a * c;
        
        if discriminant >= 0.0 && a.abs() > 1e-6 {
            let alpha1 = (-b + discriminant.sqrt()) / (2.0 * a);
            let alpha2 = (-b - discriminant.sqrt()) / (2.0 * a);
            
            // 选择合理的 alpha (0.1 ~ 1.0)
            let alpha = if alpha1 >= 0.1 && alpha1 <= 1.0 {
                alpha1
            } else if alpha2 >= 0.1 && alpha2 <= 1.0 {
                alpha2
            } else {
                println!("  ⚠ 无合理的 alpha 解（alpha1={:.3}, alpha2={:.3}）\n", alpha1, alpha2);
                continue;
            };
            
            println!("  当 SSIM = {:.2} 时:", x);
            println!("    推导出 alpha = {:.4}", alpha);
            
            // 计算遮罩后的 m_std
            let m_std = alpha * t_std;
            let m_variance = m_std * m_std;
            
            // 验证：计算回去的 x 应该等于 0.75
            let x_verify = (2.0 * t_std * m_std + c2) / (t_variance + m_variance + c2);
            println!("    验证: 用 alpha={:.4} 计算回 x={:.4} (应为 0.75)", alpha, x_verify);
            
            // 模拟去遮罩恢复（理想情况：r_std 恢复到 t_std）
            // 但实际会有误差，假设恢复到 t_std 的 95%-100%
            for recovery_rate in [0.95, 0.97, 0.99, 1.00] {
                let r_std = t_std * recovery_rate;
                let r_variance = r_std * r_std;
                
                // 计算恢复后的 SSIM
                let y = (2.0 * t_std * r_std + c2) / (t_variance + r_variance + c2);
                
                println!("    恢复率 {:.0}%: r_std={:.2}, restored_ssim={:.4}", 
                    recovery_rate * 100.0, r_std, y);
            }
            println!();
        } else {
            println!("  ⚠ 无法求解（判别式={:.2}, a={:.2}）\n", discriminant, a);
        }
    }
    
    println!("\n========== 反向分析：不同原始SSIM的等效阈值 ==========\n");
    
    let t_std = 30.0;  // 使用典型值
    let t_variance = t_std * t_std;
    
    println!("使用典型模板标准差: t_std = {:.1}\n", t_std);
    
    for original_ssim in [0.70, 0.72, 0.75, 0.78, 0.80, 0.82, 0.85] {
        // 从原始 SSIM 反推 alpha
        let x = original_ssim;
        let a = t_variance - x * t_variance;
        let b = -2.0 * t_variance;
        let c = t_variance + c2 - x * (t_variance + c2);
        
        let discriminant = b * b - 4.0 * a * c;
        
        if discriminant >= 0.0 && a.abs() > 1e-6 {
            let alpha1 = (-b + discriminant.sqrt()) / (2.0 * a);
            let alpha2 = (-b - discriminant.sqrt()) / (2.0 * a);
            
            let alpha = if alpha1 >= 0.1 && alpha1 <= 1.0 {
                alpha1
            } else if alpha2 >= 0.1 && alpha2 <= 1.0 {
                alpha2
            } else {
                continue;
            };
            
            // 计算理想恢复后的 SSIM（假设99%恢复）
            let r_std = t_std * 0.99;
            let r_variance = r_std * r_std;
            let restored_ssim = (2.0 * t_std * r_std + c2) / (t_variance + r_variance + c2);
            
            let passes = restored_ssim >= 0.98;
            let status = if passes { "✓ 通过" } else { "✗ 拒绝" };
            
            println!("  原始 SSIM {:.2} → alpha={:.3} → 恢复后={:.4}  {}", 
                original_ssim, alpha, restored_ssim, status);
        }
    }
    
    println!("\n========== 结论 ==========");
    println!("在理想遮罩模型下（99%恢复率）：");
    println!("  - 0.75 的 SSIM 阈值会被降低到约 0.99（恢复后要求）");
    println!("  - 但这等价于放宽了原始阈值约 0.24 (从 0.75 到 0.51 左右)");
    println!("  - 因为能产生 SSIM=0.75 的遮罩图像，其原始图像 SSIM ≈ 0.99+");
    println!("\n⚠️ 关键问题：如果不是真的遮罩，恢复操作会引入噪声，y < x 或仅略高");
    println!("   所以该方法的有效性取决于：遮罩模型假设 vs 实际误匹配模式");
}

#[test]
fn test_worst_case_false_positive() {
    println!("\n========== 最坏情况分析：非遮罩能否通过？ ==========\n");
    
    let c2 = (0.03f32 * 255.0f32).powi(2);
    let t_std = 30.0;
    let t_variance = t_std * t_std;
    
    // 场景1：完全不相关的图像（随机噪声）
    println!("场景1：完全不相关的图像");
    let m_std = 25.0;  // 标准差接近但不同
    let alpha_estimated = m_std / t_std;
    println!("  观察到: m_std={:.1}, 估计 alpha={:.3}", m_std, alpha_estimated);
    
    // "去遮罩"后，如果是纯噪声，标准差会增大
    let r_std_noise = m_std / alpha_estimated * 1.2;  // 噪声放大
    let r_variance_noise = r_std_noise * r_std_noise;
    let y_noise = (2.0 * t_std * r_std_noise + c2) / (t_variance + r_variance_noise + c2);
    println!("  去遮罩后: r_std={:.1}, SSIM={:.4}", r_std_noise, y_noise);
    println!("  判定: {}", if y_noise >= 0.98 { "✓ 误通过" } else { "✗ 正确拒绝" });
    
    println!();
    
    // 场景2：亮度相似但纹理不同
    println!("场景2：亮度相似但纹理不同（真实误匹配）");
    let m_std = 20.0;  // 纹理较弱
    let alpha_estimated = m_std / t_std;
    println!("  观察到: m_std={:.1}, 估计 alpha={:.3}", m_std, alpha_estimated);
    
    // 去遮罩会尝试恢复，但因为纹理结构不对，会产生伪影
    let r_std_wrong = m_std / alpha_estimated * 0.9;  // 结构不一致
    let r_variance_wrong = r_std_wrong * r_std_wrong;
    let y_wrong = (2.0 * t_std * r_std_wrong + c2) / (t_variance + r_variance_wrong + c2);
    println!("  去遮罩后: r_std={:.1}, SSIM={:.4}", r_std_wrong, y_wrong);
    println!("  判定: {}", if y_wrong >= 0.98 { "✓ 误通过" } else { "✗ 正确拒绝" });
    
    println!("\n总结: 去遮罩方法能否有效区分真遮罩和假匹配，取决于：");
    println!("  1. 遮罩模型的准确性（线性混合模型）");
    println!("  2. 恢复操作对真遮罩 vs 误匹配的不同影响");
    println!("  3. 高阈值要求（0.98）能否过滤掉噪声/伪影");
}
