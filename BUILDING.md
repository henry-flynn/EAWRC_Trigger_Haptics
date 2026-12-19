# 编译指南（BUILDING.md）

本项目 `EAWRC_Trigger_Haptics` 为纯 Rust + 原生 Win32 单文件程序，仅依赖 4 个轻量 crate（`serde`、`serde_json`、`toml`、`windows-sys`），无前端框架或 WebView2 运行时依赖。

---

## 1. 环境要求（Windows 10 / 11 x64）

1. **Rust 工具链**：`stable-x86_64-pc-windows-msvc`
   ```powershell
   winget install Rustlang.Rustup
   rustup default stable-x86_64-pc-windows-msvc
   ```
2. **Visual Studio 2022 Build Tools**（勾选 **“使用 C++ 的桌面开发”**，需包含 MSVC 链接器与 Windows 10/11 SDK 中的 `rc.exe` 资源编译器）。
3. **系统运行库**：Windows 11（或已安装系统级 `GameInput.dll` 的 Windows 10）。

---

## 2. 目录与资源说明

```text
EAWRC_Trigger_Haptics/
├── assets/
│   ├── app.png             # 原始图标 PNG
│   ├── app.ico             # 多分辨率 32-bit ICO（16~256，嵌入 EXE/任务栏/托盘）
│   └── app.rc              # Windows 资源脚本（由 build.rs 调用 rc.exe 编译）
├── ea_wrc_telemetry/       # EA Sports WRC 官方遥测配置文件
│   ├── config.json
│   └── udp/sim_trigger_haptics.json
├── src/
│   ├── main.rs             # 纯 Win32 原生 GUI 入口
│   ├── lib.rs              # 核心库导出
│   ├── runtime.rs          # 后台 200Hz 运行时控制器与实时日志开关
│   ├── logging.rs          # 会话日志与统计
│   ├── config/mod.rs       # 配置结构、独立模式参数与原子保存
│   ├── engine/             # 物理触觉合成与 DSP
│   ├── output/             # GameInput.dll COM v0 输出适配
│   └── telemetry/          # EA Sports WRC UDP 解码器
├── build.rs                # 编译 assets/app.rc 并注入 ComCtl32 v6 清单
├── Cargo.toml
├── Cargo.lock
└── config.default.toml     # 默认配置模板
```

---

## 3. 本地编译与测试

在项目根目录的 PowerShell 中执行（先加载 MSVC 编译环境）：

```powershell
# 加载 VS 2022 Build Tools 环境并运行单元测试 + Release 编译
cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && cargo test --locked && cargo build --release --locked'
```

如果本地 Cargo 缓存已就绪，也可以加上 `--offline` 离线编译：

```powershell
cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && cargo test --offline && cargo build --release --offline'
```

编译产物位于：
```text
target\release\EAWRC_trigger_haptics.exe
```

将该 EXE 复制到任意目录即可独立运行，首次启动会在同目录自动生成默认 `config.toml`。

---

## 4. 更换应用程序图标

1. 替换 `assets/app.ico`（建议包含 `16, 20, 24, 32, 48, 64, 96, 256` 多档 32-bit ARGB 帧）及可选的 `assets/app.png`。
2. 保持 `assets/app.rc` 内容为：
   ```rc
   1 ICON "app.ico"
   ```
3. 重新执行 Release 编译即可自动更新 EXE、任务栏与系统托盘图标。

---

## 5. GitHub Actions 自动编译与 Release 发布

仓库已内置 [`.github/workflows/build.yml`](.github/workflows/build.yml)（已升级至 Node 24 原生 `checkout@v6` / `upload-artifact@v6`）：
- 推送到 `main` / `master`、发起 Pull Request 或手动触发 `workflow_dispatch` 时，会自动在 `windows-latest` 上运行 `cargo test --locked` 与 `cargo build --release --locked`，并将 `release_pkg/` 上传为 Actions Artifact（`EAWRC_Trigger_Haptics-windows-x64`）。
- 推送 **`v*` 版本标签**（例如 `v1.0.0`）时，除上传 Artifact 外，还会**自动创建/更新仓库首页公开的 GitHub Release**，同时附带单独的 `EAWRC_trigger_haptics.exe` 与完整压缩包 `EAWRC_Trigger_Haptics-<tag>-windows-x64.zip`。

---

## 6. 常见问题

- **链接时报 `拒绝访问 (os error 5)`**：说明旧版 `EAWRC_trigger_haptics.exe` 仍在后台/系统托盘运行，请在托盘右键选择「退出」后重新编译。
- **提示找不到 `rc.exe`**：请在 Visual Studio Installer 中确认已安装任意版本的 Windows 10/11 SDK；`build.rs` 会自动扫描 `PATH` 与 `C:\Program Files (x86)\Windows Kits\10\bin\*\x64\rc.exe`。
- **运行时未检测到手柄**：请确认手柄已连接且使用 Xbox GIP 模式（如飞智黑武士需切至 Xbox 模式），并且系统 `C:\Windows\System32\GameInput.dll` 可正常加载。
