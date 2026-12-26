using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

// Shared private station, synthetic input and message helpers from PortableProbe.
partial class PortableProbe {
    static string LocalFile(string name) { return Path.Combine(Path.GetDirectoryName(exe),name); }
    static IntPtr SaveDialog(bool full=false) {
        if(full) Click(3840-Px(8)-3*Px(36)+Px(4)+Px(18),2160-2*Px(8)-Px(34)+Px(4)+Px(17));
        else Tool(16);
        var dialog=Window("#32770");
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
        return field;
    }
    // Repeatable high-entropy pixels for measuring an unmodified build.
    static byte[] Noise() {
        using(var image=new Bitmap(3840,2160,System.Drawing.Imaging.PixelFormat.Format24bppRgb)){
            var area=new Rectangle(0,0,image.Width,image.Height);
            var data=image.LockBits(area,System.Drawing.Imaging.ImageLockMode.WriteOnly,image.PixelFormat);
            var pixels=new byte[data.Stride*image.Height];
            new Random(17).NextBytes(pixels);
            Marshal.Copy(pixels,0,data.Scan0,pixels.Length);
            image.UnlockBits(data);
            image.Save(pattern,System.Drawing.Imaging.ImageFormat.Png);
            return pixels;
        }
    }
    static void CheckNoise(string file,byte[] expected) {
        using(var image=new Bitmap(file)){
            Check(image.Width==3840&&image.Height==2160,"4K dimensions");
            var area=new Rectangle(0,0,image.Width,image.Height);
            var data=image.LockBits(area,System.Drawing.Imaging.ImageLockMode.ReadOnly,System.Drawing.Imaging.PixelFormat.Format24bppRgb);
            var actual=new byte[data.Stride*image.Height];
            Marshal.Copy(data.Scan0,actual,0,actual.Length);
            image.UnlockBits(data);
            Check(actual.Length==expected.Length,"4K pixel count");
            for(int i=0;i<actual.Length;i++) if(actual[i]!=expected[i]) throw new Exception("4K pixel mismatch at "+i);
        }
    }
    // Slow case: one synchronous WM_NULL after writer.finish() signals the delay.
    // Normal case: request a 2 ms pause between pings and record the longest WM_NULL.
    static void Measure(int samples,byte[] expected) {
        Check(Stopwatch.IsHighResolution,"high resolution clock");
        bool full=expected!=null;
        using(var log=new StreamWriter(LocalFile("timing.csv"))){
            log.WriteLine("run,hz,ping_after_confirm_ticks,ping_ticks,confirm_to_close_ticks");
            for(int i=1;i<=samples;i++) {
                if(full) { Open(); Drag(0,0,3839,2159); }
                else if(i>1) MarkedSelection();
                string name=(full?"4k-":"slow-")+i;
                var field=SaveDialog(full);
                var path=LocalFile(name+".png");
                Check(SendMessage(field,12,Zero,path)!=Zero,"set filename");
                var dialog=Window("#32770");
                long start=Stopwatch.GetTimestamp(), longest=-1, when=0;
                Send(dialog,0x111,1,0);
                if(!full) Wait(()=>File.Exists(LocalFile(name+".writing")),"writer started");
                do {
                    long before=Stopwatch.GetTimestamp();
                    SendMessage(tray,0,Zero,Zero);
                    long ticks=Stopwatch.GetTimestamp()-before;
                    if(ticks>longest){longest=ticks;when=before-start;}
                    if(!full) break;
                    Thread.Sleep(2);
                    Check(before-start<15*Stopwatch.Frequency,"4K save timeout");
                } while(IsWindow(overlay));
                while(IsWindow(overlay)){
                    Check(Stopwatch.GetTimestamp()-start<15*Stopwatch.Frequency,"save timeout");
                    Thread.Sleep(1);
                }
                long total=Stopwatch.GetTimestamp()-start;
                if(full) CheckNoise(path,expected); else CheckSaved(path);
                string row=String.Join(",",i,Stopwatch.Frequency,when,longest,total);
                log.WriteLine(row);
                Console.WriteLine(row);
            }
        }
    }
    static string SaveAs(string name) {
        var field=SaveDialog();
        var file=LocalFile(name+".png");
        Check(SendMessage(field,12,Zero,file)!=Zero,"set save filename");
        Send(Window("#32770"),0x111,1,0);
        if(name.StartsWith("slow")) Wait(()=>File.Exists(LocalFile(name+".writing")),"writer started");
        return file;
    }
    static void CheckSaved(string path) {
        using(var image=new Bitmap(path))
            Check(image.Width==990&&image.Height==500&&image.GetPixel(70,360).R==255
                &&image.GetPixel(70,360).G==59&&image.GetPixel(70,360).B==48,"composited saved pixels");
    }
    static void LongPin(bool baseline) {
        using(var image=new Bitmap(400,30000)) Clipboard.SetImage(image);
        Send(tray,0x111,4,0);
        var h=Window(pin);
        Box before,after;
        Check(GetWindowRect(h,out before),"pin bounds");
        int w=before.right-before.left, height=before.bottom-before.top;
        Check(height<3000,"test needs an initial fit below one tenth");
        int anchor=Pos(before.left+w/2,before.top+height/3);
        SendMessage(h,0x20a,(IntPtr)(-120<<16),(IntPtr)anchor);
        Check(GetWindowRect(h,out after),"zoom bounds");
        int down=after.bottom-after.top;
        Console.WriteLine("Long pin height, initial -> wheel down: "+height+" -> "+down);
        if(!baseline) {
            Check(down==height&&before.left==after.left&&before.top==after.top,"zoom-out at fit");
            SendMessage(h,0x20a,(IntPtr)(120<<16),(IntPtr)anchor);
            Check(GetWindowRect(h,out after)&&after.bottom-after.top>height,"zoom in");
            Check(Math.Abs((after.top+(after.bottom-after.top)/3)-(before.top+height/3))<=1,"cursor anchor");
            SendMessage(h,0x20a,(IntPtr)(-120<<16),(IntPtr)anchor);
            Check(GetWindowRect(h,out after)&&after.bottom-after.top==height,"return to initial fit");
        }
        Close(h);
    }
    static void MarkedSelection() { Selection(); Tool(7); Drag(55,310,130,420); }
    static void ChangeDisplay(){
        // Synthetic notification only. Never touch the actual display settings.
        SendMessage(overlay,0x7e,(IntPtr)32,(IntPtr)Pos(800,600));
    }
    static void CancelStale(){
        MarkedSelection();
        SaveDialog();
        var dialog=Window("#32770");
        ChangeDisplay();
        Send(dialog,0x111,2,0);
        Wait(()=>!IsWindow(dialog),"cancel stale save");
        Thread.Sleep(200);
        Check(!IsWindow(overlay),"stale capture restored after display change");
        Pass("discarded obsolete selection after save dialog cancellation");
    }
    static void SaveTests(string mode,int samples) {
        bool baseline=mode=="baseline";
        File.WriteAllText(LocalFile("Tapian.update"),"false 0");
        if(mode=="display"){Start();CancelStale();Quit();return;}
        if(mode=="measure"){ var pixels=Noise();Start();Measure(samples,pixels);Quit();Pass("4K RGB byte comparison");return; }
        Start();
        LongPin(baseline);
        MarkedSelection();
        SaveDialog();
        var cancel=Window("#32770");
        Send(cancel,0x111,2,0);
        Wait(()=>!IsWindow(cancel),"cancel dialog");
        Check(IsWindow(overlay),"cancel lost selection");
        bool exported=File.Exists(LocalFile("exported"));
        Console.WriteLine("Exported before cancellation: "+exported);
        if(!baseline) Check(!exported,"unnecessary export");
        Measure(samples,null);
        if(baseline){ Quit();return; }
        MarkedSelection();
        var path=SaveAs("slow-reentry");
        var timer=Stopwatch.StartNew();
        SendMessage(tray,0,Zero,Zero);
        timer.Stop();
        Check(timer.ElapsedTicks<Stopwatch.Frequency*6/10,"save stalled event loop");
        Key(13); Key(27); Click(50,50); Tool(16);
        Send(overlay,0x10,0,0);
        Send(tray,0x312,1,0);
        Thread.Sleep(100);
        Check(IsWindow(overlay)&&Find("#32770")==Zero&&!File.Exists(path),"save reentry");
        Wait(()=>!IsWindow(overlay),"close after save");
        CheckSaved(path);
        MarkedSelection();
        path=SaveAs("slow-fail");
        using(var locked=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.Read)){
            locked.WriteByte(42); locked.Flush();
            Send(tray,0x10,0,0);
            var warning=Window("#32770");
            Wait(()=>{
                if(!IsWindow(warning))return true;
                PostMessage(warning,0x10,Zero,Zero);
                return false;
            },"dismiss save failure");
        }
        var original=File.ReadAllBytes(path);
        Check(!app.HasExited&&IsWindow(overlay)&&original.Length==1&&original[0]==42,"failed save lost original or selection");
        path=SaveAs("retry");
        Wait(()=>!IsWindow(overlay),"retry save");
        CheckSaved(path);
        CancelStale();
        MarkedSelection();
        path=SaveAs("slow-display");
        ChangeDisplay();
        Wait(()=>!IsWindow(overlay),"committed write after display change");
        CheckSaved(path);
        MarkedSelection();
        path=SaveAs("slow-stale-fail");
        using(var locked=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.Read)){
            locked.WriteByte(42); locked.Flush();
            ChangeDisplay();
            var warning=Window("#32770");
            // MessageBox can be discoverable before its button is initialized.
            Wait(()=>{
                if(!IsWindow(warning))return true;
                PostMessage(warning,0x10,Zero,Zero);
                return false;
            },"dismiss display-change failure warning");
            Wait(()=>!IsWindow(overlay),"discard obsolete selection on failed save");
        }
        Check(File.ReadAllBytes(path)[0]==42,"failure overwrote the original");
        Pass("completed committed write and discarded obsolete capture after failure");
        MarkedSelection();
        path=SaveAs("slow-quit");
        Send(tray,0x10,0,0);
        Check(!app.WaitForExit(150)&&app.WaitForExit(6000)&&app.ExitCode==0,"deferred quit");
        CheckSaved(path);
        Pass("long pin, cancel before export, responsive save, reentry, failed replace, retry and quit");
    }
}
