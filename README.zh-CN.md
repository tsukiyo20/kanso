<div align="center">
  <img src="assets/icons/app/macos.png" width="128" height="128" alt="Kanso 图标" />
  <h1>Kanso · 簡素</h1>
  <p>安静的纯 Rust 小说与漫画阅读器 —— 基于 <a href="https://github.com/longbridge/nsh">NSH</a> 原生构建。</p>
  <p>
    <a href="https://github.com/tsukiyo20/kanso/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg" alt="License" /></a>
    <img src="https://img.shields.io/badge/rust-1.97%2B-orange.svg" alt="Rust 1.97+" />
    <img src="https://img.shields.io/badge/NSH-0.8-black.svg" alt="NSH 0.8" />
    <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android-lightgrey.svg" alt="Platforms" />
  </p>
  <p>
    <a href="README.md">English</a> · <strong>简体中文</strong>
  </p>
</div>

---

**Kanso（簡素）** 意为「去除多余装饰、回归本质」—— 只留下纸张、墨色与眼前正在阅读的书。项目采用 100% 安全 Rust（`unsafe_code = "forbid"`）编写，无内置 JS 运行时，以 Apple 风格的原生质感统一支持本地电子书、漫画以及开放协议在线书源。

[阅读指南与升级说明](docs/reading-guide.zh-CN.md) · 从《潮汐邮局》体验系列接读、故事档案、漫画对照、繁简转换与本机阅读统计。

**已有书库请先备份。** 本版首次打开时会将数据库升级到版本 10，旧版可能无法打开升级后的书库。

## 核心特性

- **Apple HIG & Liquid Glass 视觉语言**
  - 原生支持 **浅色 / 深色 / 跟随系统** 外观与纯正 Apple `systemBlue` 主强调色，阅读正文区保留温润护眼暖白纸面（`#FAF9F5`）。
  - 支持在 **封面书库**（大封面预览、阅读批注、响应式多行网格）与 **实体书架**（有限队列等轴测书脊书架、左右步进按钮、底部进度条与封面飞入详情弹窗）间一键切换。
  - 桌面端隐藏系统标题栏并与内容融为一体，窄窗自动折叠为图标侧栏；已按 **macOS / Windows / Linux / iOS / Android（Adaptive & Material You 单色）/ Web** 各平台规范配置自适应应用图标。
- **本地书库与多格式导入**
  - 后台导入 **TXT**（UTF-8 / UTF-16 / GB18030）、**EPUB 2/3** 与 **CBZ** 漫画压缩包。
  - 基于 **SQLite** 持久化书目、阅读进度与提取出的本地封面缓存；重复导入自动更新，不产生重复条目。
  - 支持即时搜索（`⌘F`）、多维筛选（全部、在读、已读完、本机、在线）、排序，以及书籍详情中的「标为已读 / 清除进度 / 移除书籍」操作。
- **分页小说阅读器 & 离线多线程漫画阅读器**
  - **小说**：精准字符偏移分页，窗口缩放或重新打开自动回到同一段正文；内置思源宋体 GB 2312 子集，提供 Apple Books 风格 `Aa` 排版浮层（字号、行距、纸面底色）、左对齐章节目录与沉浸专注模式。
  - **漫画**：后台线程解码 CBZ 书页并预取下一跨页，支持单页 / 左右翻页双页跨页 / 竖向条漫模式，支持缩放与拖拽平移。
- **中立开放协议在线书源（发现）**
  - 原生支持 **OPDS 1.2（Atom XML）** 与 **OPDS 2.0（JSON）**，兼容 OpenSearch 与 RFC 6570 搜索模板，支持一键下载 `.epub` / `.cbz` / `.txt` 到本地书库。
  - 默认内置 3 个经验证的免费公版/开放 OPDS 书源（**Project Gutenberg**、**Ebooks libres et gratuits**、**The Anarchist Library**），并可直接接入 **Komga、Kavita、Calibre-Web、Standard Ebooks 会员** 等自建或认证书库。
  - 支持开放的 **Kanso Source Protocol v1**（详见 [docs/source-protocol.md](docs/source-protocol.md)），支持 **无认证 / Basic Auth / Bearer Token / 自定义请求头** 本地凭据配置，以及 `HTTP 401/403` `login_url` 跳转系统浏览器完成人工登录与人机验证。
- **多语言界面**
  - 完整支持 **简体中文**、**繁體中文** 与 **English**，可在设置页实时切换而不影响书籍原文。

## 常用快捷键

| 场景 | 快捷键 | 功能 |
| :--- | :--- | :--- |
| **书库** | `⌘F` | 聚焦书库搜索 |
| **书库** | `V` / `⌘1` / `⌘2` | 切换「封面」与「书架」视图 |
| **书库** | `←` / `→` | 选中上一本 / 下一本书 |
| **书库** | `Return` / `⌘I` | 打开书籍 / 打开书籍详情 |
| **书库** | `⌘⇧D` | 打开开发者组件画廊 |
| **阅读器** | `←` / `→` / `Space` | 翻页 |
| **阅读器** | `⌘←` / `⌘→` | 上一章 / 下一章 |
| **漫画** | `+` / `−` | 放大 / 缩小页面 |

## 快速开始

### 环境要求

- **Rust** `1.97` 或更高版本（见 [rust-toolchain.toml](rust-toolchain.toml)）
- **[NSH](https://github.com/longbridge/nsh)** `0.8`（确保 `nsh` 在 `PATH` 中）

### 运行与开发

```bash
# 使用 NSH 启动当前桌面端开发宿主
nsh run

# 或直接使用 Cargo 启动（macOS / Windows / Linux）
cargo run

# 运行全套工程检查（格式化、工程规范、Clippy、全工作区单测与 nsh check）
./scripts/check.sh

# 仅运行 Rust 单元测试
cargo test --workspace
```

### 全平台打包

```bash
nsh package --target macos     # macOS .app（内嵌符合 Apple HIG 的 AppIcon.icns）
nsh package --target windows   # Windows .exe 与运行包
nsh package --target linux     # Linux AppImage / Flatpak / deb / rpm
nsh package --target ios       # iOS .ipa / .app
nsh package --target android   # Android APK / AAB（含 Adaptive Icon 分层）
```

如需更换主图标，替换 `assets/icon.png`（`1024×1024`）后在 macOS 上运行以下命令即可重新生成全平台派生图标：

```bash
swift scripts/generate-icons.swift
```

## 目录结构

```text
.
├── src/                      NSH 应用主壳、状态仓库、页面与组件
│   ├── lib.rs                根组件 `App`
│   ├── state.rs              私有信号状态仓库（只读方法 + 命名动作）
│   ├── preferences.rs        语言、外观、视图与阅读排版偏好持久化
│   ├── source.rs             OPDS 与 Kanso Source v1 网络传输层
│   ├── theme.rs              自适应主题色板与内嵌品牌资源
│   ├── screens/              书库、小说阅读器、漫画阅读器、设置、在线书源、组件画廊
│   ├── ui/                   Apple HIG 共享控件、表面材质、设计令牌与图标
│   └── widgets/              实体书架、封面装帧与封面飞入动效
├── crates/                   与 UI 解耦的纯 Rust 领域库（零 NSH 依赖）
│   ├── kanso-core/           核心领域模型：Book、Library、阅读进度与排序
│   ├── kanso-formats/        TXT、EPUB 2/3、CBZ 解析与图片解码
│   ├── kanso-sources/        OPDS 1.2/2.0、OpenSearch、认证与 Kanso Source v1 解析器
│   └── kanso-store/          SQLite 书库与封面/章节缓存
├── assets/                   内嵌宋体子集、SVG 线框图标与各平台应用图标
├── locales/app.yml           多语言词条（en / zh-CN / zh-Hant）
├── docs/                     架构说明、设计系统、工程规范、协议文档与路线图
├── scripts/                  工程检查脚本与全平台图标生成脚本
├── nsh.json                  NSH 应用清单（权限、窗口与分平台图标）
└── theme.json                Apple HIG 自适应颜色令牌
```

更多文档：

- [架构说明](docs/architecture.md)
- [在线书源开放协议（OPDS & Kanso v1）](docs/source-protocol.md)
- [设计系统规范](docs/design-system.md)
- [工程规范](docs/engineering-standards.md)
- [开发路线图](docs/roadmap.md)

## 合规声明

Kanso 仅作为中立的本地文件与开放协议（OPDS / Kanso Source v1）阅读客户端。本项目**不包含**任何针对特定站点的爬虫，亦不托管、索引、分发或背书任何第三方版权内容；用户需自行确保所连接的外部书目、服务或书源符合当地法律法规与服务条款。

## 开源协议

基于 **GPL-3.0-or-later** 开源，详见 [LICENSE](LICENSE)。

繁简转换使用 opencc-fmmseg 和 OpenCC 词典，详见[第三方许可](docs/licenses/opencc/THIRD_PARTY_NOTICES.md)。

Kanso 链接 [NSH](https://github.com/longbridge/nsh)（Apache-2.0，与 GPLv3 兼容），并内嵌思源宋体（Noto Serif SC）GB 2312 子集（详见 `assets/fonts/README.md`）。
