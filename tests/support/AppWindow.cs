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
  [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32")] public static extern bool AllowSetForegroundWindow(uint pid);
  [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
  [DllImport("user32")] private static extern bool GetClientRect(IntPtr hwnd,out Rect rect);
  [DllImport("user32")] private static extern uint GetDpiForWindow(IntPtr hwnd);
  [StructLayout(LayoutKind.Sequential)] private struct Rect { public int left,top,right,bottom; }
  [StructLayout(LayoutKind.Sequential)] private struct Point { public int x,y; }
  [DllImport("user32")] private static extern IntPtr SendMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
  [DllImport("user32")] private static extern bool GetMenuItemRect(IntPtr hwnd,IntPtr menu,uint index,out Rect rect);
  [DllImport("user32")] private static extern bool GetCursorPos(out Point pt);
  [DllImport("user32")] private static extern bool SetCursorPos(int x,int y);
  [DllImport("user32")] private static extern IntPtr WindowFromPoint(Point pt);
  [DllImport("user32")] private static extern bool ClientToScreen(IntPtr h,ref Point pt);
  [DllImport("user32")] private static extern void mouse_event(uint flags,uint x,uint y,uint data,UIntPtr extra);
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
    return FindClass(pid,"tray_icon_app");
  }
  public static IntPtr FindClass(uint pid,string name) {
    IntPtr found=IntPtr.Zero;
    EnumWindows((h,l)=>{uint owner;GetWindowThreadProcessId(h,out owner);
      if(pid==owner){var t=new StringBuilder(256);GetClassName(h,t,256);if(t.ToString()==name){found=h;return false;}}
      return true;},IntPtr.Zero);
    return found;
  }
  public static void Quit(uint pid) {
    IntPtr tray=FindTray(pid);
    // WM_COMMAND for Quit in the pinned muda menu (Open is 1001).
    if(tray==IntPtr.Zero || !PostMessage(tray,0x111,(IntPtr)1002,IntPtr.Zero))
      throw new InvalidOperationException("Could not send Quit to test application's tray menu");
  }
  public static void ClickQuitButton(IntPtr hwnd) {
    Rect r;
    if(!GetClientRect(hwnd,out r))throw new InvalidOperationException("Test window disappeared");
    double scale=GetDpiForWindow(hwnd)/96.0;
    var point=new Point {x=r.right-(int)(36*scale), y=r.bottom-(int)(10*scale)};
    if(!ClientToScreen(hwnd,ref point))throw new InvalidOperationException("Could not locate Quit button");
    Click(hwnd,point);
  }
  public static void ChooseTrayQuit(uint pid) {
    var tray=FindTray(pid);
    if(tray==IntPtr.Zero || !PostMessage(tray,6002,IntPtr.Zero,(IntPtr)0x204))
      throw new InvalidOperationException("Test tray icon unavailable");
    var deadline=System.Diagnostics.Stopwatch.StartNew();
    IntPtr menu;
    do {
      menu=FindClass(pid,"#32768");
      if(menu!=IntPtr.Zero) { ClickQuitMenuItem(menu); return; }
      System.Threading.Thread.Sleep(80);
    } while(deadline.ElapsedMilliseconds<8000);
    throw new InvalidOperationException("Right-click did not open the test tray menu");
  }
  public static void ClickQuitMenuItem(IntPtr popup) {
    IntPtr menu=SendMessage(popup,0x01e1,IntPtr.Zero,IntPtr.Zero); // MN_GETHMENU
    Rect r;
    if(!GetMenuItemRect(IntPtr.Zero,menu,1,out r))throw new InvalidOperationException("Could not locate tray Quit");
    Click(popup,new Point {x=(r.left+r.right)/2,y=(r.top+r.bottom)/2});
  }
  private static void Click(IntPtr window,Point point) {
    Point before;
    if(!GetCursorPos(out before))throw new InvalidOperationException("Could not read cursor position");
    try {
      SetCursorPos(point.x,point.y);
      System.Threading.Thread.Sleep(120);
      var target=WindowFromPoint(point);
      if(target!=window)throw new InvalidOperationException(String.Format(
          "Test control {0} is covered by {1} at ({2},{3})",window,target,point.x,point.y));
      mouse_event(2,0,0,0,UIntPtr.Zero);
      System.Threading.Thread.Sleep(80);
      mouse_event(4,0,0,0,UIntPtr.Zero);
      System.Threading.Thread.Sleep(100);
    } finally { SetCursorPos(before.x,before.y); }
  }
  public static IntPtr Find(uint pid) {
    IntPtr found=IntPtr.Zero;
    EnumWindows((h,l)=>{uint owner;GetWindowThreadProcessId(h,out owner);
      if(pid==owner){var t=new StringBuilder(256);GetWindowText(h,t,256);if(t.ToString()=="url2spout"){found=h;return false;}}
      return true;},IntPtr.Zero);
    return found;
  }
}
