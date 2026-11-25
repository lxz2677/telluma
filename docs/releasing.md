# Telluma 发版指南（Agent & 人工标准操作手册）

本文档是 **Telluma 桌面端发版、自动更新与回滚的唯一标准操作手册（SOP）**。无论人工发版还是让 Agent 执行发版，均严格按本文档执行。

---

## 一、给 Agent 的执行红线

当用户要求「发版 / 发布新版本」时，Agent **必须**遵守以下规则：

1. **先确认再推送**：未获得用户明确同意前，**禁止**执行 `git push` 或推送 `v*` tag。推送 `v*` tag 会直接触发 CI 并在成功后原子覆盖生产环境的 `latest.json`，影响所有开启自动更新的客户端。
2. **禁止复用已发布版本号**：一旦某版本已上传到 R2 对外生效，即使发现严重 bug 也**严禁**删 tag 重打同版本号，必须递增 `PATCH` 版本号向前修复（或按第五节先回滚 `latest.json`）。
3. **禁止触碰密钥**：`TELLUMA_SIGNING_PRIVATE_KEY` 仅存于 GitHub Secrets 与用户本地安全备份，绝不写入仓库或日志；不要改动 [src/engine/updater.rs](../src/engine/updater.rs) 中的线上公钥 `DEFAULT_UPDATE_PUBLIC_KEY_B64`（除非用户明确要求轮换密钥）。
4. **必须过本地门禁**：打 tag 前必须保证工作区干净、位于 `main` 分支，且 `cargo check --all-targets` **0 警告**、`cargo test --lib` 全绿。
5. **版本与变更日志严格对齐**：`Cargo.toml` 的 `version`、Git Tag `vX.Y.Z` 与 `CHANGELOG.md` 顶部标题 `## [X.Y.Z]` 三者必须完全一致，否则 CI 会拦截或客户端读不到更新日志。

---

## 二、标准发版流程（每次约 1 分钟）

### 第 1 步：核对当前状态与收集变更

在 `telluma` 仓库根目录检查分支、工作区干净度，以及相对上一个版本的提交记录：

```bash
git status
git branch --show-current
git fetch origin --tags
git tag --sort=-v:refname | head -n 5
git log "$(git describe --tags --abbrev=0)"..HEAD --oneline
```

确认版本号递增方式（遵循 SemVer `MAJOR.MINOR.PATCH`）：
- **PATCH**（如 `0.1.0` → `0.1.1`）：缺陷修复、文案/样式微调、性能优化；
- **MINOR**（如 `0.1.1` → `0.2.0`）：向后兼容的新功能；
- **MAJOR**（如 `0.2.0` → `1.0.0`）：正式大版本或重大不兼容变更。

### 第 2 步：更新版本号与双语 Changelog

1. 修改 [Cargo.toml](../Cargo.toml) 顶部 `[package]` 的 `version`：
   ```toml
   version = "X.Y.Z"
   ```
2. 在 [CHANGELOG.md](../CHANGELOG.md) 顶部（紧接说明文字下方、旧版本之上）新增对应版本区块。**必须严格保持以下标题格式**，[examples/release_sign.rs](../examples/release_sign.rs) 会自动解析它生成 `latest.json` 的 `notes_zh` / `notes_en`：
   ```markdown
   ## [X.Y.Z] - YYYY-MM-DD

   ### 中文
   - 面向用户的简洁变更条目 1
   - 面向用户的简洁变更条目 2

   ### English
   - Concise user-facing change 1
   - Concise user-facing change 2
   ```
   > 写给终端用户看，避免塞入内部重构细节或 commit hash。
3. （可选）若本次发版包含重要阶段里程碑，顺手更新 [docs/PROGRESS.md](PROGRESS.md)。

### 第 3 步：本地编译与测试门禁

运行以下命令，同时刷新 `Cargo.lock` 中的 `telluma` 包版本并确保 **0 警告、测试全绿**：

```bash
cargo check --all-targets
cargo test --lib
git diff Cargo.toml CHANGELOG.md
```

### 第 4 步：与用户确认，提交并推送 Tag

向用户汇报即将发布的 **版本号 + 中英文 Changelog 摘要**，待用户确认后执行：

```bash
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "release: vX.Y.Z"
git tag vX.Y.Z
git push origin main
git push origin vX.Y.Z
```

### 第 5 步：跟踪 CI 与线上验收

1. 前往 `https://github.com/lxz2677/telluma/actions` 观察 workflow **Release Telluma (macOS Apple Silicon)**（[.github/workflows/release.yml](../.github/workflows/release.yml)，约 5–10 分钟）。
2. CI 会自动完成：
   - 核对 Git Tag 与 `Cargo.toml` 版本一致；
   - 运行 `cargo test --release --lib`（与后续打包共用 `release` 编译产物，避免重复编译全部依赖）；
   - 执行 [scripts/package-macos.sh](../scripts/package-macos.sh) 构建 Release 二进制、生成 `AppIcon.icns`、打包完整 `skills/telluma/` 资源、生成 `Telluma-X.Y.Z-arm64.dmg` 与 `Telluma-X.Y.Z-arm64.zip`、输出 `SHA256SUMS.txt` 并用 Ed25519 私钥签名生成 `latest.json`；
   - **先传安装包与校验文件，最后原子覆盖 `latest.json`** 到私有 Cloudflare R2 桶 `telluma-releases`；
   - 同步归档到私有 GitHub Release `vX.Y.Z`。
3. **发版后 2 分钟验收清单**：
   - [ ] GitHub Actions 全绿，且私有 GitHub Release 已出现 `vX.Y.Z` 及其 4 个附件（`.dmg` / `.zip` / `latest.json` / `SHA256SUMS.txt`）；
   - [ ] 打开 `https://telluma.app/download`（以及 `/zh/download`）输入测试访问码，确认显示 `Telluma vX.Y.Z` 与双语更新日志，点击下载 `.dmg` 正常；
   - [ ] 在旧版 Telluma 桌面端「设置 › 通用 › 软件更新」点击「立即检查」，确认可检测到新版本、后台静默下载校验通过，点击「重启并更新」可无感替换启动新版。

---

## 三、双仓库架构与关键位置速查

Telluma 的下载页、访问码管理与自动更新接口统一托管在主站 **`https://telluma.app`**（由 `telluma-web` 单一 Cloudflare Worker + D1 + 私有 R2 承接，无需额外 Worker 或 KV）：

| 职责 | 仓库 / 地址 | 说明 |
| --- | --- | --- |
| 桌面端构建、签名、自动更新客户端 | `telluma`（本仓库） | [src/engine/updater.rs](../src/engine/updater.rs)、[src/platform/mac/shell.rs](../src/platform/mac/shell.rs)、[examples/release_sign.rs](../examples/release_sign.rs)、[scripts/package-macos.sh](../scripts/package-macos.sh)、[.github/workflows/release.yml](../.github/workflows/release.yml) |
| 官网下载页 | `https://telluma.app/download`（`/zh/download`） | 输入访问码后展示最新版本、双语更新日志及安装包下载 |
| 客户端与官网共用更新 API | `GET /api/updates/latest.json`、`GET / POST /api/updates/download/<filename>` | 由 `telluma-web` 校验访问码后代理流式读取私有 R2 桶 `telluma-releases` |
| 后台：候补名单与一键发码 | `https://telluma.app/admin/waitlist` | 按平台筛选，一键批准生成访问码并发送对应语言邀请邮件 |
| 后台：访问码管理 | `https://telluma.app/admin/access-keys` | 手动新建、查看激活版本与最近活跃时间、重发邮件、停用或删除 |

> **客户端自动更新行为**：开启「自动更新」（默认开启）后，客户端每 12 小时在后台静默检查；发现新版且当前运行于可写的 `.app` 包内时，自动静默下载并校验 SHA-256 与 Ed25519 签名。用户点击「重启并更新」立即替换重启，或下次正常 `⌘Q` 退出时静默完成原子替换。

---

## 四、常见运维与异常处置

### 1. 试跑打包而不覆盖线上（Dry-Run）
在 GitHub Actions 页面手动点击 **Run workflow**（`workflow_dispatch`），勾选 **`skip_r2_upload = true`**。CI 会完整构建、测试、签名并归档，但跳过 R2 上传，不影响线上用户。

### 2. 线上发现严重 Bug，紧急回滚到上一版本
因为所有历史版本的 `.dmg` 与 `.zip` 都永久保留在 R2 桶中，**不需要重新编译**：
1. 到私有 GitHub Release 下载上一个正常版本（如 `v0.1.0`）的 `latest.json`；
2. 将该 `latest.json` 覆盖上传至 Cloudflare R2 桶 `telluma-releases` 根目录（`latest.json`）；
3. 官网下载页与客户端更新接口会立刻恢复指向旧版本（所有接口均带 `Cache-Control: no-store`）。

### 3. CI 在上传 R2 之前失败，需要修复后重打同一 Tag
**仅限尚未上传到 R2 的情况**（已对外发布过严禁复用版本号）：
```bash
git tag -d vX.Y.Z
git push origin :refs/tags/vX.Y.Z
# 修复代码、提交到 main 后，再重新打 tag 推送
```

### 4. 从邀请制切换为公开发布（免访问码）
在 Cloudflare Workers 控制台（或 `telluma-web` 配置）把环境变量 **`RELEASES_ACCESS_MODE`** 从 `key_required` 改为 **`public`** 并重新部署 `telluma-web`。
- 官网 `/download` 自动跳过访问码输入框直接展示下载；
- 已安装的老版本桌面客户端无需发补丁，自动支持免访问码更新。

### 5. 将来升级为 Apple Developer ID 签名与公证
当前默认使用免费的 Ad-hoc 签名（`codesign --sign -`）。将来申请 Apple Developer 账号后，在 `telluma` 仓库的 GitHub Secrets 中补充以下 2 个可选 Secret，CI 与 `package-macos.sh` 会自动启用硬签名与公证：
- `APPLE_SIGN_IDENTITY`（如 `Developer ID Application: ...`）
- `APPLE_NOTARY_PROFILE`（如 `telluma-notary`）

---

## 五、基础设施配置备忘（已完成，换环境/灾备时参考）

### 1. Ed25519 签名密钥
```bash
cargo run --example release_sign -- keygen
```
- 公钥已嵌入 [src/engine/updater.rs](../src/engine/updater.rs) 的 `DEFAULT_UPDATE_PUBLIC_KEY_B64`；
- 私钥保存在用户本地与 GitHub Secret `TELLUMA_SIGNING_PRIVATE_KEY`。

### 2. `telluma` 仓库 GitHub Actions Secrets
位置：`https://github.com/lxz2677/telluma/settings/secrets/actions`

| Secret 名称 | 用途 |
| --- | --- |
| `TELLUMA_SIGNING_PRIVATE_KEY` | Ed25519 私钥（Base64），用于签名 `latest.json` |
| `R2_ACCOUNT_ID` | Cloudflare Account ID |
| `R2_BUCKET` | 私有发布桶名称：`telluma-releases` |
| `R2_ACCESS_KEY_ID` | 仅限 `telluma-releases` 读写权限的 R2 API Access Key ID |
| `R2_SECRET_ACCESS_KEY` | 对应的 R2 API Secret Access Key |

### 3. 本地开发与端到端联调
支持通过环境变量临时覆写更新服务器地址与校验公钥，无需改动代码：
```bash
TELLUMA_UPDATE_URL="http://localhost:3000/api/updates" \
TELLUMA_DOWNLOAD_URL="http://localhost:3000/download" \
TELLUMA_UPDATE_PUBKEY="<测试公钥Base64>" \
cargo run
```
