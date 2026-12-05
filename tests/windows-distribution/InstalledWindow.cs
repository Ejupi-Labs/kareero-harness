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

    public sealed class WindowObservation
    {
        public IntPtr Handle;
        public bool Owned, Visible, Minimized, TopLevel, Monitor, DwmRead, Cloaked, HasTitle, TitleMatches, Foreground;
        public bool Qualified
        {
            get { return Owned && Visible && !Minimized && TopLevel && Monitor && DwmRead && !Cloaked && TitleMatches; }
        }
    }

    public static WindowObservation ObserveMain(Process app)
    {
        app.Refresh();
        IntPtr hwnd = app.MainWindowHandle;
        var result = new WindowObservation { Handle = hwnd };
        result.Owned = HasOwner(hwnd, app.Id);
        if (!result.Owned) return result;
        result.Visible = IsWindowVisible(hwnd);
        result.Minimized = IsIconic(hwnd);
        result.TopLevel = GetAncestor(hwnd, 2) == hwnd && GetWindow(hwnd, 4) == IntPtr.Zero;
        result.Monitor = MonitorFromWindow(hwnd, 0) != IntPtr.Zero;
        int cloaked;
        result.DwmRead = DwmGetWindowAttribute(hwnd, 14, out cloaked, 4) == 0;
        result.Cloaked = result.DwmRead && cloaked != 0;
        var title = new StringBuilder(128);
        result.HasTitle = GetWindowText(hwnd, title, title.Capacity) > 0;
        result.TitleMatches = result.HasTitle && title.ToString() == "Kareero";
        result.Foreground = GetForegroundWindow() == hwnd;
        return result;
    }

    public static bool IsForeground(IntPtr hwnd)
    {
        return hwnd != IntPtr.Zero && hwnd == GetForegroundWindow();
    }

    public static bool IsVisibleOwnedDialog(IntPtr hwnd, IntPtr owner, int pid)
    {
        return HasOwner(hwnd, pid) && GetWindow(hwnd, 4) == owner &&
            IsWindowVisible(hwnd) && !IsIconic(hwnd) && MonitorFromWindow(hwnd, 0) != IntPtr.Zero;
    }

    public static IntPtr Main(Process app)
    {
        WindowObservation observation = ObserveMain(app);
        return observation.Qualified ? observation.Handle : IntPtr.Zero;
    }

    public static IntPtr ForegroundMain(Process app)
    {
        IntPtr main = Main(app);
        return IsForeground(main) ? main : IntPtr.Zero;
    }

    public static void Close(Process app, IntPtr hwnd)
    {
        if (hwnd == IntPtr.Zero || ForegroundMain(app) != hwnd) throw new InvalidOperationException("Foreground window changed.");
        if (!PostMessage(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero)) throw new Win32Exception();
    }
}
