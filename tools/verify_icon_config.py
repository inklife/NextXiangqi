#!/usr/bin/env python3
"""
验证图标配置脚本
检查所有必需的图标文件是否存在且配置正确
"""
import json
from pathlib import Path

PROJECT_DIR = Path(__file__).parent.parent
ICONS_DIR = PROJECT_DIR / "src-tauri" / "icons"
TAURI_CONFIG = PROJECT_DIR / "src-tauri" / "tauri.conf.json"

# 必需的图标文件
REQUIRED_ICONS = [
    "icon.ico",
    "icon.png",
    "32x32.png",
    "128x128.png",
    "128x128@2x.png",
]

OPTIONAL_ICONS = [
    "icon.icns",  # macOS
    "icon.svg",   # 源文件
]

def check_icon_files():
    """检查图标文件是否存在"""
    print("=" * 60)
    print("检查图标文件")
    print("=" * 60)
    
    all_ok = True
    
    print("\n必需文件:")
    for icon in REQUIRED_ICONS:
        path = ICONS_DIR / icon
        if path.exists():
            size_kb = path.stat().st_size / 1024
            print(f"  ✓ {icon} ({size_kb:.1f} KB)")
        else:
            print(f"  ✗ {icon} - 缺失!")
            all_ok = False
    
    print("\n可选文件:")
    for icon in OPTIONAL_ICONS:
        path = ICONS_DIR / icon
        if path.exists():
            size_kb = path.stat().st_size / 1024
            print(f"  ✓ {icon} ({size_kb:.1f} KB)")
        else:
            print(f"  - {icon} - 未找到")
    
    return all_ok

def check_tauri_config():
    """检查Tauri配置"""
    print("\n" + "=" * 60)
    print("检查Tauri配置")
    print("=" * 60)
    
    try:
        with open(TAURI_CONFIG, 'r', encoding='utf-8') as f:
            config = json.load(f)
        
        if 'bundle' in config and 'icon' in config['bundle']:
            icons = config['bundle']['icon']
            print(f"\n配置的图标: {len(icons)} 个")
            for icon in icons:
                print(f"  - {icon}")
                # 检查文件是否存在
                icon_path = PROJECT_DIR / "src-tauri" / icon
                if not icon_path.exists():
                    print(f"    ⚠ 警告: 文件不存在!")
            return True
        else:
            print("\n✗ 未找到图标配置!")
            return False
            
    except Exception as e:
        print(f"\n✗ 读取配置文件失败: {e}")
        return False

def check_build_script():
    """检查构建脚本"""
    print("\n" + "=" * 60)
    print("检查构建脚本")
    print("=" * 60)
    
    build_rs = PROJECT_DIR / "src-tauri" / "build.rs"
    manifest = PROJECT_DIR / "src-tauri" / "nextxiangqi.manifest"
    
    if build_rs.exists():
        print(f"\n✓ build.rs 存在")
    else:
        print(f"\n✗ build.rs 不存在!")
        return False
    
    if manifest.exists():
        print(f"✓ nextxiangqi.manifest 存在")
    else:
        print(f"✗ nextxiangqi.manifest 不存在!")
        return False
    
    return True

def main():
    print("\n" + "=" * 60)
    print("NextXiangqi 图标配置验证")
    print("=" * 60)
    print()
    
    icons_ok = check_icon_files()
    config_ok = check_tauri_config()
    build_ok = check_build_script()
    
    print("\n" + "=" * 60)
    print("验证结果")
    print("=" * 60)
    
    if icons_ok and config_ok and build_ok:
        print("\n✓ 所有检查通过!")
        print("\n下一步:")
        print("  1. 运行 'npm run tauri dev' 查看开发模式图标")
        print("  2. 运行 'npm run tauri build' 构建应用程序")
        print("  3. 检查生成的 .exe 文件图标")
        return 0
    else:
        print("\n✗ 发现问题，请修复后重试")
        if not icons_ok:
            print("  - 图标文件缺失，运行: python tools/convert_icon.py")
        if not config_ok:
            print("  - Tauri配置有问题，检查 tauri.conf.json")
        if not build_ok:
            print("  - 构建脚本有问题，检查 build.rs")
        return 1

if __name__ == "__main__":
    exit(main())
