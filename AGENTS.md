# JLink 开发约定

## 接手和范围

- 默认用中文。先读本文件、相关子目录规范、docs/status.md、docs/decisions.md 和 .agent-work/plans/client/PLAN.md（若存在），核对 git status、工作树及暂存区差异、Windows 工具链和剩余空间。未完成计划恢复前重读，完成后归档到 .agent-work/archive/，新增任务独立规划。
- 项目暂名 JLink，仅做轻量 Windows 校园网客户端。托盘常驻、快捷面板、独立设置是明确范围。名称、视觉、关键交互、扩展范围、破坏性操作、真实认证、提交和发布由用户决定。无确认不落地正式外观。开机启动、自动连接默认关闭。
- Rust Stable、Cargo 单包、x86_64-pc-windows-msvc、Windows 原生 API，优先微软 windows-rs 系列。Win32 和系统控件优先，按需要引入 Direct2D/DirectWrite。禁止浏览器运行时、常驻服务、额外守护进程。主要验证 Windows 11 x64，Win11 专用视觉须可降级。Win10 未实测，不承诺兼容，不搭建其测试环境，不改虚拟化配置。
- UI 只发命令、展示快照，应用层协调配置、账号、网络与认证。认证状态机和策略不依赖 UI 或具体驱动。网络观察与账号、凭据存储解耦。平台模块隔离 FFI 和 RAII，离线替身不能伪装真实成功。
- 调整设计需在 docs/decisions.md 记录问题、证据、备选与限制，更新 docs/status.md 的状态。可测取舍先做最小实验；不要用推测替代数据。不要继承 ref/ 历史功能或复制许可未明的资源。

## Git 与工作目录

- [公开仓库](https://github.com/Randolfluo/JLink)的默认分支 main 是唯一长期分支。main 上开始改动前建单任务分支。已有工作分支续作同一任务，其他情况先确认基线。不得擅自 commit、push、合并、创建 PR 或绑定远端，禁止 reset、clean、改写历史及删除分支。保留无关更改和暂存内容。获授权后按范围选择文件，git diff --cached --check 通过后用 Conventional Commits。普通分支推送运行 Windows CI。推送匹配的版本标签会触发[发布工作流](.github/workflows/release.yml)，需单独获得发布授权。
- 本地排除 .agent-work/、git-worktree/、.codegraph/。临时资料进 .agent-work/tmp/<task>/，工具数据进 .agent-work/tooling/<tool>/<task>/。计划按任务分目录。不得提交参考快照、配置、凭据、抓包、日志、构建和打包输出。CodeGraph 优先，修改代码后交付前同步一次。
- Rust 2024，先用标准库与已有模块。新增依赖说明必要性、许可及成本，固定 Cargo.lock，尽量离线构建，保留增量缓存。unsafe 限平台边界，说明安全约束。生产路径避免 panic，错误须可定位且不泄密。回调不能阻塞 UI。
- 不读原客户端个人数据，不记录账号、密码、令牌、网卡标识或原始报文。密码只进系统凭据管理器，普通配置与安装目录分开。诊断限量、脱敏。不得改系统 IP、DHCP、DNS、ARP、路由、虚拟网卡或自启状态，用户主动选择的自启选项除外。真实校园网认证另行授权，自动化仅离线或隔离的虚构数据。
- 变更行为须加回归测试。执行 cargo fmt --check、cargo clippy --locked --all-targets -- -D warnings、cargo test --locked、cargo build --locked --release。附运行条件和未测原因，分开自动化、Win11 实机、校园网、原型和未验证。发布前检查托盘交互、DPI、窗口清理、安装升级卸载与配置保留。
- 使用事件通知，不可见窗口停绘制和刷新，计时与重试有上限。仅用当前源码 Release 测启动、后台、已连接托盘、面板、设置、反复开关和长期驻留，记录内存、CPU、GPU、句柄、线程、GDI/USER、唤醒、I/O、延迟和体积。不得主动清空工作集。
- 交付当前用户优先的 Inno Setup 安装包及单文件免安装版，两者使用同一份 Release 程序，共享当前 Windows 用户的本机配置、凭据与会话单实例锁。禁止在 EXE 旁存配置或随程序迁移密码。升级与卸载保留个人数据。切换版本不得自动改写开机启动路径。用隔离目录和虚构数据验证双向切换、单实例和启动项归属。缺 Npcap 引导官方安装，不捆绑驱动或自动更新服务。发布前核实授权、版本、依赖及构建来源。
