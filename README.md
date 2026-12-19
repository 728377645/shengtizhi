# 身体志 · 桌面版（Tauri 外壳）

在原生窗口里运行原来的 `身体志.html`，数据落在本机文件，AI 请求由 Rust 侧转发（Key 不进前端页面）。

## 运行

需要 Rust（MSVC）、WebView2、VS Build Tools 的 C++ 工具链。

```bash
npm install
npm run dev
```

打包：

```bash
npm run build
```

产物在 `src-tauri/target/release/bundle/`。

## 数据

页面仍用 localStorage 即时读写；Rust 侧提供镜像文件与备份：

- `read_data` / `write_data`：`%APPDATA%\com.miaomiao.shengtizhi\data.json`
- `backup_data`：生成 `data-backup-<时间戳>.json`
- `ai_chat`：服务端转发 `/chat/completions`，支持流式与非流式

## 前端接入

页面检测到 Tauri 时自动：

1. 启动时从 `data.json` 恢复，写回时同步
2. AI 分析走 `ai_chat`，不再由页面直连接口
3. 设置里多一个「备份到本地」按钮

浏览器直接打开 `index.html` 时走原逻辑，行为不变。
