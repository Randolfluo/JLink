# JLink {{VERSION}} · Windows x64

- 安装版适用于日常使用，默认仅为当前用户安装。单文件版可以直接运行。两版共用当前用户的配置和 Windows 凭据，切换前先从托盘退出旧实例。
- 认证成功后会用所选网卡的实际 IPv4 向 baidu.com 发一组最多 5 次 Ping。结果写入运行日志。没有收到回复时，程序仍保留校园网认证状态。
- 请单独安装 [Npcap](https://npcap.com/)。安装包不含驱动。请用 SHA256SUMS.txt 核对文件，校验值不代替数字签名。
- 主要开发平台为 Windows 11 x64。Windows 10、其他接入点及长时间保活仍需实际验证。
- JLink 采用 MIT 许可证。在程序目录用 PowerShell 运行 `.\JLink.exe --notices | Out-Host` 可查看项目许可和第三方声明。
