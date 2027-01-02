# REDMI Watch 5 eSIM (`o65m`) 开发计划与进度

> 本页同步记录固件补丁、Canopus 原生生态与健康/影音套件的当前开发状态（当前基线 **`v2.8.0`**）。如果你有功能想法或遇到 Bug，欢迎直接去 [反馈与许愿池](/feedback/) 提交（无需 GitHub 账号）。实机回归测试请参考 `docs/TESTER_GUIDE_O65M.md`。

## 一、已完成（代码 / CI / 工具链全部收尾）

| 领域 | 项目 / 模块 | 当前状态 | 核心成果 |
| :--- | :--- | :---: | :--- |
| 固件基础补丁 | `o65m-pack` Rust 打包引擎 + Python 补丁 | 已发布 | 应用/表盘上限 `20 → 256`、空间保留 `350 MB → 32 MB`、精简 17 个冗余轻应用（省约 6.49 MB）、禁用 `onetrack`、预设默认开启全部 GNSS 补丁 |
| 通信与 WAMR 稳定性 | WAMR 多实例 eSIM 修复 + 空指针别名 BusFault 修复（反馈 `#39`） | 已发布 | 修复二次启动 `iwasm` 破坏 `/etc/ofonod.aot` 导致的 eSIM 异常；通过 `debug_bridge/o65m_wamr.h` 与 `test_iwasm_busfault.js` 杜绝 `time()`/`posix_spawn()` 客体 `NULL` 别名偏移 0 触发 BusFault |
| 自建四系统 72h ELPO 星历闭环 | `o65m_core v1.5.31–1.5.32` + `ephemeris_lab` + Pages 代理 | 已发布 | 破解 GPS/GLONASS/Galileo/北斗四系统原厂 ELPO 混淆掩码与 Kepler 二进制布局并实现字节级编解码对齐（含 C34 缺钟保护与 Galileo 大偏心率筛选）；Actions 每 6 小时拉取 GFZ + WHU SP3 自动合成 72h `.arh`；表端默认开启 eSIM/BtNet 自动续期（余 `< 24h` 静默续期、全量 XOR/连续性校验 + 原子 `.bak` 回滚） |
| 交互式亮度超级岛（反馈 `#23`） | `o65m_core v1.5.32`（无固件改动） | 已发布 | 开启「状态变化超级岛」后调节亮度弹出交互滑块与「自动亮度」快捷开关，拖动每帧实时预览并 80 ms 节流回写系统亮度，松手 4 秒自动收起或上滑收起（`analysis/BRIGHTNESS_ISLAND_23_AUDIT.md`） |
| 主屏蜂窝应用视图（LVGL 真缩放 + 表冠缩放） | `o65m_core v1.5.30–1.5.34`（无固件改动） | 已发布（实验默认关闭） | `core_honeycomb.inc.c` 与 `core_honeycomb_lvgl.inc.c` 接入 `vela_ap.bin` 已核验的 `lv_obj_set_pos`、`lv_image_set_scale`、`HC_EVENT_CROWN_MOVE=60` 及 `lv_indev_get_vect`，支持 432×514 椭圆衰减、弹簧惯性回弹、表冠旋转缩放与进应用列表自动诊断抓拍 |
| 液态玻璃流畅度、省电与空闲降频 | `o65m_core v1.5.34` + HyperOS 4 Liquid Glass v2.1 | 已发布 | 重绘 26 枚控制中心水晶瓦片（含 `battery_around.bin` 边框修复）并复刻 60 FPS 控制中心动效；默认表盘静态单采底图（实时模糊可选 8s/16s）、息屏/空闲自动降频轮询、手电筒全白页跳过模糊、通知中心按钮/成组消息半透明适配及独立液态玻璃开关子菜单 |
| 防变砖、崩溃隔离与 ELF 入口门禁（反馈 `#35`） | Supervisor + `canopus_store v1.3.3` + CI 门禁 | 已发布 | +30s 错峰启动、单模块 `-28` 崩溃隔离、2-crash/90s 安全模式；隔离下架异常预编译包 `vib_player v1.2.0`（`e_entry=0`），并在 CI、文档站构建与 WASM 桥接层全面增加 ELF `e_entry` 校验；MPU 深睡重载审计完成 |
| 独立模块与快应用全面加固 | 7 款 C 模块 + 4 款快应用 + 伴随服务（`v2.8.0`） | 已发布 | 全量梳理并加固 `sleep_h4 v2.2.3`、`rec_export v1.7.9`、`music_player v1.3.5`、`video_player v2.3.1`、`breath_h4 v1.1.1`、`cpu_freq v2.0.1`、`scrollbar v7.0.3`、`audio_probe v1.0.3`、`hrv_quickapp v2.0.14`、`canopus_store v1.3.3`、`debug_quickapp v1.3.4`、`iptv_quickapp v1.0.1` 的生命周期、待机功耗与边界安全 |
| 反馈站重复批次归并（反馈 `#36`） | `scripts/build_docs_site.py` + `rec_export v1.7.9` | 已发布 | 手表 15 分钟内重复上传的同版本日志自动归并至同一条反馈并折叠历史批次，星历样本单独分组，R2 附件键含 SHA-256 防覆盖 |
| 健康监测套件与开放导出 | `sleep_h4 v2.2.3` + `pressure_h4 v1.1.0` + `breath_h4 v1.1.1` + `hrv_quickapp v2.0.14` | 已发布 | `sleep_h4` 支持 7 天睡眠趋势、有效时长加权日均心率/血氧与 V6 JSONL 快照导出；配套 Docker 趋势看板一键导出 Intervals.icu / Apple Health / Health Connect |
| 影音、音频与蓝牙通信 | `video_player v2.3.1` + `music_player v1.3.5` + `rec_export v1.7.9` + `audio_probe v1.0.3` + `astrolink v0.1.5` | 已发布 | Hantro x170 硬解 + VG-Lite 渲染；`music_player` 支持定时关机与零空闲唤醒；`rec_export` 支持 100 KB/s 断点续传、网页拖拽传歌与一键日志/星历反馈；`astrolink v0.1.5` 同步 `JS_NewCFunction3` |
| 离线传输、资产与 CI/CD 工具链 | `pack_mass_module.py` + `rfcomm_console.py` + `preflight_o65m.py` + 三模式发布 CI | 已完成 | USTAR `.mass` 打包推送、RFCOMM SPP 控制台、LZ4→RLE 表盘转码、SVG→`.vmot` 动效编译；CI 支持 `verify` / `modules` / `firmware` 自动分流与全套 Python/C/Node 宿主单测 |

## 二、仅剩实机硬件验证项（Hardware-Only Verification）

以下事项在软件代码、单测与 CI 层面均已闭环，需持有 **REDMI Watch 5 eSIM (`o65m`, FW `3.110.078`)** 实机的社区测试者按 `docs/TESTER_GUIDE_O65M.md` 完成真机验收：

1. **自建四系统 72h ELPO 室外冷启动 TTFF 实测**：升级 `o65m_core v1.5.32`，点击「更新星历 (eSIM/BtNet)」确认 `3/3` 更新成功，在开阔室外实测原厂户外运动冷启动首次定位时间（TTFF）与定位精度，验证 AG3335M 芯片吞入自生成星历的实际收益。
2. **蜂窝应用视图（`o65m_core v1.5.32`）真机挂载与表冠缩放实测**：开启「核心设置 → 蜂窝应用视图 (实验)」并进入原厂图标应用列表，验收触控拖拽、原生图标物理缩放、旋转表冠缩放与点击启动；若未挂载则上传自动抓拍的 `/data/honeycomb_diag` 用于微调。
3. **亮度超级岛（`o65m_core v1.5.32`，反馈 `#23`）实测**：开启「状态变化超级岛」，验证滑块拖动调光流畅度、0% 最低亮度边界、自动亮度开关同步及 4 秒自动收起/上滑收起。
4. **`canopus_store v1.3.3` 表端 eSIM 增量 OTA 与隔离门禁验收**：验证国内反代源（`store-cf.luomu-theend.xyz`）拉取 `/ota/manifest.json`、`< 30%` 电量拦截、分片 SHA-256 校验原子落盘，以及 `e_entry=0` 异常包拦截。
5. **`astrolink v0.1.5` 激活与 BLE LE CoC 通信实测**：验证商店内激活、冷启动与新快应用上下文中的双向 L2CAP LE CoC 通信稳定性。
6. **VibMusic 恢复分发前的验证（反馈 `#35`）**：请勿安装 `vib_player v1.2.0`。等待上游修复加载入口和回调栈后，使用新版本验证本地曲库播放、封面与 LRC 歌词；扬声器可先用 `audio_probe v1.0.3` 单独验证。
7. **`bandauth v1.3.4` 真机验收**：纯 Managed UI 版已在真机跑过（v1.0.0 Aeris 渲染卡顿、v1.2.0 列表横排图标均已回滚）；服务图标曾在最后一包被手表拒绝（保存数 0），v1.2.1 收尾防御修复已真机确认（图标已有 6 个、详情页图标显示）；v1.2.2 详情页文字居中已真机确认但验证码显示不全，v1.2.3 修正宽度估算、验证码放大、类型行恢复行样式、剩余时间进度条，v1.2.4 进度条改白色但真机仍蓝（宿主前景色不到 bar 填充段），v1.2.5 改自绘白色小条并校准验证码居中（真机确认小条生效），v1.2.6 修复剩余秒数 20 多秒时末字换行、验证码居中回调约 3px，用户已确认详情页定版；v1.2.7 启动器图标换成 BandAuth 沙漏 logo（128×128 LVGL I8 资源文件），真机已确认；v1.3.0 首页 30 秒倒计时白条、列表图标+服务名+账号（不显示验证码、每页 6 条）、详情页账号/剩余行间距、打开期间刷新超级岛提示（o65m_core ABI）、关于页移植署名（白条/列表图标/署名已真机确认）；v1.3.1 列表图标进卡片框内、账号去服务名前缀、设置页超级岛开关（默认关、持久化）、关于页改「项目移植」（v1.3.1 已真机确认），v1.3.2 设置入口小字改「点击进入设置」，v1.3.3 修复设置页开关卡顿（事件内不再同步读图标/写文件，落盘延迟刷）、开关小字缩短，v1.3.4「上一页」补页码小字与「下一页」一致，待真机验收；CI 与模块商店清单已接线，随下一次模块发版上架。

## 三、已明确 `wontfix` 项

- **反馈 #6（移植 S5E 支付宝「碰一下」贴板）**：经逆向核验 `vela_ap.bin`，`o65m` 原厂支付宝静态编译在固件内，且 NFC 栈仅实现 POS 刷卡端卡模拟（CE/eSE）模式，缺少无源贴板所需的主动 NFC NDEF 读卡器（PCD）链路；S5E 原生支付宝亦跨 SoC / ABI / NFC-HAL / TEE 安全芯片边界，无法移植。
