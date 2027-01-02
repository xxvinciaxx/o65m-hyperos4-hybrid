# BandAuth for o65m

双重验证代码查看器：REDMI Watch 5 eSIM（`o65m`，固件 `3.110.078`）的
Canopus ABI 2 原生应用，直接出现在手表主屏幕（应用列表）。

这是 [qihe114514/BandAuth](https://github.com/qihe114514/BandAuth)（小米手环
10 Pro / 11 版）的移植。手表端生成标准 TOTP（SHA-1 / SHA-256 / SHA-512，
6 位或 8 位，自定义周期）与 Steam Guard 五位验证码；条目在 AstroBox 的
BandAuth 管理器插件里导入和管理。模块 id 保持 `bandauth`、同步协议与
上游一致，管理器插件无需修改即可连接本模块。

界面是纯 Canopus Managed UI 声明式模式（`src/band.rs`）：首页分页条目
列表（每页 6 条，声明式树有 32 节点上限；每行一个圆角卡片，框内左侧
52×52 提供商图标、右侧服务名与账号，账号的「服务名:」前缀不显示，
不显示验证码，点进详情页看码）、详情页、删除确认页、设置页、关于页。
首页状态行下有 30 秒周期倒计时白条（与详情页同款自绘小条）；
设置页有「超级岛刷新提示」开关（默认关闭，状态存模块数据目录）：
开启后应用打开期间验证码每 30 秒刷新时，经 o65m_core 的超级岛接口
（`/tmp/motion_vg.abi`，见 `src/pill.rs`）弹「验证码已刷新」胶囊，
未装 o65m_core 时静默跳过。
注册方式照 `sleep-h4-o65m`：`activate()` 里先 `ctx->ui->set_entry()`
注册 Managed UI 入口，再 `ctx->launcher->register_app()`
（`pages = NULL, page_count = 0`）注册主屏幕图标，启动器图标为
BandAuth 自己的沙漏 logo（`resources/bandauth_launcher.bin`，
128×128 LVGL I8，与 `sleep-h4-o65m` 等参考模块同格式，圆外透明；
由 `tools/make_launcher_icon.py` 从上游 logo 图转换再生，安装后
Supervisor 解包到 `/data/canopus/m.bandauth/bandauth_launcher.bin`）。
注意启动器定义变更在已注册时返回 `ERR_BUSY`，覆盖安装后图标可能
要重启手表才换。v1.0.0 曾用 Aeris UI 渲染，真机反馈卡顿后
v1.1.0 已整体移除。

性能设计：1 秒定时器只在页面可见时运行（打开启动、关闭/暂停停止）；
每次 tick 先算显示内容签名，内容没变就不重建声明式树。首页/详情页
因倒计时每秒最多重绘一次，关于/删除确认等静态页不重绘；同步数据
到达时若页面可见立即刷新。

提供商图标：AstroBox 插件补传的服务图标（52×52 LVGL `.bin`，落盘为
模块数据目录下的 `brand-<hash>.bin`）同步链路完整保留，首页列表每行
左侧 52×52、详情页顶部 80×80 显示（`resource_id` 按服务名稳定赋值，
倒计时重绘不会重载图片；图标存在性在打开/同步时按服务去重检查并缓存，
不逐秒读文件）。v1.2.0 曾试首页横排图标，因当时图标传不到手表回滚；
v1.2.1 修复图标传输后，v1.3.0 恢复列表图标并改为图标+服务名+账号行，
v1.3.1 把图标移进卡片框内。真机上图标曾在最后一包被
拒绝（已保存 0）：v1.2.1 起图标收尾不再依赖可能失败的单步——
`sync` 改为尽力而为、发布走 rename → 删旧目标重试 rename → 复制
兜底、是否已保存改为读回文件校验（文件头 + 精确长度）而不是
`stat` 大小。装 v1.2.1 后需在 AstroBox 管理器重新读取/同步，
图标才会补传。

## 已知限制

- 验证码时间来自固件 `clock_gettime`（已核验符号包）与同步协议的
  时钟锚点；两者都不可用时显示 `------` 并提示时间未同步。
- 图标传输修复已真机确认（管理器显示已有 6 个图标、详情页图标
  显示）。v1.2.2 起详情页文字居中（定宽估算的 TEXT 节点 +
  `align=CENTER`），图标位置/大小未动；v1.2.2 真机反馈验证码
  显示不全（数字宽度估算偏小导致换行裁剪），v1.2.3 修正估算、
  验证码放大（宿主声明 CAP_FONT 时 44px，否则 TITLE 字号）、
  类型行恢复状态行样式、剩余时间加进度条；v1.2.4 进度条改白色但真机仍为蓝色（宿主前景色只写主部件、不到 bar 的填充段），v1.2.5 改为自绘白色小条（300×10 圆角）并校准验证码居中（真机确认小条生效）；v1.2.6 修复剩余秒数在 20 多秒时末字换行（定宽盒加余量并以 margin 补偿居中），验证码居中回调约 3px（用户已确认就这样）；v1.2.7 主屏幕启动器图标换成 BandAuth 沙漏 logo（此前为默认 Canopus 图标），覆盖安装后可能需重启手表才生效，待真机确认。
- 已接入 o65m 仓库 CI 构建与模块商店清单，随模块发版上架。启动器图标
  二进制不入库：仓库存 `resources/bandauth_launcher.bin.b64`，`build.rs`
  构建时自动还原 `.bin`（本地生成文件被模块内 `.gitignore` 忽略）。

## 隐私提示

与上游一致：手表密钥文件以明文保存在模块数据目录，同步协议本身不提供
加密；列表查询不返回密钥、账号或验证码。请妥善保管设备与导入备份。

## 构建

需要 Rust 工具链（含 `thumbv8m.main-none-eabi`）与
`xxvinciaxx/Canopus` 的 `feat/o65m` 分支。SDK crate 路径指向仓库根目录
的 `_canopus/`（CI 同款布局）；本地把 Canopus 克隆到仓库外后做软链接：

```bash
git clone -b feat/o65m https://github.com/xxvinciaxx/Canopus.git ~/workspace/Canopus
ln -s ~/workspace/Canopus _canopus   # 在 o65m-hyperos4-hybrid 仓库根目录
export CANOPUS_ROOT="$HOME/workspace/Canopus"
cd "$CANOPUS_ROOT" && cargo build --release -p canopus-cli && cd -
CANOPUS_WERROR=1 "$CANOPUS_ROOT/target/release/canopus" build \
  --manifest canopus/modules/bandauth-o65m/Canopus.toml
"$CANOPUS_ROOT/target/release/canopus" package \
  --manifest canopus/modules/bandauth-o65m/Canopus.toml \
  --output out_canopus/bandauth-1.3.4.canopus
"$CANOPUS_ROOT/target/release/canopus" package verify \
  out_canopus/bandauth-1.3.4.canopus
```

## 许可证与署名

- BandAuth 自有代码（`src/`、`core/`）：GPL-3.0-or-later，见 `LICENSE`。
  原作者：其核（qihe114514），特别感谢安龙；o65m 移植：FedruaryXD。品牌图标的授权与署名见
  上游仓库 `companion/ATTRIBUTION.md`。
