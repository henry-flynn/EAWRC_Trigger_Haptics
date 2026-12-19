# EA WRC Trigger Haptics

专为 **EA Sports WRC（PC 版）** 打造的轻量级进程外 **Xbox 脉冲扳机（Impulse Triggers）与四马达触觉引擎**。

由于 EA Sports WRC 启用了内核级反作弊（EAAC），无法使用 DLL 注入或 XInput Hook。本项目采用 **纯 UDP 遥测 + Windows 原生 `GameInput.dll`（COM v0）** 路线，零注入、不读取/不修改任何游戏进程内存，让原装 Xbox One 以上及第三方微软授权 Xbox GIP 手柄（如飞智黑武士 5S 系列等）获得独立脉冲扳机与接近《极限竞速：地平线》的四马达触觉反馈。

---

## 核心特性

- **安全进程外架构**：仅监听游戏官方 UDP 遥测数据，不读取、不修改、不注入任何游戏进程内存。
- **三种工作模式**（可随时在主界面或托盘右键菜单无缝切换）：
  1. **不介入模式**：立即释放手柄振动控制，后台物理线程完全休眠（0% 资源占用）。
  2. **仅限扳机反馈 + 游戏原生振动**：保留游戏原生握把震动，仅叠加 LT/RT 独立脉冲扳机。
  3. **全面接管振动模式**：四马达（LT/RT 扳机 + L/H 双握把）全接管，包含柏油/砂石/雪地三路面空间频率路感、手刹与侧滑、飞坡落地、严重撞停、涉水阻力、路边障碍物碾压与蹭墙刮擦反馈。
- **独立参数配置**：两种激活模式各自拥有独立保存的滑块参数组，调节实时生效。
- **超低开销纯 Win32 原生界面**：单文件独立运行（~1 MB）、无黑框、零 GPU 显存占用、支持高 DPI。
- **常驻系统托盘 & 可选日志**：点击最小化或关闭均缩入右下角托盘；右键菜单支持快速切换模式与退出。底部「开启日志」勾选后可将诊断日志写入程序同目录的 `haptics.log`（默认关闭）。
- **便携配置**：配置文件 `config.toml` 与程序本身始终位于同一目录，缺失时启动自动生成。

---

## 快速使用

### 1. 配置 EA Sports WRC 官方遥测
> **首次提示**：如果电脑上刚安装完 EA Sports WRC、从未启动过，请先启动一次游戏进入主界面后退出，让游戏自动初始化遥测目录。

#### 方式一（推荐）：软件内一键配置
1. 直接双击运行 **`EAWRC_trigger_haptics.exe`**；
2. 点击主界面底部的 **「配置游戏遥测」** 按钮（位于「最小化到托盘」左侧）；
3. 程序会自动定位系统真实的「文档」目录（兼容 OneDrive 重定向），写入 `udp\sim_trigger_haptics.json`，并在首次修改前自动备份 `config.backup.json` 后**无损合并** `config.json`（保留 SimHub 等其他遥测工具的配置）；
4. **重启 EA Sports WRC** 即可生效（游戏仅在启动时读取一次 `config.json`）。

#### 方式二：手动部署
将本仓库 `ea_wrc_telemetry/` 目录下的文件复制到：
```text
%USERPROFILE%\Documents\My Games\WRC\telemetry\
```
- `ea_wrc_telemetry/udp/sim_trigger_haptics.json` → `...\WRC\telemetry\udp\sim_trigger_haptics.json`
- `ea_wrc_telemetry/config.json` → `...\WRC\telemetry\config.json`（如已有其他遥测工具，可只将 `sim_trigger_haptics` 的 5 条 `udp.packets` 项合并到现有 `config.json` 中）

> 如重启游戏后仍无遥测数据，可查看 `Documents\My Games\WRC\telemetry\log.txt` 排查游戏侧遥测错误。

### 2. 运行与模式选择
直接双击 **`EAWRC_trigger_haptics.exe`**（单文件独立运行，无需任何其他附带程序）：
- **选择「仅限扳机反馈 + 游戏原生振动」**：保持 EA WRC 游戏内原生振动开启。
- **选择「全面接管振动模式」**：**必须在游戏设置中关闭原生振动（`Vibration and Feedback = Off`）**，避免双重振动叠加。

---

## 配置与日志

所有运行文件均与 `EAWRC_trigger_haptics.exe` 位于同一目录：
- `config.toml`：自动生成/保存，包含默认端口 `127.0.0.1:20789`、三路面预设及两种激活模式的独立参数。
- `haptics.log`：仅在底部勾选 **「开启日志」** 或将 `[logging].enabled = true` 时生成。

---

## 从源码编译

详见 [BUILDING.md](BUILDING.md)（包含本地 VS 2022 + Rust MSVC 编译、图标替换与 GitHub Actions 自动构建说明）。

---

## 关于与开源许可

- 本项目遵循 **GNU AGPL-3.0** 开源许可证发布，完整条款见 [LICENSE](LICENSE)。
- 本工具完全基于遥测数据，不读取、不修改、不注入任何游戏进程内存。
- 本项目代码完全由 Google Antigravity 构建，本人一行代码也没写，如果给你 OS 干炸了或者游戏封号了请详询 Google。
- 本人职业不是开发，不会经常维护 GitHub 项目，所以如果您有 PR 的需求，请自行 fork 之后发布，感谢您对本项目感兴趣。
- 根据 GNU AGPL-3.0 协议，任何对本项目的修改、二次分发或通过网络提供的衍生版本，均须以相同许可证完整公开源代码；本软件按“现状”提供，不附带任何明示或暗示的担保。
