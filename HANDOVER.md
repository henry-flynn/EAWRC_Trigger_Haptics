# EA WRC Trigger Haptics 项目交接文档（`v1.1.0`）

> **更新日期**：2026-12-20  
> **仓库地址**：`https://github.com/henry-flynn/EAWRC_Trigger_Haptics.git`  
> **当前基线**：分支 `main`，目标版本标签 **`v1.1.0`**，开源协议 **`GNU AGPL-3.0`**（`AGPL-3.0-only`）。  
> **构建状态**：单文件纯 Win32 原生 GUI **`EAWRC_trigger_haptics.exe`**（`1,187,328` 字节，已内嵌多分辨率图标与遥测模板），**55/55 单元测试通过、0 编译警告**，支持 `--offline` 与 `--locked` 构建；GitHub Actions 已升级至 Node 24 原生 action 并在推送 `v*` 标签时自动发布公开 Release。

---

## 1. 项目概览

* **定位**：专为 **EA Sports WRC（PC 版）** 打造的纯进程外 **Xbox 脉冲扳机（Impulse Triggers）与四马达触觉引擎**。
* **反作弊兼容性**：采用 **官方 UDP 遥测（默认 `127.0.0.1:20789`）+ Windows 原生 `GameInput.dll`（COM v0）** 路线，零 DLL 注入、不读取/不修改任何游戏进程内存。
* **手柄兼容原则**：支持原装 Xbox One 及以上与第三方微软授权 Xbox GIP 手柄（如飞智黑武士 5S 系列等）。**严禁硬编码微软 VID `0x045E`**，一律按 `GameInputKindGamepad` 与 `supported_rumble_motors` 位掩码（`0x4 | 0x8`）识别。
* **依赖精简**：仅依赖 4 个轻量 crate —— `serde`、`serde_json`、`toml`、`windows-sys = "0.59"`（已移除 `clap` 与旧 CLI 入口，零前端框架 / 零 WebView2 运行时依赖）。

---

## 2. 仓库结构与模块职责

```text
EAWRC_Trigger_Haptics/
├── .github/workflows/build.yml   # Windows Release CI（checkout@v6 / upload-artifact@v6，v* 标签自动发 Release）
├── assets/
│   ├── app.png                   # 原始 96×96 ARGB 图标
│   ├── app.ico                   # 多分辨率 32-bit ICO（16/20/24/32/48/64/96/256）
│   └── app.rc                    # 资源脚本（1 ICON "app.ico"）
├── ea_wrc_telemetry/             # 需复制到 %USERPROFILE%\Documents\My Games\WRC\telemetry\
│   ├── config.json
│   └── udp/sim_trigger_haptics.json
├── src/
│   ├── main.rs                   # 纯 Win32 原生 GUI 唯一入口（EAWRC_trigger_haptics.exe）
│   ├── lib.rs                    # 导出 config / engine / logging / output / runtime / telemetry
│   ├── runtime.rs                # 200Hz 后台运行时控制器 + 条件休眠 + 实时可选日志
│   ├── logging.rs                # 可选会话日志 RunLogger（默认关闭）
│   ├── config/mod.rs             # OutputMode / 独立参数 Profile / 原子保存 / 单一事实源校验
│   ├── engine/
│   │   ├── mod.rs                # 200Hz HapticEngine（v21 验收基线）
│   │   └── dsp.rs                # 波形/平滑器/RoadTextureSynth/ImpactPulse/ShiftPulse
│   ├── output/
│   │   ├── mod.rs                # OutputAction 与 GameInputOutput（热插拔重连）
│   │   └── gameinput.rs          # GameInput.dll COM v0 vtable 与 HighResTimerGuard
│   └── telemetry/
│       ├── mod.rs                # 通用遥测结构与 trait
│       ├── ea_wrc.rs             # EA WRC 5 包二进制解码器（20 赛地映射、乱序防护、姿态 G 力投影）
│       ├── ea_wrc_setup.rs       # 一键配置游戏遥测（Known Folder 定位、自动备份、无损合并）
│       ├── trcap.rs              # TRCAP001 录包格式编解码（保留于库中与单测）
│       └── synthetic.rs          # 合成遥测源（用于单测）
├── build.rs                      # 自动定位 rc.exe 编译图标 + 注入 ComCtl32 v6 清单
├── Cargo.toml / Cargo.lock       # 包名 eawrc-trigger-haptics，版本 1.1.0，唯一 [[bin]] EAWRC_trigger_haptics
├── config.default.toml           # 默认配置模板（与 HapticsConfig::default() 单测强绑定）
├── README.md                     # 中文项目说明（已与 GitHub 网页端同步）
├── BUILDING.md                   # 编译、换图标与 GitHub Actions 发布指南
├── LICENSE                       # GNU AGPL-3.0
└── .gitignore                    # 忽略 /target/、*.pdb、*.log、*.trcap、本地 config.toml
```

### 核心模块要点

* **`src/main.rs`（纯 Win32 GUI）**
  * `#![windows_subsystem = "windows"]`，Per-Monitor DPI v2，ComCtl32 v6 现代样式，PE 资源图标（ID `1`）统一用于 EXE / 任务栏 / 托盘。
  * 单实例保护：`CreateMutexW`（`Local\sim-trigger-haptics-gui-v1`）+ 自定义唤醒消息 `SimTriggerHapticsGuiWakeup`。
  * 两个标签页：**`主控与参数`** 与 **整体居中的 `关于`**（显示 `EA WRC Trigger Haptics`、`v1.1.0` 及完整说明与 AGPL-3.0 声明）。
  * **三种工作模式**：`不介入模式` / `仅限扳机反馈 + 游戏原生振动` / `全面接管振动模式`（后二者底部提示均为**红色加粗**，提醒保持开启或关闭 EA WRC 原生振动；`工作模式` GroupBox 已留足双行高度防裁剪）。
  * **实时状态区**：仅保留「手柄」与「遥测」两行文本（带字符串变化缓存，无变化不重绘）。
  * **独立参数配置区**：分组框标题统一为「独立参数配置」；`TriggerOverlay` 7 项滑块，`FullTakeover` 10 项滑块；拖动即内存热更新（无磁盘 I/O 卡顿）。
  * **底部操作栏**：`保存配置` / `恢复默认` / **`开启日志`** 复选框（实时开关 `<exe_dir>\haptics.log` 并保存） / **`配置游戏遥测`**（自动定位真实「文档」目录并无损合并写入 EA WRC 遥测配置）/ `最小化到托盘`；最底行显示 `配置文件：<exe_dir>\config.toml`（带 `SS_PATHELLIPSIS` 省略防溢出）。
  * **系统托盘**：拦截 `SC_MINIMIZE` 与 `WM_CLOSE` 隐藏到托盘（杀 UI 定时器、`gui_visible(false)`、回收工作集内存）；左键单击/双击恢复；右键菜单支持切换三模式与「退出」；处理 `TaskbarCreated`（Explorer 重启自恢复）与 `WM_QUERYENDSESSION`/`WM_ENDSESSION`。
* **`src/runtime.rs`（后台运行时）**
  * `Disabled` 模式下**彻底释放** `GameInputOutput`、`EaWrcSource` 与 `HighResTimerGuard(1)`，工作线程阻塞在 `Condvar::wait` 上（**0.00% CPU**）。
  * 窗口隐藏到托盘时跳过状态快照写入（零多余锁竞争）。
  * 日志开启时才记录事件、撞击、2Hz 采样与 10Hz 统计，切换关闭或退出时自动刷盘并输出汇总。
* **`src/telemetry/ea_wrc_setup.rs`（一键配置游戏遥测）**
  * 通过 `SHGetKnownFolderPath(FOLDERID_Documents)` + `CoTaskMemFree`（需 `Win32_System_Com`）定位系统真实「文档」目录，自动兼容 OneDrive 重定向。
  * 编译期 `include_str!` 内嵌 `ea_wrc_telemetry/udp/sim_trigger_haptics.json` 与完整版 `ea_wrc_telemetry/config.json`（保留原版 7 条默认禁用项、`lcd` 与 `dBox`），单文件运行无需外部 JSON。
  * 首次修改现有 `config.json` 时自动备份为 `config.backup.json`（不覆盖已有原始备份），按 `structure == "sim_trigger_haptics"` 幂等替换 5 条端点，使用当前 `config.toml` 的 `bind_addr`，并无损保留 SimHub 等第三方遥测项。
* **`src/config/mod.rs` & `config.default.toml`**
  * `[profiles.trigger_overlay]`（7 项：`master_gain`、`lt_scale`、`rt_scale`、`engine_rev_gain`、`redline_rpm_ratio`、`shift_pulse_scale`、`trigger_impact_gain`）与 `[profiles.full_takeover]`（10 项：`master_gain`、`lt_scale`、`rt_scale`、`grip_low_gain`、`grip_high_gain`、`road_texture_scale`、`engine_rev_gain`、`impact_gain`、`roadside_obstacle_gain`、`wall_scrape_gain`）完全隔离，默认值通过 `effective_config_for_mode` 严格等价于已验收的 `v21` 物理基线。
  * 配置文件始终定位在 `exe 所在目录\config.toml`；若不存在，启动时自动写入默认配置。
* **`src/engine/`（物理触觉引擎 — 已定稿基线）**
  * 柏油/砂石/雪地三路面全程高频 `RoadTextureSynth`（右握把 `H` 负责纹理，左握把 `L` 仅在极端大颠簸瞬态介入）、解耦顺滑手刹与侧滑、四马达飞坡落地与撞停、涉水阻力、路边障碍物碾压、左握把 `55 Hz` 低振度高频蹭墙刮擦、柏油重刹零误撞击、腾空/完赛全零帧/低速门控。

### 已验证硬件与物理指纹（调参/排错参考）

* **实测手柄**：飞智黑武士 5S Pro（`VID=0x37D7 PID=0x2815`，`XboxOne/Series (GIP)`，四马达掩码 `0xF`）；重型握把 ERM 起转门槛约 `>= 0.10~0.12`。
* **EA WRC 协议细节**：线上 4CC 为小写；`vehicle_acceleration` 为世界坐标且无 1g 重力偏置；**刚体蹭墙盲区**：`vehicle_acceleration` 不含墙体摩擦反力，蹭墙检测使用 `ext_drag = (-actual_g) - sqrt(g_lon^2 + g_lat^2)` 配合子撞击侧向抖动能量累积。
* **三路面 `RoadTextureSynth` 默认基线**：

  | 参数 | 柏油 `asphalt` | 砂石 `gravel` | 雪地 `snow` |
  | :--- | :---: | :---: | :---: |
  | `road_base_gain` / `road_grain_gain` | `0.135` / `0.035` | `0.085` / `0.340` | `0.105` / `0.060` |
  | `road_grain_spacing_m` | `0.45` | `1.35` | `0.65` |
  | `road_grain_min_hz` / `max_hz` | `28.0` / `60.0` | `11.0` / `26.0` | `22.0` / `44.0` |
  | `road_grain_sharpness` | `0.05` | `0.95` | `0.08` |
  | `road_susp_gain` / `bump_threshold` / `bump_gain` | `0.18` / `0.28` / `0.24` | `0.34` / `0.42` / `0.28` | `0.07` / `0.60` / `0.20` |

---

## 3. 办公室拉取、编译与发版速查

### 环境要求（Windows 10/11 x64）
* Rust：`stable-x86_64-pc-windows-msvc`
* Visual Studio 2022 Build Tools（勾选 **“使用 C++ 的桌面开发”**，需含 Windows 10/11 SDK 与 `rc.exe`）
* 游戏运行环境：Windows 11（或已安装系统级 `C:\Windows\System32\GameInput.dll` 的 Windows 10）

### 常用命令（PowerShell）

```powershell
# 1. 首次克隆 / 后续拉取
git clone https://github.com/henry-flynn/EAWRC_Trigger_Haptics.git
# 或在已有目录：
git pull origin main

# 2. 编译前先退出托盘里正在运行的 EAWRC_trigger_haptics.exe（否则 os error 5）

# 3. 加载 MSVC 环境并测试 + Release 编译
cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && cargo test --locked && cargo build --release --locked'

# 4. 产物位置（单文件独立运行，首次启动同目录自动生成 config.toml）
.\target\release\EAWRC_trigger_haptics.exe
```

### 发布新版本（触发 GitHub Actions 自动发布公开 Release）

```powershell
# 修改 Cargo.toml 中 version 并提交推送 main 后：
git tag -f v1.x.y
git push origin v1.x.y --force
```

CI 会在 `windows-latest` 上跑测试、编译并自动发布包含以下两个文件的 GitHub Release：
* `EAWRC_trigger_haptics.exe`（单文件直接下载运行）
* `EAWRC_Trigger_Haptics-<tag>-windows-x64.zip`（含 `config.toml`、`ea_wrc_telemetry/`、`README.md`、`BUILDING.md`、`LICENSE`）

### 游戏侧遥测部署
* **推荐（软件内一键配置）**：新电脑首次安装 EA Sports WRC 后先启动一次进入主界面再退出（初始化遥测目录），然后打开 `EAWRC_trigger_haptics.exe` 点击底部 **「配置游戏遥测」**（自动兼容 OneDrive 重定向、备份 `config.backup.json` 并无损合并），完成后**重启 EA Sports WRC** 生效。
* **手动备用**：将仓库 `ea_wrc_telemetry/` 内容复制到 `%USERPROFILE%\Documents\My Games\WRC\telemetry\`。
* **排错**：如重启游戏后仍无遥测数据，检查 `Documents\My Games\WRC\telemetry\log.txt`。

> 使用「全面接管振动模式」前，务必在 EA Sports WRC 游戏设置内将 **`Vibration and Feedback = Off`**。

---

## 4. 关键工程约束与避坑清单

1. **Win32 Z-Order 与消息转发（`src/main.rs`）**：
   * `state.tab`（`SysTabControl32`）必须置底（`HWND_BOTTOM`），`tab0_panel` / `tab1_panel` 切换时置顶（`HWND_TOP`），否则整个标签页会被空白控件遮挡。
   * 所有 `BS_GROUPBOX` 必须置底（`HWND_BOTTOM`），且容器面板不要加 `WS_CLIPCHILDREN`，否则分组框会裁剪内部控件或拦截点击。
   * `panel_wnd_proc` 必须将 `WM_COMMAND`、`WM_HSCROLL`、`WM_CTLCOLOR*` 转发给根窗口 `GetAncestor(hwnd, GA_ROOT)`，否则滑块拖动、按钮点击和红色警告文字着色都会失效。
2. **`GameInput.dll` COM v0 对齐（`src/output/gameinput.rs`）**：
   * 严格保持 COM v0 vtable 布局与 `GAME_INPUT_ENABLE_BACKGROUND_INPUT_V2 (0x40)`，不要混用 `GameInputRedist.dll`（v4）。
   * 不要写死微软 VID，按能力位掩码过滤设备。
3. **单一事实源校验（`src/config/mod.rs`）**：
   * 修改任何配置字段默认值时，必须同步修改 `config.default.toml`，否则 `default_toml_parses_and_matches_defaults` 单测会直接报错拦截。
4. **物理引擎红线（`src/engine/`）**：
   * `RoadTextureSynth` 颗粒输出后不要再过低通平滑器；`road_moving` 仅看 `speed_mps`；`wall_scrape` 仅限前进挡（`gear >= 1`）并仅输出到左握把 `L`；`is_truly_idle` 不要衰减活跃的 `ImpactPulse`。
5. **内嵌遥测模板与许可文案**：
   * `ea_wrc_telemetry/*.json` 通过 `include_str!` 编译进 EXE，修改这些 JSON 后需重新构建 `EAWRC_trigger_haptics.exe`。
   * 关于页文本遵循 **`GNU AGPL-3.0`** 声明（仓库根 `LICENSE` 应保留 GitHub 官方完整 AGPL-3.0 全文）。
6. **Release 编译文件锁**：
   * 重编 Release 前先在系统托盘右键「退出」运行中的 `EAWRC_trigger_haptics.exe`，避免链接器报 `拒绝访问 (os error 5)`。
7. **在办公室拉取 `HANDOVER.md`**：
   * 当前 `.gitignore` **未忽略** `HANDOVER.md`，推送后办公室 `git pull` 即可同步拿到本交接文档。
