# Windows x64 双版本构建与验收

当前源码版本为 0.2.0 公开预览版。默认构建生成两份未签名的本地产物。仓库不包含这些文件。对外分发的文件名见下方清单，以 [GitHub Releases](https://github.com/Randolfluo/JLink/releases) 为准。

- 中文安装包位于 `installer/Output/JLink-0.2.0-preview-x64-Setup.exe`。
- 单文件免安装版位于 `installer/Output/JLink-0.2.0-preview-x64/JLink.exe`，只需这一个 EXE。不要将免安装版放入已由安装器管理的目录。
- 两者共享当前 Windows 用户的本机配置及凭据。两种入口属于同一个应用，不支持在同一桌面会话中同时常驻。详情见[使用说明](../README.md)。

使用 [Inno Setup](https://jrsoftware.org/isdl.php) 7.1.1 编译，验证过安装工具签名，编译器仅解压在忽略目录。项目未捆绑 Npcap、浏览器或 VC 安装器。

## 构建

在首次构建前执行 `cargo fetch --locked`。默认构建会写入同版本的开发输出目录。若正在运行该目录内的客户端，请在独立目录验证，避免影响日常实例。

在项目根目录使用 PowerShell 7。安装脚本默认查找 `.agent-work/tooling/inno/client/compiler/ISCC.exe` 或 PATH 中的 ISCC，也可以传入编译器的完整路径。

~~~powershell
./installer/build.ps1
~~~

构建脚本使用 cargo metadata 核对锁定版本、许可证和[声明全文](../assets/third-party.txt)，编译本地 target/release，检查 EXE 版本资源，使用同一个程序生成安装包和免安装版。输出对象包含 Setup 和 Standalone 路径。更新依赖时先核实许可，再运行 `./installer/build.ps1 -RefreshNotices` 并审阅差异。当前清单均提供 MIT 选项，unicode-ident 另附 Unicode-3.0。版本来自 Cargo.toml，升级版本时同步修改 assets/windows.rc。安装输出和编译工具不得进入 Git。

安装版另附 JLink-LICENSE.txt（[项目 MIT 许可](../LICENSE)）和 JLink-Notices.txt（第三方声明）。两版主程序均内嵌这两份全文。在程序所在目录用 PowerShell 执行 `.\JLink.exe --notices | Out-Host` 可查看声明。该命令输出后退出，跳过界面、个人配置和网络初始化。加入 MIT 许可前生成的旧包缺少项目许可，请从当前源码重新构建。

## 持续检查与标签发布

[CI 工作流](../.github/workflows/ci.yml)在分支推送和拉取请求时以只读权限检查 Windows x64 MSVC。Rust Stable 拉取锁定依赖后，运行 [check.ps1](check.ps1) 做格式、Clippy、默认离线测试和 Release 优化构建。[首次推送的 Windows CI](https://github.com/Randolfluo/JLink/actions/runs/52456338564) 已通过。该工作流不发起认证、不打包、不上传程序，也不创建 GitHub Release。

[发布工作流](../.github/workflows/release.yml)只处理新建的 `v主版本.次版本.修订号` 标签，数字版本必须与 Cargo.toml 完全对应。首个预览版使用 `v0.2.0`。当前工作流统一传入 `--prerelease --latest=false`，标为公开预览版，不设为 Latest。以后转为稳定版时需同步调整工作流、版本资源、预览文案和对应断言。

**推送符合条件的新标签会在检查通过后自动公开发布。** 请先确认目标提交、[版本说明](notes.md)和发布授权。[本地打包演练](../docs/desktop.md)不创建标签，也不触发 GitHub 发布。

发布构建在只读 Windows 作业中核对 Inno Setup 7.1.1 x64 的 SHA-256 和签名，加载简体中文语言文件。再次执行全部 CI 检查，使用同一份 Release 生成安装包和单文件版。未签名文件只通过校验值核对一致性。仅最后的发布作业拥有仓库内容写权限，该作业不检出源码，不运行下载的程序。它重新计算校验和，确认远端标签仍指向已构建提交，再通过 [GitHub CLI](https://cli.github.com/manual/gh_release_create) 的 `--verify-tag` 发布，不自动补建标签。

发布前通过 `commits/refs/tags/<标签名>` 解析远端标签，比较目标提交与打包提交。对于附注标签，标签对象与提交的 SHA 不同。普通 CI 使用[离线测试](../tests/release-tag.sh)模拟 GitHub CLI，检查正常预发布、标签移动、查询失败及附件被修改四种情况。可在仓库根目录用 Git Bash 运行 `bash tests/release-tag.sh` 复测。

本地可用以下命令演练。请在没有 `dist/` 目录的干净工作区里运行。命令只生成本地文件，无需创建标签或配置 Git 远端。若目标已存在会停止，以免覆盖旧文件。

~~~powershell
cargo fetch --locked
$meta = cargo metadata --offline --locked --format-version 1 --no-deps | ConvertFrom-Json
$version = ($meta.packages | Where-Object name -eq 'jlink').version
./installer/build.ps1 -Tag "v$version"
./tests/release.ps1
~~~

| 唯一允许的四个交付文件 | 用途 |
| --- | --- |
| `JLink-<版本>-x64-Setup.exe` | 当前用户中文安装向导 |
| `JLink.exe` | 单文件程序，与安装器读取的 Release 主程序一致 |
| `RELEASE-NOTES.md` | 由版本说明模板生成，也作为发布正文 |
| `SHA256SUMS.txt` | 前三份文件的 SHA-256，使用 UTF-8 和 LF |

直接运行 `cargo build --release` 可能将本机 Cargo 依赖路径编进 EXE。对外分发只用上述脚本生成的已检查文件。脚本通过 [rustc 路径映射](https://doc.rust-lang.org/rustc/remap-source-paths.html) 和成品字符串检查降低风险。发布前仍需人工审查，尤其要复查截图、版本说明和新加入的文件。

## 离线验收条件

在 Windows 交互桌面运行 `./installer/smoke.ps1`。脚本先检查现有安装、启动项与互斥量，检测到日常实例或已有安装时停止。仅在本轮生成的临时目录中测试安装、同版覆盖、拒绝接管已有独立 EXE、卸载和两版切换。不创建快捷方式，不启用开机启动，不触发校园网认证。

脚本显式调用 tests/editions.rs，使用独立 LOCALAPPDATA、虚构账号和不可用的模拟网卡。借助 Windows 凭据管理器临时保存一条随机键的测试凭据，结束时删除并验证。tests/switch.ps1 只向自己启动的窗口发送消息。启动项路径的额外测试用 `cargo test --offline --locked --bin jlink startup::tests::isolated_path_switch -- --ignored --exact`，使用临时的 HKCU 易失子键，与系统 Run 键隔离。

## 安装与卸载

- 仅限当前用户。默认目录为用户 LocalAppData 下的 Programs/JLink，用户设置位于另一个 JLink 目录。应用、桌面快捷方式、开始菜单项和开机启动项分别处理。安装器不自动启动程序或打开网页。
- 开机启动不改变启动后自动认证偏好。检测到已有启动项时安装器不主动改写，用户可在目标程序内选择「改用此处」并确认。安装和卸载不会覆盖其他程序的同名启动项，卸载仅清理完全匹配当前程序路径的值。已运行时以 AppMutex 提醒退出。
- 准备安装页显示 64 位 Npcap DLL 检测结果，缺少时可在完成页选择官网。运行期还会检查驱动打开与权限。
- 安装器在目标已有 jlink.exe 且没有 unins000.dat 时拒绝覆盖，避免把独立 EXE 纳入卸载范围。正常通过 Windows 已安装的应用卸载。如当前用户的卸载项父键明确返回拒绝访问，安装器通过 [CreateUninstallRegKey 条件](https://jrsoftware.org/ishelp/topic_setup_createuninstallregkey.htm) 跳过注册，显示中文说明，保留安装目录下的 unins000.exe。不会提权或更改访问控制。安装目录本身仍需可写。此时升级请选相同目录。
- 卸载不删除账号设置和凭据。需要清空账号时请先从客户端删除。

## 2026-12-31 · 0.2.0 预览版验收

Windows 11 x64 普通权限下，使用独立临时目录、虚构账号和随机测试凭据。默认构建与本次标签演练生成的两组 EXE 分别逐字节一致，见[实测数据](../docs/desktop.md)。向已有单文件的目录安装返回 7，原文件未变。首次安装、同版本覆盖、卸载均返回 0。卸载登记正常，两份许可证文本与源文件一致。三轮双向切换、单实例、账号与 IP 独立编辑、凭据读回与清理均通过。

另做一次跨版本验收。从 `main` 的 `4f1b50c` 重新构建 0.1.4，在新目录安装，用隔离配置改名并保存手动 IP。退出后在同一目录运行本轮 0.2.0 安装包。安装前后配置哈希不变，注册的名称与版本更新为「JLink 0.2.0 预览版」，安装文件与新版单文件哈希一致。新版读回原选择和手动 IP，切回自动后另一版同步。卸载后保留配置和独立 EXE，虚构密码仍可读，随后由测试清理。旧版安装、升级、卸载均返回 0，未改动实际启动项。

跨版本验收复用现有切换测试并在本地补充两版安装步骤，未纳入默认 CI。未验证真实登录启动、快捷方式、真实凭据迁移或不同 Windows 用户间的切换。

## 2026-12-27 · 0.1.4 外网检测日志

重新构建安装包和单文件。安装欢迎页与程序关于页已说明认证成功后 Ping baidu.com。单文件版本号、哈希和许可文本核对通过，见[交付记录](../docs/desktop.md)。保留正在运行的 0.1.3，未执行需要退出实例的安装、切换及卸载测试。

## 2026-12-27 · 0.1.3 有线认证修复

首次安装、同版覆盖和卸载返回 0，拒绝覆盖已有单文件的检查返回 7。三轮虚构凭据和配置切换均通过。安装目录程序与单文件程序哈希一致，实网验证使用单文件版。安装器与关于页中的“尚未验证”为实测前编译的历史提示。本轮保留已验证文件及其校验值，实际范围见[有线实测](../docs/desktop.md)。

## 2026-12-27 · 0.1.2 双版本验证

首轮在安装版切回自动 IP 的组合断言处超时，未记录当时主面板是否可见，无法确定原因为写入延迟或隐藏面板未刷新。拆分了配置写入、设置响应及可见面板检查，并让免安装版在面板收起时保存。复测确认两版均完成持久化，面板重新显示后内容正确，三个切换步骤通过，凭据读回和删除通过。安装目录冲突保护返回 7，独立目录首次安装、覆盖与卸载均返回 0。见[新产物记录](../docs/desktop.md)。

## 2026-12-27 · 0.1.1 双版本验证

在普通用户的 Win11 x64 桌面完成。向单文件所在目录安装时，PrepareToInstall 明确提示已有独立程序，返回 7，原文件哈希未变。改用空目录后，首次安装和同版本覆盖均返回 0，均正常注册卸载项，安装文件与单文件版和本轮 Release 逐字节一致。安装版的许可文件和单文件版的重定向输出与 16,924 字节的源文件一致。

免安装版更改虚构账号名称和手动 IP → 安装版读取新值并切回自动 → 免安装版读回自动模式。三轮中，另一份程序启动后都唤起原实例并退出，凭据引用、选中账号 ID、网卡选择不变，测试密码仍可读。单文件所在目录到最后只有 JLink.exe。卸载返回 0，应用目录中的主程序和 Windows 卸载登记消失；配置哨兵和独立 EXE 哈希均未改变。真实启动项测试前后均不存在。校验值见[验收数据](../docs/desktop.md)。

## 2026-12-26 · 0.1.0 早期证据

Win11 build 26200，安装测试使用独立临时目录、虚构配置、静默参数，禁用快捷方式、启动项和运行应用。脚本在已有安装、运行实例或启动项时停止。每次核对二进制与当前 Release 一致，校验配置哨兵哈希和启动项，最后只运行本轮目录内的卸载器并检查残留。

早期构建在写入 HKCU 卸载记录时报告错误 5，自动回滚。单独的文件测试通过后将条件检测整合进同一安装包，已移除临时变体。当时的开发安装包在该受限环境走权限不足分支，首次安装、同版本覆盖、卸载均返回 0。此轮只验证了受限分支。

## 2026-12-27 · 0.1.0 常规权限复验

对本轮输出的同一个开发安装包运行 installer/smoke.ps1。Windows 11 x64、普通用户权限、独立临时安装目录、无快捷方式和启动项、使用虚构配置哨兵。首次安装与同版覆盖均为 registered=True、fallback=False，返回码分别为 0、0。两次安装文件与本轮 Cargo Release 哈希一致。卸载返回 0，测试应用文件和 Windows 卸载登记都已清理。配置文件哈希未变。

未测试交互式向导全部路径、默认位置实际写入、快捷方式创建、实际开机启动、旧版跨版本升级、真实凭据迁移和 Windows 10。产物校验值见[验收数据](../docs/desktop.md)。
