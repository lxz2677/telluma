# Telluma 发版、自动更新与官网对接指南

Telluma 的下载页、访问码管理与自动更新接口统一托管在主站 **`https://telluma.app`**（由 `telluma-web` 单一 Cloudflare Worker + D1 + 私有 R2 承接，无需额外 Worker 或 KV）：

- **官网下载页**：`https://telluma.app/download`（支持 `/zh/download`）
- **客户端更新接口**：
  - `GET https://telluma.app/api/updates/latest.json`（桌面端与官网下载页共用）
  - `GET / POST https://telluma.app/api/updates/download/<filename>`
- **管理员后台**：
  - `https://telluma.app/admin/waitlist`（一键批准生成访问码并按用户语言发邮件）
  - `https://telluma.app/admin/access-keys`（手动新建/查看活跃版本/吊销/重发访问码）

> 桌面客户端开启「自动更新」后，每 12 小时在后台静默检查，发现新版且运行在可写 `.app` 时自动静默下载并校验 Ed25519 签名；用户点击「重启并更新」或下次正常 `⌘Q` 退出时自动完成原子替换。
>
> 服务端通过环境变量 `RELEASES_ACCESS_MODE`（`'key_required'` 默认 / `'public'`）控制是否要求访问码：将来正式公开发布只需改为 `'public'`，已安装的老版本客户端无需改动即可自动免码更新。

---

## 一、一次性前置配置（约 10 分钟）

### 1. 生成 Ed25519 更新签名密钥对
在 `telluma` 仓库根目录运行：
```bash
cargo run --example release_sign -- keygen
```
- **PUBLIC KEY（公钥）**：粘贴到 [src/engine/updater.rs](../src/engine/updater.rs) 的 `DEFAULT_UPDATE_PUBLIC_KEY_B64` 中并提交；
- **PRIVATE KEY（私钥）**：**绝不要提交到代码库**，本地安全备份并填入第 4 步的 GitHub Secrets。

### 2. 创建私有 Cloudflare R2 桶与上传凭证
1. 在 Cloudflare 后台 → **R2 Object Storage** → 新建桶 `telluma-releases`（**关闭 Public Access**，与网站资源桶 `telluma-web` 隔离）。
2. 点击 **Manage R2 API Tokens → Create API Token**：
   - 权限选择 **Object Read & Write**，仅限 `telluma-releases` 桶；
   - 记下 `Account ID`、`Access Key ID`、`Secret Access Key`。

### 3. 应用 D1 迁移并部署 `telluma-web`
在 `telluma-web` 仓库运行：
```bash
pnpm db:migrate:remote
pnpm run deploy
```

### 4. 配置 `telluma` 仓库的 GitHub Actions Secrets
进入 `https://github.com/lxz2677/telluma/settings/secrets/actions`，添加以下 5 个 Repository Secrets：

| Secret 名称 | 说明 |
| --- | --- |
| `TELLUMA_SIGNING_PRIVATE_KEY` | 第 1 步生成的 Ed25519 私钥（Base64） |
| `R2_ACCOUNT_ID` | Cloudflare Account ID |
| `R2_BUCKET` | `telluma-releases` |
| `R2_ACCESS_KEY_ID` | 第 2 步生成的 R2 API Access Key ID |
| `R2_SECRET_ACCESS_KEY` | 第 2 步生成的 R2 API Secret Access Key |

---

## 二、日常发版流程（每次 30 秒）

1. 修改根目录 [Cargo.toml](../Cargo.toml) 的 `version`（例如 `"0.1.0"` → `"0.1.1"`），在 [CHANGELOG.md](../CHANGELOG.md) 顶部添加对应版本的中/英文说明；
2. 提交、打 tag 并推送：
   ```bash
   git commit -am "release: v0.1.1"
   git tag v0.1.1
   git push origin main
   git push origin v0.1.1
   ```
3. [.github/workflows/release.yml](../.github/workflows/release.yml) 会自动完成：
   - 核对 tag 与 `Cargo.toml` 版本一致 → `cargo check --all-targets && cargo test --lib` 门禁；
   - 运行 [scripts/package-macos.sh](../scripts/package-macos.sh) 打包 `Telluma-<ver>-arm64.dmg` + `Telluma-<ver>-arm64.zip`；
   - 使用 Ed25519 私钥签名并结合 `CHANGELOG.md` 生成 `latest.json`；
   - **先传安装包，最后原子覆盖 `latest.json`** 到私有 R2 桶 `telluma-releases`；
   - 同时在私有 GitHub Release 存一份历史归档。

---

## 三、本地开发与端到端联调

支持通过环境变量临时覆写更新服务器与公钥，无需改代码：
```bash
TELLUMA_UPDATE_URL="http://localhost:3000/api/updates" \
TELLUMA_DOWNLOAD_URL="http://localhost:3000/download" \
TELLUMA_UPDATE_PUBKEY="<测试公钥Base64>" \
cargo run
```
