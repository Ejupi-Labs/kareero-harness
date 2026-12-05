using System;
using System.Collections.Generic;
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
    [DllImport("user32")] static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32")] static extern IntPtr GetAncestor(IntPtr hwnd, uint flag);
    [DllImport("user32")] static extern IntPtr GetWindow(IntPtr hwnd, uint command);
    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint fallback);
    [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out int value, int bytes);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32", CharSet = CharSet.Unicode)]
    static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int length);
    [DllImport("user32", CharSet = CharSet.Unicode)]
    static extern int GetClassName(IntPtr hwnd, StringBuilder text, int length);
    delegate bool WindowVisitor(IntPtr hwnd, IntPtr context);
    [DllImport("user32", SetLastError = true)]
    static extern bool EnumWindows(WindowVisitor visitor, IntPtr context);
    [DllImport("user32")]
    static extern bool EnumChildWindows(IntPtr parent, WindowVisitor visitor, IntPtr context);
    [DllImport("user32")] static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32")] static extern int GetDlgCtrlID(IntPtr control);
    [DllImport("user32")] static extern IntPtr GetParent(IntPtr hwnd);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint message, IntPtr wparam, IntPtr lparam,
        uint flags, uint timeout, out UIntPtr result);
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

    static bool IsOwnedDialog(IntPtr hwnd, IntPtr owner, int pid)
    {
        if (hwnd == owner || !HasOwner(hwnd, pid) || !HasOwner(owner, pid)) return false;
        for (int depth = 0; depth < 8; depth++)
        {
            hwnd = GetWindow(hwnd, 4);
            if (hwnd == owner) return true;
            if (!HasOwner(hwnd, pid)) break;
        }
        return false;
    }

    static bool HasChooserCaption(IntPtr hwnd)
    {
        var title = new StringBuilder(128);
        return GetWindowText(hwnd, title, title.Capacity) > 0 && title.ToString() == "Choose a career document";
    }

    static bool HasDialogClass(IntPtr hwnd)
    {
        return HasClass(hwnd, "#32770");
    }

    static bool HasClass(IntPtr hwnd, string expected)
    {
        var type = new StringBuilder(64);
        return GetClassName(hwnd, type, type.Capacity) != 0 &&
            String.Equals(type.ToString(), expected, StringComparison.OrdinalIgnoreCase);
    }

    public static bool IsVisibleOwnedDialog(IntPtr hwnd, IntPtr owner, int pid)
    {
        return IsOwnedDialog(hwnd, owner, pid) && HasDialogClass(hwnd) && HasChooserCaption(hwnd) &&
            IsWindowVisible(hwnd) && !IsIconic(hwnd) && MonitorFromWindow(hwnd, 0) != IntPtr.Zero;
    }

    public sealed class ChooserObservation
    {
        public bool OwnedWindow, DialogClass, Caption, RecognizedDialog;
        public IntPtr[] Candidates;
    }

    public static ChooserObservation ObserveChooser(IntPtr owner, int pid)
    {
        if (!HasOwner(owner, pid)) throw new InvalidOperationException("Main window owner changed.");
        var result = new ChooserObservation();
        var eligible = new List<IntPtr>(2);
        if (!EnumWindows(delegate(IntPtr hwnd, IntPtr unused)
        {
            if (!IsOwnedDialog(hwnd, owner, pid)) return true;
            result.OwnedWindow = true;
            bool dialog = HasDialogClass(hwnd);
            bool caption = HasChooserCaption(hwnd);
            result.DialogClass |= dialog;
            result.Caption |= caption;
            result.RecognizedDialog |= dialog && caption;
            if (eligible.Count < 2 && dialog && caption && IsWindowVisible(hwnd) &&
                !IsIconic(hwnd) && MonitorFromWindow(hwnd, 0) != IntPtr.Zero)
                eligible.Add(hwnd);
            return true;
        }, IntPtr.Zero)) throw new Win32Exception();
        result.Candidates = eligible.ToArray();
        return result;
    }

    public static IntPtr ChooserButton(IntPtr dialog, IntPtr owner, int pid, int id)
    {
        if ((id != 1 && id != 2) || !IsVisibleOwnedDialog(dialog, owner, pid)) return IntPtr.Zero;
        IntPtr button = GetDlgItem(dialog, id);
        if (!HasOwner(button, pid) || GetParent(button) != dialog || !IsWindowVisible(button) || !IsWindowEnabled(button))
            return IntPtr.Zero;
        return HasClass(button, "Button") ? button : IntPtr.Zero;
    }

    public static void ClickChooserButton(IntPtr dialog, IntPtr owner, int pid, int id, IntPtr expected)
    {
        if (expected == IntPtr.Zero || ChooserButton(dialog, owner, pid, id) != expected)
            throw new InvalidOperationException("Native chooser button binding changed.");
        UIntPtr result;
        // BM_CLICK operates on the Button itself. The caller still observes dismissal.
        if (SendMessageTimeout(expected, 0x00F5, IntPtr.Zero, IntPtr.Zero, 3, 3000, out result) == IntPtr.Zero)
            throw new Win32Exception();
    }

    static bool IsFilenameEdit(IntPtr edit, IntPtr dialog, int pid)
    {
        if (!HasOwner(edit, pid) || !HasClass(edit, "Edit") || !IsWindowVisible(edit) || !IsWindowEnabled(edit))
            return false;
        IntPtr parent = GetParent(edit);
        if (parent == dialog) return GetDlgCtrlID(edit) == 0x0480; // edt1
        bool fileCombo = false;
        for (int depth = 0; depth < 8 && HasOwner(parent, pid); depth++)
        {
            if (parent == dialog) return fileCombo;
            if (GetDlgCtrlID(parent) == 0x047C && (HasClass(parent, "ComboBox") || HasClass(parent, "ComboBoxEx32")))
                fileCombo = true; // cmb13
            parent = GetParent(parent);
        }
        return false;
    }

    public static IntPtr ChooserFilenameEdit(IntPtr dialog, IntPtr owner, int pid)
    {
        if (!IsVisibleOwnedDialog(dialog, owner, pid)) return IntPtr.Zero;
        var edits = new List<IntPtr>(2);
        EnumChildWindows(dialog, delegate(IntPtr child, IntPtr unused)
        {
            if (IsFilenameEdit(child, dialog, pid)) edits.Add(child);
            return edits.Count < 2;
        }, IntPtr.Zero);
        return edits.Count == 1 ? edits[0] : IntPtr.Zero;
    }

    public static bool SetChooserFilename(IntPtr dialog, IntPtr owner, int pid, IntPtr expected, string path)
    {
        if (expected == IntPtr.Zero || ChooserFilenameEdit(dialog, owner, pid) != expected ||
            !System.IO.Path.IsPathFullyQualified(path) || path.Length >= 4095)
            throw new InvalidOperationException("Native filename binding changed.");
        IntPtr buffer = Marshal.StringToHGlobalUni(path);
        try
        {
            UIntPtr accepted;
            if (SendMessageTimeout(expected, 0x000C, IntPtr.Zero, buffer, 3, 3000, out accepted) == IntPtr.Zero ||
                accepted == UIntPtr.Zero) throw new Win32Exception();
        }
        finally { Marshal.FreeHGlobal(buffer); }
        if (ChooserFilenameEdit(dialog, owner, pid) != expected)
            throw new InvalidOperationException("Native filename binding changed after write.");
        buffer = Marshal.AllocHGlobal(4096 * sizeof(char));
        try
        {
            UIntPtr length;
            if (SendMessageTimeout(expected, 0x000D, (IntPtr)4096, buffer, 3, 3000, out length) == IntPtr.Zero)
                throw new Win32Exception();
            return length.ToUInt64() == (ulong)path.Length &&
                String.Equals(Marshal.PtrToStringUni(buffer, path.Length), path, StringComparison.OrdinalIgnoreCase);
        }
        finally { Marshal.FreeHGlobal(buffer); }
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
