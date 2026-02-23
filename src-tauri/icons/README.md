# NextXiangqi 图标说明

## 图标设计

本项目的图标采用中国象棋"将"字作为主题设计，体现了象棋连线程序的核心功能。

### 设计元素

- **外圈**: 木质棋盘风格的棕色背景
- **棋子**: 浅色圆形棋子造型
- **中心文字**: 深红色"将"字，象征中国象棋的核心棋子
- **边框**: 深棕色边框，增加视觉层次

## 图标文件

项目包含以下图标文件（位于 `src-tauri/icons/` 目录）：

### Windows 图标
- `icon.ico` - Windows 应用程序图标（多尺寸ICO文件）
- `icon.png` - 512x512 主图标
- `32x32.png` - 小图标
- `128x128.png` - 中等图标
- `128x128@2x.png` - 高分辨率图标 (256x256)

### Windows Store 图标
- `Square30x30Logo.png` 至 `Square310x310Logo.png` - 各种尺寸的Windows Store标志
- `StoreLogo.png` - 商店Logo

### macOS 图标
- `icon.icns` - macOS 应用程序图标（需要在macOS上生成）

### SVG 源文件
- `icon.svg` - 矢量图标源文件

## 生成图标

使用以下命令重新生成所有图标：

```bash
python tools/convert_icon.py
```

该脚本会：
1. 使用 Pillow 绘制图标
2. 生成所有需要的尺寸
3. 创建 ICO 文件（Windows）
4. 提示如何生成 ICNS 文件（macOS）

## 自定义图标

要修改图标设计，编辑 `tools/convert_icon.py` 中的 `draw_icon()` 函数：

- 修改颜色方案
- 更改文字内容
- 调整布局和样式

然后重新运行脚本生成新图标。

## Tauri 配置

图标在 `src-tauri/tauri.conf.json` 中配置：

```json
"bundle": {
  "icon": [
    "icons/32x32.png",
    "icons/128x128.png",
    "icons/128x128@2x.png",
    "icons/icon.icns",
    "icons/icon.ico"
  ]
}
```

构建应用程序时，Tauri 会自动将图标嵌入到可执行文件中。

## 测试图标

构建应用程序后，可以在以下位置看到图标：

1. **开发模式**: 运行 `npm run tauri dev` 时的窗口标题栏
2. **构建后**: `src-tauri/target/release/nextxiangqi.exe` 文件图标
3. **安装后**: Windows 任务栏和开始菜单中的应用程序图标

## 技术说明

### 依赖
- Python 3.x
- Pillow (PIL) - 图像处理库

### 字体要求
脚本会自动尝试使用系统中文字体：
- 黑体 (simhei.ttf)
- 微软雅黑 (msyh.ttc)
- 宋体 (simsun.ttc)

如果没有找到中文字体，会使用替代图案。

### 生成 macOS 图标 (icon.icns)

在 macOS 上：
```bash
# 创建临时目录
mkdir icon.iconset
sips -z 16 16     icon.png --out icon.iconset/icon_16x16.png
sips -z 32 32     icon.png --out icon.iconset/icon_16x16@2x.png
sips -z 32 32     icon.png --out icon.iconset/icon_32x32.png
sips -z 64 64     icon.png --out icon.iconset/icon_32x32@2x.png
sips -z 128 128   icon.png --out icon.iconset/icon_128x128.png
sips -z 256 256   icon.png --out icon.iconset/icon_128x128@2x.png
sips -z 256 256   icon.png --out icon.iconset/icon_256x256.png
sips -z 512 512   icon.png --out icon.iconset/icon_256x256@2x.png
sips -z 512 512   icon.png --out icon.iconset/icon_512x512.png
sips -z 1024 1024 icon.png --out icon.iconset/icon_512x512@2x.png
iconutil -c icns icon.iconset
```

或使用在线工具：https://cloudconvert.com/png-to-icns

## 更新日志

- 2026-02-22: 创建象棋主题图标，生成所有必需的格式
