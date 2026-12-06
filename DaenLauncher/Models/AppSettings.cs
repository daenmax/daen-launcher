using DaenLauncher.Models;

namespace DaenLauncher.Models;

/// <summary>
/// 用户设置，序列化保存到 data\config\settings.json。
/// 所有默认值都在这里定义（需求禁止硬编码散落在代码里）。
/// </summary>
public sealed class AppSettings
{
    // ===== 常规 =====

    /// <summary>界面语言（语言文件名去扩展名，如 "简体中文"、"English"）</summary>
    public string Language { get; set; } = "";

    /// <summary>开机自动启动</summary>
    public bool AutoStart { get; set; } = true;

    /// <summary>开机自启方式</summary>
    public AutoStartMode AutoStartMode { get; set; } = AutoStartMode.Registry;

    // ===== 常规：网络代理（软件内所有联网功能统一遵循，需求） =====

    /// <summary>代理模式（默认使用系统代理设置）</summary>
    public ProxyMode ProxyMode { get; set; } = ProxyMode.System;

    /// <summary>代理服务器地址（HTTP/SOCKS5 模式用，如 127.0.0.1）</summary>
    public string ProxyHost { get; set; } = "";

    /// <summary>代理服务器端口（0 = 未设置）</summary>
    public int ProxyPort { get; set; } = 0;

    /// <summary>代理用户名（可选，留空 = 无认证）</summary>
    public string ProxyUsername { get; set; } = "";

    /// <summary>代理密码（可选；与 webnote 密码一致，明文存于本机 settings.json）</summary>
    public string ProxyPassword { get; set; } = "";

    /// <summary>软件启动后：显示 或 隐藏</summary>
    public StartBehavior StartBehavior { get; set; } = StartBehavior.Show;

    // ===== 常规：应用更新 =====

    /// <summary>启动时静默检查新版本（默认勾选，需求）</summary>
    public bool AutoCheckUpdate { get; set; } = true;

    /// <summary>发现新版本后静默下载并自动替换重启（默认不勾选，需求）</summary>
    public bool AutoDownloadUpdate { get; set; } = false;

    /// <summary>更新渠道：GitHub 原始 / GitHub 代理（默认代理，需求）</summary>
    public UpdateChannel UpdateChannel { get; set; } = UpdateChannel.GitHubProxy;

    /// <summary>
    /// 启动器左下角显示的附属功能（有序 id 列表，最多 3 个，需求）。
    /// 不在列表里的附属功能通过底栏"更多"菜单访问。
    /// </summary>
    public List<string> AuxiliaryVisible { get; set; } = new() { "todo", "note", "clipboard" };

    // ===== 外观 =====

    /// <summary>应用主题：跟随系统/浅色/深色</summary>
    public ThemeMode Theme { get; set; } = ThemeMode.System;

    /// <summary>窗口材质：亚克力/云母</summary>
    public BackdropKind Backdrop { get; set; } = BackdropKind.Acrylic;

    /// <summary>自定义软件标题（留空使用默认）</summary>
    public string CustomTitle { get; set; } = "";

    // ===== 启动器：显示和隐藏 =====

    /// <summary>鼠标侧键单击 显示/隐藏</summary>
    public bool TriggerSideButton { get; set; } = false;

    /// <summary>使用哪个侧键</summary>
    public SideMouseButton SideButton { get; set; } = SideMouseButton.Back;

    /// <summary>鼠标中键单击 显示/隐藏（仅主窗口隐藏时）</summary>
    public bool TriggerMiddleButton { get; set; } = false;

    /// <summary>左键双击桌面（预留，后续版本完善）</summary>
    public bool TriggerDesktopDoubleClick { get; set; } = false;

    /// <summary>双击任务栏（预留，后续版本完善）</summary>
    public bool TriggerTaskbarDoubleClick { get; set; } = false;

    /// <summary>按 Ctrl 键两次 显示/隐藏</summary>
    public bool TriggerCtrlTwice { get; set; } = false;

    /// <summary>按 Alt 键两次 显示/隐藏</summary>
    public bool TriggerAltTwice { get; set; } = false;

    /// <summary>使用快捷键 显示/隐藏</summary>
    public bool TriggerHotkey { get; set; } = false;

    /// <summary>快捷键的修饰键（Win32 MOD_* 组合值）</summary>
    public int HotkeyModifiers { get; set; } = 0x0001; // MOD_ALT

    /// <summary>快捷键的虚拟键码（Win32 VK_*）</summary>
    public int HotkeyVirtualKey { get; set; } = 0x31;  // '1'

    /// <summary>快捷键显示文本，例如 "Alt+1"（仅用于界面回显）</summary>
    public string HotkeyText { get; set; } = "Alt+1";

    // ===== 启动器：行为 =====

    /// <summary>永远置顶</summary>
    public bool AlwaysOnTop { get; set; } = true;

    /// <summary>锁定尺寸（窗口不可调整大小，分隔条不可拖动）</summary>
    public bool LockSize { get; set; } = false;

    /// <summary>锁定图标（项目不能拖动调整顺序）</summary>
    public bool LockIcons { get; set; } = false;

    /// <summary>显示位置</summary>
    public ShowPosition ShowPosition { get; set; } = ShowPosition.FollowMouse;

    /// <summary>项目启动方式：单击/双击</summary>
    public ItemActivateMode ItemActivateMode { get; set; } = ItemActivateMode.SingleClick;

    /// <summary>项目启动后软件行为：隐藏/显示</summary>
    public AfterLaunchBehavior AfterLaunch { get; set; } = AfterLaunchBehavior.Hide;

    // ===== 启动器：显示尺寸 =====

    /// <summary>子分类风格：Tab/卡片</summary>
    public SubCategoryStyle SubCategoryStyle { get; set; } = SubCategoryStyle.Tab;

    /// <summary>项目分类图标大小（0 = 不显示图标）</summary>
    public double CategoryIconSize { get; set; } = 20;

    /// <summary>项目分类文字大小（0 = 不显示文字）</summary>
    public double CategoryTextSize { get; set; } = 14;

    /// <summary>子分类图标大小（0 = 不显示图标）</summary>
    public double SubCategoryIconSize { get; set; } = 18;

    /// <summary>子分类文字大小（0 = 不显示文字）</summary>
    public double SubCategoryTextSize { get; set; } = 14;

    /// <summary>项目布局：平铺/列表</summary>
    public ItemLayoutMode ItemLayout { get; set; } = ItemLayoutMode.Grid;

    // ===== 项目显示大小默认值（设置页"恢复默认"按钮与此保持一致，需求） =====

    /// <summary>项目图标大小默认值</summary>
    public const double DefaultItemIconSize = 32;

    /// <summary>项目文字大小默认值</summary>
    public const double DefaultItemTextSize = 14;

    /// <summary>项目横向间距默认值</summary>
    public const double DefaultItemHorizontalSpacing = 12;

    /// <summary>项目格子宽度默认值（按能容纳多少个文字字符算）</summary>
    public const double DefaultItemCellTextChars = 6;

    /// <summary>格子宽度可调的字符数下限（1 = 只放一个字，实际会被最小宽度兜住）</summary>
    public const double MinItemCellTextChars = 1;

    /// <summary>格子宽度可调的字符数上限（再大列数会少到只有一两列，没有实用价值）</summary>
    public const double MaxItemCellTextChars = 30;

    /// <summary>图标和文字都不显示时的格子内容保底宽度（避免格子宽度算成 0）</summary>
    public const double ItemCellMinContentWidth = 48;

    /// <summary>项目按钮的内边距（四边相同，逻辑像素）</summary>
    public const double ItemButtonPadding = 6;

    /// <summary>项目按钮的边框厚度（单边，逻辑像素）</summary>
    public const double ItemButtonBorderThickness = 1;

    /// <summary>
    /// 项目按钮自身占用的横向空间（左右内边距 + 左右边框）。
    /// 算格子宽度时必须加上，否则文字可用宽度会比"N 个字符"少这么一点、被提前省略。
    /// </summary>
    public const double ItemButtonChromeWidth =
        (ItemButtonPadding + ItemButtonBorderThickness) * 2;

    /// <summary>
    /// 项目格子宽度（逻辑像素）：由"项目图标大小 / 项目文字大小 / 横向间距 / 格子字符数"共同决定。
    /// 文字在该宽度内换行/超出省略；一行能放几列只由本宽度和窗口宽度决定，
    /// 与项目数量、文字长短无关（这样各子分类的列数和列位置完全一致，需求）。
    /// </summary>
    public double ComputeItemCellWidth()
    {
        // 凸出到下限之外的历史值钳制回范围（本设置是后加的，默认值兜底）
        var chars = ItemCellTextChars <= 0
            ? DefaultItemCellTextChars
            : Math.Clamp(ItemCellTextChars, MinItemCellTextChars, MaxItemCellTextChars);

        var textWidth = ItemTextSize > 0 ? ItemTextSize * chars : 0;
        var iconWidth = ItemIconSize > 0 ? ItemIconSize : 0;
        var contentWidth = Math.Max(iconWidth, textWidth);
        if (contentWidth <= 0) contentWidth = ItemCellMinContentWidth;
        return contentWidth + ItemButtonChromeWidth + ItemHorizontalSpacing;
    }

    /// <summary>
    /// 项目格子按"能容纳多少个文字字符"计算的宽度系数（需求：设置页滑条可调）。
    /// 这是"格子要多宽"的唯一调节点：调大 → 每格显示更多字、一行列数减少；调小反之。
    /// 默认 6：默认字号 14 下每格约 6 个中文（约 12 个西文），常见 1000px 窗口能排 7 列左右。
    /// </summary>
    public double ItemCellTextChars { get; set; } = DefaultItemCellTextChars;

    /// <summary>项目图标大小（0 = 不显示图标）</summary>
    public double ItemIconSize { get; set; } = DefaultItemIconSize;

    /// <summary>项目文字大小（0 = 不显示文字）</summary>
    public double ItemTextSize { get; set; } = DefaultItemTextSize;

    /// <summary>项目文字最多显示行数（1-3 行，超出省略号）</summary>
    public int ItemTextMaxLines { get; set; } = 1;

    /// <summary>项目内容（图标+文字）的对齐位置（平铺格子和列表整行通用）。
    /// 注：原"列表视图位置"（ListItemAlignment）已并入本设置。</summary>
    public ItemHorizontalAlignment ItemContentAlignment { get; set; } = ItemHorizontalAlignment.Center;

    /// <summary>项目之间的横向间距（总像素，平铺和列表通用）</summary>
    public double ItemHorizontalSpacing { get; set; } = DefaultItemHorizontalSpacing;

    /// <summary>项目之间的纵向间距（总像素，平铺和列表通用）</summary>
    public double ItemVerticalSpacing { get; set; } = 8;

    /// <summary>项目文字位置</summary>
    public ItemTextPosition ItemTextPosition { get; set; } = ItemTextPosition.Below;

    // ===== 窗口状态（自动保存） =====

    /// <summary>
    /// "上次窗口位置"未记录时的哨兵值。
    /// 不能用 0 或 &gt;= 0 判断——多显示器下副屏在主屏左侧/上方时坐标是负数。
    /// </summary>
    public const int WindowPositionNotSet = -1;

    // ===== 窗口尺寸：各窗口默认值 + 记忆尺寸的合法下限 =====

    /// <summary>主窗口默认宽度 / 高度（逻辑像素）</summary>
    public const double DefaultWindowWidth = 920;
    public const double DefaultWindowHeight = 640;

    /// <summary>设置窗口默认宽度 / 高度</summary>
    public const double DefaultSettingsWindowWidth = 860;
    public const double DefaultSettingsWindowHeight = 640;

    /// <summary>随手记窗口默认宽度 / 高度</summary>
    public const double DefaultNoteWindowWidth = 720;
    public const double DefaultNoteWindowHeight = 560;

    /// <summary>剪贴板窗口默认宽度 / 高度</summary>
    public const double DefaultClipboardWindowWidth = 480;
    public const double DefaultClipboardWindowHeight = 640;

    /// <summary>常用工具窗口默认宽度 / 高度</summary>
    public const double DefaultToolsWindowWidth = 1020;
    public const double DefaultToolsWindowHeight = 680;

    /// <summary>必应壁纸窗口默认宽度 / 高度</summary>
    public const double DefaultWallpaperWindowWidth = 960;
    public const double DefaultWallpaperWindowHeight = 640;

    /// <summary>
    /// 记忆的窗口尺寸合法下限（逻辑像素）。小于它的值一定不是用户真实用的尺寸
    /// （窗口最小化时系统报的占位尺寸约 160x28、客户区 0x0），恢复时按默认尺寸处理。
    /// </summary>
    public const double MinRememberedWindowWidth = 200;
    public const double MinRememberedWindowHeight = 120;

    /// <summary>主窗口宽度</summary>
    public double WindowWidth { get; set; } = DefaultWindowWidth;

    /// <summary>主窗口高度</summary>
    public double WindowHeight { get; set; } = DefaultWindowHeight;

    /// <summary>左侧分类栏宽度</summary>
    public double LeftPaneWidth { get; set; } = 200;

    /// <summary>设置窗口宽度</summary>
    public double SettingsWindowWidth { get; set; } = DefaultSettingsWindowWidth;

    /// <summary>设置窗口高度</summary>
    public double SettingsWindowHeight { get; set; } = DefaultSettingsWindowHeight;

    /// <summary>项目分类：图标在文字的左边还是右边</summary>
    public CategoryIconPosition CategoryIconPosition { get; set; } = CategoryIconPosition.Left;

    /// <summary>项目分类：整体在左侧栏的对齐位置</summary>
    public ItemHorizontalAlignment CategoryAlignment { get; set; } = ItemHorizontalAlignment.Left;

    // ===== 待办 =====

    /// <summary>待办是否启用云同步（webnote 便签；false = 数据仅存本地 data\todo）。
    /// 注意：只有在设置页验证过便签名称和密码后才会置为 true。</summary>
    public bool TodoCloudSyncEnabled { get; set; } = false;

    /// <summary>云同步便签名称（note_name）</summary>
    public string TodoNoteName { get; set; } = "";

    /// <summary>云同步便签密码（note_pwd，明文存于本机 settings.json）</summary>
    public string TodoNotePwd { get; set; } = "";

    /// <summary>待办：使用快捷键 显示/隐藏待办窗口</summary>
    public bool TodoTriggerHotkey { get; set; } = false;

    /// <summary>待办快捷键的修饰键（Win32 MOD_* 组合值）</summary>
    public int TodoHotkeyModifiers { get; set; } = 0x0001; // MOD_ALT

    /// <summary>待办快捷键的虚拟键码（Win32 VK_*，默认 '2'）</summary>
    public int TodoHotkeyVirtualKey { get; set; } = 0x32;

    /// <summary>待办快捷键显示文本（仅界面回显，默认 Alt+2）</summary>
    public string TodoHotkeyText { get; set; } = "Alt+2";

    /// <summary>待办：永远置顶</summary>
    public bool TodoAlwaysOnTop { get; set; } = true;

    /// <summary>待办：锁定尺寸（窗口不可调整大小）</summary>
    public bool TodoLockSize { get; set; } = false;

    /// <summary>待办：重要任务在列表中的底色（TodoColors 标记；None = 不加底色）</summary>
    public string TodoImportantColor { get; set; } = TodoColors.Yellow;

    /// <summary>待办：窗口显示位置（上次位置视为桌面中央）</summary>
    public ShowPosition TodoShowPosition { get; set; } = ShowPosition.Center;

    /// <summary>子分类 Tab 的视觉风格（仅 Tab 风格下有效，默认选中风格）</summary>
    public SubCategoryTabVisualStyle SubCategoryTabVisual { get; set; } = SubCategoryTabVisualStyle.Highlight;

    // ===== 随手记 =====

    /// <summary>随手记是否启用云同步（webnote 便签；false = 数据仅存本地 data\note）。
    /// 注意：便签名称不能和待办的相同（设置页有查重）。</summary>
    public bool NoteCloudSyncEnabled { get; set; } = false;

    /// <summary>随手记云同步便签名称（不能和待办的相同，需求）</summary>
    public string NoteSyncName { get; set; } = "";

    /// <summary>随手记云同步便签密码（明文存于本机 settings.json）</summary>
    public string NoteSyncPwd { get; set; } = "";

    /// <summary>随手记：使用快捷键 显示/隐藏随手记窗口（默认 Alt+3）</summary>
    public bool NoteTriggerHotkey { get; set; } = false;

    /// <summary>随手记快捷键的修饰键（Win32 MOD_* 组合值）</summary>
    public int NoteHotkeyModifiers { get; set; } = 0x0001; // MOD_ALT

    /// <summary>随手记快捷键的虚拟键码（Win32 VK_*，默认 '3'）</summary>
    public int NoteHotkeyVirtualKey { get; set; } = 0x33;

    /// <summary>随手记快捷键显示文本（仅界面回显，默认 Alt+3）</summary>
    public string NoteHotkeyText { get; set; } = "Alt+3";

    /// <summary>随手记：永远置顶</summary>
    public bool NoteAlwaysOnTop { get; set; } = true;

    /// <summary>随手记：锁定尺寸（窗口不可调整大小，左右分隔条不可拖动）</summary>
    public bool NoteLockSize { get; set; } = false;

    /// <summary>随手记：窗口显示位置（上次位置用 NoteLastWindowX/Y）</summary>
    public ShowPosition NoteShowPosition { get; set; } = ShowPosition.Center;

    /// <summary>随手记窗口宽度（逻辑像素）</summary>
    public double NoteWindowWidth { get; set; } = DefaultNoteWindowWidth;

    /// <summary>随手记窗口高度（逻辑像素）</summary>
    public double NoteWindowHeight { get; set; } = DefaultNoteWindowHeight;

    /// <summary>随手记左侧笔记列表宽度（逻辑像素，分隔条拖动后记忆）</summary>
    public double NoteLeftPaneWidth { get; set; } = 230;

    /// <summary>随手记窗口上次位置 X（物理像素，-1 = 还没记录过）</summary>
    public int NoteLastWindowX { get; set; } = -1;

    /// <summary>随手记窗口上次位置 Y（物理像素，-1 = 还没记录过）</summary>
    public int NoteLastWindowY { get; set; } = -1;

    /// <summary>上次窗口位置 X（物理像素，-1 = 还没记录过）</summary>
    public int LastWindowX { get; set; } = -1;

    /// <summary>上次窗口位置 Y（物理像素，-1 = 还没记录过）</summary>
    public int LastWindowY { get; set; } = -1;

    /// <summary>待办窗口上次位置 X（物理像素，-1 = 还没记录过）</summary>
    public int TodoLastWindowX { get; set; } = -1;

    /// <summary>待办窗口上次位置 Y（物理像素，-1 = 还没记录过）</summary>
    public int TodoLastWindowY { get; set; } = -1;

    // ===== 剪贴板 =====

    /// <summary>是否启用剪贴板功能（启用后开始监听系统剪贴板并记录，需求）</summary>
    public bool ClipboardEnabled { get; set; } = false;

    /// <summary>最大保存记录数量（超出后删除最早记录，仅针对记录，不针对归档，需求）</summary>
    public int ClipboardMaxRecords { get; set; } = 60;

    /// <summary>剪贴板：使用快捷键 显示/隐藏窗口（默认 Alt+4）</summary>
    public bool ClipboardTriggerHotkey { get; set; } = false;

    /// <summary>剪贴板快捷键的修饰键（Win32 MOD_* 组合值）</summary>
    public int ClipboardHotkeyModifiers { get; set; } = 0x0001; // MOD_ALT

    /// <summary>剪贴板快捷键的虚拟键码（Win32 VK_*，默认 '4'）</summary>
    public int ClipboardHotkeyVirtualKey { get; set; } = 0x34;

    /// <summary>剪贴板快捷键显示文本（仅界面回显，默认 Alt+4）</summary>
    public string ClipboardHotkeyText { get; set; } = "Alt+4";

    /// <summary>剪贴板：永远置顶（与待办/随手记一致，默认开）</summary>
    public bool ClipboardAlwaysOnTop { get; set; } = true;

    /// <summary>剪贴板：锁定尺寸（窗口不可调整大小）</summary>
    public bool ClipboardLockSize { get; set; } = false;

    /// <summary>剪贴板：窗口显示位置（上次位置用 ClipboardLastWindowX/Y）</summary>
    public ShowPosition ClipboardShowPosition { get; set; } = ShowPosition.Center;

    /// <summary>剪贴板窗口宽度（逻辑像素）</summary>
    public double ClipboardWindowWidth { get; set; } = DefaultClipboardWindowWidth;

    /// <summary>剪贴板窗口高度（逻辑像素）</summary>
    public double ClipboardWindowHeight { get; set; } = DefaultClipboardWindowHeight;

    /// <summary>剪贴板窗口上次位置 X（物理像素，-1 = 还没记录过）</summary>
    public int ClipboardLastWindowX { get; set; } = -1;

    /// <summary>剪贴板窗口上次位置 Y（物理像素，-1 = 还没记录过）</summary>
    public int ClipboardLastWindowY { get; set; } = -1;

    // ===== 常用工具 =====

    /// <summary>常用工具：使用快捷键 显示/隐藏窗口（默认 Alt+5）</summary>
    public bool ToolsTriggerHotkey { get; set; } = false;

    /// <summary>常用工具快捷键的修饰键（Win32 MOD_* 组合值）</summary>
    public int ToolsHotkeyModifiers { get; set; } = 0x0001; // MOD_ALT

    /// <summary>常用工具快捷键的虚拟键码（Win32 VK_*，默认 '5'）</summary>
    public int ToolsHotkeyVirtualKey { get; set; } = 0x35;

    /// <summary>常用工具快捷键显示文本（仅界面回显，默认 Alt+5）</summary>
    public string ToolsHotkeyText { get; set; } = "Alt+5";

    /// <summary>常用工具：永远置顶（与其他附属功能窗口一致，默认开）</summary>
    public bool ToolsAlwaysOnTop { get; set; } = true;

    /// <summary>常用工具：锁定尺寸（窗口不可调整大小）</summary>
    public bool ToolsLockSize { get; set; } = false;

    /// <summary>常用工具：窗口显示位置（上次位置用 ToolsLastWindowX/Y）</summary>
    public ShowPosition ToolsShowPosition { get; set; } = ShowPosition.Center;

    /// <summary>常用工具窗口宽度（逻辑像素）</summary>
    public double ToolsWindowWidth { get; set; } = DefaultToolsWindowWidth;

    /// <summary>常用工具窗口高度（逻辑像素）</summary>
    public double ToolsWindowHeight { get; set; } = DefaultToolsWindowHeight;

    /// <summary>常用工具窗口上次位置 X（物理像素，-1 = 还没记录过）</summary>
    public int ToolsLastWindowX { get; set; } = -1;

    /// <summary>常用工具窗口上次位置 Y（物理像素，-1 = 还没记录过）</summary>
    public int ToolsLastWindowY { get; set; } = -1;

    // ===== 必应每日壁纸 =====

    /// <summary>壁纸尺寸：1080P / 4K（取值见 WallpaperConstants.Size*）</summary>
    public string WallpaperSize { get; set; } = WallpaperConstants.Size1080P;

    /// <summary>壁纸显示模式：拉伸/适应/填充/平铺/居中/跨区（取值见 WallpaperConstants.Style*，需求默认拉伸）</summary>
    public string WallpaperStyle { get; set; } = WallpaperConstants.StyleStretch;

    /// <summary>数据来源：官方 / biturl（取值见 WallpaperConstants.Source*）</summary>
    public string WallpaperSource { get; set; } = WallpaperConstants.SourceOfficial;

    /// <summary>数据下载域名：通用 / 中国 / 全球（取值见 WallpaperConstants.Host*）</summary>
    public string WallpaperDownloadHost { get; set; } = WallpaperConstants.HostGeneral;

    /// <summary>每日自动更换：开机自启后自动获取今日壁纸并更换（当天已更换过则不再更换，需求）</summary>
    public bool WallpaperAutoChangeDaily { get; set; } = false;

    /// <summary>保存壁纸文件到本地：每次更换壁纸后把文件另存到 WallpaperSaveDir（需求）</summary>
    public bool WallpaperSaveLocal { get; set; } = false;

    /// <summary>壁纸文件保存目录；留空 = 默认 data\wallpaper\image（运行时解析，需求默认值）</summary>
    public string WallpaperSaveDir { get; set; } = "";

    /// <summary>壁纸：使用快捷键 显示/隐藏窗口（默认 Alt+6）</summary>
    public bool WallpaperTriggerHotkey { get; set; } = false;

    /// <summary>壁纸快捷键的修饰键（Win32 MOD_* 组合值）</summary>
    public int WallpaperHotkeyModifiers { get; set; } = 0x0001; // MOD_ALT

    /// <summary>壁纸快捷键的虚拟键码（Win32 VK_*，默认 '6'）</summary>
    public int WallpaperHotkeyVirtualKey { get; set; } = 0x36;

    /// <summary>壁纸快捷键显示文本（仅界面回显，默认 Alt+6）</summary>
    public string WallpaperHotkeyText { get; set; } = "Alt+6";

    /// <summary>壁纸：永远置顶（与其他附属功能窗口一致，默认开）</summary>
    public bool WallpaperAlwaysOnTop { get; set; } = true;

    /// <summary>壁纸：锁定尺寸（窗口不可调整大小）</summary>
    public bool WallpaperLockSize { get; set; } = false;

    /// <summary>壁纸：窗口显示位置（上次位置用 WallpaperLastWindowX/Y）</summary>
    public ShowPosition WallpaperShowPosition { get; set; } = ShowPosition.Center;

    /// <summary>壁纸窗口宽度（逻辑像素）</summary>
    public double WallpaperWindowWidth { get; set; } = DefaultWallpaperWindowWidth;

    /// <summary>壁纸窗口高度（逻辑像素）</summary>
    public double WallpaperWindowHeight { get; set; } = DefaultWallpaperWindowHeight;

    /// <summary>壁纸窗口上次位置 X（物理像素，-1 = 还没记录过）</summary>
    public int WallpaperLastWindowX { get; set; } = -1;

    /// <summary>壁纸窗口上次位置 Y（物理像素，-1 = 还没记录过）</summary>
    public int WallpaperLastWindowY { get; set; } = -1;
}
