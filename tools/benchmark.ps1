# YOLO 推理性能基准测试脚本
# 对比 CPU 多线程 vs DirectML GPU 性能

param(
    [Parameter(Position=0)]
    [string]$TestImage = "",
    
    [Parameter(Position=1)]
    [string]$ModelPath = "res\models\小模型.onnx"
)

Write-Host "==========================================" -ForegroundColor Cyan
Write-Host "  🚀 YOLO 推理性能基准测试" -ForegroundColor Cyan
Write-Host "==========================================" -ForegroundColor Cyan
Write-Host ""

# 自动查找测试图片
if ($TestImage -eq "") {
    $candidates = @(
        "test.png",
        "board_test.png",
        "res\startpos_output.txt"
    )
    
    foreach ($candidate in $candidates) {
        if (Test-Path $candidate) {
            $TestImage = $candidate
            Write-Host "✓ 自动找到测试图片: $TestImage" -ForegroundColor Green
            break
        }
    }
}

if ($TestImage -eq "" -or !(Test-Path $TestImage)) {
    Write-Host "❌ 错误: 请提供有效的测试图片路径" -ForegroundColor Red
    Write-Host ""
    Write-Host "用法:" -ForegroundColor Yellow
    Write-Host "  .\benchmark.ps1 <图片路径> [模型路径]"
    Write-Host ""
    Write-Host "示例:" -ForegroundColor Yellow
    Write-Host "  .\benchmark.ps1 test.png"
    Write-Host "  .\benchmark.ps1 D:\board.png res\models\小模型.onnx"
    Write-Host "  .\benchmark.ps1 D:\board.png res\models\中模型.onnx"
    Write-Host "  .\benchmark.ps1 D:\board.png res\models\yolov11.onnx"
    exit 1
}

if (!(Test-Path $ModelPath)) {
    Write-Host "❌ 模型文件不存在: $ModelPath" -ForegroundColor Red
    Write-Host ""
    Write-Host "可用模型:" -ForegroundColor Yellow
    Get-ChildItem "res\models\*.onnx" -ErrorAction SilentlyContinue | ForEach-Object {
        Write-Host "  - $($_.FullName)" -ForegroundColor Gray
    }
    exit 1
}

Write-Host "📁 测试图片: $TestImage" -ForegroundColor White
Write-Host "🤖 ONNX模型: $ModelPath" -ForegroundColor White
Write-Host ""
Write-Host "💡 提示: DirectML (GPU) 将通过环境变量自动启用" -ForegroundColor Gray
Write-Host ""
Write-Host "⏳ 开始编译并运行基准测试..." -ForegroundColor Yellow
Write-Host ""

Push-Location src-tauri

try {
    # 使用 release 模式编译和运行以获得准确的性能数据
    $testImagePath = Join-Path ".." (Resolve-Path $TestImage -Relative)
    $modelPathFull = Join-Path ".." (Resolve-Path $ModelPath -Relative)
    
    cargo run --release --bin benchmark -- $testImagePath $modelPathFull
    
    if ($LASTEXITCODE -ne 0) {
        Write-Host ""
        Write-Host "❌ 基准测试失败" -ForegroundColor Red
        Pop-Location
        exit $LASTEXITCODE
    }
} finally {
    Pop-Location
}

Write-Host ""
Write-Host "==========================================" -ForegroundColor Cyan
Write-Host "  ✅ 测试完成" -ForegroundColor Cyan
Write-Host "==========================================" -ForegroundColor Cyan
