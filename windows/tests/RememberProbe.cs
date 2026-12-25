// Compiled only for the isolated loopback probe. The build substitutes a fresh
// per-run target here and in the disposable Rust source. No production lookup.
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

partial class PortableProbe {
    const string ProbeTarget="__UNIQUE_PROBE_TARGET__";
    const string FirstDummy="local-fixture-not-a-key", SecondDummy="second-fixture-not-a-key";
    const string ReplyText="【本机模拟】会话已过期，请重新登录。";
    [DllImport("user32")]static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("advapi32",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool CredReadW(string target,uint kind,uint flags,out IntPtr value);
    [DllImport("advapi32",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool CredDeleteW(string target,uint kind,uint flags);
    [DllImport("advapi32")]static extern void CredFree(IntPtr value);
    [StructLayout(LayoutKind.Sequential)]
    struct Credential {
        public uint flags,kind;
        public IntPtr target,comment;
        public long written;
        public uint size;
        public IntPtr blob;
        public uint persist,attrs;
        public IntPtr values,alias,user;
    }
    static bool Matches(Credential entry,string fixture){
        if(entry.size!=fixture.Length)return false;
        for(int i=0;i<entry.size;i++)if(Marshal.ReadByte(entry.blob,i)!=fixture[i])return false;
        return true;
    }
    static int Stored(){
        Guid id;
        const string prefix="Tapian.Probe.DeepSeek.";
        Check(ProbeTarget.StartsWith(prefix,StringComparison.Ordinal)&&Guid.TryParseExact(ProbeTarget.Substring(prefix.Length),"N",out id),"unexpected test name");
        IntPtr ptr;
        if(!CredReadW(ProbeTarget,1,0,out ptr)){
            int err=Marshal.GetLastWin32Error();
            Check(err==1168,"test credential lookup failed "+err);
            return 0;
        }
        try{
            var entry=(Credential)Marshal.PtrToStructure(ptr,typeof(Credential));
            Check(entry.kind==1&&entry.persist==2&&entry.blob!=Zero,"expected generic credential with local-machine persistence");
            if(Matches(entry,FirstDummy))return 1;
            if(Matches(entry,SecondDummy))return 2;
            throw new Exception("unexpected test credential, refusing cleanup");
        }finally{CredFree(ptr);}
    }
    static void Fault(string name){
        File.WriteAllText(Path.Combine(folder,"fault.case"),name,new UTF8Encoding(false));
    }
    static bool Visible(IntPtr h,int id){
        return (GetWindowLong(GetDlgItem(h,id),-16)&0x10000000)!=0;
    }
    static bool Ticked(IntPtr h,int id){return SendMessage(GetDlgItem(h,id),0xf0,Zero,Zero)!=Zero;}
    static void Toggle(IntPtr h,int id,bool value){
        Check(Ticked(h,id)!=value,"unexpected starting checkbox");
        Press(h,id);
        Wait(()=>Ticked(h,id)==value,"checkbox transition");
    }
    static void CheckSavedPage(IntPtr h){
        Check(Visible(h,220)&&Field(h,220).Contains("已保存")&&!Visible(h,214)&&!Visible(h,218),"stored state instead of secret");
        Check(Visible(h,219)&&Visible(h,221)&&!Ticked(h,216),"replace and forget visible, no implicit consent");
        Check(SendMessage(GetDlgItem(h,214),14,Zero,Zero)==Zero,"saved secret never populated in the edit");
    }
    static void ClosePrompt(IntPtr h){
        Press(h,2);Wait(()=>!IsWindow(h),"cancel prompt");
        Key(27);EndView();
    }
    static void Manage(){
        StartView("LOCAL MOCK   /   KEY MANAGEMENT",login,false);
        var h=GetDialog();CheckSavedPage(h);
        Press(h,219);Wait(()=>Visible(h,214),"edit replacement");
        SetField(h,214,"not valid");Press(h,1);
        Wait(()=>Field(h,217).Contains("请填写"),"reject bad replacement");
        Check(Stored()==1,"invalid input retained old entry");
        SetField(h,214,SecondDummy);Press(h,222);
        Wait(()=>Visible(h,220),"return without saving");CheckSavedPage(h);
        Press(h,221);Wait(()=>Field(h,219)=="确认忘记","forget confirmation");
        Check(Stored()==1&&!Visible(h,1),"first forget click does not delete or send");
        DialogShot(h,"confirm-forget");
        Press(h,221);Wait(()=>Field(h,219)=="更换","cancel forget");
        CheckSavedPage(h);
        Press(h,219);Wait(()=>Visible(h,214),"change again");
        SetField(h,214,SecondDummy);ClosePrompt(h);
        Check(Stored()==1,"cancelled replacement retained entry");
        Pass("invalid input, abandon replacement and cancel forgetting preserve old entry");
    }
    static void Forget(){
        StartView("LOCAL MOCK   /   FORGET",login,false);
        var h=GetDialog();CheckSavedPage(h);
        Fault("forget");
        Press(h,221);Wait(()=>Field(h,219)=="确认忘记","begin forget");
        Press(h,219);Wait(()=>Field(h,217).Contains("未能忘记"),"forget error");
        Check(Stored()==2,"failed delete preserved old entry");
        Fault("none");
        Press(h,221);Wait(()=>Field(h,219)=="确认忘记","begin forget again");
        Press(h,219);Wait(()=>Field(h,217).Contains("已忘记"),"confirmed forget");
        Check(Stored()==0&&Visible(h,214)&&!Ticked(h,218)&&!Ticked(h,216),"forget clears state and consent");
        DialogShot(h,"forgotten");ClosePrompt(h);
        Pass("failed forget retained entry, confirmed forget removed just the test entry");
    }
    static void RememberChecks(){
        Check(keysOnly&&Stored()==0,"expected a fresh, unused probe target");
        try{
            Fault("none");
            Exercise("only-once",200,login,ReplyText);
            Check(Stored()==0,"one-use never persisted");
            Exercise("first-rejected",401,login,"","remember");
            Check(Stored()==0,"no save on failed authentication");
            Fault("write");
            Exercise("write-fail-first",200,login,ReplyText,"remember");
            Check(Stored()==0,"no entry on failed write");
            Fault("none");
            Exercise("remembered",200,login,ReplyText,"remember");
            Check(Stored()==1,"first remember persisted after process exit");
            Exercise("reuse-first",200,login,ReplyText,"reuse");
            Manage();
            Exercise("replace-rejected",401,login,"","replace",SecondDummy);
            Check(Stored()==1,"401 retained original");
            Exercise("cancel-replacement",200,login,"","replace",SecondDummy);
            Check(Stored()==1,"cancelled request retained original");
            Exercise("use-temporary",200,login,ReplyText,"temporary",SecondDummy);
            Check(Stored()==1,"temporary override did not replace");
            Fault("write");
            Exercise("write-fail-replace",200,login,ReplyText,"replace",SecondDummy);
            Check(Stored()==1,"failed replacement retained original");
            Fault("read");
            Exercise("read-fail",200,login,ReplyText,"unavailable",SecondDummy);
            Check(Stored()==1,"failed read allowed manual once, retained original");
            Fault("none");
            Exercise("reuse-preserved",200,login,ReplyText,"reuse");
            Exercise("replaced",200,login,ReplyText,"replace",SecondDummy);
            Check(Stored()==2,"successful replacement persisted");
            Exercise("reuse-second",200,login,ReplyText,"reuse",SecondDummy);
            Forget();
            Exercise("after-forget",200,login,ReplyText);
            Check(Stored()==0,"restart after forgetting asked for a key, no persistence");
            Pass("verified Windows local credential lifecycle across independent app launches");
        }finally{
            Fault("none");
            // Only remove this run's known invalid fixture, never an unknown value.
            if(Stored()!=0)Check(CredDeleteW(ProbeTarget,1,0),"test cleanup failed");
            Check(Stored()==0,"test entry still present");
            Pass("unique test entry absent after cleanup");
        }
    }
}
