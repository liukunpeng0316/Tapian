// Compiled with PortableProbe.cs. Never read screen pixels or inject global input.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;

partial class PortableProbe {
    [DllImport("user32", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr SendMessageTimeout(IntPtr h,uint msg,IntPtr w,IntPtr l,uint flags,uint ms,out IntPtr r);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32")] static extern int GetSystemMetrics(int index);
    [DllImport("user32")] static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int height,uint flags);
    [DllImport("kernel32")] static extern int GetCurrentThreadId();
    [DllImport("user32")] static extern bool AttachThreadInput(int caller,int other,bool attach);
    [DllImport("user32")] static extern bool SetKeyboardState(byte[] keys);
    [DllImport("user32")] static extern int GetGuiResources(IntPtr proc,int kind);
    [DllImport("kernel32")] static extern bool GetProcessHandleCount(IntPtr proc,out uint count);
    [DllImport("psapi")] static extern bool GetProcessMemoryInfo(IntPtr proc,out Counters info,int size);
    [StructLayout(LayoutKind.Sequential)]
    struct Counters {
        public int size,faults;
        public long peakWs,ws,peakPaged,paged,peakNonPaged,nonPaged,pageFile,peakPageFile,privateBytes;
    }
    static int width,height,cycle,right,bottom;
    static StreamWriter rows;
    static long Now(){return Stopwatch.GetTimestamp();}
    static void Log(string metric,long t,string hash=""){
        double elapsed=t==0?0:(Now()-t)*1000.0/Stopwatch.Frequency;
        Counters info;
        uint handles;
        Check(GetProcessMemoryInfo(app.Handle,out info,Marshal.SizeOf(typeof(Counters))),"memory counters");
        Check(GetProcessHandleCount(app.Handle,out handles),"handle count");
        rows.WriteLine("{0},{1},{2},{3:F5},{4},{5},{6},{7},{8},{9},{10}",
            width,cycle,metric,elapsed,info.privateBytes,info.peakPageFile,
            handles,GetGuiResources(app.Handle,0),GetGuiResources(app.Handle,1),dpi,hash);
    }
    static void Sync(IntPtr h,uint msg,int w,int l){
        IntPtr ret;
        Check(h!=Zero && SendMessageTimeout(h,msg,(IntPtr)w,(IntPtr)l,2,8000,out ret)!=Zero,
              "sync timeout "+msg+" error "+Marshal.GetLastWin32Error());
    }
    static void FlushPaint(IntPtr h){Sync(h,15,0,0);}
    static IntPtr Visible(string cls){
        long t=Now();
        IntPtr view;
        while((view=Find(cls))==Zero || (keysOnly&&!IsWindowVisible(view))){
            if(Now()-t>8*Stopwatch.Frequency){
                var caption=new StringBuilder(200);
                GetWindowText(Find("#32770"),caption,200);
                throw new Exception(cls+" timeout "+view+" "+caption);
            }
            Thread.Sleep(1);
        }
        FlushPaint(view);
        return view;
    }
    static void Begin(string tag=null){
        long t=Now();
        if(keysOnly) Send(tray,0x312,1,0x830000);
        else Send(tray,0x8001,0,0x10400);
        overlay=Visible(capture);
        dpi=Math.Max(96,GetDpiForWindow(overlay));
        Log(tag??(keysOnly?"hotkeyPaint":"stationOpen"),t);
        if(keysOnly && cycle==0){
            using(var img=new Bitmap(width,height,PixelFormat.Format24bppRgb))
            using(var original=new Bitmap(pattern)){
                Paint(overlay,img);
                Color a=img.GetPixel(7,7),b=original.GetPixel(7,7);
                Check(a.B>50 && a.B<b.B && a.R<b.R,"first masked paint");
                a=img.GetPixel(width-10,height-10);b=original.GetPixel(width-10,height-10);
                Check(a.B>50&&a.B<b.B&&a.R<b.R,"far edge of full-resolution print");
            }
        }
    }
    // A 4K overlay can exceed this isolated desktop. Position the measured
    // edge, toolbar or picker hint on the desktop before starting each timer.
    static void Place(bool farX,bool farY){
        int w=GetSystemMetrics(0),h=GetSystemMetrics(1);
        if(width<=w&&height<=h)return;
        int x=farX?Math.Min(w-width,0):0, y=farY?Math.Min(h-height,0):0;
        Check(keysOnly&&SetWindowPos(overlay,Zero,x,y,0,0,0x15),"position private overlay");
        FlushPaint(overlay);
        Box b;
        Check(GetWindowRect(overlay,out b)&&b.left==x&&b.top==y,"overlay viewport");
    }
    static void End(int code,string name){
        long t=Now();
        Sync(overlay,0x100,code,0);
        Check(!IsWindow(overlay),"overlay did not close");
        if(code==80){
            var view=Visible(pin);
            Log(name,t);
            for(int n=0;n<4;n++){
                t=Now();
                Sync(view,0x20a,(n%2==0?120:-120)<<16,Pos(150,180));
                FlushPaint(view);
                Log("pinZoom",t);
            }
            Sync(view,0x10,0,0);
            Check(!IsWindow(view),"pin close");
        }else Log(name,t);
    }
    static void Mouse(uint id,int x,int y){
        Sync(overlay,id,id==0x202?0:1,Pos(x,y));
        FlushPaint(overlay);
    }
    static void Stroke(int x,int y,int u,int v){
        Mouse(0x201,x,y); Mouse(0x200,u,v); Mouse(0x202,u,v);
    }
    static void Choose(int n){
        int x=right-Px(36)*19-Px(8)+Px(4)+n*Px(36)+Px(18);
        int y=bottom+Px(8)+Px(4)+Px(17);
        Stroke(x,y,x,y);
    }
    static void Markup(){
        long t=Now();
        Choose(3); Stroke(130,155,300,300);
        Choose(4); Stroke(250,550,470,460);
        Choose(5); Stroke(370,210,540,230);
        Choose(6); Stroke(620,250,620,250);
        Choose(7); Stroke(450,350,610,490);
        Choose(8); Stroke(415,325,width*3/4,height*2/3);
        Choose(0);
        Log("sixTools",t);
    }
    static void Motion(string name,int x,int y,int n){
        Mouse(0x201,x,y);
        for(int i=1;i<=n;i++){
            int d=Math.Min(i,n-i);
            long t=Now();
            Mouse(0x200,x+5*d,y+2*d);
            Log(name,t);
        }
        Mouse(0x202,x,y);
    }
    static void StrokeBenchmark(string name,int n){
        Choose(5);
        Mouse(0x201,142,330);
        int x=0,y=0;
        for(int i=1;i<=n;i++){
            x=142+Math.Abs(i%360-180);
            y=330+Math.Abs(i%94-47)+i/24;
            long t=Now();
            Mouse(0x200,x,y);
            Log(name,t);
        }
        Mouse(0x202,x,y);
        Choose(11);
        Choose(0);
    }
    static void Hover(){
        Place(true,true);
        int left=right-Px(36)*19-Px(8)+Px(4)+Px(18);
        int y=bottom+Px(8)+Px(4)+Px(17);
        for(int i=0;i<19;i++){
            long t=Now();
            Mouse(0x200,left+i*Px(36),y);
            Log("hover",t);
        }
        Choose(10);
        Stroke(left+8*Px(36),y+Px(34),left+8*Px(36),y+Px(34));
        for(int i=0;i<24;i++){
            if(i==0||i==13)Place(false,i==0);
            long t=Now();
            Mouse(0x200,130+42*i,height/2+5*(i-12));
            Log("picker",t);
        }
        Sync(overlay,0x100,27,0);
        Check(IsWindow(overlay),"picker not entered");
    }
    static void HandleChanges(){
        Begin("handleOpen");
        Stroke(60,60,right-1,bottom-1);
        Choose(8);Stroke(60,60,right-1,bottom-1);Choose(0);
        for(int i=0;i<20;i++){
            int p=i%2==0?60:120;
            long t=Now();
            Mouse(0x200,p,p);
            Log("mosaicHandle",t);
        }
        End(27,"handleClose");
    }
    static void Pattern(){
        using(var image=new Bitmap(width,height,PixelFormat.Format24bppRgb))
        using(var g=Graphics.FromImage(image))
        using(var brush=new System.Drawing.Drawing2D.LinearGradientBrush(new Point(0,0),new Point(247,85),Color.FromArgb(32,144,224),Color.FromArgb(232,240,251)))
        using(var f=new Font("Segoe UI",18)){
            g.FillRectangle(brush,0,0,width,height);
            for(int y=25;y<height;y+=74)for(int x=15;x<width;x+=290)
                g.DrawString("Tapian 2468 / "+x,f,Brushes.DarkSlateBlue,x,y);
            image.Save(pattern,ImageFormat.Png);
        }
    }
    static string Digest(Bitmap bmp){
        Check(bmp.Width==right-60 && bmp.Height==bottom-60,"selection size");
        Check(bmp.GetPixel(455,365).R==255&&bmp.GetPixel(455,365).G==59,"redaction");
        var data=bmp.LockBits(new Rectangle(0,0,bmp.Width,bmp.Height),ImageLockMode.ReadOnly,PixelFormat.Format32bppArgb);
        try{
            byte[] buf=new byte[data.Stride*bmp.Height];
            Marshal.Copy(data.Scan0,buf,0,buf.Length);
            using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(buf)).Replace("-","");
        }finally{bmp.UnlockBits(data);}
    }
    static void Save(){
        int x=right-Px(36)*3-Px(8)+Px(4)+Px(18),y=bottom+Px(8)+Px(4)+Px(17);
        long start=Now();
        Mouse(0x201,x,y);
        Send(overlay,0x202,0,Pos(x,y));
        var dialog=Window("#32770");
        var file=Path.Combine(Path.GetDirectoryName(exe),"保存"+cycle+".png");
        IntPtr field=Zero;
        Wait(()=>{
            EnumChildWindows(dialog,(h,l)=>{
                var s=new StringBuilder(100);
                GetClassName(h,s,100);
                if(s.ToString()=="Edit"&&GetDlgCtrlID(h)==1001){field=h;return false;}
                return true;
            },Zero);
            return field!=Zero;
        },"save filename");
        Log("saveOpen",start);
        Check(SendMessage(field,12,Zero,file)!=Zero,"save filename");
        long t=Now();
        Send(dialog,0x111,1,0);
        while(IsWindow(overlay)){
            if(Now()-t>8*Stopwatch.Frequency)throw new Exception("PNG timeout");
            Thread.Sleep(1);
        }
        Log("saveConfirm",t);
        Log("saveTotal",start);
        using(var img=new Bitmap(file))Log("pngPixels",0,Digest(img));
    }
    static void Ctrl(int key){
        // Both threads are on this probe's non-interactive desktop. Never
        // use SendInput or attach to the signed-in user's input queue.
        int pid;
        int tid=GetWindowThreadProcessId(overlay,out pid),me=GetCurrentThreadId();
        Check(keysOnly&&pid==app.Id&&tid!=0&&AttachThreadInput(me,tid,true),"private input");
        try{
            var keys=new byte[256];
            keys[17]=128;
            Check(SetKeyboardState(keys),"private keyboard state");
            Sync(overlay,0x100,key,0);
        }finally{
            SetKeyboardState(new byte[256]);
            AttachThreadInput(me,tid,false);
        }
    }
    static void CheckMark(bool black,string label){
        using(var bmp=new Bitmap(width,height,PixelFormat.Format24bppRgb)){
            Paint(overlay,bmp);
            Color c=bmp.GetPixel(515,425);
            Check(black ? (c.R|c.G|c.B)==0 : c.R==255&&c.G==59&&c.B==48,label+" "+c);
        }
    }
    static void Integrity(bool outside){
        Check(keysOnly,"private desktop required");
        Begin();Stroke(60,60,right-1,bottom-1);
        Choose(7);Stroke(450,350,610,490);
        Choose(8);Stroke(415,325,width*3/4,height*2/3);
        CheckMark(false,"solid must cover later mosaic");
        Choose(10);
        int x=right-Px(36)*12-Px(8)+Px(4)+Px(18),y=bottom+Px(8)+Px(4)+Px(17)+Px(34);
        Stroke(x,y,x,y);
        Choose(7);Stroke(480,390,580,465);
        CheckMark(true,"black palette");
        Ctrl(90); CheckMark(false,"undo");
        if(outside){
            Stroke(width-10,height-10,width-10,height-10);
            CheckMark(false,"outside click lost the selection");
        }
        Ctrl(89); CheckMark(true,"redo");
        Ctrl(90); CheckMark(false,"second undo");
        Mouse(0x201,460,370);Mouse(0x200,550,440);
        Sync(overlay,0x215,0,0);
        CheckMark(false,"lost mouse capture kept partial mark");
        Choose(5);
        Mouse(0x201,124,365);
        for(int i=1;i<=1024;i++){
            x=125+Math.Abs(i%350-175);
            y=140+Math.Abs(i%652-326);
            Sync(overlay,0x200,1,Pos(x,y));
        }
        Mouse(0x202,x,y);
        Sync(overlay,0x100,80,0);
        var pinned=Visible(pin);
        using(var bmp=new Bitmap(right-60,bottom-60,PixelFormat.Format24bppRgb)){
            Paint(pinned,bmp);
            Log("integrityPixels",0,Digest(bmp));
        }
        Sync(pinned,0x10,0,0);
        Quit();
        Pass("palette, overlap, cancel, undo/redo, long pen");
    }
    static void Cancellation(){
        Check(!keysOnly,"private station required");
        uint before=GetClipboardSequenceNumber();
        for(int i=0;i<10;i++){
            Begin();
            Stroke(60,60,right-1,bottom-1);
            Choose(i%2==0?12:14);
            Sync(overlay,0x100,27,0);
            Check(IsWindow(overlay),"cancel should return to selection");
            Sync(overlay,0x7e,0,0);
            Check(!IsWindow(overlay),"display change did not close");
        }
        Thread.Sleep(800);
        Check(before==GetClipboardSequenceNumber(),"late clipboard write");
        Begin();
        Stroke(60,60,right-1,bottom-1);Choose(12);
        Quit();
        Check(before==GetClipboardSequenceNumber(),"write on process exit");
        Pass("OCR/QR cancellation and quit");
    }
    static void Benchmark(string[] args){
        Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
        width=int.Parse(args[3]);height=width*9/16;
        right=width-100;bottom=height-140;
        int count=int.Parse(args[4]);
        bool stress=args[2]=="stress"||args[2]=="burst";
        Console.WriteLine("Desktop "+GetSystemMetrics(0)+" x "+GetSystemMetrics(1));
        Pattern();
        using(rows=new StreamWriter(args[5])){
            rows.WriteLine("width,cycle,metric,ms,privateBytes,peakCommitBytes,handles,gdi,user,dpi,pixels");
            Start();
            Sync(tray,0,0,0);
            Log("startup",0);
            if(args[2]=="integrity"||args[2]=="outside"){
                Integrity(args[2]=="outside");return;
            }
            if(args[2]=="cancelJobs"){Cancellation();return;}
            for(cycle=0;cycle<=count;cycle++){
                Begin();
                if(stress){
                    if(cycle%4==0)for(int k=0;k<4;k++)
                        if(keysOnly)Sync(tray,0x312,1,0x830000);
                        else Sync(tray,0x8001,0,0x10400);
                    Stroke(60,60,right-1,bottom-1);
                    Motion("stressMove",450,430,4);
                    if(cycle%10==0)Markup();
                    switch(cycle%5){
                        case 0: if(keysOnly)End(27,"cancel");else End(13,"copy"); break;
                        case 1: End(80,"pin"); break;
                        default: End(27,"cancel"); break;
                    }
                }else if(args[2]=="hotkey"){
                    Stroke(60,60,right-1,bottom-1);
                    Markup();
                    Save();
                }else if(args[2]=="paint"){
                    Stroke(60,60,right-1,bottom-1);
                    Motion("move",450,430,20);
                    Place(true,true);
                    Motion("resize",right-1,bottom-1,20);
                    Place(false,false);
                    StrokeBenchmark("pen",cycle<=1?1280:128);
                    Markup();
                    Motion("markedMove",450,430,20);
                    Place(true,true);
                    Motion("markedResize",right-1,bottom-1,20);
                    Place(false,false);
                    StrokeBenchmark("penWithMosaic",cycle<=1?1280:128);
                    Hover();
                    End(80,"markedPin");
                    Begin();
                    End(27,"cancel");
                    HandleChanges();
                }else{
                    Check(!keysOnly,"private clipboard required");
                    Stroke(60,60,right-1,bottom-1);
                    Markup();
                    End(13,"markedCopy");
                    using(var src=Clipboard.GetImage())
                    using(var bmp=new Bitmap(src))Log("copyPixels",0,Digest(bmp));
                    Begin();
                    Stroke(60,60,right-1,bottom-1);
                    End(13,"copy");
                }
                Sync(tray,0,0,0);
                Check(Find(capture)==Zero&&Find(pin)==Zero,"orphan window");
                Log("idle",0);
                rows.Flush();
            }
            Quit();Pass(args[2]+" "+count+" cycles + warmup");
        }
    }
}
