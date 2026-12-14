# 番茄雷达 · TomatoRadar

番茄雷达是一款面向 World of Warships（Wargaming）与 Мир кораблей（Lesta）的 Windows 桌面应用。它读取本地回放，显示双方阵容、公开战绩与对比图表，也可以在游戏目录中自动侦测新对局。

## 快速上手

首页左侧的大磁贴是 **自动监控**，右上角是 **打开回放**，右下角是 **设置** 和 **关于**。

- **自动监控**　点击磁贴右上角的文件夹按钮选择游戏目录或回放文件夹。侦测到对局后，点击磁贴查看战绩，用右上角的按钮暂停或继续监控。
- **历史对局**　点击 **打开回放** 或按 `Ctrl+O`，选择 `.wowsreplay`、`.korablireplay` 或阵容 `.json` 文件。打开 WoWs 回放时，请确认玩家所在的服务器。

## 系统要求

- Windows 10 或 Windows 11，64 位
- Microsoft Edge WebView2 运行时
- 从源码构建时需要 Node.js 20.19+、22.12+ 或 24+，pnpm，Rust stable，以及带有“使用 C++ 的桌面开发”工作负载的 Visual Studio 2022 Build Tools

## 安装与构建

```powershell
pnpm install
pnpm tauri dev
```

### 构建发布版本

```powershell
pnpm tauri build
```

### 构建调试版

```powershell
pnpm tauri build --debug --no-bundle
```

Tauri 会在构建前自动运行 `pnpm build`。调试版可执行文件位于 `target/debug/TomatoRadar.exe`。

## 功能

### 回放与自动监控

等待对局时，点击磁贴可开启、暂停或继续监控。绿色表示监控中，黄色表示已暂停。磁贴显示客户端、已确认的 WoWs 地区和所选目录。悬停可查看完整路径。

侦测到对局后，磁贴改用深色背景，顶部色条表示监控状态。概览页显示地图、模式和双方人数。战绩查询结束后，如果有可用胜率，磁贴会每 6 秒在概览与折线图之间切换。折线按队内排名展示玩家的账号胜率，下方列出各队平均胜率和有效人数。鼠标悬停或键盘焦点停留在磁贴上时暂停轮播。开启系统的“减少动态效果”后不自动轮播。

查看历史回放时，实时对局仍在后台更新。点击左上角返回首页，用 **自动监控** 和 **返回回放** 在两场对局间切换。两边各自保留名单、地区、排序和战绩。底栏的 **关闭对局** 只关闭手动打开的回放。

应用根据游戏目录识别客户端。无法识别或打开阵容 JSON 时，使用 **设置 → 客户端类型** 中手动指定的客户端。更换监控目录或切换到另一款游戏后，应用会清空上一次侦测的对局。

### 联网战绩

应用向公开战绩服务发送本局玩家的昵称、账号 ID 或舰艇 ID，用于读取公开场次、胜率和场均伤害。联网战绩默认开启，可在设置中关闭。AI 玩家不查询。

Мир кораблей 无需选择地区。实时监控时，应用会自动识别 WoWs亚服、WoWs欧服或 WoWs美服。关闭自动识别或识别失败时，使用 **设置 → 战绩地区** 中手动指定的地区。

### 玩家与外部档案

名单默认将 AI 排在真人之后。悬停或用键盘聚焦玩家，可同时查看账号和本舰战绩。右键或按 `Shift+F10` 可打开官网档案及第三方战绩网站。WoWs 支持 WoWs Numbers，Мир кораблей 支持 ProShips 和 CryShips。

### 舰艇名称列表

应用默认在启动时更新两个客户端的[舰艇名称列表](https://dl.localizedkorabli.org/tomatoradar/ships/)，离线时使用缓存或内置列表。可在 **设置 → 舰艇名称列表** 中关闭 **启动时更新**，也可以分别手动更新。此开关独立于联网战绩。

舰名跟随界面语言，繁中缺失时使用简中，德语、西语或日语缺失时使用英语。

### 外观与语言

界面支持简体中文、繁體中文、English、日本語、Deutsch 和 Español。首次启动跟随系统语言，也可以在设置中固定语言。深色和浅色主题可在设置中切换，应用会立即更新并保存。

### 战绩配色

名单左侧的色条与胜率同色。白条表示没有场次记录，灰条表示 AI、隐藏战绩或查询结果不可用。**按场次淡化** 默认开启，账号达到 2,000 场、本舰达到 60 场后显示完整颜色。这两个数值可分别调整。

本舰伤害比值为本舰场均伤害除以同等级舰艇的参考伤害。算法参考 [Kokomi](https://github.com/SangonomiyaKoko/Kokomi_Backend/blob/eb5af86b3053f7f96253a039984ad007f267ef4c/shard/algo/rating.py)。两个客户端共用按等级计算的 [WoWs Numbers 期望伤害](https://api.wows-numbers.com/personal/rating/expected/json/)均值。

| 颜色 | 胜率 | 账号场均伤害 | 本舰伤害比值 |
| --- | --- | --- | --- |
| 红 | ≤ 47% | < 30,000 | < 0.80 |
| 橙 | > 47% 且 ≤ 49% | ≥ 30,000 且 < 40,000 | ≥ 0.80 且 < 0.95 |
| 黄 | > 49% 且 ≤ 52% | ≥ 40,000 且 < 50,000 | ≥ 0.95 且 < 1.00 |
| 绿 | > 52% 且 ≤ 56% | ≥ 50,000 且 < 60,000 | ≥ 1.00 且 < 1.20 |
| 天蓝 | > 56% 且 ≤ 60% | ≥ 60,000 且 < 80,000 | ≥ 1.20 且 < 1.40 |
| 紫 | > 60% | ≥ 80,000 | ≥ 1.40 |

### 更新

应用、回放库 `tomato-replay` 和战绩库 `tomato-stats` 均采用两位年份作为主版本号，例如 `26.0.0` 表示 2026 年的首个版本。

已启用更新渠道的 Windows x64 发布版默认在启动时检查更新。可在 **关于** 中手动检查或关闭自动检查。发现新版后，选择 **下载并安装** 或 **稍后**。安装时应用会关闭。

## 许可证

本项目使用 [GNU GPL 3.0 许可证](LICENSE)。

## 开发与检查

```powershell
pnpm check
pnpm build
pnpm test
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

### 项目结构

- `src/` 包含 Svelte 5 界面及 TypeScript 统计与图表逻辑。
- `src-tauri/` 负责 Tauri 2 桌面命令、目录监控、舰艇名称列表、设置与更新。
- `crates/replay` 是独立的 World of Warships 和 Lesta 回放解析库。
- `crates/stats` 提供公开战绩查询客户端。

## 来源与致谢

- [OpenKorabli/TomatoRadar-Next](https://github.com/OpenKorabli/TomatoRadar-Next)，当前项目仓库。
- [OpenKorabli/TomatoRadar](https://github.com/OpenKorabli/TomatoRadar)，早期项目，GNU GPL 3.0。
- [ApeRadar](https://lxdev.org/aperadar/)，作者 zylalx1，MIT 许可证。

舰艇名称、等级与舰种数据整理自上述公开项目与公开归档。舰种符号来自 Korabli 客户端图标并在本地绘制。应用图标中的雷达、磁贴与命令图标来自 [Material Design Icons](https://materialdesignicons.com/)（`@mdi/js`）。

World of Warships、Мир кораблей 及相关名称、舰艇与素材归其各自权利人所有。
