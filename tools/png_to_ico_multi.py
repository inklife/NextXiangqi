#!/usr/bin/env python3
"""
生成包含多个尺寸的 ICO 文件
使用手动方法确保所有尺寸都被正确包含
"""
from pathlib import Path
from PIL import Image
import struct
import io

PROJECT_DIR = Path(__file__).parent.parent
ICONS_DIR = PROJECT_DIR / "src-tauri" / "icons"
SOURCE_PNG = ICONS_DIR / "icon.png"
OUTPUT_ICO = ICONS_DIR / "icon.ico"

def create_multi_size_ico(source_path, output_path, sizes):
    """
    手动创建包含多个尺寸的 ICO 文件
    """
    # 读取源图像
    source_img = Image.open(source_path)
    if source_img.mode != 'RGBA':
        source_img = source_img.convert('RGBA')
    
    # 准备所有尺寸的图像数据
    images_data = []
    
    for size in sizes:
        print(f"  准备 {size}x{size}...")
        # 缩放图像
        img = source_img.resize((size, size), Image.Resampling.LANCZOS)
        
        # 转换为 PNG 数据
        png_buffer = io.BytesIO()
        img.save(png_buffer, format='PNG')
        png_data = png_buffer.getvalue()
        
        images_data.append({
            'size': size,
            'data': png_data,
            'width': size,
            'height': size
        })
    
    # 构建 ICO 文件
    # ICO 文件格式：
    # ICONDIR 头部 (6 bytes)
    # ICONDIRENTRY 数组 (每个 16 bytes)
    # 图像数据
    
    with open(output_path, 'wb') as f:
        # 写入 ICONDIR
        f.write(struct.pack('<HHH', 0, 1, len(images_data)))  # Reserved, Type(1=ICO), Count
        
        # 计算图像数据开始位置
        offset = 6 + len(images_data) * 16
        
        # 写入所有 ICONDIRENTRY
        for img_data in images_data:
            size = img_data['size']
            data_len = len(img_data['data'])
            
            # Width (0 表示 256)
            width = size if size < 256 else 0
            # Height (0 表示 256)
            height = size if size < 256 else 0
            
            f.write(struct.pack('<BBBB', width, height, 0, 0))  # Width, Height, ColorCount, Reserved
            f.write(struct.pack('<HH', 1, 32))  # Planes, BitCount
            f.write(struct.pack('<I', data_len))  # Size
            f.write(struct.pack('<I', offset))  # Offset
            
            offset += data_len
        
        # 写入所有图像数据
        for img_data in images_data:
            f.write(img_data['data'])
    
    return len(images_data)

def main():
    print("=" * 60)
    print("多尺寸 ICO 生成工具")
    print("=" * 60)
    
    if not SOURCE_PNG.exists():
        print(f"\n错误: 找不到源文件 {SOURCE_PNG}")
        return 1
    
    print(f"\n源文件: {SOURCE_PNG}")
    
    # 定义需要的尺寸 - 涵盖 Windows 所有使用场景
    sizes = [32, 48, 64, 128, 256]
    print(f"\n生成包含 {len(sizes)} 个尺寸的 ICO 文件...")
    print(f"尺寸: {', '.join(str(s) + 'x' + str(s) for s in sizes)}")
    
    count = create_multi_size_ico(SOURCE_PNG, OUTPUT_ICO, sizes)
    
    # 显示结果
    if OUTPUT_ICO.exists():
        size_kb = OUTPUT_ICO.stat().st_size / 1024
        print(f"\n✓ 成功生成: {OUTPUT_ICO}")
        print(f"  文件大小: {size_kb:.1f} KB")
        print(f"  包含 {count} 个独立尺寸")
        print(f"\n这样可以确保:")
        print(f"  - 任务栏 (32x32/48x48) 清晰")
        print(f"  - 文件浏览器 (各种尺寸) 清晰")
        print(f"  - Alt+Tab (48x48) 清晰")
    
    print("\n" + "=" * 60)
    print("完成! 请重新编译程序以应用新图标")
    print("=" * 60)

if __name__ == "__main__":
    main()
