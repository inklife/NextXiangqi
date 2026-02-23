@echo off
setlocal

set "SCRIPT_DIR=%~dp0"
for %%I in ("%SCRIPT_DIR%..") do set "ROOT_DIR=%%~fI"
set "MANIFEST=%ROOT_DIR%\src-tauri\Cargo.toml"

if not exist "%MANIFEST%" (
  echo 错误: 未找到 Cargo manifest: "%MANIFEST%"
  exit /b 1
)

if "%~1"=="" (
  echo 用法: tools\yolo_probe.bat ^<png路径^> [onnx路径]
  echo 示例: tools\yolo_probe.bat C:\temp\board.png
  echo 示例: tools\yolo_probe.bat C:\temp\board.png C:\Users\Qv\Desktop\NextXiangqi\res\models\yolov11.onnx
  exit /b 1
)

set "PNG_PATH=%~1"
set "MODEL_PATH=%~2"
set "DEFAULT_MODEL=%ROOT_DIR%\res\models\yolov11.onnx"

if "%MODEL_PATH%"=="" (
  if exist "%DEFAULT_MODEL%" (
    cargo run --manifest-path "%MANIFEST%" --bin yolo_probe -- "%PNG_PATH%" "%DEFAULT_MODEL%"
  ) else (
    cargo run --manifest-path "%MANIFEST%" --bin yolo_probe -- "%PNG_PATH%"
  )
) else (
  cargo run --manifest-path "%MANIFEST%" --bin yolo_probe -- "%PNG_PATH%" "%MODEL_PATH%"
)

endlocal
