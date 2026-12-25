using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

partial class PortableProbe {
    static string FileAt(string name) { return Path.Combine(Path.GetDirectoryName(exe),name); }
    static string[] Backups() { return Directory.GetDirectories(Path.GetDirectoryName(exe),"Tapian-backup-*"); }
    static string[] Stages() { return Directory.GetDirectories(Path.GetDirectoryName(exe),".Tapian-stage-*"); }
    static string Requests() { return File.Exists(FileAt("requests.log"))?File.ReadAllText(FileAt("requests.log")).Trim():""; }
    static void Tick() { Send(tray,0x113,3,0); }
    static void VerifyFeedback(string expected) {
        var alert=Window("#32770");
        Wait(()=>{
            var all=new StringBuilder();
            EnumChildWindows(alert,(h,l)=>{
                var text=new StringBuilder(1024);
                GetWindowText(h,text,1024); all.Append(text);
                return true;
            },Zero);
            return all.ToString().Contains(expected);
        },"feedback "+expected);
        Wait(()=>{
            if(!IsWindow(alert))return true;
            PostMessage(alert,0x10,Zero,Zero);
            return false;
        },"close feedback");
    }
    static void Updates(string test) {
        var original=File.ReadAllBytes(exe);
        var expected=File.ReadAllBytes(FileAt("expected.bin"));
        var settings=FileAt("Tapian.update");
        var notice=FileAt("THIRD-PARTY-NOTICES.txt");
        File.WriteAllText(notice,"old notices");
        File.WriteAllText(FileAt("user.txt"),"unchanged");
        Start();
        if(test=="optout") {
            Send(tray,0x111,8,0);
            Wait(()=>File.Exists(settings)&&File.ReadAllText(settings).StartsWith("false "),"disable");
            Quit(); Start(); Tick(); Thread.Sleep(1200);
            Check(Requests()==""&&!app.HasExited,"disabled after restart");
            Send(tray,0x111,7,0);
            VerifyFeedback("开启自动更新");
            Check(Requests()=="check"&&Stages().Length==0,"manual lookup only");
            Quit(); Pass("opt out survives restart, manual feedback without download");
            return;
        }
        if(test=="invalid") {
            Send(tray,0x111,7,0);
            VerifyFeedback("SHA-256");
            Check(Stages().Length==0&&Backups().Length==0&&original.SequenceEqual(File.ReadAllBytes(exe)),"wrong digest");
            Quit(); Pass("invalid digest rejected before staging"); return;
        }
        Selection();
        Tool(9); Click(450,300);
        IntPtr edit=Zero;
        Wait(()=> (edit=FindWindowEx(overlay,Zero,"Edit",null))!=Zero,"annotation");
        Check(SendMessage(edit,12,Zero,"草稿")!=Zero,"enter draft");
        Tick();
        Wait(()=>Stages().Length==1&&File.Exists(Path.Combine(Stages()[0],"Tapian.exe")),"verified package "+Requests());
        Wait(()=>Requests()=="check\ndownload","one check, one download");
        var schedule=File.ReadAllText(settings);
        if(test=="cancel") {
            Send(tray,0x111,8,0);
            Wait(()=>File.ReadAllText(settings).StartsWith("false ")&&Stages().Length==0,"discard pending");
            Send(edit,0x100,27,0); Wait(()=>!IsWindow(edit),"cancel edit");
            Key(27); Wait(()=>!IsWindow(overlay),"close overlay");
            Thread.Sleep(6200);
            Check(!app.HasExited&&Backups().Length==0&&original.SequenceEqual(File.ReadAllBytes(exe)),"cancel blocked installation");
            Quit(); Pass("turning updates off discarded a verified pending package"); return;
        }
        if(test=="quit") {
            Quit(); Thread.Sleep(600);
            Check(Backups().Length==0&&Stages().Length==0&&FindWindow(host,null)==Zero,"quit cancelled pending install");
            Start(); Tick(); Thread.Sleep(1000);
            Check(Requests()=="check\ndownload"&&File.ReadAllText(settings)==schedule,"daily throttle after restart");
            Quit(); Pass("user quit, no relaunch, daily throttle across restarts"); return;
        }
        if(test=="upgrade") {
            Thread.Sleep(6200);
            Check(IsWindow(edit)&&IsWindow(overlay)&&!app.HasExited&&Backups().Length==0,"draft retained");
            Send(edit,0x100,13,0); Wait(()=>!IsWindow(edit),"commit draft");
            Key(80); var pinned=Window(pin);
            Selection();Key(80);Wait(()=>!IsWindow(overlay),"second pin");
            Check(FindWindowEx(Zero,Find(pin),pin,null)!=Zero,"two pins while pending");
            Close(pinned);pinned=Window(pin);
            Thread.Sleep(6100);
            Check(IsWindow(pinned)&&!app.HasExited&&Backups().Length==0,"pin retained");
            Close(pinned);
            Send(tray,0x111,5,0);var editor=Window(panel);
            Thread.Sleep(6100);Check(IsWindow(editor)&&Backups().Length==0,"shortcut editor retained");
            Close(editor);
            Send(tray,0x111,3,0); Opened(); Thread.Sleep(3200);
            Check(IsWindow(overlay)&&Backups().Length==0,"delayed selection retained");
            Key(27); Wait(()=>!IsWindow(overlay),"safe idle");
            Pass("unsaved text, pins, settings and delayed selection defer restart");
            int oldPid=app.Id;
            Check(app.WaitForExit(15000)&&app.ExitCode==0,"old process exit");
            var h=FindWindow(host,null);int pid;
            GetWindowThreadProcessId(h,out pid);
            Check(h!=Zero&&pid!=oldPid&&pid>0,"restarted host PID");
            app=Process.GetProcessById(pid);
            Check(app.Handle!=Zero,"keep restarted process handle for exit status");
            tray=Window(host);
            Check(original.SequenceEqual(File.ReadAllBytes(Path.Combine(Backups().Single(),"Tapian.exe"))),"recoverable backup");
            Check(expected.SequenceEqual(File.ReadAllBytes(exe))&&File.ReadAllText(notice)!="old notices","exact final candidate");
            Check(File.ReadAllText(config).Trim()=="0 134"&&File.ReadAllText(settings)==schedule&&File.ReadAllText(FileAt("user.txt"))=="unchanged","settings retained");
            Check(!File.Exists(FileAt(".Tapian-update.lock"))&&Stages().Length==0,"cleanup");
            Open(); Key(27); Wait(()=>!IsWindow(overlay),"new capture");
            var other=Launch(); Check(other.WaitForExit(5000),"duplicate after upgrade"); Opened();
            Key(27); Wait(()=>!IsWindow(overlay),"new mutex");
            Pass("automatic replacement and restart "+oldPid+" -> "+pid+", exact ZIP bytes, backup, settings, capture, duplicate");
            Send(tray,0x111,8,0);
            Wait(()=>File.ReadAllText(settings).StartsWith("false "),"new binary toggle");
            Quit(); Start();
            Check(File.ReadAllText(settings).StartsWith("false "),"final disabled");
            Quit(); Pass("final packaged app toggle and restart"); return;
        }
        if(test=="rollback") {
            // File creation precedes the last write and flush. Acquire exclusive
            // access and verify the complete candidate before changing a byte.
            var staged=Path.Combine(Stages().Single(),"Tapian.exe");
            Wait(()=>{
                FileStream file;
                try { file=new FileStream(staged,FileMode.Open,FileAccess.ReadWrite,FileShare.None); }
                catch(IOException e){
                    if((e.HResult&0xffff)==32)return false; // ERROR_SHARING_VIOLATION
                    throw;
                }
                using(file)
                using(var reader=new BinaryReader(file)){
                    Check(file.Length==expected.Length&&expected.SequenceEqual(reader.ReadBytes(expected.Length)),"intact staged candidate");
                    file.WriteByte(1);
                    file.Flush(true);
                    return true;
                }
            },"write completed before rollback test");
        }
        using(var held=test=="locked"?new FileStream(exe,FileMode.Open,FileAccess.Read,FileShare.Read):null) {
            Send(edit,0x100,27,0); Wait(()=>!IsWindow(edit),"cancel draft");
            Key(27); Wait(()=>!IsWindow(overlay),"exit overlay");
            Wait(()=>Backups().Length==1&&Stages().Length==0&&!File.Exists(FileAt(".Tapian-update.lock")),"automatic rollback");
            Check(!app.HasExited&&original.SequenceEqual(File.ReadAllBytes(exe))&&File.ReadAllText(notice)=="old notices","restored original");
            Check(File.ReadAllText(settings)==schedule&&File.ReadAllText(config).Trim()=="0 134","retained configuration");
            Open(); Key(27); Wait(()=>!IsWindow(overlay),"capture after rollback");
            Quit(); Pass(test+" restored old version, settings and continued capture");
        }
    }
}
