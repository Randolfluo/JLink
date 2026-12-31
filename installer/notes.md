# JLink v{{VERSION}} 公开预览版 · Windows x64

面向暨南大学有线校园网的首个公开预览版。可以从托盘连接、断开和查看日志。换了 IP，只需打开网络设置，账号和密码会保留。

## 下载哪一个

| 文件 | 用途 |
| --- | --- |
| `JLink-{{VERSION}}-x64-Setup.exe` | 推荐日常使用。中文安装向导，默认仅为当前用户安装。 |
| `JLink.exe` | 免安装，放到固定目录直接运行。与安装版二选一即可。 |
| `SHA256SUMS.txt` | 安装包、单文件程序和版本说明的 SHA-256 校验值。 |
| `RELEASE-NOTES.md` | 本页的离线副本。 |

程序和安装包均未做代码签名。请从[项目发布页](https://github.com/Randolfluo/JLink/releases)下载，在 PowerShell 用 `Get-FileHash .\JLink.exe -Algorithm SHA256` 核对校验值。下载了安装包时请替换文件名。校验值可以检查文件完整性，不能证明发布者身份。

## 第一次使用

1. 单独安装 [Npcap](https://npcap.com/)，两种版本都需要它。请先退出其他正在认证的客户端。
2. 在「账号管理」添加账号。在「网络设置」选择物理以太网卡，建议先用自动获取 IPv4。手动指定的地址只用于认证，不会修改 Windows 网络配置。
3. 点击「连接校园网」。认证成功后，程序通过所选网卡的实际 IPv4 向 `baidu.com` 发一组最多 5 次 Ping。两处运行日志同步显示结果，未收到回复时保留认证状态。

两版共用同一台电脑上当前 Windows 用户的配置和 Windows 凭据。切换前请从托盘退出旧实例。复制 EXE 不会带走密码。

## 适用范围与反馈

用户在 Windows 11 x64 的暨南大学有线校园网环境中手动验证了本版候选程序，认证成功，Ping 结果正常写入日志。其他接入点、无线认证和长期保活仍待验证。**Windows 10 未实测。**

遇到问题可在 [Issues](https://github.com/Randolfluo/JLink/issues) 提交版本、系统版本、复现步骤和脱敏错误信息。请勿上传账号、密码、IP、网卡标识、配置、抓包或未遮挡的截图。

JLink 采用 MIT 许可证。在程序目录运行 `.\JLink.exe --notices | Out-Host` 可查看项目许可和第三方声明。
