// Launch the actual unpacked executable on a private, non-interactive window station.
// Its clipboard, hotkeys and desktop are distinct from the signed-in user's.
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

partial class PortableProbe {
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct Startup {
        public int cb;
        public string reserved, desktop, title;
        public int x,y,w,h,cols,rows,fill,flags;
        public short show,bytes;
        public IntPtr data,input,output,error;
    }
    struct Child { public IntPtr process, thread; public int pid, tid; }
    [StructLayout(LayoutKind.Sequential)]
    struct Box { public int left, top, right, bottom; }
    [DllImport("kernel32", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcess(string exe,StringBuilder line,IntPtr proc,IntPtr thread,bool inherit,int flags,IntPtr env,string dir,ref Startup si,out Child child);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
    [DllImport("user32", SetLastError=true)] static extern IntPtr CreateWindowStation(string name,uint flags,uint access,IntPtr sec);
    [DllImport("user32", SetLastError=true)] static extern IntPtr CreateDesktop(string name,string dev,IntPtr mode,uint flags,uint access,IntPtr sec);
    [DllImport("user32")] static extern bool SetProcessWindowStation(IntPtr sta);
    [DllImport("user32", SetLastError=true)] static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport("user32")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls,string name);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr after,string cls,string name);
    [DllImport("user32")] static extern int GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32")] static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32")] static extern bool IsWindow(IntPtr h);
    [DllImport("user32")] static extern int GetDpiForWindow(IntPtr h);
    [DllImport("user32")] static extern bool GetWindowRect(IntPtr h,out Box b);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h,uint msg,IntPtr w,string text);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32",EntryPoint="GetClassLongPtrW")] static extern IntPtr ClassIcon(IntPtr h,int index);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
    [DllImport("user32")] static extern bool GetLayeredWindowAttributes(IntPtr h,out uint key,out byte alpha,out uint flags);
    [DllImport("user32")] static extern uint GetClipboardSequenceNumber();
    [DllImport("user32")] static extern bool RegisterHotKey(IntPtr h,int id,uint mods,uint vk);
    [DllImport("user32")] static extern bool UnregisterHotKey(IntPtr h,int id);
    [DllImport("user32")] static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
    delegate bool EnumProc(IntPtr h,IntPtr l);
    [DllImport("user32")] static extern bool ShowWindow(IntPtr h,int how);
    [DllImport("user32")] static extern bool EnumChildWindows(IntPtr h,EnumProc e,IntPtr l);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder value,int n);
    [DllImport("user32")] static extern int GetDlgCtrlID(IntPtr h);
    static readonly IntPtr Zero=IntPtr.Zero;
    static readonly string station="TapianTest"+Guid.NewGuid().ToString("N");
    static string exe, pattern, config, desktop;
    static bool keysOnly;
    static IntPtr tray,overlay;
    static int dpi;
    static Process app;
    static readonly string host="Tapian.Portable.Tray", capture="TapianCaptureOverlay", pin="Tapian.Pin", panel="Tapian.Panel";
    static void Check(bool ok,string why) { if(!ok)throw new Exception(why); }
    static void Pass(string s){Console.WriteLine("PASS "+s);}
    static void Wait(Func<bool> ready,string why){
        Stopwatch sw=Stopwatch.StartNew();
        while(!ready()){
            Application.DoEvents();
            Thread.Sleep(30);
            if(sw.ElapsedMilliseconds>8500){
                var caption=new StringBuilder(512);
                GetWindowText(FindWindow("#32770",null),caption,512);
                throw new Exception(why+" timed out, dialog "+caption.ToString());
            }
        }
    }
    static IntPtr Find(string cls) {
        var h=FindWindow(cls,null);
        int pid; GetWindowThreadProcessId(h,out pid);
        return h!=Zero && app!=null && app.Id==pid ? h : Zero;
    }
    static IntPtr Window(string cls){
        IntPtr h=Zero;
        Wait(()=> (h=Find(cls))!=Zero,cls);
        return h;
    }
    static void Send(IntPtr h,uint msg,int w,int l){
        Check(h!=Zero&&PostMessage(h,msg,(IntPtr)w,(IntPtr)l),"post "+msg);
    }
    static void Close(IntPtr h){Send(h,0x10,0,0);Wait(()=>!IsWindow(h),"close");}
    static void Start(){
        app=Launch();
        tray=Window(host);
        Console.WriteLine("PID "+app.Id);
    }
    static Process Launch(){
        var si=new Startup();
        si.cb=Marshal.SizeOf(si);
        si.desktop=desktop;
        Child child;
        var line=new StringBuilder("\""+exe+"\" --test-image \""+pattern+"\"");
        Check(CreateProcess(exe,line,Zero,Zero,false,0,Zero,Path.GetDirectoryName(exe),ref si,out child),"CreateProcess "+Marshal.GetLastWin32Error());
        var proc=Process.GetProcessById(child.pid);
        Check(proc.Handle!=Zero,"process handle");
        CloseHandle(child.process);CloseHandle(child.thread);
        return proc;
    }
    static void Quit(){
        Send(tray,0x111,2,0);
        Check(app.WaitForExit(5000)&&app.ExitCode==0,"normal tray exit");
    }
    static void Opened(){
        overlay=Window(capture);
        dpi=Math.Max(96,GetDpiForWindow(overlay));
    }
    static void Open(){
        Send(tray,0x8001,0,0x10400);
        Opened();
    }
    static int Pos(int x,int y){return x|(y<<16);}
    static void Key(int code){Send(overlay,0x100,code,0);}
    static void Drag(int x,int y,int u,int v){
        Send(overlay,0x201,1,Pos(x,y));
        Send(overlay,0x200,1,Pos(u,v));
        Send(overlay,0x202,0,Pos(u,v));
    }
    static int Px(int value){return (value*dpi+48)/96;}
    static void Click(int x,int y){Drag(x,y,x,y);}
    static void Tool(int index,int right=1000,int bottom=510,int row=0){
        int columns=Math.Min(19,(1100-Px(16))/Px(36));
        int left=Math.Max(0,right-Px(36)*columns-Px(8));
        int mainRows=(19+columns-1)/columns;
        int rows=mainRows+(row==0?0:(9+columns-1)/columns);
        int height=rows*Px(34)+Px(8);
        int top=bottom+Px(8);
        if(top+height>700)top=bottom-height-Px(8);
        int y=(row==0?0:mainRows)+index/columns;
        Click(left+Px(4)+Px(36)*(index%columns)+Px(18),top+Px(4)+Px(34)*y+Px(17));
    }
    static Bitmap Copy(){
        Key(13);
        Wait(()=>!IsWindow(overlay),"copy");
        Wait(()=>Clipboard.ContainsImage(),"CF_DIB");
        using(var im=Clipboard.GetImage()){return new Bitmap(im);}
    }
    static void Selection(){Open(); Drag(10,10,999,509);}
    static void Paint(IntPtr h,Bitmap image){
        using(var graphics=Graphics.FromImage(image)){
            var dc=graphics.GetHdc();
            try { Check(PrintWindow(h,dc,1),"render client"); }
            finally {graphics.ReleaseHdc(dc);}
        }
    }
    static Bitmap Render(IntPtr h,string name){
        Box frame;Check(GetWindowRect(h,out frame),"window rectangle");
        var image=new Bitmap(frame.right-frame.left,frame.bottom-frame.top,System.Drawing.Imaging.PixelFormat.Format24bppRgb);
        Paint(h,image);
        image.Save(Path.Combine(Path.GetDirectoryName(exe),name+".png"),System.Drawing.Imaging.ImageFormat.Png);
        return image;
    }
    static void CheckIcons(IntPtr h){
        foreach(int index in new int[]{-14,-34}){
            var handle=ClassIcon(h,index);
            Check(handle!=Zero&&handle==ClassIcon(tray,index),"shared window and tray icon");
            using(var icon=Icon.FromHandle(handle))
            using(var pixels=icon.ToBitmap()){
                int n=pixels.Width;
                var cream=pixels.GetPixel(n/3,n/3);
                var gold=pixels.GetPixel(n*2/3,n*2/3);
                var blue=pixels.GetPixel(n/2,n/5);
                Check(n>=16&&cream.R>cream.B+10&&gold.R>gold.B+30&&cream.B>gold.B&&blue.B>blue.R+20&&pixels.GetPixel(0,0).A==0,"color icon and transparency");
            }
        }
    }
    static void ContinuousDrag(){
        Open();
        CheckIcons(overlay);
        // Inspect the changing edge and both sides before mouse-up, including reversals.
        using(var frame=new Bitmap(1100,700,System.Drawing.Imaging.PixelFormat.Format24bppRgb)){
            SendMessage(overlay,0x201,(IntPtr)1,(IntPtr)Pos(80,200));
            for(int i=0;i<96;i++){
                int x=490+19*Math.Abs(i%48-24);
                SendMessage(overlay,0x200,(IntPtr)1,(IntPtr)Pos(x,500));
                Paint(overlay,frame);
                Check(frame.GetPixel(x,295).B==255&&frame.GetPixel(x-30,295).B==224
                    &&frame.GetPixel(x+30,295).B<180,"selection frame "+i);
            }
            SendMessage(overlay,0x202,Zero,(IntPtr)Pos(945,500));
            SendMessage(overlay,0x201,(IntPtr)1,(IntPtr)Pos(490,270));
            for(int i=0;i<96;i++){
                int dx=7*Math.Abs(i%48-24)-60;
                SendMessage(overlay,0x200,(IntPtr)1,(IntPtr)Pos(490+dx,270));
                Paint(overlay,frame);
                Check(frame.GetPixel(80+dx,360).B==255&&frame.GetPixel(110+dx,360).B==224
                    &&frame.GetPixel(60+dx,360).B<180,"move frame "+i);
            }
            SendMessage(overlay,0x202,Zero,(IntPtr)Pos(490,270));
        }
        Key(27); Wait(()=>!IsWindow(overlay),"end drag");
        Pass("192 drag/move frames with intact selection, border and exterior mask");
    }
    static void Test(){
        Start();
        Pass("isolated tray host");
        Open();
        Console.WriteLine("DPI "+dpi);
        Drag(84,80,163,139);
        Drag(110,102,116,106);
        Drag(169,114,179,114);
        using(var image=Copy()){
            Check(image.Width==90&&image.Height==60,"90x60 selection");
            Check(image.GetPixel(20,20).R==255,"frozen pixels");
        }
        Pass("tray capture, move, resize, Enter, clipboard dimensions and pixels");
        Selection();
        Tool(3); Drag(50,250,150,310);
        Tool(4); Drag(460,350,510,400);
        Tool(5); Drag(550,260,650,260);
        Tool(6); Click(730,270); Click(780,270);
        Tool(7); Drag(60,350,140,405);
        Tool(8); Drag(200,250,400,340);
        Tool(9); Click(450,300);
        IntPtr edit=Zero;
        Wait(()=> (edit=FindWindowEx(overlay,Zero,"Edit",null))!=Zero,"text annotation");
        Clipboard.SetText("拓片\r\nTapian");
        Send(edit,0x302,0,0);
        Send(edit,0x100,13,0);
        Wait(()=> !IsWindow(edit),"text commit");
        Click(710,415);
        Wait(()=> (edit=FindWindowEx(overlay,Zero,"Edit",null))!=Zero,"second text annotation");
        Check(SendMessage(edit,12,Zero,"取消")!=Zero,"Chinese edit input");
        Send(edit,0x100,27,0);
        Wait(()=>!IsWindow(edit),"cancel draft");
        Tool(10);Tool(7,1000,510,1);
        Tool(7); Drag(800,320,850,360);
        Drag(890,320,930,360); Tool(11);
        Tool(10); Tool(8,1000,510,1);
        Send(overlay,0x200,0,Pos(5,500));
        uint original=GetClipboardSequenceNumber();
        Key(67);
        Wait(()=>GetClipboardSequenceNumber()!=original&&Clipboard.ContainsText(),"picker");
        Check(Clipboard.GetText()=="#2090E0","original pixel HEX: "+Clipboard.GetText());
        Pass("full-frame color picker and HEX");
        using(var image=Copy()){
            Check(image.Width==990&&image.Height==500,"export size");
            Check(image.GetPixel(40,260).R==255,"rectangle edge");
            Check(image.GetPixel(470,360).R==255,"arrow");
            Check(image.GetPixel(580,250).R==255,"pen");
            Check(image.GetPixel(720,253).R==255,"number");
            Check(image.GetPixel(70,360).R==255,"redaction");
            Check(image.GetPixel(198,260)==image.GetPixel(199,260),"mosaic block");
            Check(image.GetPixel(810,330).R==0,"black palette");
            Check(image.GetPixel(900,330).R==32,"undo");
            for(int x=700;x<770;x++)for(int y=387;y<420;y++)Check(image.GetPixel(x,y).R==32,"cancelled text pixels");
            int ink=0;
            for(int x=425;x<620;x++)for(int y=265;y<320;y++)if(image.GetPixel(x,y).R>160)ink++;
            if(ink<=20)image.Save(Path.Combine(Path.GetDirectoryName(exe),"failed.png"),System.Drawing.Imaging.ImageFormat.Png);
            Check(ink>20,"text ink "+ink);
        }
        Pass("seven tools, Chinese text, color, undo, composited clipboard pixels");
        Send(tray,0x111,4,0);
        var pinned=Window(pin);
        Box before,after;GetWindowRect(pinned,out before);
        Send(pinned,0x20a,120<<16,Pos(before.left+100,before.top+100));
        Wait(()=>{GetWindowRect(pinned,out after);return after.right-after.left>before.right-before.left;},"wheel zoom");
        Send(pinned,0x20a,(-120<<16)|4,0);
        Wait(()=>{uint color,flags;byte alpha;return GetLayeredWindowAttributes(pinned,out color,out alpha,out flags)&&alpha<255&&alpha>=51;},"opacity");
        Selection();Key(80);Wait(()=>!IsWindow(overlay),"pin shortcut");
        Check(FindWindowEx(Zero,Find(pin),pin,null)!=Zero,"two pins");
        Close(pinned);
        var another=Window(pin);
        Send(another,0xa5,2,0);Wait(()=>!IsWindow(another),"right click close");
        Pass("clipboard pin, zoom, opacity, multiple pins and close");
        Open();Drag(0,0,619,179);Tool(12,620,180);
        Wait(()=>!IsWindow(overlay),"OCR");
        var ocr=Clipboard.GetText();
        Check(ocr.Contains("中文")&&ocr.Contains("Tapian")&&ocr.Contains("2026"),"OCR "+ocr);
        Pass("local Chinese and English OCR");
        Open();Drag(0,0,619,179);Tool(7,620,180);Drag(0,0,605,90);Tool(12,620,180);
        Wait(()=>!IsWindow(overlay),"OCR on redacted pixels");
        var covered=Clipboard.GetText();
        Check(covered.Contains("Tapian")&&!covered.Contains("中文"),"OCR leaked a redacted line");
        Pass("OCR sees only composited pixels");
        Open();Drag(645,0,1099,226);Tool(14,1100,227);
        Wait(()=>!IsWindow(overlay),"QR");
        var qr=Clipboard.GetText();
        Check(qr.Contains("Tapian QR 123")&&qr.Contains("拓片本地"),"QR "+qr);
        Pass("two local QR codes and Unicode copy");
        uint previous=GetClipboardSequenceNumber();
        Selection(); Tool(12);Key(27);Thread.Sleep(600);
        Check(IsWindow(overlay)&&previous==GetClipboardSequenceNumber(),"cancelled OCR");
        Send(overlay,0x205,0,0);
        Wait(()=>!IsWindow(overlay),"right-click cancel");
        Check(previous==GetClipboardSequenceNumber(),"cancel clipboard");
        Pass("cancel recognition, cancel capture, unchanged clipboard");
        Open();Drag(200,250,280,330);Key(39);Key(40);
        using(var shifted=Copy()){Check(shifted.Width==81&&shifted.Height==81&&shifted.GetPixel(0,0).R==201,"one original pixel nudge");}
        Pass("one pixel arrow key movement");
        var clock=Stopwatch.StartNew();
        Send(tray,0x111,3,0);Opened();
        Check(clock.ElapsedMilliseconds>=2900,"delay");
        Drag(20,200,79,239);Key(39);Tool(1,81,240);
        using(var image=Copy()){Check(image.Width==1100&&image.Height==700,"select all");}
        Pass("3 second delay and full display");
        Quit();Pass("clean exit");
    }
    static void WindowTests(){
        ContinuousDrag();
        Send(tray,0x111,6,0);var monitor=Window(panel);CheckIcons(monitor);Thread.Sleep(750);Render(monitor,"memory").Dispose();Close(monitor);
        Pass("memory graph lifecycle");
        using(var reference=new Form()){
            reference.StartPosition=FormStartPosition.Manual;
            reference.FormBorderStyle=FormBorderStyle.None;
            reference.Bounds=new Rectangle(100,120,250,200);
            reference.Show();ShowWindow(reference.Handle,5);reference.Refresh();Application.DoEvents();
            Selection();Tool(2);Click(125,160);
            Key(80);Wait(()=>!IsWindow(overlay),"clicked window pin");
            var clicked=Window(pin);Box result;GetWindowRect(clicked,out result);Close(clicked);
            Check(result.right-result.left==250&&result.bottom-result.top==200,"click window bounds "+(result.right-result.left)+" x "+(result.bottom-result.top));
            Pass("clicked window");
            Open();
            Send(overlay,0x200,0,Pos(130,170));Key(32);
            Key(80);Wait(()=>!IsWindow(overlay),"Space window pin");
            var picked=Window(pin);GetWindowRect(picked,out result);Close(picked);
            Check(result.right-result.left==250&&result.bottom-result.top==200,"window bounds");
        }
        Pass("window selection by Space and toolbar");
        Selection();Tool(7);Drag(55,310,130,420);
        Thread.Sleep(120);
        using(var preview=Render(overlay,"preview")){
            Check(preview.GetPixel(70,370).R==255,"redaction preview");
            Check(preview.GetPixel(50,620).B<200,"dim exterior of selection");
        }
        Tool(16);
        var cancelled=Window("#32770");
        Send(cancelled,0x111,2,0);
        Wait(()=>!IsWindow(cancelled),"cancel save");
        Check(IsWindow(overlay),"selection lost on cancel save");
        Tool(16);
        var dialog=Window("#32770");
        var file=Path.Combine(Path.GetDirectoryName(exe),"saved.png");
        IntPtr field=Zero;
        Wait(()=>{
            EnumChildWindows(dialog,(h,l)=>{
                var s=new StringBuilder(100);
                GetClassName(h,s,100);
                if(s.ToString()=="Edit"&&GetDlgCtrlID(h)==1001){field=h;return false;}
                return true;
            },Zero);
            return field!=Zero;
        },"save dialog filename");
        Check(SendMessage(field,12,Zero,file)!=Zero,"save filename");
        Send(dialog,0x111,1,0);
        Wait(()=>!IsWindow(overlay),"save PNG");
        using(var png=new Bitmap(file)){
            Check(png.Width==990&&png.Height==500&&png.GetPixel(70,360).R==255,"saved pixel");
        }
        Pass("save dialog and composited PNG");
        Selection();Tool(7);Drag(55,310,130,420);Tool(8);Drag(60,330,120,395);
        Key(80);Wait(()=>!IsWindow(overlay),"composited pin");
        var pinView=Window(pin);Thread.Sleep(180);
        CheckIcons(pinView);Pass("tray, overlay, tool and pin use matching color icons");
        using(var preview=Render(pinView,"pinned")){
            Check(preview.GetPixel(70,360).R==255&&preview.GetPixel(70,360).G==59,"pin keeps solid over mosaic");
        }
        Send(pinView,0xa3,2,0);
        Wait(()=>!IsWindow(pinView),"double click close");
        Pass("composited pin pixels, redaction under mosaic and double click");

    }
    static void Keys(){
        Start();
        WindowTests();
        Send(tray,0x111,5,0);var shortcut=Window(panel);
        Render(shortcut,"shortcut").Dispose();Check(RegisterHotKey(Zero,713,0,0x85),"reserve F22");
        Send(shortcut,0x100,0x85,0);Thread.Sleep(350);
        Check(IsWindow(shortcut)&&File.ReadAllText(config).Trim()=="0 134","conflict preservation");
        UnregisterHotKey(Zero,713);
        Send(shortcut,0x100,0x84,0);
        Wait(()=>!IsWindow(shortcut),"F21 shortcut");
        Check(File.ReadAllText(config).Trim()=="0 132","persisted F21");
        Quit(); Start();
        Check(!RegisterHotKey(Zero,713,0,0x84),"restored F21");
        Send(tray,0x312,1,0x840000);Opened();Key(27);
        Wait(()=>!IsWindow(overlay),"Esc");
        var other=Launch(); Check(other.WaitForExit(5000),"single instance");Opened();
        Key(27);Wait(()=>!IsWindow(overlay),"second launch Esc");
        Pass("hotkey conflict, persistence after restart, WM_HOTKEY and duplicate activation");
        Quit();Pass("clean exit");
    }
    [STAThread] static int Main(string[] args){
        exe=Path.GetFullPath(args[0]);pattern=Path.GetFullPath(args[1]);
        config=Path.Combine(Path.GetDirectoryName(exe),"Tapian.hotkey");
        keysOnly=args.Length==3&&args[2]=="keys";
#if PERF_PROBE
        keysOnly=args[2]=="hotkey"||args[2]=="paint"||args[2]=="burst"
            ||args[2]=="integrity"||args[2]=="outside";
        Check(!File.Exists(config),"fresh benchmark directory required");
        File.WriteAllText(config,"0 131");
        File.WriteAllText(Path.ChangeExtension(config,"update"),"false 0\n");
#endif
#if TRANSLATION_PROBE
        keysOnly=args.Length>=4&&args[3]=="screens";
#endif
#if !TRANSLATION_PROBE && !PERF_PROBE
        if(!keysOnly)Check(!File.Exists(config),"use a freshly unpacked package");
        else Check(File.ReadAllText(config).Trim()=="0 134","use probe's own test setting");
        File.WriteAllText(config,"0 134");
#endif
        if(!keysOnly){
            var s=CreateWindowStation(station,0,0xF037F,Zero);
            Check(s!=Zero&&SetProcessWindowStation(s),"create private station");
        }
        string name=keysOnly?station:"Default";
        desktop=(keysOnly?"WinSta0":station)+@"\"+name;
        var d=CreateDesktop(name,null,Zero,0,0xF01FF,Zero);
        Check(d!=Zero,"create private desktop");
        int status=1;
        var t=new Thread(()=>{
            try {
                Check(SetThreadDesktop(d),"enter private desktop "+Marshal.GetLastWin32Error());
                SetThreadDpiAwarenessContext((IntPtr)(-4));
#if TRANSLATION_PROBE
                TranslationTests(args[2],args.Length==5?args[4]:null);
#elif UPDATE_PROBE
                Updates(args[2]);
#elif PERF_PROBE
                Benchmark(args);
#elif SAVE_PROBE
                SaveTests(args[2],int.Parse(args[3]));
#else
                if(keysOnly)Keys();else Test();
#endif
                status=0;
            }catch(Exception e){Console.WriteLine("FAIL "+e.Message+" "+e.StackTrace);}
            finally {
                if(app!=null&&!app.HasExited){
#if TRANSLATION_PROBE
                    var view=Find(capture);if(view!=Zero)Send(view,0x10,0,0);
#endif
                    // A failed save can open a modal warning after the first quit
                    // request and discard that request to preserve the selection.
                    var cleanup=Stopwatch.StartNew();
                    do {
                        var h=Find("#32770");
                        if(h==Zero)h=Find(host);
                        // Find checks the child PID. A window can close before we post.
                        if(h!=Zero)PostMessage(h,0x10,Zero,Zero);
                        if(app.WaitForExit(100))break;
                    } while(cleanup.ElapsedMilliseconds<5000);
                    if(!app.HasExited){
                        status=1;
                        Console.WriteLine("FAIL cleanup timed out for probe PID "+app.Id);
                    }
                }
#if UPDATE_PROBE
                // A failed assertion can occur just after a successful handoff.
                var child=FindWindow(host,null);
                if(child!=Zero)PostMessage(child,0x10,Zero,Zero);
#endif
            }
        });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();t.Join();
        return status;
    }
}
