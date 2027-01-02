# REDMI Watch 5 eSIM (`o65m`) 开发者文档

> 本文档面向固件逆向、Canopus 原生模块开发与 CI/CD 维护者。如果你只想下载固件并日常使用手表，请阅读 [普通用户指南](USER_GUIDE.md)。

## 星历反馈样本

`rec_export` 的三个 ELPO 别名仅在用户发起的反馈上传中解析。普通录音操作和失败重试不解析星历路径。附件分类为 `ephemeris`，请将同一批的 `elpo_gps_gr.arh`、`elpo_bds.arh`、`elpo_gal.arh` 保存在独立目录，核对 GPS 起始小时、校验和及用户说明的同步来源。文件名和结构检查都不足以证明来源。不要将反馈附件纳入自动分发。

### 星历与模块回归

- Worker 写入 R2 前、核心模块发布到 GPS 目录前，分别检查 12 个时段的逐条校验和、卫星顺序和历元。结构通过不代表 72 小时定位精度已验证。对照 SP3 时单独记录 `extended_sp3_clock_svids` 和无参考钟差的区间。
- 表端使用独立的 `.o65m-swap` 回滚文件。启动恢复优先处理该文件，目标仍缺失时才恢复旧 `.bak`。目标和旧备份并存时保留旧备份。若目标深检失败且交换文件仍在，暂停替换，先导出两份文件核对。
- 运行 `bash scripts/test_module_regressions.sh` 覆盖嵌套蜂窝容器的拖动与还原、混合控件缩放、睡眠短读及星历中断恢复。运行 `node --test ephemeris_lab/test_worker.mjs` 覆盖中段损坏与卫星错位。

### 星历缓存与预热

正式站和国内代理共用 Pages 的 `/api/ephemeris/{gps,bds,gal}`。每次请求先向 Worker 发送 `HEAD`，由 Worker 检查 R2 当前对象和有效期。边缘缓存按域名、星座、起始 GPS 小时和 ETag 分开保存，最长 6 小时。命中时只需读取元数据，未命中时再下载正文，并以正文实际版本写入。固定 URL 返回 `Cache-Control: no-store`，避免下游缓存上一批。上游过期或不可用时不会回退到旧缓存。

星历 Actions 上传结束后访问两个公开入口并与本批清单比对。预热仅覆盖请求经过的节点，其他节点在首次访问时按当前版本读取。排查时可下载对应运行的 `elpo-lab-test-batch`，对最新批次执行 `python3 -m ephemeris_lab.verify_distribution /path/to/manifest.json`。若有更新批次发布，旧清单会报不匹配。

## 独立更新反馈站

手表批次按 `client_hash`、固件和核心版本、标题前缀匹配，仅合并创建后 15 分钟内仍为 `open` 的手表反馈。`client_hash` 由请求 IP 派生，共用出口的手表可能归入同组。D1 沿用原表，新增附件的 R2 键包含内容 SHA-256，以区分同名同大小的不同文件。历史卡片只在页面折叠。

本地运行 `python3 -m unittest scripts.test_build_docs_site -v`。安装 Node.js 22.13 或更高版本后，该命令还会用内存 SQLite 和模拟 R2 测试生成的 Worker。可单独运行 `node --test scripts/test_feedback_worker.mjs`。

更新 `scripts/build_docs_site.py`、`scripts/stage_store_site.py`、文档或部署工作流后，合并至 `main` 会触发 `Deploy Docs to Cloudflare Pages`。也可在 Actions 选择 `main` 手动重跑。独立文档站和商店正式站分别部署，均无需打标签。

正式站与发版共用发布队列。任务从已发布清单还原各模块对应版本的文件，另从最近的完整固件版本恢复 OTA 清单和本站托管的增量包。部署前核对线上两份清单，部署后再核对反馈页。遇到缺件、哈希或版本冲突时先检查最近一次发版和 Pages 部署结果。不要将仅含文档的目录部署到正式商店。

## 发布 Canopus 模块更新

常规发布推送稳定标签 `vX.Y.Z` 即可。CI 日志中 `plan` 的 `mode` 有三种取值。

| 模式 | 触发条件 | 执行内容 |
| --- | --- | --- |
| `verify` | 仅文档、测试、发布脚本或不改变固件构建步骤的 CI 调整 | 保留检查和适用的文档部署，跳过固件、快应用、模块及 Docker 打包，不创建 Release |
| `modules` | 仅变更已发布模块，可同时更新文档和测试 | 仅构建并校验变更模块（未涉及 `astrolink` 时跳过 Rust 工具链更新与交叉目标），发布变更的 `.canopus`、完整清单和校验文件。未变模块保留原文件和下载链接 |
| `firmware` | 固件源码、资源、快应用、构建参数、未知输入或手动触发 | 完整构建，按分区差异决定是否生成 Slim |

推送到 main 不发版。若本次推送只有维护改动，直接进入 `verify`。稳定标签始终比较上一可达的已发布稳定版与当前提交，覆盖期间的全部提交。需要更新外部 Canopus SDK、Supervisor 或 ROM 预装模块时，在 **Build & Release** 手动运行完整流程，发布时使用新标签并勾选 `publish_release`。

### 共享头文件和版本号

CI 沿模块 C 源文件和头文件中的相对路径 `#include "..."` 追踪依赖。核心版 `o65m_motion_vg.h` 影响 `o65m_core`、`music_player`、`video_player`，同名旧版头文件由睡眠模块使用。`h4_health_ui.h` 同时影响睡眠、压力和呼吸。检查 `plan` 中的 `changed`，为每个受影响模块更新 `Canopus.toml` 的 `version` 并递增 `version_code`。缺少版本更新时模块发布会中止。

### GitHub 已发布但 Pages 部署失败

在原标签的 Actions 任务中选择 **Re-run failed jobs**。CI 核对远端标签对应的提交和最新 Release，从已发布的清单恢复模块，校验文件大小和 SHA-256 后重试 Pages。不会覆盖发布文件或说明。若已有更新版本、标签已移动或文件校验失败，任务会停止，避免回滚商店。

Pages 会替换整个站点，模块版复用上一固件版的 `firmware_ota.json` 和原有 OTA 文件。旧版无快照时从线上读取清单，核对标签、文件集、大小和 SHA-256 后才部署。下一次固件发布以同时提供两个全量包的稳定版为基线，跳过模块标签。

## 一、目标硬件与运行环境概览

- **设备代号 / 固件基线**：`miwear.watch.o65m`（REDMI Watch 5 eSIM），目标固件 `3.110.078`（`vela_ap.bin` 基址 `0x605C0000`）。
- **核心硬件**：ARM Cortex-M55 r1p1（`CPUID = 0x411fd221`，ARMv8.1-M，Thumb-2 + `fpv5-d16` hard-float）、Vivante 2.5D GPU（`VG-Lite`）、Hantro G1/x170 VPU（`/dev/hx170dec` + `/dev/venc`）、GNSS `AG3335MN`（单频 L1）。
- **关键平台约束**：
  - **无 LuaLVGL 表盘运行时**：`o65m` 原生表盘仅支持静态/布局 `.bin`，Supervisor 通过 NuttX `insmod` + `u.sh` / `boot.sh` 拉起。
  - **无 WLAN / 仅 USB `adbd`**：联网走 `bt-net`（`tun0`）或 eSIM。
  - **NuttX FLAT 构建**：全系统共享地址空间，WAMR（`iwasm`）与 `/etc/ofonod.aot` 共享全局 BSS，必须使用多实例补丁（`--fix-wamr-multi-instance`）。

### 模块回归检查

在仓库根目录执行 `CANOPUS_ROOT=/path/to/Canopus bash scripts/test_module_regressions.sh`。使用 Canopus 的 `feat/o65m` 分支。CI 在模块构建前执行同一组检查。

- `o65m_core` 的主页面、诊断页和液态玻璃页分别使用 28、11、8 个节点。`test_core_settings.c` 直接链接 SDK 的 UI 构建器，逐页检查 32 个节点的上限。
- `test_brightness_island.c` 直接驱动亮度超级岛的 LVGL 回调和计时器，覆盖触点边界、31–255 映射、自动调光、写入回读、超时与销毁。拖动时每帧更新显示，连续写入间隔为 80 ms，松手立即提交。浮窗关闭后仅保留原有状态检测。固件调用依据见 `analysis/BRIGHTNESS_ISLAND_23_AUDIT.md`。
- `test_core_power.c` 使用目标包生成的头文件和模拟的 LVGL 对象、时钟、文件系统。共享前台定时器保持 500 ms，表盘空闲时每 4 次回调处理一次。息屏或表盘暂停且无前台应用时停止常规轮询，保留正在运行的 GPS、星历和录音保活任务。快应用在前台或有通知任务时每 500 ms 检查命令，空闲时每 16 秒遍历一次应用目录。蜂窝视图关闭时不读命令文件。
- 清理任务和自动星历检查分别在激活 60 秒和 90 秒后首次执行，之后间隔 6 小时。清理任务遇到未校准的实时时钟时等 5 分钟重试。星历失败后至少冷却 1 小时。两者共享 `CLOCK_MONOTONIC` 读数，失败时按实际累计的 500 ms 回调数补时。文件时间戳和提醒仍使用实时时钟。
- 实时模糊默认关闭，设置开关会同步 `/data/enable_live_blur` 和 `/data/no_live_blur`，两个文件同时存在时优先关闭。仅在表盘无遮挡时允许更新共享底图，周期为 8 秒，上一帧耗时超过 80 ms 时为 16 秒。手电筒没有已验证的页面 ID，按帧缓冲内 25 个采样点中至少 23 个近白点跳过系统模糊。通知样式只在通知页和已确认的详情根节点内处理。实机回归时请检查手电筒白屏、半滑出的通知中心、清除全部按钮和展开后的成组消息。
- 星历更新取消后等待下载任务退出。先尝试原子替换，只有文件系统返回 EEXIST 时才将当前文件移到同目录的 `.bak`。发布失败时尝试回滚，未完成的恢复会在激活和下次发布前重试。
- `o65m_core 1.5.34`（`version_code = 60`，无固件改动）：合入液态玻璃滑动流畅度与低开销补丁（`#17`/`#18`/`#31`/`#32`：通知边沿触发 restyle、小组件 `400ms` 稳定门控、应用列表 `350ms` 防抖、`1200ms` 返回稳定延迟、慢帧阈值 `40ms`）；在 `core_motion_vg.inc.c` 补回系统通知转超级岛时的 `CANOPUS_HAPTIC_DOUBLE_CLICK` 振动（`#41`）；在 `core_honeycomb.inc.c` 新增 `hc_find_icon_container()` 在 `lsub` 为空时下钻 `lroot` 真实图标容器（`#42`）。同期 `sleep_h4 2.2.4`（`version_code = 13`）支持 `view_sleep_v1` 尾部对齐流式读取并细化无数据诊断提示（`#40`）。 同版合入反馈 `#44` 三项修复：在 `core_frosted_glass.inc.c` 排除 `alipay/widget_` 与 `wxpay/widget_` 防止纯色付款卡片出现黑色边框；在 `core_motion_vg.inc.c` 将带进度条的展开态卡片高度增至 `184px`、正文容器放宽至 `56px`（进度条下移至 `112px`），并精简充电与 `core_gps_sync.inc.c` NTP 对时成功提示文案防止截断；新增 `/data/o65m_sys_vol` 持久化保存与启动恢复 `sys_vol_pct`。
- `o65m_core 1.5.32`（`v2.8.0`，`version_code = 58`，无固件改动）：在 `v1.5.30`（蜂窝视图接入已验证 LVGL 原生缩放与表冠旋转缩放 + 4 星座 ELPO 解码）和 `v1.5.31`（放开自托管 eSIM/BtNet 72h ELPO 自动更新，指向 `/api/ephemeris/{gps,bds,gal}` 并执行全量 XOR/6h 段连续性/不降级校验与原子替换，配套 `ephemeris_lab/elpo_encode.py` 与 Worker `/v2/elpo/*` 字节级对齐原厂格式 `#34`）基础上，新增亮度超级岛交互滑块与自动调光开关（`#23`）、降低表盘空闲唤醒并保护液态玻璃底图；同期 7 个独立 C 模块完成生命周期/功耗/边界加固，快应用与宿主机服务同步加固，`vib_player v1.2.0` 因 `e_entry=0` 已在 CI 与商店桥接器双重拦截隔离（`#35`），WAMR 修复偏移 0 时间戳/子进程指针别名的总线异常（`#39`）。
- `o65m_core 1.5.27`（历史节点，`version_code = 53`）曾临时移除第三方写入、定时器和旧事件 119/120。仅把旧自动续期配置迁移到 0，迁移失败依然只读。模块不删除、不恢复、不替换 `/data/user/gps/` 下任何文件。用事件 133 完整核对星座、位图、SVID 顺序、每条记录的 XOR 和严格 6h 段位。事件 134 按需将原件和遗留备份导出到 `/data/canopus/ep_{gps,bds,gal}.arh` 与 `ep_{gps,bds,gal}_bak.arh`。这些文件不走反馈日志通道，已有副本需先取走再采样。备份来源无法从格式确认，恢复走小米运动健康。云端实验流程见仓库 `ephemeris_lab/README.md`，没有表端入口。
- `o65m_core 1.5.26`（`version_code = 52`，无固件改动）：`core_eph_commit.h` 新增 `eph_decide_replace()` 与 `eph_classify_finish()`；`core_eph_sync.inc.c` 新增 `eph_validate_file_ex_mode()`（提交阶段开启 `full_check=1` 校验全部 12 段连续性、每条 72B 记录 XOR、GPS+GLO `12×56×72` 固定结构及严格 `cur_gh >= gh0`），写入前重读本地文件拒绝降级并记录 `EPH_UPGRADE_BETTER` / `EPH_REJECT_DOWNGRADE` / `EPH_REJECT_NOT_YET_VALID`；`core_gps_sync.inc.c` 细化 3 类回退原因并在每轮开始清零 `alt_gnss_present`。
- `o65m_core 1.5.25`（`version_code = 51`，无固件改动）：`core_motion_vg.inc.c` 将超级岛混色从 `143/113`（`56%/44%`）调整为 `192/64`（`~75%/25%`），并在 `mvg_island_maybe_refresh_backdrop()` 中按 `g_fg.cc_last_act_scr` 变化（600ms 节流）从 `g_fg.cc_bg_pixels` 重采样刷新，避免硬件帧缓冲自抓取递归；`core_settings.inc.c` 新增独立「液态玻璃开关」子菜单（8 节点，主页面 28 节点、诊断页 9 节点，均 `< 32`），通过 `fg_set_flag_file()` 读写 `/data/no_*` 与 `/data/fg_diag` 并即时刷新 `g_fg.*`。
- `o65m_core 1.5.24`（`version_code = 50`，无固件改动）：`core_eph_sync.inc.c` 新增 `eph_should_skip_local()`，在启动 `curl` 前校验本地 `elpo_*.arh`，若有效且 `rem_h > 24` 则跳过覆盖并写入 `EPH_SKIP_VALID`（`rem_h`、`sz`、`gh0`、`ght`）；`core_eph_control.inc.c` 将全跳过返回值视为 `EPH_ST_DONE`。`core_gps_sync.inc.c` 在探测 `/dev/uorb/sensor_gps0` 与 `/dev/uorb/gnss_info0` 的 `open_fn` 前显式清零 `*canopus_fw_errno_location()`，并新增 `GPS_FALLBACK_NTP` 日志及明确的回退灵动岛提示（未对未验证的 `gnss_info0` 结构体做读取）。
- `music_player 1.3.4` 区分用户停止和切歌期间的解码器重置。手动停止清除定时，切歌保留定时。
- `sleep_h4 2.2.2` 按有效睡眠分钟数加权计算每日心率和血氧。每项指标优先采用主睡眠，仅在缺少该项时使用小睡数据。周均值仍按有效天数计算。
- `astrolink 0.1.5` 与 Canopus 机型分支同步使用 JS_NewCFunction3。实机验证应覆盖商店内激活、冷启动及新快应用上下文中的接口调用。

## 二、核心子系统与固件补丁架构

### 1. Rust 并行打包引擎与 Python 参考实现

- **CI 主力打包器**：[`tools/o65m-pack/`](../tools/o65m-pack/) 基于 `rayon` 并行修补 `vela_ap.bin` / `vela_sensor.bin` / `vela_quickapp.bin`，零拷贝重组全部 OTA `.zip` 变体，内建 `genromfs -a 512` 校验与两级防变砖 `u.sh` 脚本生成。
- **Python 参考补丁**：[`scripts/patch_o65m_3110078.py`](../scripts/patch_o65m_3110078.py) 与 [`scripts/patch_quickapp_romfs.py`](../scripts/patch_quickapp_romfs.py) 与 Rust 引擎保持字节级一致。
- **2 变体 HyperOS 4 杂交发布架构（原 `os4_lab` 已退役合入）**：`o65m-pack build-all` 与 [`scripts/build_hybrid_private.py`](../scripts/build_hybrid_private.py) 统一只产出 2 款内置 HRV + GNSS 完整修复 + Canopus + 精简预装 + **255 KB FreeType 字体缓存 + 829 枚全量零解压热图标 + 内置 2.97 MiB 精简 OS 4 `breath.res`** 的 HyperOS 4 杂交固件（`3.110.078_o65m_os4.zip` 公开主力版、`3.110.078_o65m_os4_private.zip` 极客满血版）及符合条件的 `< 25 MiB` 增量包（`*_code_slim.zip`），已退役全部纯 OS 3 固件及冗余 `*_slim.zip` / `*_ddelta.zip`；`build_hybrid_private.py` 无损保留 `vela_ap.bin` / `vela_sensor.bin` / `vela_quickapp.bin`，替换 4 个资源分区（含红米手表 7 `q65` 全量 46 个原生 `.res` 包共 1,130 项素材，其中血氧 `432×200` / 压力 `280×280` / 心率 `368×240` 测量动画采用原生尺寸无损 LZ4→RLE 转码 + 249 帧排水动画 + `grasslte` 49 枚 OS4 桌面图标与热图标零解压）；`egmi_res_tool.py` 在打包 `vela_app.bin` 时将高频迭代的健康 `.res` 包（`breath/sleep/heartrate/oxygen/pressure.res`）固定尾置，确保前置稳定资源偏移不变。同时通过 `scripts/liquid_glass_control_center.py` 将 26 枚控制中心瓦片重绘为 HyperOS 4 Liquid Glass v2.1 水晶边框风格（含 `battery_around.bin` 边框修复），负一屏默认保留稳定的原厂 OS 3 小组件（Phase 1 OS 4 `.res` 小组件移植通过 `--port-os4-widgets` 按需开启）。底层 9 个开发运行时文件（5 个 WASM 守护进程含 `ui_boost.wasm` + `canopus_supervisor.elf` + `manager_icon.bin` + `canopus_i18n.bin` + `boot.sh.example`）统一打包为单个 `o65m_dev_runtime.zip` 分发；发布时同步提供带版本号后缀的产物别名（如 `3.110.078_o65m_os4_<tag>.zip`、`3.110.078_o65m_os4_private_<tag>.zip`、`*_code_slim_<tag>.zip` 及 `o65m_dev_runtime_<tag>.zip`），同时保留原有无后缀文件名以兼容自动更新与既有链接。
- **发布与基线**　推送固件标签或从该标签运行发布流程。从分支手动发布时填写独立的 `release_tag`，例如 `v1.6.3`。工作流拒绝覆盖其他提交的标签。手动运行且未勾选 `publish_release` 时，仅构建和测试，不发布固件、Pages 或容器镜像。`python3 -m scripts.release_ota` 只使用历史中已有正式 Release 的同名档位全量包。构建报告与 ZIP 的 SHA-256 一同校验，Pages 和 Release 共享 `resource_base_tag` 与 `resource_mode`。四种状态为 `delta`（含差分）、`unchanged`（沿用基线资源）、`omitted`（超限省略）、`unverified`（未取得基线）。后两种情况请用全量包更新资源。
- **商店安装状态**　桥接器核对 `/data/canopus/inbox/` 内同一代的 `.ko` 和 `.cmi`（无后缀、`.b` 或 `.c`）。临时文件不计入安装记录。替换模块时先确认 INSTALL，再请求 REMOVE。若旧模块需要重启才能移除，则仅设置新模块的启用意图，返回重启提示。
- **OTA 首启覆盖自洁（`/quickapp/.rom_rev` + NSH `cmp`）**：打包器在 `/quickapp/.rom_rev` 写入本次内置 ELF/WASM/图标的 16 位 SHA-256 指纹。每次开机 `u.sh` 通过 NuttX NSH 内置 `cmp /quickapp/.rom_rev /data/.rom_rev` 检测固件版本变化：仅在刷入新固件的首次开机自动清除 `/data/canopus/{supervisor.elf,cpc_boot_init.wasm,canopus_store_bridge.wasm,manager_icon.bin,i18n.bin}` 与 `/data/quickapp/files/com.hrv.o65m/hrv_daemon.override.wasm` 并更新 `/data/.rom_rev`；同版本常规重启不动 `/data`，从而同时保证 OTA 更新不被旧残留遮蔽且保留开发期热覆盖调试能力。

| 补丁项 | 目标镜像与地址 | 核心改动 |
| :--- | :--- | :--- |
| 应用/表盘数量与空间门槛 | `vela_ap.bin` (`watchface/data.c` 等) | 数量上限 `20 → 256`；空间保留 `350 MiB (0x15e00000) → 32 MiB` |
| Canopus 代码执行放行 | `vela_ap.bin` (`xr_mpu_init @ 0x60f5e2d4`) | 清除 MPU Region 1 `XN + PXN`，允许 `insmod` 动态装载 `ET_REL` 模块 |
| WAMR 多实例防冲突 | `vela_ap.bin` (`0x607e2750` / `0x607d1898`) | `wasm_runtime_destroy` 打桩 `bx lr` + 幂等初始化跳板，保护 `/etc/ofonod.aot` 与 eSIM |
| 快应用 GPS 零值过滤修复 | `vela_ap.bin` (`sensor_gps_topic_cb @ 0x60D699A0`) | NOP 4 处 `< FLT_MIN` 分支（12 B），保留经纬度零值与 6 项 `NaN/Inf` 检查 |
| 海拔刷新 & EPO 修复 | `vela_ap.bin` (`0x60D69AE0`) / `vela_sensor.bin` | 解除静态海拔缓存锁死；修复 `gnss_epo_6h_aiding` 重复打开与 FD 泄漏 |
| `/quickapp` ROMFS 精简 | `vela_quickapp.bin` | 清理 17 个冗余轻应用与 3 个重复包（省约 `6.49 MB`），禁用 `onetrack` 遥测，预内置上游 `canopus_supervisor.elf` 与 `canopus_i18n.bin` |
| 离线日志与调频/RIL 日志静音 | `vela_ap.bin` (`rc.sysinit @ 0x616EE5E3`、`dvfs_cpufreq_notifier @ 0x60F6374A`、`rcS @ 0x616EEB61`) | 注释 `offline_log start &`（消除 `log_service` 每次 `/dev/kmsg` 唤醒调用 `fsync()` 及 5 MB `gzip`）、NOP 调频 `syslog()`（`00 bf 00 bf`）、全线 `OFONO_RIL_TRACE=0`；`os4` 与 `os4_private` 均保留 `power_log`（`/data/log/power/tdp*.log`）用于实测续航（仅传 `--disable-power-log` 时才禁用） |
| 低功耗休眠基线收口（`v2.1.2+`） | `vela_ap.bin` + `Canopus (feat/o65m)` | 实测 `pm_ap.c`（`0x60FF9D6A: cmp r0, #0x65`）存在 `10.1 ms`（101 ticks）AP 深睡门槛；Supervisor 已将 10 ms libuv 定时器改为事件驱动 + 250/1000 ms 低频，同时固件移除 `qapp_bg_keepalive` / `qapp_bg_timers` / `ui_poll_8ms` / `hr_broadcast_bg` |

#### 同档增量与 HRV 版本

- 发布入口为 `python3 -m scripts.release_ota`。先核对同档上一个正式全量包的 GitHub SHA-256，再比较七个分区。未变化的分区跳过。QuickApp 在压缩补丁较小时用 DDELTA50，AP、Sensor 有变化才整分区写入。四个资源分区用差分。无变化、缺少基线、达到 25 MiB 时都不发布 Slim。下载损坏、出现未支持的分区变化时停止构建。
- CI 按发布附件大小发送明确起止位置的 HTTP Range 请求，读取历史 ZIP 目录的长度和 CRC32。沿同档版本向前回溯，读取失败或指纹不连续就停止。`code_compatible_from_tags` 与 `resource_compatible_from_tags` 分别用于排查兼容性，只有交集 `compatible_from_tags` 可用于选包。完整版本的兼容性无法证明某块手表的实际分区状态。
- 下载站 `/ota/manifest.json` 中的 `base_partitions` 包含源镜像长度和 SHA-256。用下面的命令检查同档来源全量包或一份本机导出的分区文件目录。目录应含 `vela_ap.bin`、`vela_sensor.bin`、`vela_quickapp.bin`、`vela_app.bin`、`vela_font.bin`、`vela_misc.bin` 和 `vela_system.bin`。对分区快照仅校验有效镜像长度。此命令不连接手表，无法替代实际设备的基线确认。设备端按块写入，不提供跨分区回滚。
- HRV 的版本由 `hrv_quickapp/src/manifest.json` 独立管理。修改应用源码或依赖时更新 `versionName` 并递增 `versionCode`。相同版本且输入匹配时复用上一版已签名 RPK 并验证摘要。需要轮换签名或升级构建环境时也请提升应用版本。

```bash
python3 -m scripts.check_ota_base manifest.json 3.110.078_o65m_os4_code_slim.zip previous/3.110.078_o65m_os4.zip --from-tag v2.0.9 --variant os4
```

### 2. WAMR 原生守护进程与调试桥

**指针参数与 [Feedback #39](../analysis/IWASM_BUSFAULT_39_AUDIT.md)** — 开启边界检查时，WAMR 可将偏移 0 转为线性内存首地址。读取时间与启动子进程请使用 [o65m_wamr.h](../debug_bridge/o65m_wamr.h)，为时间戳提供独立的 64 位存储，显式传入空的参数和环境向量。重建后运行 `node scripts/test_iwasm_busfault.js` 离线检查实际 WASM 导入参数。

利用固件内置 `iwasm` 导出的 691 个原生 C / POSIX / Socket / `posix_spawn` / `insmod` 符号（源码位于 [`debug_bridge/`](../debug_bridge/)）：

- `hrv_daemon.wasm`：独立沙箱 HRV 后台引擎（默认 `ch_mode=1` 单通道低功耗 PPG、可切 `ch:12` 双路融合；默认 `sched_mode=3` 节能策略：睡眠 `30 min` / 清醒 `60 min` 并保留 `10 min` DailyHR 整点搭便车对齐；息屏空闲态改用单路 `screen_status0` `poll()` 零唤醒等待，亮屏 `500 ms` 轮询，仅亮屏执行历史同步与每秒刷写 `live.json`，`ppg_open_err` 退避 `10 min`，息屏采样批读间隔 `400 ms`；仍严禁对多路传感器 latched uORB 使用 `poll()`）。
- `cpu_freq`（v2.0.1，Canopus 商店独立模块）：已将原 `ui_boost.wasm` 的亮屏持续升频与 1.8 s 唤醒预提频完整迁移至 Canopus 原生模块（直接调用内核 `cpufreq_qos` + `CANOPUS_BUS_TOPIC_SCREEN`，息屏零唤醒、100% eSIM 安全），两款固件均不再内置 `ui_boost.wasm`。
- `canopus_store_bridge.wasm`：监听 `canopus_store`（`v1.3.3`）暂存目录，经 `/dev/canopus` CPC2 协议完成模块安装、旧冲突模块自动清理、禁用/卸载与 `mass_install`；并承接表端 eSIM 增量固件 OTA 暂存（30% 电量门禁、`reqId` 竞态防重、分片 SHA-256 校验期间主动让出 CPU 防阻塞 UI/BLE、以及原子重命名落盘）。商店默认采用三级回退源：`store-cf.luomu-theend.xyz`（国内反代）→ `canopus-store-o65m.pages.dev`（Cloudflare Pages）→ GitHub Releases。
- `debug_agent.wasm` + [`debug_bridge/debug_server.py`](../debug_bridge/debug_server.py) + [`debug_quickapp/`](../debug_quickapp/)（v1.3.4）：经 `bt-net` 主动出站的按需唤醒反向 TCP `ap>` root 终端（开机默认待命休眠、零蓝牙唤醒，可通过快应用写入 `debug_cmd.txt` (`wake`/`sleep`) 一键切换并读取 `debug_status.json` 实时状态；可选 `auto_connect` 开启开机自连；活跃态息屏 `poll(-1)` 零唤醒挂起、亮屏 `5s×3 → 15s → 30s → 60s` 指数退避、连续 5 分钟不可达自动回休眠）。

## 三、Canopus `o65m` 原生模块开发

上游移植分支维护在 [xxvinciaxx/Canopus (`feat/o65m`)](https://github.com/xxvinciaxx/Canopus/tree/feat/o65m)，完整 API 与约束详见 [CANOPUS_O65M_MODULE_DEV_GUIDE.md](CANOPUS_O65M_MODULE_DEV_GUIDE.md)。

### 1. 关键 ABI 与构建约束

- **工具链与入口**：Cortex-M55 / Thumb-2 / `-mfloat-abi=hard` / `-ffreestanding`，`ET_REL` 通过 `scripts/canopus_supervisor_sections.ld` 与 `patch_et_rel_entry` 将 `e_entry` 指向 `module_initialize | 1`。
- **UI 与启动器**：
  - `s_ui_entry.label` 不得超过 `CANOPUS_UI_ENTRY_LABEL_MAX = 24` 字节（超长返回 `-20`）。
  - 通过 `ctx->launcher->register_app`（`pages = NULL, page_count = 0`）可直接将 Managed UI 模块注册到手表桌面启动器。
  - 原生资源文件统一采用 LVGL v9 `magic=0x19, cf=0x0a`（I8 调色板）或 `cf=0x10`（ARGB8888），通过 `Canopus.toml` 的 `[resources] files` 随 `.canopus` 打包至 `/data/canopus/m.<id>/`。
- **ABI 2 模块生命周期约定（`o65m`）**：
  - `o65m` Supervisor 激活模块时直接调用 `descriptor->activate(ctx)` 而不调用 `prepare(ctx)`；所有依赖非零默认状态（如 `ipc_timer_id = -1`、`ipc_enabled = 1`、`volume_pct = 80`）的模块必须在 `activate()` 入口做幂等 `if (!prepared) prepare(ctx)` 初始化（参考 `video_player v2.1.2+`）。
  - `mediad` (`movie_async@Video0`) 在网络流 `avformat_open_input` 探测时默认 `probesize=5,000,000`（5 MB），与 `vpu5m` 叠加会触发 `mm_heap/mm_malloc.c:330` OOM panic；网络流必须显式注入 `probesize=262144`、`analyzeduration=1000000`（参考 `video_player v2.1.3+`）。
  - 亮屏与电源锁 ABI（`o65m 3.110.078`）：亮屏必须调用公开封装 `screen_turn_on(const char *tag, uint32_t source)`（`0x60F0BB01`，`source = 26`），切勿直调内部 `0x60F0A5E0`（否则会无条件递增泄漏 `g_screen.refcount`，导致常亮且遮盖息屏失效）；`wakelock_create`（`0x60F0498D`）原型为 `void *wakelock_create(uint32_t level, const char *tag)`（保持亮屏 `level = 6u`）（参考 `video_player v2.1.4`）。
- **全模块功耗、异常唤醒与收益比审计基线**：详见 [CANOPUS-POWER-WAKEUP-AUDIT.md](../analysis/CANOPUS-POWER-WAKEUP-AUDIT.md)。`sleep_h4` / `rec_export` 已实现空闲零轮询；后续新模块严禁无条件常驻打开传感器 uORB 或设置 `< 300 ms` 空转轮询。
- **离线资源落盘机制（已移除 `ReFetch`）**：
  - `Canopus` 已移除慢速联网下载的 `ReFetch`，改由 `.canopus` `[resources]`（`STAGE_RES_*` 蓝牙 L2 直推）及支持 Lua 表盘机型的 `canopus package --installer` 8 KB 分块流式落盘承接。
- **HyperOS 4 四合一核心引擎（`o65m_core v1.5.34`，统一取代已下架的独立 `frosted_glass` / `motion_vg` / `notify_bridge`）**：位于 [`canopus/modules/o65m-core-o65m/`](../canopus/modules/o65m-core-o65m/)，将三大核心基础能力与只读 HRV 状态合并为单个 Canopus ABI v2 模块，共享**单一 `500 ms` 亮屏定时器**并通过 C 内部函数直接调用（消除跨模块 `/tmp/motion_vg.abi` 跳转），同时保留导出 `/tmp/frosted_glass.abi` 与 `/tmp/motion_vg.abi` 向后兼容 `sleep_h4`。商店安装时由 `canopus_store_bridge` 自动经 CPC2（`CMD_DISABLE=4` / `CMD_REMOVE=5`）清理旧版独立模块，且模块内建运行时冲突退让保护（原三独立模块已从商店下架，源码目录仅保留归档）：
  1. **Q12 实时液态玻璃子系统**（`core_frosted_glass.inc.c` + `o65m_frosted_glass.h`）：LVGL `S:` 白名单拦截 `gaussian_blur_1/2.bin` 与 `S:/frosted/{screen,card,light,heavy}.bin`（支持 `/data/no_frosted_sys` 开关）+ `/tmp/frosted_req.txt` → PNG 快应用桥接。详见 [O65M-FROSTED-GLASS-PIPELINE.md](../analysis/O65M-FROSTED-GLASS-PIPELINE.md)。
  2. **VelaMotion 60 FPS 硬件矢量与灵动胶囊子系统**（`core_motion_vg.inc.c` + `o65m_motion_vg.h`）：Vivante VG-Lite 矢量形变、可打断阻尼弹簧、`show_pill` / `show_pill_ex` / `update_pill_text` / `dismiss_pill`、`show_breath_viz` / `show_gauge_viz`；系统 uORB 充电/高心率监听默认关闭以保续航（可在面板开启）。**反馈 #1 修复说明（仅更新 `o65m_core` 模块与文档，无固件改动，无需重刷）**：
     - 媒体活态岛文本刷新：提取共用 `mvg_format_media_buffers()` 与 `mvg_refresh_media_island_text()`（展开态标题统一按 `9u` 截断，避开右上 `×` 按钮）；`mvg_poll_media_live_island()` 中 `track_changed` 同时比对 `media_last_title` 与 `media_last_artist`，切歌及 `MVG_MEDIA_STATE_PAUSED` 状态切换均同步刷新 `pill_sub_buf` / `pill_sub_label`（` · 正在播放` / ` · 已暂停` 与 `♪ ` / `‖ `）及 `pill_body_scroll` 可见性。
     - 超级岛动画流畅度与可打断性：`pill_sp_h` 由 `O65M_SPRING_BOUNCY` 调整为与宽/纵坐标一致的 `O65M_SPRING_LIQUID`，抑制纵向过冲抖动；`mvg_island_on_body_click()` 在 `pill_closing` 期间不再丢弃点击，而是保留当前弹簧速度平滑反向 retarget 至 `MVG_ISLAND_COMPACT` / `MVG_ISLAND_BANNER`；`mvg_state_t` 新增整型布局缓存（`pill_last_w` / `pill_last_h` / `pill_last_y` / `pill_last_prog` / `pill_last_exp` / `pill_last_show_prog`，于 `mvg_close_pill()` 重置），在 `mvg_island_apply_layout()` 跳过参数未变的重复 LVGL 样式与布局调用，并通过 `child_align_changed`（仅在 `h`、`expanded` 或 `show_prog` 变化时）门控 `pill_badge` / `pill_label` 重新对齐。
     - 反馈 #2 收尾抖动修复（`o65m_core v1.4.4`）：新增 `mvg_round_i32()` 替代 `mvg_pill_tick()` 中的 `(int32_t)` 截断；仅针对超级岛像素空间弹簧微调阻尼与收敛阈值（`pill_sp_w.damping = 24.0f`，`pill_sp_h/y.damping = 26.0f`，`epsilon = 0.40f` px），不改动 `o65m_motion_vg.h` 与归一化 `[0, 1]` 弹簧调用方。
     - 媒体超级岛缺字方块修复（`o65m_core v1.4.5`）：移除 `mvg_format_media_buffers()` 中手表 MiSans 字体缺失的 `♪`（`U+266A`）与 `‖`（`U+2016`）前缀，直接配合左侧紫色圆点展示歌名（单行截断上限提升至 `10` 字符）。
     - 零遍历快应用 IPC 快路径（`o65m_core v1.4.6`，`version_code = 15`）：保持全目录 `opendir` 发现扫描为 `4.0 s`（`NB_SCAN_DIV = 8`）不变，同时在其余 `500 ms` 亮屏拍中仅对已追踪包（`g_nb.pkgs`）与内置 SDK 包（`com.canopus.store` / `com.hrv.o65m` / `com.dbg.o65m`）执行单次直查 `open("notify_cmd.json")`，消除 4 秒冷等且不增加 `opendir` 扫盘或息屏唤醒；配套 `o65m_core_sdk.js` 新增 `findCachedGlass()` 缓存预显与 `ACK_POLL_MS = 80 ms`，`canopus_store v1.2.2` 首帧即显示液态玻璃并无闪烁切换 ping-pong 槽位。
     - HyperOS 4 控制中心 60 FPS 动画管线与表盘毛玻璃（`o65m_core v1.4.13 ~ v1.5.0`，`version_code = 26`）：`v1.4.13 ~ v1.4.14` 禁用有缺陷的 `112×128` 负一屏小部件 `S:` 拦截（消除左上角蓝块花屏）、修复超级岛毛玻璃描述符缓存并清除切换时的黑色小胶囊重影；`v1.5.0` 复刻 HyperOS 4 控制中心 60 FPS 下拉/收起动画管线与表盘预渲染毛玻璃背景，配合 26 枚 Liquid Glass v2.1 控制中心瓦片与 `battery_around.bin` 边框修复，实现流畅且零花屏的桌面/控制中心体验。
     - 结构诊断一键上报接入（`rec_export v1.7.5`，`version_code = 24`，无固件改动）：在 `rec_export.c` 的 `REC_FB_MASK_CANOPUS` 枚举与 `rec_build_path()` 映射中新增 `/data/honeycomb_diag` → `log_canopus_honeycomb_diag.log` 与 `/tmp/fg_diag.txt` → `log_canopus_fg_diag.log`；不存在时自动跳过，且上传文件名符合服务端 `log_canopus_*` 与 `.log` 白名单，服务端无需修改。
     - 启动器祖先链防护与生命周期 UAF 热修（`o65m_core v1.5.22`，`version_code = 58`，无固件改动）：在 `core_frosted_glass.inc.c` 的 `fg_clear_ancestor_chain()` 中增加 `cur != lsub` 硬拦截，禁止异步修改 `FW_LAUNCHER_SUB_PTR` 样式；在 `fg_launcher_bg_detach()` 中将 `lv_obj_remove_event_cb()` 收入 `hooked == lroot_now` 分支，并在 `fg_launcher_bg_sync()` 切换 `lroot` 时不再对旧 `launcher_lroot_hooked` 调用 `lv_obj_remove_event_cb()`，消除启动器销毁/重建窗口的悬空指针访问风险。
     - 主屏蜂窝应用视图 MVP（`o65m_core v1.5.20`，`version_code = 56`，无固件改动）：新增 `core_honeycomb.inc.c`（纯 C99 + Cortex-M55 FPU，零 malloc、零 `__aeabi_*`），实现 1..60 应用紧凑六边形轴向坐标簇（30 应用构成 `1+6+12+11` 完美簇）、面向 `432×514` 竖长屏的非对称椭圆径向衰减（`ry > rx`）与角落收拢淡出，并复用 `o65m_motion_vg.h` 的 `o65m_spring_t` 驱动拖拽跟随（`SNAPPY`）、惯性回弹（`LIQUID`）与缩放档位震动（`CANOPUS_HAPTIC_TICK`）。默认受 `/data/enable_honeycomb` 控制（仅开启后每 4 秒读取 `/tmp/honeycomb_cmd.txt` 的 `on|off|diag|zoom` 命令与 `/data/honeycomb_diag` 诊断导出，及 Canopus Manager 原生开关），路线 A 原地重排仅使用已验证 LVGL API（保留原厂子项 `CLICKED` 启动回调），并复用现有 `96×112` Q12 双缓冲模糊底图。仓库尚无原厂设置「应用视图」菜单、`lv_obj_set_pos`、`lv_image_set_scale`、`lv_obj_set_style_transform_scale` 与表冠编码器符号，相关占位宏默认 `0u`（未编造任何固件地址）。
     - 默认开启 GNSS 补丁预设与 eSIM NTP 诊断日志（`o65m_core v1.5.18`，`version_code = 54`，含固件工具改动）：`tools/o65m-pack/src/ap_patch.rs` 中 `ApPatchOptions::preset_all()` 将 `fix_gnss_altitude` 与 `fix_gnss_epo` 均设为默认 `true`（与正式发布变体 `Os4Clean`/`Os4Private` 保持一致）；`core_gps_sync.inc.c` 新增线程安全的 DNS/NTP 分步结果与 `errno` 采样，统一在 UI 线程输出 `NTP_DNS`、`NTP_TRY` 与扩展后的 `NTP_DONE`（含 `elapsed_ms`、`before`、`utc`、`delta`）至 `gps_diag.log`，并修复 `gnss_info0` 探测改用 `canopus_fw_close()`。
     - 小组件毛玻璃各向异性圆角掩膜与 GPS `gnss_info0` 探测（`o65m_core v1.5.17`，`version_code = 53`，反馈 #22 / #21，无固件改动）：`core_frosted_glass.inc.c` 新增纯整数椭圆圆角掩膜 `fg_apply_rounded_corner_mask_ex()`（保留 `fg_apply_rounded_corner_mask()` 兼容封装），对 `112×128` 拉伸至 `416×200` 的 `FG_VAR_WIDGET` 卡片改用 `rx=11 / ry=26` 补偿半径（对应约 `40.9 × 40.6 px` 原生圆角）；`core_gps_sync.inc.c` 在 `/dev/uorb/sensor_gps0` 打开失败后按只读非阻塞探测 `/dev/uorb/gnss_info0`、记录 `GPS_ALT_OPEN` 与 `alt_gnss_present` 后立即关闭句柄并回落阿里云 NTP（未对未验证的 `gnss_info0` 结构体布局做假设读取）。
     - 星历更新源优先级与完整性校验加固（`o65m_core v1.5.15`，`version_code = 51`，反馈 #16，无固件改动）：调整 `core_eph_sync.inc.c` 为直连源 `download.sxsznb.cn` 优先、中转代理 `canopus-store-o65m.pages.dev` 兜底，并将单次 `curl` 超时收紧至 `--connect-timeout 8 --max-time 20`（`EPH_FILE_TIMEOUT_TICKS = 48`）以避免冷缓存长时间卡死；同时强化 `eph_validate_file()`：新增 BD/GAL 72 字节头 XOR 校验与 `popcount` 卫星数 × 12 段精确文件大小核对、GPS+GLONASS 12 段完整性校验，以及文件末尾 72 字节记录的 XOR 与 GPS 小时跨度（`>= 60h` 且 `<= 72h`）校验，确保异常或截断下载不会覆盖 `/data/user/gps/` 下已有可用星历。
     - 通知超级岛正文宽度同步与左右边距优化（`o65m_core v1.5.14`，`version_code = 50`，反馈 #15，无固件改动）：修复 `mvg_show_island_ex()` 将 `pill_sub_label` 硬编码为 `336px`（宽于滚动容器 `pill_body_scroll` 的 `298px`）导致横向溢出、需要左右滑动阅读的问题；展开态 `pill_body_scroll` 改为 `sw = iw - 48`（左右各留 `24px` 边距，`336px` 卡片内可用宽 `286px`），在 `mvg_island_apply_layout()` 中动态将 `pill_sub_label` 的 `MVG_STYLE_WIDTH` 同步为 `sw`（初始值同步为 `286px`，本地媒体模式同步为 `286px`）。
     - 超级岛圆角毛玻璃裁切修复（`o65m_core v1.4.10`，`version_code = 19`）：修复 `pill_blur_img`（原全幅 `384×300` 不透明矩形）在部分渲染路径下未被父容器 `clip_corner` 裁切、导致超级岛呈现直角正方形并遮盖圆角描边的问题；新增纯整数 `mvg_render_pill_blur_rounded()`，按实时 `iw × ih` 与圆角 `ir` 从 `108×128` 缓存直接采样并写入 1 px 抗锯齿圆角 Alpha 掩膜，图像在 `inner` 内固定 `(0, 0)` 对齐，彻底杜绝溢出。同步在 `scripts/port_q65_assets.py` 为天气背景引入 `MEDIANCUT` + Floyd-Steinberg 抖动量化（消除天空色块断层）及分天气云层 Alpha 柔化/对比系数（`clear`: `0.65/r=1.6`，`cloudy`/`native`: `1.18/r=1.8`，其余: `1.0/r=1.4`，需下一版固件重打包生效）。
     - 零轮询系统版本追踪（`o65m_core v1.4.9`，`version_code = 18`）：新增 `core_fw_version.inc.c`，在激活及打开面板时按需只读 `/quickapp/.fw_version`（由 `o65m-pack --fw-tag/--fw-variant` 与 `scripts/release_ota.py` 写入，`tag=<tag>\nvariant=<variant>\n`，不计入 `/quickapp/.rom_rev` 哈希；当某档位的 7 个受控分区与上一已发布版本字节一致时，`release_ota.py` 保持上一版 `fw_tag` 以避免产生冗余 `*_code_slim.zip`）。旧版未标记固件回退扫描 `/etc/init.d/rcS`（`com.dbg.o65m/boot.sh` → `os4_private`、`/quickapp/u.sh` → `os4`）或 `/quickapp/.rom_rev`。
     - 静音状态轮询 4 字节栈对齐修复（`o65m_core v1.4.8`，`version_code = 17`）：`mvg_poll_system_status_island()` 中的 `mute_buf[8]` 增加 `__attribute__((aligned(4)))`，避免 `FW_SYS_STATE_GET`（`0x60b52d4c`）执行 `stm.w r4, {r0, r1}` 时在 Cortex-M55 上触发 `UNALIGNED UsageFault`。
     - 超级岛 2.0 全面进化与社区反馈 #1 / #5 闭环（`o65m_core v1.4.7`，`version_code = 16`）：
       1. **实时毛玻璃胶囊背景**：在 `mvg_show_island_ex()` 创建 `pill_box` 前先直调 `fg_api_capture_and_blur()` 截取并模糊底层画面，经 4× 双线性升采样与黑曜石半透明着色写入临时 `384×300` VG-Lite PSRAM 缓冲（`pill_blur_buf`，于 `mvg_close_pill()` 立即释放），挂载于 `pill_inner` 底层并开启 `MVG_STYLE_CLIP_CORNER = 1` 随每帧弹簧坐标精准对齐。
       2. **直觉手势与更顺滑可打断弹簧**：接入 `3.110.078` 实测 LVGL v9 输入接口（`0x60a0a921` / `0x60a0a961`），支持下滑展开、上滑收起、收起态再上滑关闭，并微调 `stiffness = 280.0f` / `damping = 26.0f` / `epsilon = 0.25f`。
       3. **静音 / 音量 / 亮度系统状态弹岛**：复用现有 `500 ms` 亮屏拍直读 RAM 状态（`0x60f0b38d` / `0x609f9b15` / `0x60b52d4d` key=4），零新增定时器、息屏零唤醒，可通过 `/data/no_status_island` 或面板开关关闭。
       4. **双击媒体岛直达系统音乐 & 快应用媒体协议**：双击媒体岛（`<= 420 ms`）通过 `0x61a7cb30+4` 打开 `com.xiaomi.wear.media`（`0x00150000`）或拉起快应用播放器；`core_notify_bridge.inc.c` 新增 `op: "media"` 协议，`o65m_core_sdk.js` 新增 `updateMediaIsland()` / `clearMediaIsland()` 支持 `0..100` 实时音乐进度条（注：原厂蓝牙音乐结构体 `0x61b8a1c8` 无播放时长/进度字段，故系统蓝牙音乐不显示假进度条）。
       5. **音乐图标视觉尺寸修复（固件资源侧）**：`scripts/port_q65_assets.py` 新增 `DIFF_DIM_GLYPH_MATCH` 与 `transcode_q65_match_o65m_glyph_box()`，按原版 `o65m` `media.res` 非透明字形边界框等比缩放 `q65` 播放/暂停/切歌/音量加减图标（修正 ~1.45× 视觉偏大问题），随下一版固件构建生效。
  5. **隐藏原生截屏与可选三连击触发子系统**（`core_screenshot.inc.c` + `scripts/shot_raw_to_png.py`）：复用 `o65m_core` 单一 `500 ms` 亮屏定时器与 `fg_get_active_fb()`，按 8 KB 分块导出原生 `432×514` `/tmp/shot.raw`（16 字节 `O65S` 头 + 原始像素，无缩放无模糊），支持 `/tmp/o65m_shot.cmd`（`1` / `delay=N` / `burst=N`）及默认关闭、由 `/data/enable_shot_tap` 启用的 `/dev/uorb/sensor_accel0`（25 Hz 有界非阻塞读取，重力无关增量 `|Δx|+|Δy|+|Δz| > 12.0 m/s²`、`160 ms` 防抖、`1500 ms` 三击窗口、`2500 ms` 冷却）；宿主机用零依赖 `scripts/shot_raw_to_png.py` 无损转 PNG。
  3. **快应用托管通知桥子系统**（`core_notify_bridge.inc.c` + `notify_client.js`）：详见 [NOTIFY_BRIDGE_O65M_PROTOCOL.md](NOTIFY_BRIDGE_O65M_PROTOCOL.md)。File IPC 托管定时通知与实时倒计时胶囊，直接 C 内联调用 `mvg_api_show_pill_ex`，点击胶囊调用 `quickapp_launch_app`（`0x60A49E85`，`fp=NULL`）唤醒快应用路由直达。
  4. **内置 HRV 只读状态摘要**（`core_hrv_reader.inc.c`）：后台零轮询，仅在打开 `o65m_core` 面板时按需读取固件内置 `hrv_daemon.wasm` 落盘的 `/data/quickapp/files/com.hrv.o65m/hrv_history.jsonl` 最近一条完整 RMSSD 记录。读取器按守护进程的 384 字节行缓冲区处理跨块记录，忽略未写完的末行，并兼容 `bpm` 和旧版 `hr` 字段。
- **HyperOS 4 风格原生前端与 Rust/音频扩展模块**（位于 `canopus/modules/`）：
  - `sleep-h4-o65m`（`sleep_h4 v2.2.4`）、`pressure-h4-o65m`（`pressure_h4 v1.1.0`）、`breath-h4-o65m`（`breath_h4 v1.1.1`）：共享 `h4_health_ui.h`，其中 `sleep_h4 v2.2.3` 解析原厂 `view_sleep_v1` + `<YYYYMMDD>_stage_for_ui`（含 7 天睡眠趋势与 V6 JSONL 快照导出）、流式切片 `hrv_history.jsonl` 聚合昨夜睡眠 HRV，并内置 60s 手动测量与本地 Docker (`POST /hrv-export/daemon-sync`) 局域网导出，空闲零轮询。
  - `astrolink-o65m`（`astrolink v0.1.5`，Rust，`version_code = 51`）：为快应用提供 BLE 设备发现与双向 L2CAP LE CoC 通信；`v0.1.3` 修复 `qjs/legacy.rs` 在商店打开时因检测到活跃快应用返回 `-1104` 以及开机早启 `*D_FRAMEWORK == 0` 返回 `-1101` 的激活失败问题。
  - `bandauth-o65m`（`bandauth v1.3.4`，Rust，`version_code = 15`）：qihe114514/BandAuth 的 o65m 移植，纯 Managed UI 声明式界面（首页分页列表/详情/删除确认/关于，1 秒定时器仅页面可见时运行且内容变化才重绘；v1.0.0 的 Aeris UI 渲染因真机卡顿已移除），Managed UI + 启动器注册（照 `sleep-h4-o65m`；v1.2.7 起启动器图标为自带资源 `resources/bandauth_launcher.bin`，128×128 LVGL I8 索引色、圆外透明，由模块 `tools/make_launcher_icon.py` 从上游 logo 转换，`[resources].files` 打包、注册路径 `/data/canopus/m.bandauth/bandauth_launcher.bin`，定义变更覆盖安装时可能 `ERR_BUSY` 需重启生效），模块 id 与同步协议保持上游不变以兼容 AstroBox 管理器，插件补传的服务图标以 IMAGE 节点显示（v1.2.0 首页横排图标因图标传输失败在 v1.2.1 回滚；传输修复后 v1.3.0 恢复：每行横向 section = 52×52 图标/占位 + action 行（服务名/账号，不显示验证码），每页 6 条，含状态倒计时自绘白条与「更多」设置入口 worst-case 29 节点；v1.3.1 起外层 section 自绘圆角卡片（416 宽、背景色+圆角、16px 内边距）把图标包进框内，内层 action 行背景透明（`CANOPUS_UI_COLOR_TRANSPARENT`）保留点击与箭头，账号显示去掉「服务名:」前缀（仅显示层）；图标存在性打开/同步时按服务去重读回检查并缓存位图）。真机上图标上传曾在最后一包被拒绝（保存数 0，条目存储的 sync+rename 却正常），v1.2.1 起图标收尾做防御性处理：sync 尽力而为、rename 失败时删旧目标重试再不行复制兜底、已保存判定改为读回文件校验文件头与精确长度而非 stat 大小，条目存储的 sync 同样容错；协议 wire 格式不变。GPL-3.0 许可文件随模块分发。图标修复已真机确认（管理器显示已有 6 个、详情页图标显示）；v1.2.2 详情页文字改为居中 TEXT 节点（定宽估算 + align=CENTER），图标节点未动；v1.2.2 真机验证码显示不全（MiSans 数字进宽约 0.63em，旧估算偏小致换行裁剪），v1.2.3 按真机照片校准进宽估算，验证码在宿主声明 CAP_FONT 时用 font_px=44 放大（o65m 目标包已绑定原生字体生命周期符号，运行时查 capabilities，不支持则回退 TITLE），类型行恢复 status_row，剩余时间加进度条（v1.2.3/v1.2.4 用 PROGRESS 节点，但宿主把 foreground_rgb 写成样式属性 88 且 selector 为 0，只到主部件、不到 LVGL bar 的 indicator 填充段，真机填充始终是固件主题蓝；v1.2.5 改为嵌套 section 自绘 300×10 圆角小条，深灰轨道 + 白色填充，填充宽=总宽×剩余/周期）。v1.2.5 同时按真机照片量得的 44px 数字进宽（约 0.60em）校准验证码定宽估算，修正居中偏左；真机确认小条生效，但剩余秒数行在 20 多秒时末字换行（CJK 实际进宽为整字 24px、宽数字超出估算），且验证码右移过头，v1.2.6 给剩余行定宽盒加 36px 余量并以 margin_left 等量补偿保持视觉居中（宿主居中公式下字形原点不变），验证码数字系数由 600‰ 回调至 618‰（约左移 3px），用户已确认 v1.2.6 详情页定版。v1.3.0 另在打开期间 30 秒周期翻转时经 o65m_core 超级岛 ABI（`/tmp/motion_vg.abi` 描述符校验 magic/version/checksum 后调 `show_pill`，照 `sleep-h4-o65m` 先例每次重新 discover 不缓存指针，缺失静默降级；Rust 侧 `src/pill.rs` 以 repr(C) 复刻至 show_pill 的前缀布局，整数/指针参数不跨浮点 FFI），详情页账号行与剩余秒数行加 12px 间距，关于页加「移植 FedruaryXD」（v1.3.1 改「项目移植」）；v1.3.1「更多」加设置页，超级岛提示改为 stock switch_row 开关（照 o65m_core 功能开关页，`UI_EVENT_VALUE_CHANGED`），默认关闭，状态存模块数据目录 `settings-v1.bin`（staging+rename 发布），关闭时 tick 不弹；v1.3.2「更多」设置入口第二行小字改为固定「点击进入设置」；v1.3.3 修复设置页开关卡顿：宿主在原生开关滑动动画中同步派发 `VALUE_CHANGED`，旧处理在事件内同步写 settings 文件并全量读回每个服务图标（每图标 10,828 B）阻塞 UI 线程，改为事件内只翻状态+重绘、跳过图标重读，落盘延迟到 1 秒 tick 或 pause/close 时刷，开关小字缩短为「已开启/已关闭」防截断；v1.3.4 列表「更多」区「上一页」补上与「下一页」一致的「第 X / Y 页」动态页码小字。已接入 CI 构建与模块商店清单（`build-release.yml` 照 `astrolink` 模式含 Rust 工具链条件与 `/rustc/<hash>/` ASCII 碰撞动态合并，`scripts/build_canopus_store_manifest.py` 商店条目 order=50），随下一次模块发版上架；启动器图标二进制不入库，仓库存 `resources/bandauth_launcher.bin.b64`，`build.rs` 构建时还原 `.bin`（模块内 `.gitignore` 忽略生成文件）。
  - `music-player-o65m`（`music_player v1.3.5`，C）：原生扬声器音乐播放器（无固件变更，无需重新刷机）。`v1.3.3` 修复反馈 #25 待机异常耗电：移除 `mod_activate()` 中无条件启动的 `500 ms` 后台/前台常驻定时器，改为按需调用 `mp_sync_timers()`（`poll_timer_id` 仅在 `playing`、`need_auto_next`、`sleep_end_ms != 0` 或 `sync_active` 时运行；`fg_timer_id` 仅在 UI/全屏页面/同步待重扫或活跃灵动岛状态下运行，空闲零唤醒）；同时在 `s_pl.mvg_api` 中缓存 `o65m_mvg_api_v1_t*`（`mod_deactivate()` 置空），消除每次回调对 `/tmp/motion_vg.abi` 的重复 VFS `open/read/close`。
  - `audio-probe-o65m`（`audio_probe v1.0.3`，C）直调 `mediad`（`Music` / `InMedia1`）验证扬声器发声、硬浮点音量与淡出退出。
  - **反馈 #35** · `vib_player v1.2.0` 仅保留预编译包供审计，暂停分发。o65m 的 `insmod` 对 `ET_REL` 直接调用 `textalloc + e_entry`。该包入口为 0，缺少 `module_initialize`，即使 `package verify` 通过也会在注册前触发异常。发布 CI 检查新包的 ELF 头，更新后的商店桥接器在解包时以 `-35` 拦截不兼容入口。恢复分发前须从源码重建，核对入口与 `module_initialize | 1` 一致，复核回调栈和 UI 线程，再用新版本实机验证。详见[审计报告](../analysis/VIB_PLAYER_120_REBOOT_AUDIT.md)。
- **`bt-net` 明文 HTTP 高速传输与 TLS 卸载（`rec_export v1.7.9` + `rec_server.py`）**：
  - `rec_export v1.3.0`（`canopus/modules/rec-export-o65m/`）通过 `task_create`（`0x605c8811`）+ `waitpid`（`0x605c569d`）+ `curl_main`（`0x60769255`）以 `prio = 60` 后台拉起明文 HTTP `curl -T` 上传：采用 `--limit-rate 100k` 稳态限速 + `-H "Expect:"` 跳过 `Expect: 100-continue` RTT 停顿 + `500 ms` 文件间冷却间隔 + `20 KB` 栈（防止 `bt-net` / NuttX IOB 耗尽重启；所有 `argv_curl` 字符串字面量严格保留在 `SHF_STRINGS` `.rodata.str1.1` 以通过 Canopus `elf-verifier`），并在表端提供「修改电脑接收 IP」编辑子页与基于 `failed_list.txt` 持久化的「仅导出失败的录音」重试能力（同步支持 `PUSH_FAILED` / `LIST_FAILED` 蓝牙命令），并在 `v1.3.0` 中配合 `rec_server.py` `/upload_status/<name>?size=<N>` 与 `.part` + `Content-Range`（`curl -C <offset> -T`）实现大文件断点续传、已传秒过与动态 `--max-time`（300–7200 s）。
  - 宿主机/Termux 零依赖中转 [`rec_export_server/rec_server.py`](../rec_export_server/rec_server.py) 除 `/upload/<name>` 与 `/files/<name>` 外，新增 `/videos/<name>`（`GET`/`HEAD` + `Accept-Ranges: bytes` / `206 Partial Content`）、`/videos.json` 与 `/proxy?url=<http_or_https_url>` TLS 卸载流式转发（默认仅允许 `127.0.0.1`/`::1` 回环访问以适配 Termux `bt-net`，局域网需显式传 `--allow-lan-proxy`）。

### 2. 硬件视频播放器（`video_player v2.3.1`）跨应用调用、码流规范与在线视频客户端架构

完整 IPC 协议与 JS SDK 参见 [`canopus/modules/video-player-o65m/README.md`](../canopus/modules/video-player-o65m/README.md) 与实战样例 [`iptv_quickapp/`](../iptv_quickapp/)。

#### 2.1 跨应用调用方式（File IPC，无需改固件）

任意快应用或原生模块都可通过读写约定的 JSON 文件调用 `video_player` 硬解服务（模块激活后以 `150 ms` 间隔监听当前调用方目录的 `vp_cmd.json`，每 `450 ms` 扫描 `/data/quickapp/files/<包名>/vp_cmd.json` 与全局 `/data/canopus/vp_cmd.json`，消费后立即 `unlink` 并原子写回 `vp_status.json`）：

- **快应用接入**：直接复用 `iptv_quickapp/src/common/vp_client.js`，向 `internal://files/vp_cmd.json` 发送指令并轮询 `internal://files/vp_status.json`：
  - `ping`：探活并续期 `ttl_sec` 租约（验证 `st.service === "video_player"` 与 `st.version`）；
  - `play`：支持 `internal://files/...`、`internal://cache/...`、`/data/...` 本地文件，以及 `http://` / `https://` / `rtsp://` / `rtmp://` 网络流（URL 最长 `1535` 字节，支持可选点播时长 `duration`）；支持全屏（默认 `0,0,432,514`）或内嵌窗口 `(x, y, w, h)`、`hud`（`0/1`）、`touch_pass`（`1` 时触控穿透给底层快应用手势层）、`loop`、`volume`（`0..100`）、`ttl_sec`（防僵尸浮层看门狗）、以及 `referer` / `user_agent` / `cookie` / `headers` / `reconnect` / `options`；
  - 播控指令：`pause`、`resume`、`seek`（`sec` / `delta`）、`volume`、`rect`（播放中动态缩放/移动浮层，不重启 VPU）、`hud`、`toast`（顶层半透明药丸提示）、`stop`。
- **原生模块 / WAMR 守护进程接入**：直接向 `/data/canopus/vp_cmd.json` 写入同类 JSON 指令即可复用，无需自行操作 `lvx_video_*` 或 MPU 切分。

#### 2.2 合理使用与稳定性红线

1. **模块升级后必须重启手表**：Canopus Supervisor（`CAN-P0-005`）不支持对已常驻内存的模块做热替换。通过商店或 `canopus-push` 升级 `video_player` 后，必须重启一次手表才会加载新版 ELF（可通过 `vp_status.json` 的 `version` 字段核对）。
2. **严格遵守内存预算（`vpu5m` 5 MB 堆）**：播放期间 `video_player` 会动态切出 5 MB Non-Cacheable MPU 堆给 Hantro VPU。前台快应用应保持轻量（避免缓存大图/超大列表），并在 `onBackPress` / `onHide` / `onDestroy` 中**务必调用 `stop` / `destroy()`** 释放浮层与 VPU 堆，同时开启 `ttl_sec`（建议 `10–20 s`）防快应用异常退出后残留僵尸浮层。
3. **网络流探测内存限制（`v2.1.3+` 已内置）**：`mediad`（`movie_async@Video0`）对网络流默认 `probesize = 5 MB`，与 `vpu5m` 叠加会触发 `mm_malloc` OOM panic。`v2.1.3+` 已自动为所有网络流注入 `probesize=262144` 与 `analyzeduration=1000000`，业务侧无需重复配置，但升级后切记重启生效。
4. **退场、二次起播与亮屏锁保护（`v2.1.5+`）**：停止播放前先同步 `flush` 再 `lvx_video_stop`，`v2.1.5+` 在停播后自动等待 `600 ms` 冷却期再拉起下一条 `play`（避免 0 ms 撞上 `mediad` 异步释放导致二次起播卡加载），并实时校验硬件 MPU R15 防止休眠唤醒后失配；`vp_client.js` 已内置串行发送队列防 `vp_cmd.json` 覆写丢指令；`v2.1.4+` 修复了 `screen_turn_on` / `wakelock_create` 签名并在 `pause` / `eof` / `stop` 时释放亮屏锁。

#### 2.3 推荐编码格式与码流规格（Hantro x170 VPU + `o65m`）

| 维度 | 推荐规格（最稳） | 兼容上限 / 避坑提醒 |
| :--- | :--- | :--- |
| **视频编码** | **H.264 (AVC)**，`Baseline` 或 `Main Profile`，8-bit `yuv420p`，`refs=2..3`，GOP `1–2 s` | **不支持** H.265 (HEVC)、AV1、VP9、10-bit；高 Profile + 多参考帧易撑爆 5 MB VPU DPB |
| **音频编码** | **AAC-LC**（44.1 / 48 kHz，单声道或立体声，`48–96 kbps`） | 避开 AC-3 / EAC-3 / Opus-in-MP4；固件仅内置 `libfdk_aac` |
| **分辨率与帧率** | 像素总数 `≤ 307,200`（如 **`640×360`** / `480×480` / `432×512` @ `24–30 fps`）；**超 480 需传 `outputWidth`/`outputHeight`** | 反汇编确认 `h264_mcvdec`（`0x617e2610`）默认输出 **`480×480`**，且 `PPCheckConfig`（`0x60fa6522`）禁止一轴放大另一轴缩小；对 B 站 360P（`640×360`）传 `outputWidth: 432, outputHeight: 240`（纯硬件下采样，且省 55% PP 缓冲），对竖屏 `432×512` 传 `outputWidth: 432, outputHeight: 480`，即可零固件改字节直出 |
| **码率（`bt-net` 在线流）** | **总码率 `300–600 kbps`**（视频 `250–500 kbps` + 音频 `48–64 kbps`） | `bt-net` 稳态带宽约 `100–150 KB/s`（`800–1200 kbps`），超过易卡顿或缓冲积压 |
| **码率（本地 Flash MP4）** | **`800 kbps – 2 Mbps`**（强烈建议 `-movflags +faststart` 把 `moov` 放文件头） | 避免把 `moov` 放文件尾导致首帧慢或网络点播反复 seek |
| **封装容器** | `.mp4`（单文件音视频合流）、MPEG-TS（`.ts`）、HLS（`.m3u8` + H.264/AAC `.ts`）、HTTP-FLV | `Video0` 为单输入管线，**不支持 DASH 音视频分离双流（`.m4s`）直接播放** |

#### 2.4 开发在线视频客户端（如 B 站 / 网盘播放器）的 HTTPS 协议栈方案

面向 B 站这类需要 **HTTPS + 防盗链 Header（`Referer` / `User-Agent` / `Cookie`）** 的在线视频站点，在 `o65m` 上完全可行，建议按场景在三种架构中选择：

1. **方案 A：内置 `curl` 拉取缓存 + `video_player` 本地播放（纯手表独立、免外部服务器）**
   - 固件已内置带完整 TLS/HTTPS 能力的 `curl`（`0x60769255`），原生模块或 WAMR 守护进程可直接用 `curl` 带 `-H "Referer: ..."` / `-b "SESSDATA=..."` / `--limit-rate 100k` 将低码率单文件 MP4（例如 B 站 `playurl` 接口传 `fnval=1&qn=16` 获取 360P H.264+AAC 单文件）下载到 `/data/quickapp/cache/<包名>/`，再交由 `video_player` 本地零 TLS 硬解播放。
   - **优势**：把 **TLS 内存峰值** 与 **VPU 5 MB 堆** 完全错峰隔离，彻底避免并发 OOM，且支持断点续传与离线回看。
2. **方案 B：手机 Termux `rec_server.py /proxy` 做 HTTPS TLS 卸载（推荐在线流式播放）**
   - 快应用用 `@system.fetch` 调站点 API 拿到 `https://` MP4/HLS 直链后，将其拼成 `http://127.0.0.1:8768/proxy?url=<urlencoded>` 交给 `video_player`（同时照常传 `referer` / `user_agent` / `cookie`，`/proxy` 会自动透传 `Range` 与请求头）。
   - **优势**：由手机侧完成 TLS 1.3 握手与加解密，手表端走纯明文 `bt-net` 硬解，**零 TLS 内存/CPU 负担、无需电脑/公网服务器**。
3. **方案 C：手表直连 `https://` 或局域网转码（按片源形态抉择）**
   - **手表直连 `https://`**：`video_player v2.1.3+` 支持直接传 `https://` URL 与 `referer`/`user_agent`/`cookie`，但仅建议用于低码率 360P H.264+AAC 单流（Cortex-M55 并发跑 TLS + VPU 堆余量较紧）。
   - **局域网轻量转码**（如自宅服务器 / PC 跑 FFmpeg）：当片源是 **DASH 音视频分离（`m4s`）**、**H.265/AV1** 或 **1080p 高码率直播源** 时，由服务端实时转封装/转码为 `480×270`~`640×360` H.264+AAC（`400–600 kbps`）明文 HTTP/HLS 流喂给手表，是 IPTV 与高清站点的最佳体验方案。

### 3. 本地编译、测试与调试命令

```bash
cd tools/o65m-pack && cargo test && cargo build --release && cd ../..
python3 -m unittest discover -s scripts -p "test_*.py" -v
python3 -m unittest rec_export_server/test_rec_server.py -v
cd hrv_quickapp && npm test && cd ../canopus_store && npm test && cd ../debug_quickapp && npm test && cd ..
python3 scripts/build_docs_site.py --repo-root . --out-dir docs_site_dist
python3 debug_bridge/debug_server.py --host 0.0.0.0 --port 9999 --stage-port 9998 --keepalive 5
```

在 `Canopus` 仓库（`feat/o65m`）构建与打包原生模块：

```bash
cargo test -p canopus-cli
cargo run -p canopus-cli -- build --manifest modules/sleep-h4-o65m/Canopus.toml --target redmi-watch-5-esim-3.110.078
cargo run -p canopus-cli -- package --manifest modules/sleep-h4-o65m/Canopus.toml
```

### 4. NuttX 真机调试禁忌

- `ls` 仅支持 `ls -l`（不支持 `ls -la`）。
- 严禁通过 `debug_agent` 执行 `uorb_listener -l`。
- NSH `mw` 会先读后写，**严禁**对 Cortex-M55 Write-Only 缓存寄存器（`0xe000ef70` / `0xe000ef50`）调用 `mw`（会直接触发 BusFault）。

## 四、仓库目录与逆向分析索引

- [`tools/o65m-pack/`](../tools/o65m-pack/)：Rust 并行固件修补与 ROMFS 打包引擎
- [`canopus/`](../canopus/)：实机验证版 Supervisor、在役原生模块与 Rust 模板
- [`canopus_store/`](../canopus_store/) / [`hrv_quickapp/`](../hrv_quickapp/) / [`debug_quickapp/`](../debug_quickapp/) / [`iptv_quickapp/`](../iptv_quickapp/)：表端快应用源码与单测
- [`debug_bridge/`](../debug_bridge/)：WAMR 原生守护进程、宿主机调试控制台与 `boot.sh.example`
- [`scripts/`](../scripts/)：Python 补丁参考实现、表盘生成、商店清单与文档站生成器（`build_docs_site.py`）
- [`docs/CODING_AGENT_GUIDE.md`](CODING_AGENT_GUIDE.md)：面向 Claude Code / Cursor / Codex / Antigravity 等 Coding Agent 的全仓上下文与协作指南
- [`docs/CANOPUS_O65M_MODULE_DEV_GUIDE.md`](CANOPUS_O65M_MODULE_DEV_GUIDE.md) & [`AGENTS.md`](../AGENTS.md)：Canopus 模块开发规范与机器级 ABI 约束
- 逆向分析与排障档案（[`analysis/`](../analysis/)）：
  - [CANOPUS-O65M-BRINGUP.md](../analysis/CANOPUS-O65M-BRINGUP.md)
  - [VIDEO-PLAYER-O65M.md](../analysis/VIDEO-PLAYER-O65M.md)
  - [O65M-FROSTED-GLASS-PIPELINE.md](../analysis/O65M-FROSTED-GLASS-PIPELINE.md)
  - [QUICKAPP-ROMFS-DEBLOAT.md](../analysis/QUICKAPP-ROMFS-DEBLOAT.md)
  - [NATIVE-DEBUG-AND-WAMR.md](../analysis/NATIVE-DEBUG-AND-WAMR.md)
  - [RECOVERY-AND-BOOT-ARCHITECTURE.md](../analysis/RECOVERY-AND-BOOT-ARCHITECTURE.md)
  - [HYPEROS4-GRASSLTE-MCU-PORTABILITY.md](../analysis/HYPEROS4-GRASSLTE-MCU-PORTABILITY.md)
  - [CURRENT-FIRMWARE-SENSOR-ACCESS.md](../analysis/CURRENT-FIRMWARE-SENSOR-ACCESS.md) / [HEALTH-SENSOR-INTERFACES.md](../analysis/HEALTH-SENSOR-INTERFACES.md)
  - [QUICKAPP-BRIDGE.md](../analysis/QUICKAPP-BRIDGE.md) / [AP-PATCH-ACCEPTANCE-RECOVERY.md](../analysis/AP-PATCH-ACCEPTANCE-RECOVERY.md) / [LOADING-OPTIONS.md](../analysis/LOADING-OPTIONS.md)


## o65m 动效和健康前端验证

- 从本仓库根目录运行 `python3 -m unittest scripts.test_h4_frontend scripts.test_svg2vmot scripts.test_build_docs_site -v`。需要宿主机 C 编译器，血氧转码用例需要 Pillow。内置演示源见 [build_vmot_demos.py](../scripts/build_vmot_demos.py)。通过 `python3 -m scripts.build_vmot_demos` 再生成当前发布模块 `o65m-core-o65m/vmot_demos.h`。
- 在 Canopus 仓库根目录运行 `sh scripts/test_o65m_health_pages.sh`。测试用合成数据调用实际 UI 树构建器，检查空记录、睡眠分期和 HRV、压力四档、呼吸阶段与结束页。保留共享头文件 `modules/h4_health_ui.h`。未修改数据解析器、呼吸计时引擎、健康上传协议或原厂入口。
- [port_q65_assets.py](../scripts/port_q65_assets.py) 的 `--patch-egmi` 为 `oxygen.res` 显式映射测量与提醒资源。按循环相位从 50 帧中选择 26 帧，等比缩放至 240×240 黑色画布，保留原有文件键和压缩方式。两张提醒图按原尺寸转码。缺少所需资源或尺寸不符时整组跳过，检查返回的 `spo2_replaced` 是否为 28。动画节奏、读数及上传由原厂应用负责。
- 设备验收需检查测量页文字是否遮挡波形、循环衔接、压力卡片裁切、呼吸阶段切换、胶囊快速反向与退出重开。绘制统计只包含 GPU 清屏、路径提交和等待完成的时间。屏幕呈现帧率、功耗和稳定性需在手表上另测。

## QuickApp 接入 `o65m_core` 统一 SDK（`v1.4.0+` 参考样例）

自 `o65m_core v1.4.0` 起，快应用可通过单一沙箱通道（`internal://files/notify_cmd.json` → `notify_status.json`）直接调用全部三大原生引擎，无需申请额外权限或触碰 `/tmp`：

- **统一 SDK 源文件**：`canopus/modules/o65m-core-o65m/quickapp_sdk/o65m_core_sdk.js`（直接复制到快应用 `src/common/` 即可；未安装 `o65m_core` 时所有接口自动优雅降级为 `{ ok: false }`，不抛异常）。
- **新增原生 IPC 指令**：
  - `op: "glass_capture"`：将实时模糊液态玻璃 PNG 渲染至调用方自己的 `internal://files/<out>`（严格限制单层文件名，防路径穿越）；SDK 交替使用 `*_0.png` / `*_1.png` 双槽位无查询串 URI 并经 `file.get` 校验文件存在且大小 `>= 68` 字节（异常时优雅回退纯黑背景），页面侧必须将 `<image class="glass-bg">` 置于常驻 `<div class="glass-layer">` 内作为 `<stack>` 第 0 个子节点，避免异步 `if` 挂载置顶遮挡触控（`canopus_store v1.3.3`、`debug_quickapp v1.3.4` 及 `hrv_quickapp v2.0.14` 均已同步修复，并修正商店卡片右侧与调试桥左上角圆角安全边距）。
  - `op: "motion_demo"`：触发原生 60 FPS VelaMotion VG-Lite 矢量形变演示（`mode`: `pill` | `morph` | `breath` | `gauge`）。
  - 超级岛 2.0 & 通知：`showIsland()`、`scheduleNotify()`、`startLiveCountdown()`、`startLiveStopwatch()`、`updateLive()`、`endLive()`、`updateMediaIsland()`、`clearMediaIsland()`、`consumePendingAction(router)`。
- **三个官方参考样例**：
  - **模块商店**（`canopus_store`）：实时液态玻璃底图 + 安装完成/失败超级岛通知跳回 + 设置页「液态玻璃 / VG 动效 / 超级岛」三合一开发者交互演示。
  - **调试桥**（`debug_quickapp`）：实时液态玻璃底图 + 调试连接使用 `lease` 展示状态，断开或休眠时撤销+ 更新完成超级岛通知。
  - **HRV 监测**（`hrv_quickapp`）：实时液态玻璃底图 + 手动静息采集确认启动后申请 `hosted` 倒计时胶囊 + 测量完成 RMSSD/心率超级岛通知直达 `pages/history`。
- **超时传输包自动回收（`core_mass_gc.inc.c`）**：累计 60 秒前台计时后，按 `CLOCK_REALTIME` 检查至少 6 小时未更新的文件。仅处理 `/data/mass/tmp/` 内普通文件、`/data/mass/` 根目录的 `.tmp` 和 `.part`、无待处理安装指令的商店 `stage/*.canopus`。跳过子目录、隐藏文件和 2026 年前的无效时间戳，删除前复核大小和修改时间。每个 tick 最多扫描一个目录，动效播放期间延后清理。`/data/no_mass_gc` 可禁用清理。

#### 超级岛 2.0 交互浮窗与分层后台资源申请指南（`o65m_core >= 1.4.0`）

快应用接入 `o65m_core_sdk.js` 时，应按业务场景选择对应的后台资源模式，避免无节制常驻唤醒 AP 核耗电：

| 业务场景 | 推荐模式 / SDK 接口 | 功耗与策略 | 参考样例 |
| --- | --- | --- | --- |
| 保留浏览进度、退后台零耗电 | **软墓碑** `saveTombstone()` + `restoreTombstone()`（可选 `pinIsland: true`） | 快照存盘，恢复入口按 TTL 撤销 | `canopus_store`（`pages/index/index.ux`） |
| 倒计时、提醒、进度追踪 | **托管后台** `requestBackground({ mode: 'hosted', ttlSec })` | 由 `o65m_core` 统一托管（全局 16 槽位 / 单包 4 槽位），快应用可立即退出 | `hrv_quickapp`（60 秒静息测量） |
| 短时会话、调试桥、传输同步 | **限时租约** `requestBackground({ mode: 'lease', ttlSec: 30..1800 })` | 计时到期仅回收展示槽，视频播放器包名限制（`err=6`） | `debug_quickapp`（10 分钟状态展示） |
| 不打断当前前台的快捷状态与操作 | **交互浮窗** `showMiniWindow({ progress, primaryLabel, secondaryLabel })` | 渲染于 `lv_layer_top()`，支持进度条、双操作键与右上 `×`，点击回调通过 `notify_action.json` 精准路由 | 三款快应用及商店设置页演示按钮 |
| 第三方快应用音乐播放器联动超级岛 | **快应用媒体岛** `updateMediaIsland({ title, artist, playing, progress, uri, params })` / `clearMediaIsland()` | 复用超级岛 2.0 媒体卡片（毛玻璃背景 + `0..100` 实时进度条 + 上下曲/暂停键），双击胶囊直接拉起快应用指定页面；活跃期间保护不被系统蓝牙音乐覆盖，10 分钟无更新自动让出 | `o65m_core_sdk.js` (`v1.4.7+`) |

#### 快应用与 `o65m_core` 交互协议速查（`v1.4.6 ~ v1.4.7` 新增）

1. **沙箱文件通道与响应延迟**：
   - 快应用只需向自身沙箱目录写入 `internal://files/notify_cmd.json`，并轮询 `internal://files/notify_status.json` 等待同 `seq` 的 ACK（`o65m_core_sdk.js` 已内置 `80 ms` 轮询与串行队列）。
   - `o65m_core v1.4.6+` 保持全目录 `opendir` 首次发现为 `4.0 s`（每 8 拍一次），但对**已追踪过的包名**及三款内置快应用在其余 `500 ms` 亮屏拍直查 `open("notify_cmd.json")`，常规交互延迟为 `~0.5 s`（息屏零唤醒）。

2. **液态玻璃首帧缓存预显（`findCachedGlass()` + `captureGlass()`）**：
   ```js
   import { o65mCore } from '../../common/o65m_core_sdk'

   // onShow()：先读上次生成的 ping-pong 缓存图，首帧零黑屏
   const cached = await o65mCore.findCachedGlass({ out: 'glass_bg.png' })
   if (cached) this.glassBgUri = cached

   // 后台抓屏重算，写入另一槽位后无闪烁切换
   const res = await o65mCore.captureGlass({ out: 'glass_bg.png', w: 108, h: 128, r: 6 })
   if (res.ok && res.uri) this.glassBgUri = res.uri
   ```

3. **快应用音乐超级岛协议（`op: "media"`，`o65m_core >= 1.4.7`）**：
   - **JS SDK 调用**（切歌、暂停、进度变化时重复调用，核心引擎原位刷新文本与进度条，不重建 LVGL 树、零闪烁）：
     ```js
     // 展示或刷新音乐超级岛（含 0..100 实时进度条）
     await o65mCore.updateMediaIsland({
       id: 'qa_music',
       title: '晴天',
       artist: '周杰伦',
       playing: true,
       progress: 42,              // 0..100；省略或 -1 表示不显示进度条
       accentRgb: 0xA78BFA,
       uri: 'pages/player',       // 用户双击媒体岛时拉起的快应用页面
       params: { trackId: 101 }
     })

     // 停止播放或退出时关闭
     await o65mCore.clearMediaIsland('qa_music')
     ```
   - **底层 `notify_cmd.json` 原始报文格式**（不使用 JS SDK 时亦可直接按此格式写入）：
     ```json
     {
       "seq": 1001,
       "op": "media",
       "id": "qa_music",
       "active": true,
       "title": "晴天",
       "artist": "周杰伦",
       "playing": true,
       "progress": 42,
       "accentRgb": 10980346,
       "uri": "pages/player",
       "params": { "trackId": 101 },
       "validUntil": 1766500000
     }
     ```
   - **手势与双击回跳**：用户下滑展开媒体卡片、上滑收起、收起态再上滑关闭；双击媒体岛（`<= 420 ms`）时，`o65m_core` 写入 `internal://files/notify_action.json` 并调用 `quickapp_launch_app` 拉起快应用，入口页 `onShow()` 调用 `await o65mCore.consumePendingAction(router)` 即可自动跳转至 `pages/player`。

### 交互回归检查

- 单文件 IPC 全目录发现每 8 个 `500 ms` 前台 tick 扫描一次，已追踪包名与三款内置快应用在每个 `500 ms` 亮屏拍直查 `notify_cmd.json`。SDK 按序等 ACK（`80 ms` 轮询），短时展示命令（含 `media`）携带过期时间 `validUntil`。页面隐藏时调用 `cancelPageEffects()` 取消排队中的玻璃、动效和探测请求，保留托管任务。所有应用的 SDK 副本需与模块目录源文件同步。
- `bg_lease` 不申请系统保活，也无法强制结束进程。仅 `hosted` 倒计时跨重启恢复，`lease` 随模块退出释放。副按钮取消计时后写入动作文件，由应用处理业务命令。计时结束不能证明业务已完成。
- 在手表上交叉检查来电、系统通知、媒体切歌替换浮窗，检查 × 与副按钮命中区域、返回栈、熄屏后再次抬腕、安装途中切后台、手动采集冷启动停止与调试桥休眠确认。主机测试不覆盖固件触摸事件与真实功耗。
- 仅在合并 `breath.res` 动画时启用 `deduplicate=True`。对其他应用全局去重会改变 ROMFS 中后续文件的偏移，放大按位置计算的 OTA 差分。新版 Lab 的 `breath.res` 随 ROM 分发。Pages 仍向旧设备提供同一份资源的兼容下载，不要从新版 ROM 删除该文件。
