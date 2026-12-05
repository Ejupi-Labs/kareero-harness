using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

public static class InstalledWindow
{
    [DllImport("advapi32", SetLastError = true)]
    static extern bool OpenProcessToken(IntPtr process, uint access, out SafeAccessTokenHandle token);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32")] static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32")] static extern IntPtr GetAncestor(IntPtr hwnd, uint flag);
    [DllImport("user32")] static extern IntPtr GetWindow(IntPtr hwnd, uint command);
    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint fallback);
    [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out int value, int bytes);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32", CharSet = CharSet.Unicode)]
    static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int length);
    [DllImport("user32", SetLastError = true)]
    static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wparam, IntPtr lparam);

    public static SafeAccessTokenHandle ReadToken(Process process)
    {
        SafeAccessTokenHandle token;
        if (!OpenProcessToken(process.Handle, 8, out token)) throw new Win32Exception();
        return token;
    }

    public static bool HasOwner(IntPtr hwnd, int pid)
    {
        uint owner;
        return hwnd != IntPtr.Zero && GetWindowThreadProcessId(hwnd, out owner) != 0 && owner == (uint)pid;
    }

    public static IntPtr Main(Process app)
    {
        app.Refresh();
        IntPtr hwnd = app.MainWindowHandle;
        int cloaked;
        if (!HasOwner(hwnd, app.Id) || !IsWindowVisible(hwnd) || IsIconic(hwnd) ||
            GetAncestor(hwnd, 2) != hwnd || GetWindow(hwnd, 4) != IntPtr.Zero ||
            MonitorFromWindow(hwnd, 0) == IntPtr.Zero || DwmGetWindowAttribute(hwnd, 14, out cloaked, 4) != 0 ||
            cloaked != 0) return IntPtr.Zero;
        var title = new StringBuilder(128);
        return GetWindowText(hwnd, title, title.Capacity) == 7 && title.ToString() == "Kareero"
            ? hwnd : IntPtr.Zero;
    }

    public static IntPtr ForegroundMain(Process app)
    {
        IntPtr main = Main(app);
        return main != IntPtr.Zero && GetForegroundWindow() == main ? main : IntPtr.Zero;
    }

    public static void Close(Process app, IntPtr hwnd)
    {
        if (hwnd == IntPtr.Zero || ForegroundMain(app) != hwnd) throw new InvalidOperationException("Foreground window changed.");
        if (!PostMessage(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero)) throw new Win32Exception();
    }
}
