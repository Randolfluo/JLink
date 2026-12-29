# 第一阶段 · 原工程与保护记录

以下是 2026-12-26 对 MentoHUST 参考工程的初始核对。下文的 Git 状态、运行依赖和静态测试均针对该参考版本。JLink 的[开发进度](status.md)和[后续有线实测](desktop.md)单独记录。

## 证据范围

- 本人实测（用户陈述）：该客户端在自己的网络环境能上网。未指明采用的具体参数、适配器组合或 IP 获取方式，也没有证明 JLink 可以上网。
- 本机检查：原仓库 main 的 HEAD 与本地 origin/main 一致，版本见 [来源](../ref/README.md)，没有刷新远端。已跟踪工作树和暂存区无差异。两份使用教程未跟踪，dist/ 和 .codegraph/ 被忽略。未读 Config.ini、未执行旧二进制。父目录不在任何仓库内，新旧目录相互独立，无目录联接。
- 原 README 推荐 Release_GB|Win32、兼容模式和参数组合。教程中的下载验证与虚拟交换机建议为历史记录，不能证明本机当前运行情况。发布包对空配置的说明不能用于推断已使用目录。
- 工程文件 MentoHUST.vcxproj:42–50 使用 v145、动态 MFC 和多字节配置；原工程通过 wpcap 接口工作，dist 有 x86 客户端和 VC/MFC 运行库。本机检查发现 npcap 服务正在运行、System32 和 SysWOW64 下均有 wpcap.dll（含 Npcap 子目录，文件版本 1.10.7）。未打开抓包句柄，未验证驱动权限、登录或虚拟网卡共存。
- CodeGraph 命中旧版同名符号，以下定位均以 VS2012/MentoHUST/Source/ 为准。旧 references/ 不作为产品要求。

## 源码确认

| 文件和入口 | 现有行为与 JLink 决策 |
| --- | --- |
| MentoHUST.cpp:42 InitInstance，MentoHUSTDlg.cpp:293 MyInitDialog | 枚举窗口尝试唤起旧实例，模态窗口初始化配置、账号、网卡、可选自动认证及托盘。新应用需要独立的单实例保护，启动项与自动连接默认关闭。 |
| AccountPage.cpp:97 WriteConfig、130 OnBnAdd，MentoHUSTDlg.cpp:509 GetAccount | 同一列表项写用户名、可逆编码密码和 IP，新增时校验用户名密码，编辑耦合。改用独立网络设置、稳定账号 ID 与系统凭据。 |
| MentoHUSTDlg.cpp:323 ReadConfig、430 InitAdapterList、561 SaveSelect | 读取紧凑的 CertFlag 参数，pcap 排除环回，保存默认设备名，未命中会选第一项。新应用保留失联设备标识，不擅自换卡。 |
| Process.cpp:64 getAddress、114–121、446 fillHeader | 实际 IPv4 来自选中网卡的 IP 列表首项，DHCP 模式为 0 且指定非零不同 IP 时优先采用指定值，其余使用实际值。新应用分别展示实际 IPv4 与认证用值，不改系统配置。 |
| MentoHUSTDlg.cpp:720 OnOK → Process.cpp:47 startCert、134 openAdapter、205–292 捕获线程和回调 | 主界面校验账号与网卡后打开设备，线程接收事件，直接操作主窗口。典型路径为开始、身份、挑战、成功或失败。JLink 以可取消事件和会话标识隔离 UI。 |
| Process.cpp:323 restart、676 switchState、877 sendEchoPacket，MentoHUSTDlg.cpp:691 OnTimer | 阶段超时有计数，重启可再次循环。默认锐捷 6 模式非教育网分支停止旧心跳，认证成功不能证明互联网可用。JLink 禁止无限重试。 |
| MentoHUSTDlg.cpp:611 ToTray、374 OnDestroy，Process.cpp:364 endCert、912 sendLogoffPacket | 隐藏主窗口，断开时发送注销、终止捕获并无限等待工作线程。销毁入口未显式调用 endCert。JLink 要求退出清理与有界等待，不继承强制压低工作集的定时器。 |
| ParameterPage.cpp:87–114，Process.cpp:294、928、957 | 旧参数包含网关绑定、ARP、DHCP 工具、教育网模式和自定义包。均不默认移植。保留用户主动选择的开机启动、自动连接需求。 |

tests/verify_ruijie6_static.py 的 9 项检查只搜索源码、资源、配置中的文本及函数结构。此前直接调用 9/9 通过，Python 未安装 pytest。它们无法验证实际 UI、凭据保留、网卡切换、时序、登录、断线与退出。

未确认的事项包括更换实际地址后服务器是否要求重认证、原机使用的特定厂商参数、权限与运行稳定性。禁止从私人配置推断，真实认证需单独授权。
