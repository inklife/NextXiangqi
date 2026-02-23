# NextXiangqi

## 简介

NextXiangqi 是一款中国象棋辅助软件，支持连线对弈、引擎分析、棋盘识别等功能。采用 Tauri 框架开发，后端使用 Rust 实现高性能核心逻辑，前端基于 Vue 3 构建现代化界面。

## 核心功能

### 连线功能（重要）

1. **打开目标窗口**：启动需要连线的象棋应用程序并置于前台
2. **启动连线**：打开 NextXiangqi，点击刷新按钮更新窗口列表
3. **选择连接**：从下拉菜单中选择目标窗口，点击连接图标建立连线

### 其他功能

- **引擎分析**：集成 Pikafish 引擎，提供实时局面评估和最佳着法建议
- **棋盘识别**：基于 YOLO 模型自动识别棋盘局面
- **开局库**：支持库查询和走法推荐
- **自动续盘**：支持自动开启下一局
- **多语言**：界面支持多语言显示（Automatic detection system language）
- **深色模式**：自动匹配系统深色配置

## 致谢

本项目参考和借鉴了以下优秀项目：

- [public-Xiangqi](https://github.com/sojourners/public-Xiangqi)
- [VinXiangQi](https://github.com/Vincentzyx/VinXiangQi)
- [Pikafish](https://github.com/official-pikafish/Pikafish)
