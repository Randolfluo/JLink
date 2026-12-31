# JLink

给暨南大学有线校园网用户的 Windows 原生认证客户端，面向锐捷 6.61 环境。选好账号和网卡后，日常连接从系统托盘完成。**换了 IP，打开网络设置就能单独修改，原密码会保留。**

**[下载 v0.2.0 公开预览版](https://github.com/Randolfluo/JLink/releases/tag/v0.2.0) · Windows x64**　提供中文安装包和单文件免安装版，也可[从源码构建](#从源码构建)。

下图是并排双窗的设计预览，使用虚构账号和示例地址。[查看 Windows 原生网络设置截图](docs/ui/0.1.2-network.png)。

![左侧可选择认证网卡和 IP，右侧显示连接状态与运行日志](docs/ui/side-by-side.png)

## 下载与安装

| 选择 | 文件 | 适用场景 |
| --- | --- | --- |
| 安装版（推荐） | `JLink-0.2.0-x64-Setup.exe` | 跟随中文向导安装，可选快捷方式和开机启动 |
| 单文件免安装版 | `JLink.exe` | 放在安装目录以外的固定位置，双击运行 |

任选其一。两版均未做代码签名，均需单独安装 [Npcap](https://npcap.com/)。下载后可用 PowerShell 的 `Get-FileHash .\JLink.exe -Algorithm SHA256` 与同一版本的 `SHA256SUMS.txt` 比对，安装版请替换为安装包文件名。

## 第一次连接

1. 确认已安装 Npcap，退出其他正在认证的客户端。
2. 打开 JLink。安装版默认仅为当前用户安装。两版默认都不开启开机启动或启动后自动连接。
3. 打开「设置 → 账号管理」，添加本人的校园网账号。可临时显示本次输入的密码。打开「网络设置」，选择物理以太网卡，建议先用「自动获取」。
4. 点击「连接校园网」。认证成功后，程序使用所选网卡的实际 IPv4 向 `baidu.com` 发一组最多 5 次 Ping，日志显示回复数、丢包率和平均延迟。未收到回复时保持认证状态。可另用浏览器确认网页访问。
5. 关闭面板会返回托盘。要结束程序，右键托盘图标选择「退出」。

两版在**同一台电脑、同一 Windows 用户**下共享配置、Windows 凭据和单实例锁。切换版本前从托盘完全退出。移动 EXE 不会带走密码。若开机启动仍指向旧位置，可在「常规」中确认切换。卸载会保留本机数据，需清除已保存的凭据时先在账号管理中删除对应账号。

配置保存在 `%LOCALAPPDATA%\JLink\settings.json`，含账号名与网卡信息。运行日志只在内存中保留最近 500 条。请在 [Issues](https://github.com/Randolfluo/JLink/issues) 反馈版本、复现步骤和脱敏后的错误信息。请勿公开账号、密码、IP、网卡标识、配置文件、个人截图或抓包。

## 与参考客户端的区别

对比对象是[暨南大学环境定制的 MentoHUST Windows 版本](https://github.com/Hjdd14/mentohust-windows-jnu/tree/4a8a7582d14e81a75a89b5fe30edee536cc71bb9)。对比依据见[源码核对记录](docs/reference.md)。

| 日常操作 | MentoHUST Windows 参考版 | JLink |
| --- | --- | --- |
| 更改认证 IP | 用户名、密码和 IP 在同一账号项中编辑 | 单独修改，自动读取或手动指定，不改 Windows 网络设置 |
| 保存密码 | 配置文件中保存可逆编码 | 使用 Windows 凭据管理器，编辑账号时默认保留 |
| 选择网卡 | 通过 pcap 枚举，排除环回 | 列出支持 IPv4 的物理以太网和 Wi-Fi，原选择失效时提示重选 |
| 查看连接情况 | 主窗口可展开运行日志 | 托盘快捷面板和设置双窗共享日志，分开显示认证和外网检测结果 |

## 实测范围

在 Windows 11 x64 的暨南大学有线校园网环境中，用户已手动确认 0.2.0 候选版认证成功，Ping 结果正常写入日志。实测范围有限，长期保活、其他接入点和无线认证仍待验证。**Windows 10 未实测。** 详见[实测记录](docs/desktop.md)和[手动验收](docs/manual-check.md)。

## 从源码构建

准备 Git、Rust Stable（`x86_64-pc-windows-msvc`）、Visual Studio C++ 构建工具、Windows SDK 和 PowerShell 7。首次获取源码和依赖需要联网。已有源码时直接在项目根目录从 `cargo fetch` 开始。

~~~powershell
git clone https://github.com/Randolfluo/JLink.git
Set-Location JLink
cargo fetch --locked
./installer/check.ps1
~~~

生成的程序位于 `target/release/jlink.exe`。[Windows CI](https://github.com/Randolfluo/JLink/actions/workflows/ci.yml) 使用同一检查脚本，执行格式检查、Clippy、离线测试和优化构建，不发起校园网认证。制作安装包还需要带简体中文语言文件的 [Inno Setup](https://jrsoftware.org/inno-setup/downloads)。参阅[打包说明](installer/README.md)和[开发进度](docs/status.md)。

## 许可与致谢

JLink 自有代码采用 [MIT 许可证](LICENSE)。再分发时请保留版权与许可声明。依赖项遵循各自的[第三方许可](assets/third-party.txt)。两版均可在 PowerShell 运行 `.\JLink.exe --notices | Out-Host` 查看完整声明。

感谢 MentoHUST 原作者及 [Hjdd14/mentohust-windows-jnu](https://github.com/Hjdd14/mentohust-windows-jnu) 维护者。JLink 参考了原客户端的功能行为与兼容性设计，使用 Rust 与 Win32 独立实现。构建和发行不包含参考源码、图标或专有数据模板。JLink 的 MIT 许可证不适用于参考项目或 Npcap。安装程序使用 Inno Setup。详见[参考来源](ref/README.md)和[首次公开审查](docs/public-review.md)。
