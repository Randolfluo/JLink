# 原生资源

窗口和托盘的 J 字图标由项目 build.rs 根据自有几何图形生成，包含 16、32 和 48 像素三种资源。assets/windows.rc 将五种状态图标与文件版本嵌入 Windows 程序。界面使用系统 Microsoft YaHei UI、Segoe MDL2 Assets，未复制字体或参考客户端资源。

安装版分别以 JLink-LICENSE.txt 和 JLink-Notices.txt 随附[项目 MIT 许可](../LICENSE)与[第三方声明](third-party.txt)。两版的主程序均内嵌两份全文。第三方声明按 Cargo.lock 对应的本地依赖生成。更新锁文件后核对许可，再用 `./installer/build.ps1 -RefreshNotices` 刷新并审阅差异。
