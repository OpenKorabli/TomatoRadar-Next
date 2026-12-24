# Privacy Policy / 隐私政策 — Tomato Radar (番茄雷达)

**Effective Date / 生效日期:** 2026-12-24  
**Publisher / 发布者:** OpenKorabli  
**Project Repository / 项目仓库:** https://github.com/OpenKorabli/TomatoRadar-Next

---

## English

### 1. Overview

Tomato Radar ("番茄雷达", "番茄雷達") is an open-source Windows desktop application developed by OpenKorabli for viewing match rosters, public player statistics, and live match monitoring for *World of Warships* and *Мир кораблей*.

OpenKorabli **does not** operate user accounts, collect telemetry, run analytics or crash-tracking services, display advertisements, or sell or share personal data.

### 2. Local File Access & Storage

- **Read-only Game & Replay Access:** When you select or enable auto-discovery for a game directory or replay folder, Tomato Radar reads only the files required to identify the client and display match information—specifically `.wowsreplay`, `.korablireplay`, and roster `.json` files, `profile/clientrunner.log` (for automatic Wargaming region detection), and local `.mo` game localization files. It never modifies game directories or executes game binaries.
- **Local App Data:** Your preferences, saved directory paths, cached ship name lists, and downloaded/imported game text files are stored locally on your device in the Windows application data directory (or inside the MSIX package's isolated local app data on Microsoft Store installations).

### 3. Network Communications & User Controls

Tomato Radar connects to external services only for the features listed below, each of which you can control:

1. **Public Player Statistics (Optional, toggleable in Settings):**  
   When enabled, Tomato Radar sends in-match player nicknames, account IDs, or ship IDs to official Wargaming (`api.worldofwarships.*`, `vortex.worldofwarships.*`) or Lesta (`api.korabli.su`, `vortex.korabli.su`) public endpoints to retrieve public battle counts, win rates, and average damage. AI players are never queried. You can disable online statistics at any time in **Settings → Network statistics**.
2. **Ship Name Lists (Startup check toggleable in Settings):**  
   By default, Tomato Radar checks `https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/ships/` and downloads updated public ship name catalogs from `https://dl.vulpestela.dev/`. You can disable startup checks in **Settings → Ship names**.
3. **Game Text Downloads (User-initiated; daily auto-update toggleable in Settings):**  
   When you choose to download or update game localization files, Tomato Radar contacts official Wargaming / Lesta CDN update services (for official game languages) or LocalizedKorabli community repositories on GitHub, GitLab, or Gitee (for *Мир кораблей* community translations). Automatic daily updates only check packs you already downloaded and can be disabled in **Settings → Language → Manage game text**.
4. **Application Updates:**  
   - **Microsoft Store (MSIX) version:** Updates are managed entirely by Microsoft Store; the Store build contains no built-in updater.
   - **Direct-download version:** Checks `https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/latest.json` for signed release updates (toggleable in **About**).
5. **External Links (User-initiated):**  
   Opening a player's profile (official game portals, WoWs Numbers, ProShips, CryShips) or feedback channels (GitHub Issues, Discord, QQ) launches your system's default web browser.
6. **LAN Sharing (Optional, off by default):**  
   When explicitly enabled in **LAN Sharing** or **Settings**, Tomato Radar starts a read-only web server on your local network so your phone or tablet browser can display the active match roster and statistics via QR code or local URL. Access requires a random local access token generated on your device, and all data stays strictly inside your local area network without passing through any external server.

### 4. Third-Party Services

When Tomato Radar sends a network request to Wargaming, Lesta, Cloudflare R2 / GitHub / GitLab / Gitee, or any external site you open in your browser, those providers receive standard HTTP connection metadata (such as your IP address and User-Agent) subject to their respective privacy policies.

### 5. Data Retention & Deletion

OpenKorabli stores no user data on its servers. To remove all locally stored settings and cached files, uninstall the Microsoft Store app or delete the local Tomato Radar application data folder.

### 6. Changes & Contact

Updates to this policy will be published in `PRIVACY.md` in the project repository. For privacy questions or requests, please contact:

- **Email:** openkorabli@outlook.com
- **Issues:** https://github.com/OpenKorabli/TomatoRadar-Next/issues

---

## 简体中文

### 1. 概述

Tomato Radar（“番茄雷达”、“番茄雷達”）是由 OpenKorabli 开发的开源 Windows 桌面应用，用于为《World of Warships》和《Мир кораблей》提供对局阵容查看、公开战绩查询及自动对局监控功能。

OpenKorabli **不提供**用户账号体系，**不收集**遥测数据，**不使用**第三方统计分析或广告组件，也不会出售或向第三方共享您的任何个人数据。

### 2. 本地文件访问与存储

- **只读访问游戏与回放文件：** 当您启用自动发现或手动选择游戏目录 / 回放文件夹时，番茄雷达仅以只读方式读取识别客户端和展示对局所需的本地文件——包括 `.wowsreplay`、`.korablireplay`、阵容 `.json` 文件、`profile/clientrunner.log`（用于自动识别 WoWs 服务器地区）以及本地 `.mo` 游戏文本文件。应用不会修改游戏目录，也不会启动任何游戏可执行文件。
- **本地应用数据：** 您的偏好设置、已保存的目录路径、缓存的舰艇名称列表以及下载或导入的游戏文本副本仅保存在本机的 Windows 应用数据目录中（Microsoft Store 版本保存在 MSIX 隔离的本地应用数据目录中）。

### 3. 网络通信与用户控制

应用仅在以下功能中访问网络，且均提供开关或由用户主动触发：

1. **公开玩家战绩查询（可在设置中关闭）：**  
   开启时，应用仅将本局玩家的昵称、账号 ID 或舰艇 ID 发送至 Wargaming 或 Lesta 官方公开战绩接口，以读取公开的战斗场次、胜率和场均伤害（AI 玩家不进行联网查询）。您可随时在 **设置 → 联网战绩** 中关闭此功能。
2. **舰艇名称列表（启动检查可在设置中关闭）：**  
   默认情况下，应用启动时会检查 `https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/ships/`，并在有更新时从 `https://dl.vulpestela.dev/` 下载公开的舰艇名称列表。您可在 **设置 → 舰艇名称列表** 中关闭启动更新。
3. **游戏文本下载（由用户触发；已下载文本的每日自动更新可关闭）：**  
   当您下载或更新游戏文本时，应用会连接 Wargaming / Lesta 官方更新服务（官方语言包）或 LocalizedKorabli 社区托管在 GitHub、GitLab、Gitee 的仓库（《Мир кораблей》社区翻译）。自动更新仅检查您已下载过的语言包，可在 **设置 → 语言 → 管理游戏文本** 中关闭。
4. **应用更新：**  
   - **Microsoft Store（MSIX）版本：** 应用更新完全由 Microsoft Store 负责分发与管理，包内不包含自更新模块。
   - **官网直装版本：** 会检查 `https://ok-meta.vulpestela.dev/openkorabli/tomatoradar/latest.json` 获取带签名的版本更新（可在 **关于** 中关闭）。
5. **外部链接（由用户主动点击）：**  
   在玩家菜单中查看官网档案 / 第三方战绩站（WoWs Numbers、ProShips、CryShips），或在“关于”页面点击问题反馈（GitHub Issues、Discord、QQ 群）时，将调用系统默认浏览器打开对应链接。
6. **局域网共享（可选，默认关闭）：**  
   当您在 **局域网共享** 或 **设置** 中手动开启后，番茄雷达会在本机局域网启动只读网页服务，方便手机或平板浏览器通过扫描二维码或访问局域网链接实时查看当前对局。访问需要校验本机生成的随机令牌，所有对局数据仅在您的局域网内传输，不会经过任何外部中转服务器。

### 4. 第三方服务说明

当应用向上述游戏官方接口、代码托管平台或 CDN 发起请求，或您在浏览器中打开外部链接时，相关服务提供方可能会依据各自的隐私政策接收标准 HTTP 网络连接信息（例如 IP 地址与 User-Agent）。

### 5. 数据保留与删除

OpenKorabli 不会在自身服务器上留存用户数据。如需彻底删除本机保存的设置与缓存，卸载 Microsoft Store 应用或删除本机应用数据目录即可。

### 6. 政策更新与联系方式

本隐私政策的更新将发布于项目仓库的 `PRIVACY.md`。如有任何隐私相关问题，请通过以下方式联系我们：

- **电子邮箱：** openkorabli@outlook.com
- **问题反馈：** https://github.com/OpenKorabli/TomatoRadar-Next/issues
