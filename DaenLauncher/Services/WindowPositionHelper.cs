using DaenLauncher.Models;
using Microsoft.UI.Windowing;
using Windows.Graphics;

namespace DaenLauncher.Services;

/// <summary>
/// 窗口显示位置计算（主窗口 + 全部附属功能窗口共用，禁止各窗口各写一套）。
///
/// 关键点（多显示器的坑）：
/// 1) 虚拟桌面坐标系里，副屏在主屏左侧/上方时坐标是负数 —— 判断"是否记录过位置"
///    必须用哨兵值 <see cref="AppSettings.WindowPositionNotSet"/>，不能写 x &gt;= 0；
/// 2) 钳制（防止超出屏幕）必须用"目标坐标所在那块显示器"的工作区，
///    用窗口当前所在显示器会把副屏坐标硬拉回主屏，表现为"永远回到主屏中央"；
/// 3) 各显示器缩放可能不同，尺寸换算要用目标显示器的 DPI。
/// </summary>
public static class WindowPositionHelper
{
    /// <summary>窗口最小化时系统使用的占位坐标：最小化的窗口会被系统挪到 (-32000, -32000)</summary>
    public const int MinimizedWindowCoordinate = -32000;

    /// <summary>
    /// 按显示策略计算左上角坐标（物理像素）。
    /// </summary>
    /// <param name="windowHandle">窗口句柄（用于定位"窗口当前所在显示器"）</param>
    /// <param name="showPosition">显示位置策略</param>
    /// <param name="logicalWidth">窗口宽度（逻辑像素，来自设置）</param>
    /// <param name="logicalHeight">窗口高度（逻辑像素，来自设置）</param>
    /// <param name="lastX">上次位置 X（物理像素；哨兵值 = 未记录）</param>
    /// <param name="lastY">上次位置 Y（物理像素；哨兵值 = 未记录）</param>
    public static PointInt32 Compute(IntPtr windowHandle, ShowPosition showPosition,
        double logicalWidth, double logicalHeight, int lastX, int lastY)
    {
        // "上次位置"：先按记录的坐标找到那块显示器，再按它的工作区/缩放钳制与换算
        if (showPosition == ShowPosition.LastPosition && IsRecordedPosition(lastX, lastY))
        {
            return AtLastLocation(logicalWidth, logicalHeight, lastX, lastY);
        }

        // 其余策略都以"窗口当前所在显示器"为基准（首次显示时即主显示器）
        var area = CurrentWorkArea(windowHandle);
        var scale = GetWindowDpiScale(windowHandle);
        var width = (int)(logicalWidth * scale);
        var height = (int)(logicalHeight * scale);

        return showPosition switch
        {
            ShowPosition.TopLeft => new PointInt32(area.X, area.Y),
            ShowPosition.TopRight => new PointInt32(area.X + area.Width - width, area.Y),
            ShowPosition.BottomLeft => new PointInt32(area.X, area.Y + area.Height - height),
            ShowPosition.BottomRight => new PointInt32(area.X + area.Width - width, area.Y + area.Height - height),
            ShowPosition.FollowMouse => FollowMouse(area, width, height),
            // Center 以及"上次位置但从未记录过"：都退回居中
            _ => Center(area, width, height)
        };
    }

    /// <summary>在"上次位置"坐标所在的显示器上恢复位置（负数坐标、跨屏缩放都正确）</summary>
    private static PointInt32 AtLastLocation(double logicalWidth, double logicalHeight, int lastX, int lastY)
    {
        var target = DisplayArea.GetFromPoint(new PointInt32(lastX, lastY), DisplayAreaFallback.Nearest);
        var area = target.WorkArea;

        // 用目标显示器的缩放换算尺寸（各屏缩放可能不同）
        var scale = Win32Helper.GetDpiScaleForPoint(lastX, lastY);
        var width = (int)(logicalWidth * scale);
        var height = (int)(logicalHeight * scale);

        // 屏幕被拔掉/分辨率变化时钳制回该显示器工作区内
        return new PointInt32(
            Math.Clamp(lastX, area.X, Math.Max(area.X, area.X + area.Width - width)),
            Math.Clamp(lastY, area.Y, Math.Max(area.Y, area.Y + area.Height - height)));
    }

    /// <summary>跟随鼠标：以鼠标为中心，并防止超出鼠标所在显示器的工作区</summary>
    private static PointInt32 FollowMouse(Windows.Graphics.RectInt32 fallbackArea, int width, int height)
    {
        Win32Helper.GetCursorPos(out var cursor);
        // 鼠标可能在任何一块屏幕上，按鼠标所在显示器的工作区钳制
        var area = DisplayArea.GetFromPoint(
            new PointInt32(cursor.X, cursor.Y), DisplayAreaFallback.Nearest).WorkArea;

        var x = cursor.X - width / 2;
        var y = cursor.Y - height / 2;
        return new PointInt32(
            Math.Clamp(x, area.X, Math.Max(area.X, area.X + area.Width - width)),
            Math.Clamp(y, area.Y, Math.Max(area.Y, area.Y + area.Height - height)));
    }

    private static PointInt32 Center(Windows.Graphics.RectInt32 area, int width, int height)
    {
        return new PointInt32(
            area.X + (area.Width - width) / 2,
            area.Y + (area.Height - height) / 2);
    }

    /// <summary>
    /// 把弹窗类窗口（固定尺寸、居中显示）放到"参考窗口所在显示器"的中央，并按其 DPI 换算尺寸。
    /// 用途：常用工具里的"管理配置"等子窗口。不指定位置时 Windows 会把新窗口默认放到
    /// 它自己选的那块显示器（多显示器下可能跑到左侧副屏），所以必须显式定位。
    /// </summary>
    /// <param name="appWindow">要定位的窗口</param>
    /// <param name="referenceHandle">参考窗口句柄（一般是父窗口，如常用工具窗口）</param>
    /// <param name="ownHandle">自身窗口句柄（参考窗口不存在时用它）</param>
    public static void PlaceDialogCenteredCenter(AppWindow appWindow, IntPtr referenceHandle,
        IntPtr ownHandle, double logicalWidth, double logicalHeight)
    {
        var dpiHandle = referenceHandle != IntPtr.Zero ? referenceHandle : ownHandle;
        var area = CurrentWorkArea(dpiHandle);
        var scale = GetWindowDpiScale(dpiHandle);
        var width = Math.Max(1, (int)Math.Round(logicalWidth * scale));
        var height = Math.Max(1, (int)Math.Round(logicalHeight * scale));

        var point = Center(area, width, height);
        appWindow.Move(point);
        appWindow.Resize(new SizeInt32(width, height));
    }

    /// <summary>窗口当前所在显示器的工作区</summary>
    private static Windows.Graphics.RectInt32 CurrentWorkArea(IntPtr windowHandle)
    {
        return DisplayArea.GetFromWindowId(
            Microsoft.UI.Win32Interop.GetWindowIdFromWindow(windowHandle),
            DisplayAreaFallback.Nearest).WorkArea;
    }

    /// <summary>窗口当前所在显示器的缩放系数（窗口未移动时即主显示器）</summary>
    private static double GetWindowDpiScale(IntPtr windowHandle)
    {
        try
        {
            var dpi = Win32Helper.GetDpiForWindow(windowHandle);
            return dpi <= 0 ? 1.0 : dpi / 96.0;
        }
        catch
        {
            return 1.0;
        }
    }

    /// <summary>
    /// 按记忆的"窗口客户区逻辑尺寸"恢复窗口大小（主窗口/设置窗口/随手记窗口共用）。
    ///
    /// 为什么要在这里换算（用户实测：手动调宽 991 → 重启变 975）：
    /// - Window.SizeChanged 保存的是 **XAML 客户区** 的逻辑像素尺寸；
    /// - AppWindow.Resize 设置的是 **含边框的外框** 的物理像素尺寸；
    /// - 两者相差一个窗口边框（100% 缩放下宽 16px、高 8px），把保存值直接传给 Resize，
    ///   每次重启窗口都会缩小一个边框差。这里补上边框差并换算 DPI，保存什么尺寸就恢复什么尺寸。
    /// </summary>
    public static void ApplyClientSize(AppWindow appWindow, IntPtr windowHandle,
        double logicalWidth, double logicalHeight)
    {
        var scale = GetWindowDpiScale(windowHandle);

        // 边框差 = 外框尺寸 − 客户区尺寸（按当前窗口实测，不同主题/缩放下值不同）
        var frameDx = 0;
        var frameDy = 0;
        try
        {
            var okOuter = Win32Helper.GetWindowRect(windowHandle, out var outer);
            var okClient = Win32Helper.GetClientRect(windowHandle, out var client);
            if (okOuter && okClient)
            {
                frameDx = outer.Right - outer.Left - (client.Right - client.Left);
                frameDy = outer.Bottom - outer.Top - (client.Bottom - client.Top);
            }
        }
        catch
        {
            // 量不出边框差就按 0 处理（退化为旧行为，比给一个离谱值安全）
        }

        // 边框差是物理像素，正常恒 ≥ 0；防御负值（量测异常时按 0）
        if (frameDx < 0) frameDx = 0;
        if (frameDy < 0) frameDy = 0;

        var width = (int)Math.Round(logicalWidth * scale) + frameDx;
        var height = (int)Math.Round(logicalHeight * scale) + frameDy;
        appWindow.Resize(new SizeInt32(Math.Max(1, width), Math.Max(1, height)));
    }

    // ===== 窗口状态：最小化 / 最大化 =====
    //
    // 背景（用户实测的 BUG）：窗口被最小化时，系统会把窗口挪到 (-32000, -32000)、
    // 尺寸缩成大约 160x28 —— 这些是"最小化占位值"，不是用户真实使用的位置和尺寸。
    // 旧代码只要窗口位置变了就照抄记录，占位值被当成"上次位置/记忆尺寸"存进设置，
    // 下次启动窗口就按 160x28 创建，快捷键打开后只剩一条小缝。

    /// <summary>窗口当前是否处于最小化状态</summary>
    public static bool IsMinimized(OverlappedPresenter? presenter)
    {
        try
        {
            return presenter != null && presenter.State == OverlappedPresenterState.Minimized;
        }
        catch
        {
            return false;
        }
    }

    /// <summary>
    /// 如果窗口是最小化状态就还原成正常状态（显示窗口之前调用）。返回 true 表示执行了还原。
    /// 注意：还原会顺带把窗口显示出来，所以"显示前是否可见"要在调用它之前先判断。
    /// </summary>
    public static bool RestoreIfMinimized(OverlappedPresenter? presenter)
    {
        if (!IsMinimized(presenter)) return false;
        try
        {
            presenter!.Restore();
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <summary>
    /// 窗口是否处于"正常状态"（既没最小化也没最大化）。
    /// 只有正常状态下的位置/尺寸才是用户真实使用的，才允许记成"上次位置/记忆尺寸"。
    /// </summary>
    public static bool IsInNormalState(OverlappedPresenter? presenter)
    {
        try
        {
            // 拿不到 OverlappedPresenter 时不拦截（宁可多记也不漏记）
            return presenter == null || presenter.State == OverlappedPresenterState.Restored;
        }
        catch
        {
            return false;
        }
    }

    /// <summary>宽高是否达到"能正常使用"的下限（逻辑像素）。最小化占位尺寸（约 160x28）和 0x0 都会被拦下</summary>
    public static bool IsUsableSize(double width, double height)
    {
        return width >= AppSettings.MinRememberedWindowWidth &&
               height >= AppSettings.MinRememberedWindowHeight;
    }

    /// <summary>
    /// 校验"记忆的窗口尺寸"（逻辑像素）：宽高都达到下限才算有效，否则退回该窗口的默认尺寸。
    /// </summary>
    public static (double Width, double Height) SanitizeRememberedSize(
        double width, double height, double defaultWidth, double defaultHeight)
    {
        return IsUsableSize(width, height) ? (width, height) : (defaultWidth, defaultHeight);
    }

    /// <summary>该坐标是否是真实记录过的窗口位置（哨兵值 -1 和最小化占位坐标都算"没记录"）</summary>
    public static bool IsRecordedPosition(int x, int y)
    {
        return x != AppSettings.WindowPositionNotSet && y != AppSettings.WindowPositionNotSet &&
               x > MinimizedWindowCoordinate && y > MinimizedWindowCoordinate;
    }

    /// <summary>
    /// 修复历史版本误存的窗口记忆数据（启动时调用一次）。
    /// 旧版本在窗口最小化时也会记录位置/尺寸，把系统的最小化占位值存进了 settings.json。
    /// 这里一次性复位：尺寸不合法 → 恢复默认尺寸；坐标是最小化占位坐标 → 视为没记录过。
    /// 返回 true 表示有字段被修正过（调用方据此决定要不要立即写盘）。
    /// </summary>
    public static bool RepairRememberedState(AppSettings settings)
    {
        var repaired = false;

        // 尺寸不合法就换成默认尺寸
        (double Width, double Height) FixSize(double width, double height, double defaultWidth, double defaultHeight)
        {
            var size = SanitizeRememberedSize(width, height, defaultWidth, defaultHeight);
            if (size.Width != width || size.Height != height) repaired = true;
            return size;
        }

        // 坐标没真实记录过就复位成"未记录"
        (int X, int Y) FixPosition(int x, int y)
        {
            if (IsRecordedPosition(x, y)) return (x, y);
            repaired = true;
            return (AppSettings.WindowPositionNotSet, AppSettings.WindowPositionNotSet);
        }

        // 各窗口的记忆尺寸
        (settings.WindowWidth, settings.WindowHeight) = FixSize(settings.WindowWidth, settings.WindowHeight,
            AppSettings.DefaultWindowWidth, AppSettings.DefaultWindowHeight);
        (settings.SettingsWindowWidth, settings.SettingsWindowHeight) = FixSize(settings.SettingsWindowWidth, settings.SettingsWindowHeight,
            AppSettings.DefaultSettingsWindowWidth, AppSettings.DefaultSettingsWindowHeight);
        (settings.NoteWindowWidth, settings.NoteWindowHeight) = FixSize(settings.NoteWindowWidth, settings.NoteWindowHeight,
            AppSettings.DefaultNoteWindowWidth, AppSettings.DefaultNoteWindowHeight);
        (settings.ClipboardWindowWidth, settings.ClipboardWindowHeight) = FixSize(settings.ClipboardWindowWidth, settings.ClipboardWindowHeight,
            AppSettings.DefaultClipboardWindowWidth, AppSettings.DefaultClipboardWindowHeight);
        (settings.ToolsWindowWidth, settings.ToolsWindowHeight) = FixSize(settings.ToolsWindowWidth, settings.ToolsWindowHeight,
            AppSettings.DefaultToolsWindowWidth, AppSettings.DefaultToolsWindowHeight);
        (settings.WallpaperWindowWidth, settings.WallpaperWindowHeight) = FixSize(settings.WallpaperWindowWidth, settings.WallpaperWindowHeight,
            AppSettings.DefaultWallpaperWindowWidth, AppSettings.DefaultWallpaperWindowHeight);

        // 各窗口的上次位置
        (settings.LastWindowX, settings.LastWindowY) = FixPosition(settings.LastWindowX, settings.LastWindowY);
        (settings.TodoLastWindowX, settings.TodoLastWindowY) = FixPosition(settings.TodoLastWindowX, settings.TodoLastWindowY);
        (settings.NoteLastWindowX, settings.NoteLastWindowY) = FixPosition(settings.NoteLastWindowX, settings.NoteLastWindowY);
        (settings.ClipboardLastWindowX, settings.ClipboardLastWindowY) = FixPosition(settings.ClipboardLastWindowX, settings.ClipboardLastWindowY);
        (settings.ToolsLastWindowX, settings.ToolsLastWindowY) = FixPosition(settings.ToolsLastWindowX, settings.ToolsLastWindowY);
        (settings.WallpaperLastWindowX, settings.WallpaperLastWindowY) = FixPosition(settings.WallpaperLastWindowX, settings.WallpaperLastWindowY);

        return repaired;
    }
}
