using System;
using System.Runtime.InteropServices;
using System.Text;
public static class AppWindow {
  private delegate bool Visitor(IntPtr hwnd,IntPtr param);
  [DllImport("user32")] private static extern bool EnumWindows(Visitor v,IntPtr param);
  [DllImport("user32")] private static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
  [DllImport("user32",CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
  [DllImport("user32")] public static extern bool ShowWindowAsync(IntPtr h,int n);
  [DllImport("user32")] public static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
  [DllImport("user32")] public static extern bool IsIconic(IntPtr h);
  [DllImport("advapi32",SetLastError=true)] private static extern bool OpenProcessToken(IntPtr h,uint access,out IntPtr token);
  [DllImport("advapi32",SetLastError=true)] private static extern bool GetTokenInformation(IntPtr token,int kind,IntPtr buffer,int size,out int needed);
  [DllImport("advapi32")] private static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
  [DllImport("advapi32")] private static extern IntPtr GetSidSubAuthority(IntPtr sid,uint index);
  [DllImport("kernel32")] private static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32",SetLastError=true)] private static extern IntPtr OpenProcess(uint access,bool inherit,uint id);
  public static int Integrity(uint pid) {
    var proc=OpenProcess(0x1000,false,pid); if(proc==IntPtr.Zero)throw new System.ComponentModel.Win32Exception();
    IntPtr token=IntPtr.Zero,buf=IntPtr.Zero;
    try {
      if(!OpenProcessToken(proc,8,out token))throw new System.ComponentModel.Win32Exception();
      int needed;GetTokenInformation(token,25,IntPtr.Zero,0,out needed);
      buf=Marshal.AllocHGlobal(needed);
      if(!GetTokenInformation(token,25,buf,needed,out needed))throw new System.ComponentModel.Win32Exception();
      var sid=Marshal.ReadIntPtr(buf); uint n=Marshal.ReadByte(GetSidSubAuthorityCount(sid));
      return Marshal.ReadInt32(GetSidSubAuthority(sid,n-1));
    } finally {Marshal.FreeHGlobal(buf);if(token!=IntPtr.Zero)CloseHandle(token);CloseHandle(proc);}
  }
  [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32",CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr h,StringBuilder s,int n);
  public static IntPtr FindTray(uint pid) {
    IntPtr found=IntPtr.Zero;
    EnumWindows((h,l)=>{uint owner;GetWindowThreadProcessId(h,out owner);
      if(pid==owner){var t=new StringBuilder(256);GetClassName(h,t,256);if(t.ToString()=="tray_icon_app"){found=h;return false;}}
      return true;},IntPtr.Zero);
    return found;
  }
  public static IntPtr Find(uint pid) {
    IntPtr found=IntPtr.Zero;
    EnumWindows((h,l)=>{uint owner;GetWindowThreadProcessId(h,out owner);
      if(pid==owner){var t=new StringBuilder(256);GetWindowText(h,t,256);if(t.ToString()=="url2spout"){found=h;return false;}}
      return true;},IntPtr.Zero);
    return found;
  }
}
