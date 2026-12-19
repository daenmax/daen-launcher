using System.Runtime.InteropServices;

namespace DaenLauncher.Services;

/// <summary>
/// Win32 API 封装：窗口子类化（处理 WM_HOTKEY 等）、隐藏系统标题栏按钮、光标位置等。
/// </summary>
public static class Win32Helper
{
    #region 常量

    public const int GWL_STYLE = -16;
    public const long WS_SYSMENU = 0x00080000;
    public const long WS_CAPTION = 0x00C00000;

    public const int WM_HOTKEY = 0x0312;

    // RegisterHotKey 修饰键
    public const int MOD_ALT = 0x0001;
    public const int MOD_CONTROL = 0x0002;
    public const int MOD_SHIFT = 0x0004;
    public const int MOD_WIN = 0x0008;
    public const int MOD_NOREPEAT = 0x4000;

    #endregion

    #region P/Invoke

    [DllImport("user32.dll")]
    public static extern bool GetCursorPos(out POINT lpPoint);

    [DllImport("user32.dll")]
    public static extern bool RegisterHotKey(IntPtr hWnd, int id, uint fsModifiers, uint vk);

    [DllImport("user32.dll")]
    public static extern bool UnregisterHotKey(IntPtr hWnd, int id);

    [DllImport("user32.dll", SetLastError = true, EntryPoint = "GetWindowLongPtrW")]
    public static extern long GetWindowLongPtr(IntPtr hWnd, int nIndex);

    [DllImport("user32.dll", SetLastError = true, EntryPoint = "SetWindowLongPtrW")]
    public static extern long SetWindowLongPtr(IntPtr hWnd, int nIndex, long dwNewLong);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool GetClientRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter,
        int x, int y, int cx, int cy, uint uFlags);

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    // SetWindowPos 常量（"置顶到最上层"用）
    /// <summary>不改变窗口大小</summary>
    public const int SWP_NOSIZE = 0x0001;

    /// <summary>不改变窗口位置</summary>
    public const int SWP_NOMOVE = 0x0002;

    /// <summary>不激活窗口</summary>
    public const int SWP_NOACTIVATE = 0x0010;

    /// <summary>HWND_TOPMOST 句柄值（-1）</summary>
    public static readonly IntPtr HWND_TOPMOST = new(-1);

    /// <summary>HWND_NOTOPMOST 句柄值（-2）：取消置顶，回到普通窗口层</summary>
    public static readonly IntPtr HWND_NOTOPMOST = new(-2);

    /// <summary>
    /// 把窗口放到"置顶层"的最上面（比同为置顶的启动器窗口更上层）。
    /// 设置窗口用：保证它始终盖在启动器上面（需求）。
    /// </summary>
    public static void BringToTopMost(IntPtr hWnd)
    {
        SetWindowPos(hWnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }

    /// <summary>
    /// 呼出窗口时把窗口带到最上层并激活（主窗口"呼出时永远在最上层"需求）。
    /// 即使窗口没有设置"永远置顶"，呼出的这一刻也要盖在所有其他窗口之上：
    /// 先临时设为置顶（HWND_TOPMOST）并激活，再按 keepTopMost 决定是否降回普通层。
    /// - keepTopMost = true：留在置顶层最上面（相当于"永远置顶"）；
    /// - keepTopMost = false：降回普通层——此刻仍在所有普通窗口最上面（且是当前激活窗口），
    ///   但之后用户点击其他窗口时允许被其他窗口遮挡（"永远置顶"设置的本意）。
    /// </summary>
    public static void BringToFrontOnShow(IntPtr hWnd, bool keepTopMost)
    {
        // 临时置顶：保证盖住当前前台窗口（含其他普通窗口）。不带 SWP_NOACTIVATE 会同时激活窗口
        SetWindowPos(hWnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        SetForegroundWindow(hWnd);
        if (!keepTopMost)
        {
            // 取消置顶：HWND_NOTOPMOST 会把窗口放到所有非置顶窗口的最上面，焦点不丢
            SetWindowPos(hWnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        }
    }

    [DllImport("comctl32.dll", SetLastError = true)]
    private static extern bool SetWindowSubclass(IntPtr hWnd, SUBCLASSPROC pfnSubclass,
        uint uIdSubclass, nuint dwRefData);

    [DllImport("comctl32.dll", SetLastError = true)]
    private static extern bool RemoveWindowSubclass(IntPtr hWnd, SUBCLASSPROC pfnSubclass,
        uint uIdSubclass);

    [DllImport("comctl32.dll")]
    private static extern IntPtr DefSubclassProc(IntPtr hWnd, uint uMsg, nint wParam, nint lParam);

    [DllImport("user32.dll")]
    public static extern short GetAsyncKeyState(int vKey);

    [DllImport("user32.dll")]
    public static extern IntPtr SendMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll", EntryPoint = "SetClassLongPtrW")]
    public static extern IntPtr SetClassLongPtr(IntPtr hWnd, int nIndex, IntPtr dwNewLong);

    public const int GCLP_HICON = -14;
    public const int GCLP_HICONSM = -34;

    public const uint WM_SETICON = 0x0080;
    public const uint WM_GETICON = 0x007F;
    public static readonly IntPtr ICON_SMALL = IntPtr.Zero;
    public const IntPtr ICON_BIG = (IntPtr)1;

    [DllImport("user32.dll")]
    public static extern uint GetDpiForWindow(IntPtr hwnd);

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromPoint(POINT pt, uint dwFlags);

    [DllImport("shcore.dll")]
    private static extern int GetDpiForMonitor(IntPtr hmonitor, int dpiType, out uint dpiX, out uint dpiY);

    /// <summary>剪贴板序列号：剪贴板内容每次变化都 +1（剪贴板监听轮询用）</summary>
    [DllImport("user32.dll")]
    public static extern uint GetClipboardSequenceNumber();

    /// <summary>MONITOR_DEFAULTTONEAREST：坐标不在任何显示器上时返回最近的显示器</summary>
    private const uint MonitorDefaultToNearest = 2;

    /// <summary>MDT_EFFECTIVE_DPI：获取显示器"有效 DPI"（受缩放设置影响，与窗口 DPI 一致）</summary>
    private const int MdtEffectiveDpi = 0;

    /// <summary>
    /// 取指定屏幕坐标所在显示器的 DPI 缩放系数（1.0 = 100%）。
    /// 多显示器且各屏缩放不同时，必须按"目标点所在的显示器"取 DPI——
    /// 用窗口当前 DPI（GetDpiForWindow）在把窗口移动到另一块屏时会算错尺寸。
    /// 获取失败返回 1.0。
    /// </summary>
    public static double GetDpiScaleForPoint(int x, int y)
    {
        try
        {
            var monitor = MonitorFromPoint(new POINT { X = x, Y = y }, MonitorDefaultToNearest);
            if (monitor == IntPtr.Zero) return 1.0;

            var hr = GetDpiForMonitor(monitor, MdtEffectiveDpi, out var dpiX, out _);
            // S_OK(0) 或 S_FALSE(1，表示当前系统不支持按显示器 DPI，返回系统 DPI) 都可用
            if (hr != 0 && hr != 1) return 1.0;
            return dpiX <= 0 ? 1.0 : dpiX / 96.0;
        }
        catch
        {
            return 1.0;
        }
    }

    #endregion

    public delegate IntPtr SUBCLASSPROC(IntPtr hWnd, uint uMsg, nint wParam, nint lParam,
        nuint uIdSubclass, nuint dwRefData);

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    /// <summary>热键回调：收到 WM_HOTKEY 时触发（主窗口热键，id=1）</summary>
    public static event Action? HotkeyPressed;

    /// <summary>热键回调：待办窗口热键（id=2）触发</summary>
    public static event Action? TodoHotkeyPressed;

    /// <summary>热键回调：随手记窗口热键（id=3）触发</summary>
    public static event Action? NoteHotkeyPressed;

    /// <summary>热键回调：剪贴板窗口热键（id=4）触发</summary>
    public static event Action? ClipboardHotkeyPressed;

    /// <summary>热键回调：常用工具窗口热键（id=5）触发</summary>
    public static event Action? ToolsHotkeyPressed;

    /// <summary>热键回调：必应壁纸窗口热键（id=6）触发</summary>
    public static event Action? WallpaperHotkeyPressed;

    /// <summary>热键 id：主窗口 显示/隐藏</summary>
    public const int HotkeyIdMain = 1;

    /// <summary>热键 id：待办窗口 显示/隐藏</summary>
    public const int HotkeyIdTodo = 2;

    /// <summary>热键 id：随手记窗口 显示/隐藏</summary>
    public const int HotkeyIdNote = 3;

    /// <summary>热键 id：剪贴板窗口 显示/隐藏</summary>
    public const int HotkeyIdClipboard = 4;

    /// <summary>热键 id：常用工具窗口 显示/隐藏</summary>
    public const int HotkeyIdTools = 5;

    /// <summary>热键 id：必应壁纸窗口 显示/隐藏</summary>
    public const int HotkeyIdWallpaper = 6;
    private static readonly Dictionary<long, SUBCLASSPROC> SubclassProcs = new();
    private static long _nextSubclassId = 1;

    /// <summary>
    /// 子类化窗口，拦截消息。返回拦截器 id（用于移除）。
    /// </summary>
    public static long SubclassWindow(IntPtr hWnd, Func<uint, nint, nint, bool> handler)
    {
        var id = _nextSubclassId++;
        SUBCLASSPROC proc = (hWnd2, uMsg, wParam, lParam, uIdSubclass, dwRefData) =>
        {
            if (handler(uMsg, wParam, lParam)) return IntPtr.Zero; // 已处理
            return DefSubclassProc(hWnd2, uMsg, wParam, lParam);
        };
        SubclassProcs[id] = proc; // 防止委托被 GC
        SetWindowSubclass(hWnd, proc, (uint)id, 0);
        return id;
    }

    /// <summary>移除子类化</summary>
    public static void UnsubclassWindow(IntPtr hWnd, long id)
    {
        if (SubclassProcs.Remove(id, out var proc))
        {
            RemoveWindowSubclass(hWnd, proc, (uint)id);
        }
    }

    /// <summary>注册全局热键（WM_HOTKEY 发到 hWnd）</summary>
    public static bool RegisterHotKeyId(IntPtr hWnd, int id, uint modifiers, uint vk)
    {
        return RegisterHotKey(hWnd, id, modifiers, vk);
    }

    /// <summary>注销全局热键</summary>
    public static void UnregisterHotKeyId(IntPtr hWnd, int id)
    {
        UnregisterHotKey(hWnd, id);
    }

    /// <summary>
    /// 隐藏系统标题栏的最小化/最大化/关闭按钮（去掉 WS_SYSMENU）。
    /// 用于实现"自绘按钮"的需求（需求-主窗口布局1）。
    /// </summary>
    public static void HideCaptionButtons(IntPtr hWnd)
    {
        var style = GetWindowLongPtr(hWnd, GWL_STYLE);
        style &= ~WS_SYSMENU;
        SetWindowLongPtr(hWnd, GWL_STYLE, style);
    }

    /// <summary>处理 WM_HOTKEY 消息（供子类化处理器调用），按 wParam 里的热键 id 分发</summary>
    public static bool HandleHotkeyMessage(uint uMsg, IntPtr wParam)
    {
        if (uMsg == WM_HOTKEY)
        {
            switch (wParam.ToInt64())
            {
                case HotkeyIdTodo:
                    TodoHotkeyPressed?.Invoke();
                    break;
                case HotkeyIdNote:
                    NoteHotkeyPressed?.Invoke();
                    break;
                case HotkeyIdClipboard:
                    ClipboardHotkeyPressed?.Invoke();
                    break;
                case HotkeyIdTools:
                    ToolsHotkeyPressed?.Invoke();
                    break;
                case HotkeyIdWallpaper:
                    WallpaperHotkeyPressed?.Invoke();
                    break;
                default:
                    HotkeyPressed?.Invoke();
                    break;
            }
            return true;
        }
        return false;
    }
}
