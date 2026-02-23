@echo off
REM YOLO 推理性能基准测试脚本
REM 对比 CPU 多线程 vs DirectML GPU 性能

echo ==========================================
echo   YOLO 推理性能基准测试
echo ==========================================
echo.

REM 默认使用第一个找到的测试图片
set TEST_IMAGE=
if exist "res\startpos_output.txt" (
    set TEST_IMAGE=res\startpos_output.txt
)
if exist "test.png" (
    set TEST_IMAGE=test.png
)

REM 默认模型路径
set MODEL_PATH=res\models\小模型.onnx

REM 如果用户提供了参数，使用用户参数
if not "%~1"=="" (
    set TEST_IMAGE=%~1
)
if not "%~2"=="" (
    set MODEL_PATH=%~2
)

if "%TEST_IMAGE%"=="" (
    echo [错误] 请提供测试图片路径
    echo.
    echo 用法:
    echo   benchmark.bat ^<图片路径^> [模型路径]
    echo.
    echo 示例:
    echo   benchmark.bat test.png
    echo   benchmark.bat D:\board.png res\models\小模型.onnx
    echo   benchmark.bat D:\board.png res\models\中模型.onnx
    echo   benchmark.bat D:\board.png res\models\yolov11.onnx
    pause
    exit /b 1
)

echo 测试图片: %TEST_IMAGE%
echo ONNX模型: %MODEL_PATH%
echo.
echo 开始编译并运行基准测试...
echo.

cd src-tauri
cargo run --release --bin benchmark -- ..\%TEST_IMAGE% ..\%MODEL_PATH%

cd ..
echo.
echo ==========================================
echo   测试完成
echo ==========================================
pause
