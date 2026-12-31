using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Diagnostics;
public static class NativeTest {
    [StructLayout(LayoutKind.Sequential)]public struct Rect {public int x,y,r,b;}
    [StructLayout(LayoutKind.Sequential)]public struct Counters {
        public uint Size,Faults;
        public ulong PeakWorking,Working,PeakPaged,Paged,PeakNonPaged,NonPaged,PageFile,PeakPageFile,PrivateBytes,PrivateWorkingSet,SharedCommit;
    }
    [StructLayout(LayoutKind.Sequential)]public struct IO {
        public ulong Reads,Writes,Other,ReadBytes,WriteBytes,OtherBytes;
    }
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string n);
    [DllImport("user32.dll")]public static extern int GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")]public static extern IntPtr GetDlgItem(IntPtr h,int id);
    [DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")]public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")]public static extern bool IsZoomed(IntPtr h);
    [DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,int m,IntPtr a,IntPtr b);
    [DllImport("user32.dll")]public static extern IntPtr SendMessageW(IntPtr h,int m,IntPtr a,IntPtr b);
    [DllImport("user32.dll",EntryPoint="SendMessageW",CharSet=CharSet.Unicode)]public static extern IntPtr SetText(IntPtr h,int m,IntPtr a,string b);
    [DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out Rect r);
    [DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
    [DllImport("user32.dll")]public static extern uint GetGuiResources(IntPtr h,uint flags);
    [DllImport("user32.dll")]public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpi);
    [DllImport("kernel32.dll")]public static extern bool K32GetProcessMemoryInfo(IntPtr h,out Counters c,int n);
    [DllImport("kernel32.dll")]public static extern bool GetProcessIoCounters(IntPtr h,out IO io);
    public static int[] Box(IntPtr h){Rect a; GetWindowRect(h,out a);return new int[]{a.x,a.y,a.r-a.x,a.b-a.y};}
    [StructLayout(LayoutKind.Sequential)] public struct Identifier {public int Size;public IntPtr Hwnd;public int Id;public Guid Guid;}
    [DllImport("shell32.dll")] public static extern int Shell_NotifyIconGetRect(ref Identifier id,out Rect r);
    public static int Tray(IntPtr w){
        var id=new Identifier{Size=Marshal.SizeOf(typeof(Identifier)),Hwnd=w,Id=1};
        Rect box;return Shell_NotifyIconGetRect(ref id,out box);
    }
    [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr h,int rights,out IntPtr token);
    [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr token,int type,IntPtr data,int n,out int bytes);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    static int Integrity(Process p){
        IntPtr token;
        if(!OpenProcessToken(p.Handle,8,out token))return -1;
        var buf=Marshal.AllocHGlobal(512);
        try{
            int bytes;
            if(!GetTokenInformation(token,25,buf,512,out bytes))return -2;
            return Marshal.ReadInt32(Marshal.ReadIntPtr(buf),8);
        } finally{Marshal.FreeHGlobal(buf);CloseHandle(token);}
    }
    [StructLayout(LayoutKind.Sequential)]struct GuiThreadInfo {
        public uint size,flags;
        public IntPtr active,focus,capture,menu,move,caret;
        public Rect rect;
    }
    [DllImport("user32.dll")]static extern bool GetGUIThreadInfo(int thread,ref GuiThreadInfo info);
    [DllImport("user32.dll")]static extern bool IsWindowEnabled(IntPtr h);
    static bool IsMenu(IntPtr panel) {
        var info=new GuiThreadInfo{size=(uint)Marshal.SizeOf<GuiThreadInfo>()};
        int pid;
        int thread=GetWindowThreadProcessId(panel,out pid);
        return pid==Client.Id && GetGUIThreadInfo(thread,ref info) && info.menu==panel && (info.flags&4)!=0;
    }
    public static string Profile;
    // Permit the client's atomic MoveFileEx replacement while this probe reads.
    // Only retry Windows sharing/lock violations, never hide content failures.
    static string ReadProfile(){
        var readTime=Stopwatch.StartNew();
        while(true) {
            try {
                using var stream=new System.IO.FileStream(Profile,System.IO.FileMode.Open,
                    System.IO.FileAccess.Read,System.IO.FileShare.ReadWrite | System.IO.FileShare.Delete);
                using var reader=new System.IO.StreamReader(stream);
                return reader.ReadToEnd();
            } catch (System.IO.IOException ex) when (
                ((ex.HResult & 0xffff)==32 || (ex.HResult & 0xffff)==33) && readTime.ElapsedMilliseconds<1500) {
                Thread.Sleep(15);
            }
        }
    }
    public static Process Client;
    public static Stopwatch Clock=new Stopwatch();
    public static IntPtr Find(string name) {
        var w=FindWindow("JLink."+name+".v1",null);
        if(w!=IntPtr.Zero) {
            int pid;GetWindowThreadProcessId(w,out pid);
            if(pid!=0 && pid!=Client.Id)throw new Exception("Foreign window");
        }
        return w;
    }
    public static void Measure(string name){
        Client.Refresh();
        var h=Client.Handle;
        Counters c;
        if(!K32GetProcessMemoryInfo(h,out c,Marshal.SizeOf(typeof(Counters))))throw new Exception("memory");
        IO i;GetProcessIoCounters(h,out i);
        Console.WriteLine($"{name} ms={Clock.ElapsedMilliseconds} privateKiB={c.PrivateBytes/1024} privateWsKiB={c.PrivateWorkingSet/1024} threads={Client.Threads.Count} handles={Client.HandleCount} gdi={GetGuiResources(h,0)} user={GetGuiResources(h,1)} cpuMs={Client.TotalProcessorTime.TotalMilliseconds} read={i.ReadBytes} write={i.WriteBytes}");
    }
    public static void Wait(Func<bool> f,string msg){
        var t=Stopwatch.StartNew();
        while(!f()){
            if(Client.HasExited || t.ElapsedMilliseconds>6000)throw new Exception("timeout or exit at "+msg);
            Thread.Sleep(12);
        }
    }
    public static void Post(IntPtr w,int msg,int a=0,int b=0){
        if(w==IntPtr.Zero || !PostMessageW(w,msg,(IntPtr)a,(IntPtr)b))throw new Exception("PostMessage "+msg+" exited="+Client.HasExited);
    }
    public static IntPtr Control(IntPtr w,int id){
        Wait(()=>GetDlgItem(w,id)!=IntPtr.Zero,"control "+id);
        return GetDlgItem(w,id);
    }
    public static void Click(IntPtr w,int id){Post(Control(w,id),0xf5);}
    [DllImport("user32.dll",EntryPoint="SendMessageW",CharSet=CharSet.Unicode)]
    static extern IntPtr ReadText(IntPtr h,int msg,IntPtr length,System.Text.StringBuilder text);
    static bool Shows(IntPtr w,int id,string expected){
        var h=GetDlgItem(w,id);
        if(h==IntPtr.Zero)return false;
        var text=new System.Text.StringBuilder(128);
        ReadText(h,13,(IntPtr)text.Capacity,text);
        return text.ToString()==expected;
    }
    // Exercise the same native controls with each copy. No network actions.
    public static void Edition(IntPtr panel,int step) {
        Wait(()=>IsWindowVisible(panel)&&IsWindowEnabled(GetDlgItem(panel,101)),"existing instance raised");
        Click(panel,103);
        Wait(()=>Find("Settings")!=IntPtr.Zero,"settings");
        var p=Find("Settings");
        Control(p,222);
        Wait(()=>Shows(p,217,step==1?"JNU-FIXTURE":"JNU-SHARED"),"selected account");
        if(GetDlgItem(p,218)!=IntPtr.Zero)throw new Exception("password requested");
        if(step==1){
            SetText(Control(p,217),12,IntPtr.Zero,"JNU-SHARED");
            Click(p,211);
            Wait(()=>ReadProfile().Contains("JNU-SHARED")&&IsWindowEnabled(GetDlgItem(p,211)),"rename");
        }
        Click(p,201);
        Wait(()=>Shows(p,224,"已关闭")&&Shows(p,225,"已关闭"),"startup defaults");
        Click(p,203);
        Control(p,212);
        if(step==3){
            if(GetDlgItem(p,215)!=IntPtr.Zero||GetDlgItem(panel,106)!=IntPtr.Zero)throw new Exception("manual override retained");
            return;
        }
        Wait(()=>Shows(p,215,step==1?"192.0.2.91":"192.0.2.92"),"shared manual IP");
        if(step==1){
            if(Tray(panel)>=0 && IsWindowVisible(panel)){
                Post(panel,16); // Explicitly exercise saving while the panel is in the tray.
                Wait(()=>!IsWindowVisible(panel)&&IsWindowVisible(p),"panel hidden, settings still open");
            }
            SetText(Control(p,215),12,IntPtr.Zero,"192.0.2.92");
            Click(p,211);
            Wait(()=>ReadProfile().Contains("192.0.2.92"),"standalone IP persisted");
        }else{
            Click(p,213);
            Wait(()=>GetDlgItem(p,215)==IntPtr.Zero && IsWindowEnabled(GetDlgItem(p,211)),"use automatic address");
            Click(p,211);
            Wait(()=>!ReadProfile().Contains("192.0.2.92"),"installed IP persisted");
        }
        Wait(()=>IsWindowEnabled(GetDlgItem(p,211)),"settings acknowledged IP update");
        // The client skips repainting hidden windows. Validate the visible panel
        // independently of the disk write, including restoration from the tray.
        bool hidden=!IsWindowVisible(panel)||IsIconic(panel);
        Console.WriteLine($"IP persisted step={step} panelHidden={hidden}");
        if(hidden)Post(panel,0x800c);
        Wait(()=>IsWindowVisible(panel)&&!IsIconic(panel)&&
             (GetDlgItem(panel,106)!=IntPtr.Zero)==(step==1),"visible panel IP after save");
    }
    public static string[] PhysicalNames;
    static void CheckAdapterList(IntPtr combo) {
        if(PhysicalNames==null)return;
        int count=(int)SendMessageW(combo,0x146,0,0); // CB_GETCOUNT
        if(count!=PhysicalNames.Length)throw new Exception($"physical count {count} expected {PhysicalNames.Length}");
        foreach(var name in PhysicalNames){
            // Match the prefix including the separator. Never print interface names or addresses.
            if(SetText(combo,0x14c,-1,name+"    ·    ")==(IntPtr)(-1))throw new Exception("missing physical interface");
        }
        if(SendMessageW(combo,0x147,0,0)!=(IntPtr)(-1))throw new Exception("stale adapter silently replaced");
        Console.WriteLine($"physical list count={count} match=PASS");
    }
    static void CheckReveal(IntPtr w,IntPtr p,Action<IntPtr,string> snap) {
        const string sample="Demo-Only-42";
        const int password=218, button=228;
        if(GetDlgItem(p,button)!=IntPtr.Zero)throw new Exception("unexpected reveal with saved password");
        var original=ReadProfile();
        Click(p,223);
        var field=Control(p,password);
        var mask=SendMessageW(field,0xd2,0,0); // EM_GETPASSWORDCHAR
        if(mask==IntPtr.Zero || !Shows(p,button,"显示密码"))throw new Exception("initial mask");
        SetText(field,12,0,sample);
        snap(p,"password-hidden");
        void Toggle(bool show){
            Click(p,button);
            Wait(()=>Shows(p,button,show?"隐藏密码":"显示密码") &&
                SendMessageW(field,0xd2,0,0)==(show?IntPtr.Zero:mask),"password toggle");
            if(GetDlgItem(p,password)!=field || (show&&!Shows(p,password,sample)))throw new Exception("password changed");
        }
        Toggle(true);
        snap(p,"password-shown");
        Toggle(false);
        Toggle(true);
        Post(p,6); // WM_ACTIVATE, WA_INACTIVE
        Wait(()=>SendMessageW(field,0xd2,0,0)==mask && Shows(p,button,"显示密码"),"mask on deactivate");
        Toggle(true);
        Post(p,0x112,0xf020);
        Wait(()=>IsIconic(p)&&SendMessageW(field,0xd2,0,0)==mask,"mask on minimize");
        Post(p,0x112,0xf120);
        Wait(()=>!IsIconic(p)&&Shows(p,button,"显示密码"),"restore hidden");
        Toggle(true);
        Click(p,222);
        Wait(()=>GetDlgItem(p,password)==IntPtr.Zero&&GetDlgItem(p,button)==IntPtr.Zero,"keep saved password");
        Click(p,219);
        field=Control(p,password);
        Wait(()=>Shows(p,button,"显示密码")&&SendMessageW(field,0xd2,0,0)==mask,"fresh add form masked");
        if(SendMessageW(field,14,0,0)!=IntPtr.Zero)throw new Exception("reused password input");
        SetText(field,12,0,sample);
        Toggle(true);
        Click(p,211); // Empty username, validation must conceal the text without saving it.
        Wait(()=>SendMessageW(field,0xd2,0,0)==mask,"hide before validation");
        Toggle(true);
        Click(p,203);
        Wait(()=>GetDlgItem(p,password)==IntPtr.Zero&&GetDlgItem(p,button)==IntPtr.Zero,"clear on page change");
        Click(w,103);
        Control(p,222);
        if(ReadProfile()!=original)throw new Exception("unexpected profile change");
        Console.WriteLine("password reveal, re-mask, discard and keep=PASS");
    }
    public static void Check(IntPtr w, int cycles,int idle,Action<IntPtr,string> snap){
        Measure("start");
        Console.WriteLine("integrity host="+Integrity(Process.GetCurrentProcess())+" child="+Integrity(Client));
        Thread.Sleep(1200);
        bool tray=Tray(w)>=0;
        Console.WriteLine("tray HRESULT="+Tray(w)+" visible="+IsWindowVisible(w));
        if(tray && IsWindowVisible(w)) {Post(w,16);Wait(()=>!IsWindowVisible(w),"hide after second instance");Thread.Sleep(300);}
        if(!tray){Console.WriteLine("Restricted shell. Testing fallback.");Post(w,0x112,0xf020);Wait(()=>IsIconic(w)&&Box(w)[0]<-30000,"fallback");}
        if(tray){
            Post(w,0x800a,1,0x205);
            try { Wait(()=>IsMenu(w),"tray context menu"); }
            finally { Post(w,0x1f); }
            Wait(()=>!IsMenu(w),"dismiss context menu");
            Console.WriteLine("trayMenu=PASS");
        }
        Measure("idle0");
        Thread.Sleep(idle*1000);
        Measure("idle1");
        var t=Clock.ElapsedMilliseconds;
        Post(w,tray?0x800a:0x800c,1,0x202);
        Wait(()=>IsWindowVisible(w)&&!IsIconic(w)&&Box(w)[0]>-30000 && Box(w)[2]>300,"tray");
        Control(w,102);
        Console.WriteLine($"openMs={Clock.ElapsedMilliseconds-t} dpi={GetDpiForWindow(w)}");
        string before=String.Join(",",Box(w));
        Measure("panel");
        snap(w,"main");
        var open=Clock.ElapsedMilliseconds;
        Click(w,102);
        Wait(()=>Find("Settings")!=IntPtr.Zero,"settings");
        var p=Find("Settings");
        Control(p,212);
        Console.WriteLine("settingsMs="+(Clock.ElapsedMilliseconds-open));
        CheckAdapterList(Control(p,212));
        snap(p,"network");
        Console.WriteLine("panel="+before+" settings="+String.Join(",",Box(p)));
        Measure("settings");
        Click(p,214);
        string original=ReadProfile();
        SetText(Control(p,215),12,IntPtr.Zero,"999.0.2.9");
        Click(p,211);
        Thread.Sleep(150);
        if(original!=ReadProfile())throw new Exception("invalid IP changed settings");
        snap(p,"invalid");
        SetText(Control(p,215),12,IntPtr.Zero,"192.0.2.99");
        snap(p,"manual");
        Click(p,211);
        Wait(()=>ReadProfile().Contains("192.0.2.99"),"save IP without adapter");
        Wait(()=>GetDlgItem(w,106)!=IntPtr.Zero && IsWindowEnabled(GetDlgItem(p,211)),"manual IP on panel");
        snap(w,"manual-panel");
        snap(p,"saved");
        Click(p,213);
        Wait(()=>GetDlgItem(p,215)==IntPtr.Zero,"automatic mode");
        Click(p,211);
        Wait(()=>GetDlgItem(w,106)==IntPtr.Zero && IsWindowEnabled(GetDlgItem(p,211)),"restore automatic IP");
        if(ReadProfile().Contains("192.0.2.99"))throw new Exception("manual IP retained");
        Console.WriteLine("IP save and restore=PASS");
        Click(w,103);Control(p,222);
        if(GetDlgItem(p,218)!=IntPtr.Zero)throw new Exception("unexpected password");
        snap(p,"account");
        CheckReveal(w,p,snap);
        SetText(Control(p,217),12,IntPtr.Zero,"JNU-2026-TEST");
        Click(p,211);
        Wait(()=>ReadProfile().Contains("JNU-2026-TEST"),"save with original password");
        Wait(()=>GetDlgItem(p,222)!=IntPtr.Zero,"return from save");
        Thread.Sleep(150);
        Click(w,109);Control(p,110);
        snap(p,"log");
        if(String.Join(",",Box(w))!=before||!IsWindowVisible(w) || IsIconic(w))throw new Exception("panel moved or hidden");
        Click(p,108);
        Wait(()=>GetDlgItem(p,110)==IntPtr.Zero,"clear prefs");
        Wait(()=>GetDlgItem(w,110)==IntPtr.Zero,"clear panel");
        Click(p,206);
        Wait(()=>GetDlgItem(p,108)==IntPtr.Zero && GetDlgItem(p,210)!=IntPtr.Zero,"about page");
        snap(p,"about");
        Post(p,0x100,27);Wait(()=>!IsWindowVisible(p) && GetDlgItem(p,211)==IntPtr.Zero,"esc settings");
        if(GetDlgItem(p,218)!=IntPtr.Zero)throw new Exception("password field retained");
        var height=Box(w)[3];
        Click(w,107);Wait(()=>Box(w)[3]<height,"collapse");
        Click(w,107);Wait(()=>Box(w)[3]==height,"expand");
        if(tray) {
            Post(w,0x800a,1,0x202);
            Wait(()=>!IsWindowVisible(w),"tray collapse");
            Thread.Sleep(300);
            Post(w,0x800a,1,0x202);
            Wait(()=>IsWindowVisible(w),"tray restore");
        }
        Post(w,0x112,0xf030);Wait(()=>IsZoomed(w),"maximize");
        Post(w,0x112,0xf120);Wait(()=>!IsZoomed(w),"restore");
        Post(w,0x112,0xf020);Wait(()=>IsIconic(w),"minimize");
        Post(w,0x800c);Wait(()=>!IsIconic(w) && IsWindowVisible(w) && Box(w)[0]>-30000,"raise");
        Measure("warm");
        for(int i=1;i<=cycles;i++){
            Click(w,102);Wait(()=>IsWindowVisible(Find("Settings")),"cycle");
            p=Find("Settings");Control(p,211);
            Post(p,16);Wait(()=>!IsWindowVisible(p) && GetDlgItem(p,211)==IntPtr.Zero,"close");
            if(i==1 || i==cycles || i%25==0)Measure("closed-"+i);
        }
        Post(w,0x100,27);Wait(()=>tray?!IsWindowVisible(w):IsIconic(w),"esc panel");
        Thread.Sleep(300);
        t=Clock.ElapsedMilliseconds;
        Post(w,tray?0x800a:0x800c,1,0x202);Wait(()=>IsWindowVisible(w)&&!IsIconic(w)&&Box(w)[0]>-30000,"tray reopen");
        Console.WriteLine("reopenMs="+(Clock.ElapsedMilliseconds-t));
        if(tray){Post(w,16);Wait(()=>!IsWindowVisible(w),"close to tray");}else{Post(w,0x100,27);Wait(()=>IsIconic(w),"fallback minimized");}
        Measure("hidden");
        Thread.Sleep(idle*1000);
        Measure("resident");
        if(!tray){Post(w,16);if(!Client.WaitForExit(5000))throw new Exception("fallback exit");}
    }
}
