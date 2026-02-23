import { defineConfig, type Plugin } from "vite";
import vue from "@vitejs/plugin-vue";
import fs from "node:fs";
import path from "node:path";

const host = process.env.TAURI_DEV_HOST;

/**
 * 构建后从 dist/ 删除大资源目录（models、engines）。
 * 这些文件只被 Rust 后端通过文件系统访问，不需要内嵌进 exe。
 * Tauri 会通过 bundle.resources 把它们以独立文件的方式部署到 exe 同级目录。
 */
function excludeBackendAssets(): Plugin {
  return {
    name: "exclude-backend-assets",
    closeBundle() {
      const distDir = path.resolve(__dirname, "dist");
      // const excludeDirs = ["models", "engines", "openbooks", "pics", "sounds"];
      // 大资源已经移动到 res/，先不排除了，后续如果有了再加回来
      const excludeDirs = [];
      for (const dir of excludeDirs) {
        const target = path.join(distDir, dir);
        if (fs.existsSync(target)) {
          fs.rmSync(target, { recursive: true, force: true });
          console.log(`[exclude-backend-assets] 已从 dist 移除: ${dir}/`);
        }
      }
    },
  };
}

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [vue(), excludeBackendAssets()],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
