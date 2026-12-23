using DaenLauncher.Controls;
using DaenLauncher.Dialogs;
using DaenLauncher.Models;
using DaenLauncher.Services;
using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;

namespace DaenLauncher;

/// <summary>
/// 主窗口：自定义标题栏 + 左侧分类列表 + 右侧项目面板。
/// </summary>
public sealed partial class MainWindow : Window
{
    private AppWindow _appWindow = null!;
    private IntPtr _hWnd;
    private OverlappedPresenter? _presenter;

    // 窗口图标句柄（WM_SETICON 设置后需保持存活，防止被 GC 回收）
    private System.Drawing.Icon? _titleBarIconSmall;
    private System.Drawing.Icon? _titleBarIconBig;

    // 分类列表数据（ObservableCollection 用于拖动排序）
    private readonly System.Collections.ObjectModel.ObservableCollection<LauncherCategory> _categories = new();
    private readonly DispatcherTimer _saveSizeTimer;
    private readonly DispatcherTimer _savePositionTimer;

    // 拖动分隔条状态
    private bool _isDraggingSplitter;

    // ===== 项目拖动（原生拖放，参考 DeskBox 文件格子的做法）=====
    // 原理：Button.CanDrag 开启后，按住拖动会启动系统拖拽，
    // 系统自动生成"被拖按钮"的内容快照跟随鼠标移动（即"鼠标拽着图标"的动画），
    // 不再需要手写指针捕获和浮动图标。
    // 内部拖放通过 DataPackage.Properties 里的标记识别，与外部文件/网址拖放区分开。
    private const string ItemDragMarkerProperty = "DaenLauncher.InternalItemDrag";
    private const string ItemDragMarkerValue = "DaenLauncher.ItemDrag.v1";

    // 拖动中源按钮的透明度：变淡表示"正在被拖走"，拖动结束后恢复
    private const double DragSourceOpacity = 0.45;

    // 触发让位的覆盖比例：拖动图标覆盖某项目 ≥70% 面积才重排（低覆盖不触发，防抖动）
    private const double DragCoverThreshold = 0.7;

    // 当前拖拽会话的项目（DragStarting 记录，Drop/DropCompleted 清空）
    private LauncherItem? _dragItem;
    private LauncherSubCategory? _dragItemSub;
    private Button? _dragButton;

    // 指针级拖拽启动状态。注意：WinUI 3 的 Button（ButtonBase 类控件）会吞掉指针输入，
    // 系统"按住自动拖动"检测永远不会触发（微软 Q&A 确认的设计限制），
    // 参考 DeskBox 的做法：手动检测拖动阈值，超过后调用 StartDragAsync 主动发起原生拖拽
    private Button? _pressedItemButton;
    private Windows.Foundation.Point _itemDragStartPoint;
    private bool _isStartingItemDrag;

    // 拖拽启动后短时间内屏蔽 Click（防止拖完松手误启动项目）
    private DateTime _suppressClickUntil = DateTime.MinValue;

    // 拖放/拖动目标：Tab 模式记录当前选中的 Tab；卡片模式记录指针悬停的卡片
    private LauncherSubCategory? _currentTabSub;
    private LauncherSubCategory? _dropHoverSub;

    // 当前面板的子分类 -> 项目容器映射（拖放新增项目时直接追加，避免整面板重建）
    private readonly Dictionary<Guid, Panel> _itemsPanelBySub = new();

    // 子分类 -> 可视化元素映射（卡片 Border / Tab 项），用于跨子分类拖动命中检测
    private readonly List<(LauncherSubCategory Sub, FrameworkElement Element)> _panelTargets = new();

    public MainWindow()
    {
        InitializeComponent();

        // ===== 窗口基础设置 =====
        _hWnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        var windowId = Microsoft.UI.Win32Interop.GetWindowIdFromWindow(_hWnd);
        _appWindow = AppWindow.GetFromWindowId(windowId);
        _presenter = _appWindow.Presenter as OverlappedPresenter;

        Title = AppInfoService.Config.AppName;
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(AppTitleBar);
        _appWindow.TitleBar.PreferredHeightOption = Microsoft.UI.Windowing.TitleBarHeightOption.Standard;

        if (_presenter != null)
        {
            _presenter.IsMinimizable = false;
            _presenter.IsMaximizable = false;
        }

        // 关闭 = 隐藏（需求-布局1：点击关闭按钮隐藏窗口，不退出进程和托盘）
        _appWindow.Closing += (_, e) =>
        {
            if (!App.IsExiting)
            {
                e.Cancel = true;
                HideWindow();
            }
            else
            {
                // 真正退出前把窗口位置落盘（"上次位置"显示策略依赖它）
                SaveWindowPositionNow();
            }
        };

        // 记录窗口位置（拖动/移动后防抖保存，"上次位置"显示策略用）
        _appWindow.Changed += AppWindow_Changed;

        // 全局热键注册到 App 的消息窗口（WinUI 主窗口收不到 WM_HOTKEY）
        // 这里无需额外处理，App.OnLaunchedCore -> SetupHotkeys 已完成

        // 任务栏图标：必须在窗口显示前同步设置（显示后设置不生效）
        var appIconPath = IconService.EnsureAppIconExtracted();
        if (appIconPath != null) _appWindow.SetIcon(appIconPath); else _appWindow.SetIcon(@"C:\Windows\System32\shell32.dll");

        // ===== 材质与主题 =====
        BackdropService.Apply(this, SettingsService.Instance.Settings.Backdrop);
        ThemeService.Apply(RootGrid, SettingsService.Instance.Settings.Theme);
        // 系统标题栏按钮配色（参考 DeskBox：透明背景 + 按深浅色着色）
        ThemeService.ApplyCaptionButtonColors(_appWindow, RootGrid);

        // ===== 窗口大小与位置 =====
        var settings = SettingsService.Instance.Settings;
        // 保存的是"客户区逻辑尺寸"，Resize 需要补边框差 + DPI 换算（直接传会每次重启缩小一个边框宽）
        WindowPositionHelper.ApplyClientSize(_appWindow, _hWnd, settings.WindowWidth, settings.WindowHeight);
        LeftColumn.Width = new GridLength(settings.LeftPaneWidth);
        ApplyLockSize(settings.LockSize);
        ApplyAlwaysOnTop(settings.AlwaysOnTop);
        this.SizeChanged += MainWindow_SizeChanged;
        // Tick 只订阅一次（缩放窗口时 SizeChanged 高频触发，反复订阅会叠加导致异常）
        _saveSizeTimer = new DispatcherTimer
        {
            Interval = TimeSpan.FromMilliseconds(500)
        };
        _saveSizeTimer.Tick += SaveSizeTimer_Tick;

        // 位置保存防抖计时器（拖动窗口时会高频触发位置变化）
        _savePositionTimer = new DispatcherTimer
        {
            Interval = TimeSpan.FromMilliseconds(500)
        };
        _savePositionTimer.Tick += SavePositionTimer_Tick;

        // 窗口级按键（窗口有焦点时才触发）：
        // - Ctrl+F 打开/关闭项目搜索弹层；
        // - Esc 隐藏窗口。
        // 这里用 PreviewKeyDown 而不是 KeyboardAccelerator：KeyboardAccelerator 会给挂载元素
        // （RootGrid）自动生成一个"Ctrl+F"提示，而提示会被所有子元素继承，
        // 导致鼠标停在窗口任何位置（按钮/分类/空白）都弹这个提示。
        // PreviewKeyDown 是隧道事件，即使焦点控件（如输入框）处理了按键也能先收到。
        RootGrid.AddHandler(UIElement.PreviewKeyDownEvent,
            new KeyEventHandler(RootGrid_PreviewKeyDown), handledEventsToo: true);

        // ===== 初始化界面 =====
        _ = LoadTitleBarIconAsync();
        ApplyLocalization();
        LoadCategories();
        RebuildAuxiliaryBar();

        // 分隔条：悬停时显示左右调整光标，提示可拖拽（优化项）
        Splitter.PointerEntered += (_, _) => Splitter.SetSplitterCursor(true);
        Splitter.PointerExited += (_, _) => Splitter.SetSplitterCursor(false);

        // 语言切换后刷新
        LocalizationService.LanguageChanged += ApplyLocalization;
    }

    #region 窗口行为

    /// <summary>
    /// 窗口级按键处理（构造函数里挂到 RootGrid 的 PreviewKeyDown）：
    /// Ctrl+F 打开/关闭搜索弹层；Esc 隐藏窗口。
    /// </summary>
    private void RootGrid_PreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        switch (e.Key)
        {
            case Windows.System.VirtualKey.F when IsControlDown():
                ToggleSearchPopup();
                e.Handled = true;
                break;

            case Windows.System.VirtualKey.Escape:
                // 有弹出层（菜单/下拉框/对话框）时让弹出层自己处理 Esc
                if (WindowKeyHelper.IsPopupOpen(RootGrid)) break;

                // 搜索弹层打开时，Esc 只关闭弹层，不隐藏整个窗口
                if (SearchOverlay.Visibility == Visibility.Visible)
                {
                    HideSearchPopup();
                }
                else
                {
                    HideWindow();
                }
                e.Handled = true;
                break;
        }
    }

    /// <summary>当前是否按着 Ctrl 键（WinUI 3 用 InputKeyboardSource 读取修饰键状态）</summary>
    private static bool IsControlDown()
    {
        var state = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(
            Windows.System.VirtualKey.Control);
        return (state & Windows.UI.Core.CoreVirtualKeyStates.Down) != 0;
    }

    /// <summary>窗口句柄</summary>
    public IntPtr WindowHandle => _hWnd;

    private async Task LoadTitleBarIconAsync()
    {
        var bitmap = await IconService.LoadEmbeddedAsync("DaenLauncher.Assets.logo.logo_64.png");
        if (bitmap != null) TitleBarIcon.Source = bitmap;
    }

    /// <summary>按设置的显示位置显示主窗口（需求-启动器6）</summary>
    public void ShowAtConfiguredPosition()
    {
        var settings = SettingsService.Instance.Settings;
        ApplyAlwaysOnTop(settings.AlwaysOnTop);

        // 先记住"显示前是否可见"：还原最小化会顺带把窗口显示出来，判断必须放在还原之前
        var wasVisible = _appWindow.IsVisible;

        // 窗口可能被 Win+D（显示桌面）等操作最小化了：先还原成正常状态，否则它仍然缩在任务栏里
        WindowPositionHelper.RestoreIfMinimized(_presenter);

        if (!wasVisible)
        {
            ComputeShowPosition(settings);
            _appWindow.Show();
            _appWindow.IsShownInSwitchers = true;
        }
        else
        {
            // 已显示：激活置前
            _appWindow.Show(true);
        }

        // 呼出时必须盖在所有其他窗口之上（即使未勾选"永远置顶"）：
        // 未勾选"永远置顶"时只是呼出这一刻临时置顶，之后点击其他窗口仍会被遮挡
        Win32Helper.BringToFrontOnShow(_hWnd, settings.AlwaysOnTop);

        ApplyWindowIcon();
    }

    /// <summary>设置窗口/任务栏图标：按尺寸分别创建句柄后 WM_SETICON + 窗口类图标</summary>
    private void ApplyWindowIcon()
    {
        try
        {
            var iconPath = IconService.EnsureAppIconExtracted();
            if (iconPath == null) return;

            // ICON_SMALL 必须是 16x16、ICON_BIG 是 32x32，
            // 传 256px 大图句柄会被任务栏拒绝（回退默认图标）
            using var fs = File.OpenRead(iconPath);
            _titleBarIconSmall = new System.Drawing.Icon(fs, 16, 16);
            fs.Position = 0;
            _titleBarIconBig = new System.Drawing.Icon(fs, 32, 32);

            Win32Helper.SendMessage(_hWnd, Win32Helper.WM_SETICON,
                Win32Helper.ICON_SMALL, _titleBarIconSmall.Handle);
            Win32Helper.SendMessage(_hWnd, Win32Helper.WM_SETICON,
                Win32Helper.ICON_BIG, _titleBarIconBig.Handle);
            Win32Helper.SetClassLongPtr(_hWnd, Win32Helper.GCLP_HICON, _titleBarIconBig.Handle);
            Win32Helper.SetClassLongPtr(_hWnd, Win32Helper.GCLP_HICONSM, _titleBarIconSmall.Handle);
        }
        catch { /* 图标设置失败不影响运行 */ }
    }

    /// <summary>计算显示位置（跟随鼠标时以鼠标为中心并防止超出屏幕）</summary>
    private void ComputeShowPosition(AppSettings settings)
    {
        // 位置计算统一走 WindowPositionHelper（多显示器/负数坐标/各屏缩放都在那里处理）
        var point = WindowPositionHelper.Compute(_hWnd, settings.ShowPosition,
            settings.WindowWidth, settings.WindowHeight,
            settings.LastWindowX, settings.LastWindowY);
        _appWindow.Move(point);
    }

    private double GetDpiScale()
    {
        try
        {
            // 通过 Win32 获取窗口 DPI
            var dpiValue = Win32Helper.GetDpiForWindow(_hWnd);
            return dpiValue / 96.0;
        }
        catch
        {
            return 1.0;
        }
    }

    /// <summary>显示/隐藏切换</summary>
    public void ToggleVisibility()
    {
        // 最小化的窗口在系统眼里仍然算"可见"：这时应该还原并显示，而不是把它藏起来
        if (_appWindow.IsVisible && !WindowPositionHelper.IsMinimized(_presenter))
        {
            HideWindow();
        }
        else
        {
            ShowAtConfiguredPosition();
        }
    }

    /// <summary>隐藏窗口（不退出进程）。隐藏前把当前位置落盘（"上次位置"用），并关闭搜索弹层</summary>
    public void HideWindow()
    {
        HideSearchPopup();
        SaveWindowPositionNow();
        _appWindow.Hide();
    }

    /// <summary>窗口位置变化：记录到设置（防抖），供"上次位置"显示策略使用</summary>
    private void AppWindow_Changed(AppWindow sender, AppWindowChangedEventArgs args)
    {
        if (!args.DidPositionChange) return;

        // 只有窗口处于"正常状态"（没最小化、没最大化）时的位置才是用户真实使用的。
        // 最小化时系统报的是占位坐标 (-32000, -32000)，记下来"上次位置"就错了。
        if (!WindowPositionHelper.IsInNormalState(_presenter)) return;

        var settings = SettingsService.Instance.Settings;
        settings.LastWindowX = sender.Position.X;
        settings.LastWindowY = sender.Position.Y;
        _savePositionTimer.Stop();
        _savePositionTimer.Start();
    }

    private void SavePositionTimer_Tick(object? sender, object e)
    {
        _savePositionTimer.Stop();
        SettingsService.Instance.Save();
    }

    /// <summary>立即把待保存的窗口位置写盘（隐藏/退出前调用，防止防抖期间丢数据）</summary>
    private void SaveWindowPositionNow()
    {
        if (_savePositionTimer.IsEnabled)
        {
            _savePositionTimer.Stop();
            SettingsService.Instance.Save();
        }
    }

    /// <summary>应用置顶设置</summary>
    private void ApplyAlwaysOnTop(bool onTop)
    {
        if (_presenter != null) _presenter.IsAlwaysOnTop = onTop;
    }

    /// <summary>应用锁定尺寸设置</summary>
    private void ApplyLockSize(bool lockSize)
    {
        if (_presenter != null) _presenter.IsResizable = !lockSize;
    }

    /// <summary>窗口大小变化：保存到设置（防抖）</summary>
    private void MainWindow_SizeChanged(object sender, WindowSizeChangedEventArgs args)
    {
        var settings = SettingsService.Instance.Settings;
        // 仅在未锁定尺寸时记录
        if (!settings.LockSize)
        {
            // 最小化 / 最大化时 SizeChanged 报的不是用户平时用的尺寸（最小化时客户区是 0x0），不能记成记忆尺寸
            if (!WindowPositionHelper.IsInNormalState(_presenter)) return;

            settings.WindowWidth = args.Size.Width;
            settings.WindowHeight = args.Size.Height;
            ScheduleSaveSettings();
        }
    }

    private void ScheduleSaveSettings()
    {
        _saveSizeTimer.Stop();
        _saveSizeTimer.Start();
    }

    private void SaveSizeTimer_Tick(object? sender, object e)
    {
        _saveSizeTimer.Stop();
        SettingsService.Instance.Save();
    }

    #endregion

    #region 标题栏按钮

    private void SettingsButton_Click(object sender, RoutedEventArgs e)
    {
        App.Instance.ShowSettingsWindow();
    }

    /// <summary>打开附属功能（todo = 待办窗口，note = 随手记窗口，clipboard = 剪贴板窗口）</summary>
    private void OpenAuxiliaryFeature(string id)
    {
        if (id == AuxiliaryFeatures.TodoId)
        {
            App.Instance.ShowTodoWindow();
            return;
        }
        if (id == AuxiliaryFeatures.NoteId)
        {
            App.Instance.ShowNoteWindow();
            return;
        }
        if (id == AuxiliaryFeatures.ClipboardId)
        {
            App.Instance.ShowClipboardWindow();
            return;
        }
        if (id == AuxiliaryFeatures.ToolsId)
        {
            App.Instance.ShowToolsWindow();
            return;
        }
        if (id == AuxiliaryFeatures.WallpaperId)
        {
            App.Instance.ShowWallpaperWindow();
            return;
        }
        _ = ShowMessageDialog(LocalizationService.Tr("Main.UnderDevelopment"),
            LocalizationService.Tr("Dialog.Info"));
    }

    #region 附属功能栏（左下角，按设置动态构建）

    /// <summary>重建左下角附属功能栏（启动时和设置变化后调用）：
    /// 显示设置里勾选的功能（最多 3 个），未勾选的通过"更多"菜单访问（需求）</summary>
    public void RebuildAuxiliaryBar()
    {
        AuxBarPanel.Children.Clear();

        var visibleIds = SettingsService.Instance.Settings.AuxiliaryVisible;
        // 顺序跟随 AuxiliaryVisible 的排列（设置里可上下调整），防御性截断最多 3 个
        var visible = visibleIds
            .Select(id => AuxiliaryFeatures.All.FirstOrDefault(f => f.Id == id))
            .OfType<AuxiliaryFeature>()
            .Take(AuxiliaryFeatures.MaxVisible)
            .ToList();
        var hidden = AuxiliaryFeatures.All
            .Where(f => !visibleIds.Contains(f.Id))
            .ToList();

        foreach (var feature in visible)
        {
            AuxBarPanel.Children.Add(BuildAuxiliaryButton(feature));
        }
        if (hidden.Count > 0)
        {
            AuxBarPanel.Children.Add(BuildMoreAuxiliaryButton(hidden));
        }
    }

    /// <summary>构建一个附属功能按钮（52x44 图标按钮，与原占位按钮一致）</summary>
    private Button BuildAuxiliaryButton(AuxiliaryFeature feature)
    {
        var button = new Button
        {
            Width = 52,
            Height = 44,
            Padding = new Thickness(4),
            Background = new SolidColorBrush(Colors.Transparent),
            BorderThickness = new Thickness(0)
        };
        var icon = new Image { Height = 26 };
        button.Content = icon;
        // 悬停提示：附属功能名称（与"更多"菜单里的文字一致，语言切换后重建）
        ToolTipService.SetToolTip(button, LocalizationService.Tr(feature.NameKey));
        _ = LoadAuxiliaryImageAsync(icon, feature.IconResource);
        button.Click += (_, _) => OpenAuxiliaryFeature(feature.Id);
        return button;
    }

    /// <summary>构建"更多功能"按钮（⋯，点击弹出未勾选功能的菜单，需求）</summary>
    private Button BuildMoreAuxiliaryButton(List<AuxiliaryFeature> hidden)
    {
        var button = new Button
        {
            Width = 34,
            Height = 44,
            Padding = new Thickness(0),
            Background = new SolidColorBrush(Colors.Transparent),
            BorderThickness = new Thickness(0)
        };
        button.Content = new FontIcon { Glyph = "\uE712", FontSize = 14 }; // More：省略号
        ToolTipService.SetToolTip(button, LocalizationService.Tr("Main.MoreFeatures"));
        button.Click += (_, _) => ShowAuxiliaryMenu(button, hidden);
        return button;
    }

    /// <summary>弹出"更多功能"菜单（竖排：图标 + 名称，在按钮上方弹出）。
    /// 每次点击都重建菜单，保证语言切换后文字是最新的。</summary>
    private void ShowAuxiliaryMenu(FrameworkElement anchor, List<AuxiliaryFeature> features)
    {
        var menu = new MenuFlyout();
        foreach (var feature in features)
        {
            var item = new MenuFlyoutItem { Text = LocalizationService.Tr(feature.NameKey) };
            var icon = new ImageIcon { Width = 20, Height = 20 };
            item.Icon = icon;
            _ = LoadAuxiliaryIconAsync(icon, feature.IconResource);
            var id = feature.Id;
            item.Click += (_, _) => OpenAuxiliaryFeature(id);
            menu.Items.Add(item);
        }
        menu.ShowAt(anchor, new FlyoutShowOptions { Placement = FlyoutPlacementMode.Top });
    }

    private static async Task LoadAuxiliaryImageAsync(Image image, string resource)
    {
        image.Source = await IconService.LoadEmbeddedAsync(resource);
    }

    private static async Task LoadAuxiliaryIconAsync(ImageIcon icon, string resource)
    {
        icon.Source = await IconService.LoadEmbeddedAsync(resource);
    }

    #endregion

    #endregion

    #region 本地化

    /// <summary>应用界面文字（首次加载和语言切换时调用）</summary>
    private void ApplyLocalization()
    {
        var loc = LocalizationService.Instance;
        var title = App.GetDisplayTitle();
        TitleBarText.Text = title;
        Title = title;
        ToolTipService.SetToolTip(SettingsButton, loc.T("Main.SettingsTooltip"));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(SettingsButton, loc.T("Main.SettingsTooltip"));

        // 语言切换后重建面板，让 Tab 头/卡片头等动态文字也更新；附属功能栏重建保证"更多"菜单文字最新
        RebuildPanel();
        RebuildAuxiliaryBar();
    }

    #endregion

    #region 分类列表

    /// <summary>加载分类到左侧列表</summary>
    private void LoadCategories()
    {
        _categories.Clear();
        foreach (var category in LauncherDataService.Instance.Data.Categories)
        {
            _categories.Add(category);
        }
        CategoryListView.ItemsSource = _categories;
        if (_categories.Count > 0)
        {
            CategoryListView.SelectedIndex = 0;
        }
        RebuildPanel();
    }

    /// <summary>保存分类顺序（拖动排序后同步回数据，需求-说明3）</summary>
    private void SaveCategoryOrder()
    {
        var list = LauncherDataService.Instance.Data.Categories;
        list.Clear();
        foreach (var category in _categories)
        {
            list.Add(category);
        }
        LauncherDataService.Instance.Save();
    }

    private void CategoryListView_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        RebuildPanel();
    }

    /// <summary>渲染分类项（XAML 模板 + 动态设置图标和文字大小，大小跟随设置）</summary>
    private void CategoryListView_ContainerContentChanging(ListViewBase sender,
        ContainerContentChangingEventArgs args)
    {
        if (args.InRecycleQueue) return;
        if (args.Item is not LauncherCategory category) return;
        var settings = SettingsService.Instance.Settings;

        var iconHost = FindTemplateElement<ContentControl>(args.ItemContainer, "IconHost");
        var nameText = FindTemplateElement<TextBlock>(args.ItemContainer, "NameText");
        if (iconHost == null) return;

        // 图标（0 = 不显示）
        if (settings.CategoryIconSize > 0)
        {
            iconHost.Width = settings.CategoryIconSize;
            iconHost.Height = settings.CategoryIconSize;
            iconHost.Visibility = Visibility.Visible;
            iconHost.Content = CreateIconElement(category.Icon, settings.CategoryIconSize);
        }
        else
        {
            iconHost.Content = null;
            iconHost.Visibility = Visibility.Collapsed;
        }

        // 文字（0 = 不显示）
        if (nameText != null)
        {
            nameText.FontSize = settings.CategoryTextSize;
            nameText.Visibility = settings.CategoryTextSize > 0 ? Visibility.Visible : Visibility.Collapsed;
        }

        // 图标位置（左边/右边）+ 整体对齐（居左/居中/居右，需求-优化2）
        if (iconHost.Parent is StackPanel row)
        {
            var index = row.Children.IndexOf(iconHost);
            var textIndex = nameText != null ? row.Children.IndexOf(nameText) : -1;
            var wantIndex = settings.CategoryIconPosition == CategoryIconPosition.Right ? 1 : 0;
            if (textIndex >= 0 && index != wantIndex && index >= 0 && textIndex >= 0)
            {
                row.Children.RemoveAt(index);
                row.Children.Insert(wantIndex, iconHost);
            }
            row.HorizontalAlignment = settings.CategoryAlignment switch
            {
                ItemHorizontalAlignment.Center => HorizontalAlignment.Center,
                ItemHorizontalAlignment.Right => HorizontalAlignment.Right,
                _ => HorizontalAlignment.Left
            };
        }
    }

    /// <summary>创建图标元素：emoji 返回文本，png 文件名返回图片（带缓存）</summary>
    private static UIElement? CreateIconElement(string? icon, double size)
    {
        if (string.IsNullOrEmpty(icon)) return null;

        if (EmojiCatalog.IsEmoji(icon))
        {
            return new TextBlock
            {
                Text = icon,
                FontSize = Math.Max(12, size - 2),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
        }

        var image = new Image { Stretch = Stretch.Uniform };
        _ = LoadIconIntoImageAsync(image, icon);
        return image;
    }

    /// <summary>异步把 png 图标加载进 Image（IconService 内部有缓存）</summary>
    private static async Task LoadIconIntoImageAsync(Image image, string icon)
    {
        var source = await IconService.ResolveImageAsync(icon);
        if (source != null) image.Source = source;
    }

    /// <summary>在可视化树中按名字查找模板内元素</summary>
    private static T? FindTemplateElement<T>(DependencyObject root, string name) where T : FrameworkElement
    {
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < count; i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is T target && target.Name == name) return target;
            var result = FindTemplateElement<T>(child, name);
            if (result != null) return result;
        }
        return null;
    }

    /// <summary>分类列表右键菜单（需求-说明4/5）</summary>
    private void CategoryListView_RightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        var itemContainer = FindAncestor<ListViewItem>(e.OriginalSource as DependencyObject);
        var menu = new MenuFlyout();
        var loc = LocalizationService.Instance;

        if (itemContainer != null &&
            CategoryListView.ItemFromContainer(itemContainer) is LauncherCategory category)
        {
            // 选中右键的分类
            CategoryListView.SelectedItem = category;

            // 编辑分类
            var editItem = new MenuFlyoutItem { Text = loc.T("Main.Category.Edit") };
            editItem.Click += (_, _) => _ = ShowCategoryEditDialog(category);
            menu.Items.Add(editItem);

            // 向上移动
            var upItem = new MenuFlyoutItem { Text = loc.T("Main.Category.MoveUp"), IsEnabled = _categories.IndexOf(category) > 0 };
            upItem.Click += (_, _) =>
            {
                var index = _categories.IndexOf(category);
                _categories.Move(index, index - 1);
                SaveCategoryOrder();
            };
            menu.Items.Add(upItem);

            // 向下移动
            var downItem = new MenuFlyoutItem { Text = loc.T("Main.Category.MoveDown"), IsEnabled = _categories.IndexOf(category) < _categories.Count - 1 };
            downItem.Click += (_, _) =>
            {
                var index = _categories.IndexOf(category);
                _categories.Move(index, index + 1);
                SaveCategoryOrder();
            };
            menu.Items.Add(downItem);

            // 删除当前分类
            var deleteItem = new MenuFlyoutItem { Text = loc.T("Main.Category.Delete") };
            deleteItem.Click += (_, _) => _ = DeleteCategory(category);
            menu.Items.Add(deleteItem);

            menu.Items.Add(new MenuFlyoutSeparator());

            // 新建子分类
            var newSubItem = new MenuFlyoutItem { Text = loc.T("Main.SubCategory.New") };
            newSubItem.Click += (_, _) => _ = ShowSubCategoryEditDialog(category, null);
            menu.Items.Add(newSubItem);

            // 管理子分类
            var manageSubItem = new MenuFlyoutItem { Text = loc.T("Main.SubCategory.Manage") };
            manageSubItem.Click += (_, _) => _ = ShowManageSubCategoriesDialog(category);
            menu.Items.Add(manageSubItem);
        }
        else
        {
            // 右键空白处：新建分类（需求-说明4）
            var newItem = new MenuFlyoutItem { Text = loc.T("Main.Category.New") };
            newItem.Click += (_, _) => _ = ShowCategoryEditDialog(null);
            menu.Items.Add(newItem);
        }

        menu.ShowAt(CategoryListView, e.GetPosition(CategoryListView));
    }

    /// <summary>删除分类（二次确认）</summary>
    private async Task DeleteCategory(LauncherCategory category)
    {
        var loc = LocalizationService.Instance;
        var dialog = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            Title = loc.T("Main.Category.DeleteConfirmTitle"),
            Content = string.Format(loc.T("Main.Category.DeleteConfirmContent"), category.Name),
            PrimaryButtonText = loc.T("Dialog.Delete"),
            CloseButtonText = loc.T("Dialog.Cancel"),
            DefaultButton = ContentDialogButton.Close
        };
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;

        LauncherDataService.Instance.Data.Categories.Remove(category);
        LauncherDataService.Instance.Save();
        _categories.Remove(category);

        if (_categories.Count > 0)
        {
            CategoryListView.SelectedIndex = 0;
        }
        else
        {
            RebuildPanel();
        }
    }

    /// <summary>拖动排序完成后保存</summary>
    private void CategoryListView_DragItemsCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        SaveCategoryOrder();
    }

    #endregion

    /// <summary>查找可视化树祖先节点</summary>
    private static T? FindAncestor<T>(DependencyObject? element) where T : DependencyObject
    {
        while (element != null)
        {
            if (element is T match) return match;
            element = VisualTreeHelper.GetParent(element);
        }
        return null;
    }

    #region 分隔条拖动（需求-说明1）

    private void Splitter_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (SettingsService.Instance.Settings.LockSize) return;
        _isDraggingSplitter = true;
        Splitter.CapturePointer(e.Pointer);
    }

    private void Splitter_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (!_isDraggingSplitter) return;
        var position = e.GetCurrentPoint(PanelHost).Position;
        // PanelHost 从分隔条右侧开始，需要加上分隔条与左栏的偏移
        var rootPosition = e.GetCurrentPoint(RootGrid).Position;
        var newWidth = Math.Clamp(rootPosition.X - 8, 120, RootGrid.ActualWidth - 300);
        LeftColumn.Width = new GridLength(newWidth);
    }

    private void Splitter_PointerReleased(object sender, PointerRoutedEventArgs e)
    {
        if (!_isDraggingSplitter) return;
        _isDraggingSplitter = false;
        Splitter.ReleasePointerCapture(e.Pointer);
        var settings = SettingsService.Instance.Settings;
        settings.LeftPaneWidth = LeftColumn.Width.Value;
        SettingsService.Instance.Save();
    }

    #endregion

    #region 项目面板

    /// <summary>刷新分类列表和面板（显示参数变化、数据修改后调用）</summary>
    public void RefreshMainPanel()
    {
        RefreshCategoryList();
        RebuildPanel();
    }

    /// <summary>只重建右侧项目面板（布局/尺寸等设置变化时用，左侧分类列表不动，需求-BUG1）</summary>
    public void RefreshPanelOnly()
    {
        RebuildPanel();
    }

    /// <summary>数据被外部变更（删除数据/导入）后，从磁盘重新加载全部数据并刷新界面</summary>
    public void ReloadData()
    {
        LoadCategories();
    }

    /// <summary>应用窗口行为设置（置顶/锁定尺寸），不重建面板</summary>
    public void ApplyBehaviorSettings()
    {
        var settings = SettingsService.Instance.Settings;
        ApplyAlwaysOnTop(settings.AlwaysOnTop);
        ApplyLockSize(settings.LockSize);
    }

    /// <summary>刷新窗口标题（自定义标题变化后调用）</summary>
    public void RefreshTitle()
    {
        var title = App.GetDisplayTitle();
        TitleBarText.Text = title;
        Title = title;
    }

    /// <summary>重建右侧项目面板（Tab 或 卡片风格，需求-布局4）。
    /// 注意：只重建面板本身，不能修改 _categories（SelectionChanged 事件中禁止集合修改）；
    /// 会尽量保持当前选中的子分类（Tab 选中项）不变。</summary>
    private void RebuildPanel()
    {
        PanelHost.Children.Clear();
        _itemsPanelBySub.Clear();
        _panelTargets.Clear();
        _dropHoverSub = null;

        if (CategoryListView.SelectedItem is not LauncherCategory category)
        {
            return;
        }

        if (category.SubCategories.Count == 0) return;

        // 保持上次选中的子分类（Tab 模式重建后仍选中原来的 Tab）
        if (_currentTabSub == null || !category.SubCategories.Contains(_currentTabSub))
        {
            _currentTabSub = category.SubCategories[0];
        }

        PanelHost.Children.Add(
            SettingsService.Instance.Settings.SubCategoryStyle == SubCategoryStyle.Tab
                ? BuildTabPanel(category)
                : BuildCardPanel(category));
    }

    /// <summary>整个项目面板区域作为拖放目标（需求-布局4：支持拖拽多个到当前子分类）。
    /// 同时也接收"内部项目拖动"（拖图标排序）经过 Tab 头/卡片/空白区时的 DragOver。</summary>
    private void PanelHost_DragOver(object sender, DragEventArgs e)
    {
        // 内部项目拖动：接受移动，拖到 Tab 头/卡片上松手即可把项目移过去
        if (IsInternalItemDrag(e) && _dragItem != null)
        {
            e.Handled = true;
            e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
            // 只保留跟随鼠标的图标快照，隐藏系统默认的"移动"角标和文字（更干净）
            e.DragUIOverride.IsContentVisible = true;
            e.DragUIOverride.IsGlyphVisible = false;
            e.DragUIOverride.IsCaptionVisible = false;
            return;
        }

        // 外部拖放（从资源管理器等拖入文件/网址）
        e.Handled = true;
        if (e.DataView.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.StorageItems) ||
            e.DataView.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.WebLink))
        {
            e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
        }
    }

    /// <summary>拖放落地：解析拖入内容并添加到目标子分类（悬停的卡片 > 当前 Tab > 第一个子分类）。
    /// 注意：不重建整个面板，直接把新项目按钮追加到目标容器，Tab 选中状态保持不变。</summary>
    private async void PanelHost_Drop(object sender, DragEventArgs e)
    {
        e.Handled = true;
        if (CategoryListView.SelectedItem is not LauncherCategory category) return;

        // ===== 内部项目拖动落到 Tab 头/卡片/空白区（项目面板上的 Drop 已由 ItemPanel_Drop 处理）=====
        if (IsInternalItemDrag(e))
        {
            // 已被子面板处理过（状态已清空）就不再重复处理
            if (_dragItem == null) return;

            // 用指针位置实时命中 Tab 头/卡片，确定目标子分类
            var pointer = e.GetPosition(PanelHost);
            var internalTargetSub = FindSubAtPanelPointer(pointer);
            internalTargetSub ??= _dropHoverSub ?? _currentTabSub;
            if (internalTargetSub == null || !category.SubCategories.Contains(internalTargetSub))
            {
                internalTargetSub = category.SubCategories.FirstOrDefault();
            }
            if (internalTargetSub == null) return;

            if (internalTargetSub == _dragItemSub)
            {
                // 放回原子分类：拖动过程中的实时重排已生效，把 UI 顺序写回数据即可
                if (_dragButton?.Parent is Panel sourcePanel) CommitPanelOrder(sourcePanel);
                LauncherDataService.Instance.Save();
            }
            else
            {
                // 跨子分类移动：从原子分类移除，追加到目标子分类末尾
                _dragItemSub?.Items.Remove(_dragItem);
                internalTargetSub.Items.Add(_dragItem);
                LauncherDataService.Instance.Save();
                RebuildPanel();
            }
            ResetItemDrag();
            return;
        }

        // ===== 外部拖放（从资源管理器等拖入文件/网址）=====
        // 优先用指针位置实时命中（比 DragEnter 悬停记录更可靠）
        var extPointer = e.GetPosition(PanelHost);
        var targetSub = FindSubAtPanelPointer(extPointer);
        // 实时命中失败再退回悬停记录/当前 Tab/第一个
        targetSub ??= _dropHoverSub ?? _currentTabSub;
        if (targetSub == null || !category.SubCategories.Contains(targetSub))
        {
            targetSub = category.SubCategories.FirstOrDefault();
        }
        if (targetSub == null) return;

        // 目标容器和指针位置要在 await 之前确定（DragEventArgs 在 await 之后不可再用）
        var settings = SettingsService.Instance.Settings;
        var panelIsNew = false;
        if (!_itemsPanelBySub.TryGetValue(targetSub.Id, out var panel))
        {
            panelIsNew = true;
            // 与 BuildItemsHost 用同一个工厂：格子宽度/列数规则保持一致（需求）
            panel = CreateItemsPanel(settings);
            _itemsPanelBySub[targetSub.Id] = panel;
        }

        var pointerInPanel = e.GetPosition(panel);

        var items = await DropResolver.ResolveAsync(e.DataView);
        if (items.Count == 0) return;

        // 计算插入位置（需求-优化3）：找中心离鼠标最近的项目，
        // 鼠标在其右/下则插到它后面，否则插到它前面；面板不在可视树上时追加到末尾
        var insertIndex = panel.Children.Count;
        if (!panelIsNew && panel.Parent != null)
        {
            Button? nearest = null;
            double bestDist = double.MaxValue;
            foreach (var child in panel.Children)
            {
                if (child is not Button b || b.Tag is not LauncherItem) continue;
                var bounds = b.TransformToVisual(panel).TransformBounds(
                    new Windows.Foundation.Rect(0, 0, b.ActualWidth, b.ActualHeight));
                var cx = bounds.X + bounds.Width / 2;
                var cy = bounds.Y + bounds.Height / 2;
                var dx = cx - pointerInPanel.X;
                var dy = cy - pointerInPanel.Y;
                var dist = dx * dx + dy * dy;
                if (dist < bestDist)
                {
                    bestDist = dist;
                    nearest = b;
                }
            }
            if (nearest != null)
            {
                var idx = panel.Children.IndexOf(nearest);
                var nb = nearest.TransformToVisual(panel).TransformBounds(
                    new Windows.Foundation.Rect(0, 0, nearest.ActualWidth, nearest.ActualHeight));
                // 列表（固定单列）看垂直方向，平铺看水平方向
                var verticalFlow = panel is UniformWrapPanel { FixedColumns: 1 };
                var after = verticalFlow
                    ? pointerInPanel.Y > nb.Y + nb.Height / 2
                    : pointerInPanel.X > nb.X + nb.Width / 2;
                insertIndex = after ? idx + 1 : idx;
            }
        }

        foreach (var item in items)
        {
            targetSub.Items.Insert(Math.Min(insertIndex, targetSub.Items.Count), item);
            panel.Children.Insert(Math.Min(insertIndex, panel.Children.Count),
                BuildItemButton(targetSub, item, panel));
            insertIndex++;
        }
        LauncherDataService.Instance.Save();
        _dropHoverSub = null;
    }

    /// <summary>Tab 风格面板</summary>
    private FrameworkElement BuildTabPanel(LauncherCategory category)
    {
        // Tab 视觉风格：选中风格（按钮式标签 + 底部高亮条）走自绘实现（第二十轮优化6）
        if (SettingsService.Instance.Settings.SubCategoryTabVisual == SubCategoryTabVisualStyle.Highlight)
        {
            return BuildHighlightTabPanel(category);
        }

        var tabView = new TabView
        {
            Background = null,
            IsAddTabButtonVisible = false,
            TabWidthMode = TabViewWidthMode.SizeToContent
        };

        TabViewItem? selectedTab = null;
        foreach (var sub in category.SubCategories)
        {
            var tab = new TabViewItem
            {
                Header = BuildSubCategoryHeader(sub),
                IsClosable = false,
                // 内容包一层透明 Grid，作为该 Tab 的拖放/悬停区域
                Content = BuildTabContent(category, sub)
            };
            tabView.TabItems.Add(tab);
            // 跨子分类拖动目标：Tab 头（把项目拖到另一个 Tab 上即可移动过去）
            _panelTargets.Add((sub, tab));
            if (sub == _currentTabSub) selectedTab = tab;
        }

        // 保持当前选中的子分类（Tab 选中项）
        tabView.SelectionChanged += (_, _) =>
        {
            var index = tabView.SelectedIndex;
            if (index >= 0 && index < category.SubCategories.Count)
            {
                _currentTabSub = category.SubCategories[index];
            }
        };
        tabView.SelectedItem = selectedTab ?? (tabView.TabItems.Count > 0 ? tabView.TabItems[0] : null);
        if (tabView.SelectedItem is TabViewItem st && category.SubCategories.Count > 0)
        {
            var idx = tabView.TabItems.IndexOf(st);
            if (idx >= 0) _currentTabSub = category.SubCategories[idx];
        }

        return tabView;
    }

    /// <summary>
    /// Tab"选中风格"面板（第二十轮优化6）：按钮式标签（选中项高亮）+ 选中项底部的蓝色横条。
    /// 结构：外层 Grid 三行 —— 标签按钮行（一行 N 列）、高亮条行、内容区；
    /// 高亮条用 Grid.SetColumn 移到选中标签所在列，天然对齐；内容区只放当前选中的子分类。
    /// </summary>
    private FrameworkElement BuildHighlightTabPanel(LauncherCategory category)
    {
        var root = new Grid { Background = null };
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Auto) });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

        // 标签行：一行 N 列（Auto 列宽），第 1 行放按钮、第 2 行放高亮条
        var tabGrid = new Grid { ColumnSpacing = 6, Margin = new Thickness(8, 8, 8, 0) };
        tabGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Auto) });
        tabGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Auto) });

        // 底部横条：用系统强调色画刷（默认主题下即蓝色，跟随深浅色和用户强调色）
        var accentBar = new Border
        {
            Height = 3,
            CornerRadius = new CornerRadius(1.5),
            Margin = new Thickness(0, 3, 0, 0),
            Background = (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"]
        };
        Grid.SetRow(accentBar, 1);

        // 内容区：只放当前选中子分类的项目容器
        var contentHost = new Grid();
        Grid.SetRow(contentHost, 1);
        root.Children.Add(tabGrid);
        root.Children.Add(contentHost);

        var buttons = new Dictionary<Guid, Button>();

        // 选中某个子分类：移动高亮条、更新按钮视觉、切换内容区
        void Select(LauncherSubCategory sub)
        {
            _currentTabSub = sub;
            var index = category.SubCategories.IndexOf(sub);
            if (index < 0) return;

            Grid.SetColumn(accentBar, index);
            foreach (var (id, button) in buttons)
            {
                var selected = id == sub.Id;
                button.Background = (Brush)Application.Current.Resources[selected
                    ? "SubtleFillColorSecondaryBrush"
                    : "SubtleFillColorTransparentBrush"];
                SetHeaderFontWeight(button, selected);
            }

            contentHost.Children.Clear();
            contentHost.Children.Add(BuildTabContent(category, sub));
        }

        for (var i = 0; i < category.SubCategories.Count; i++)
        {
            var sub = category.SubCategories[i];
            tabGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Auto) });

            var button = new Button
            {
                Content = BuildSubCategoryHeader(sub),
                Padding = new Thickness(12, 6, 12, 6),
                CornerRadius = new CornerRadius(6),
                BorderThickness = new Thickness(0),
                Background = (Brush)Application.Current.Resources["SubtleFillColorTransparentBrush"]
            };
            var subRef = sub;
            button.Click += (_, _) => Select(subRef);
            Grid.SetColumn(button, i);
            tabGrid.Children.Add(button);
            buttons[sub.Id] = button;

            // 跨子分类拖动目标：把项目拖到标签按钮上即可移动过去（与 TabView 版一致）
            _panelTargets.Add((sub, button));
        }
        tabGrid.Children.Add(accentBar);

        // 保持当前选中的子分类（面板重建后不跳回第一个）
        Select(_currentTabSub ?? category.SubCategories[0]);

        return root;
    }

    /// <summary>递归把头部里所有文字的粗细设为选中/未选中（按钮式标签的选中加粗效果）</summary>
    private static void SetHeaderFontWeight(Button button, bool selected)
    {
        var weight = selected ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal;
        void Walk(DependencyObject parent)
        {
            var count = VisualTreeHelper.GetChildrenCount(parent);
            for (var i = 0; i < count; i++)
            {
                var child = VisualTreeHelper.GetChild(parent, i);
                if (child is TextBlock text) text.FontWeight = weight;
                else Walk(child);
            }
        }
        Walk(button);
    }

    /// <summary>Tab 内容容器（项目区 + 拖放/拖动悬停区域）</summary>
    private Grid BuildTabContent(LauncherCategory category, LauncherSubCategory sub)
    {
        var grid = new Grid { Background = null, MinHeight = 320, AllowDrop = true };
        var itemsHost = BuildItemsHost(sub);
        // 项目区必须包一层 ScrollViewer，内容超出窗口高度时才能滚动（并出现纵向滚动条）
        var scrollViewer = new ScrollViewer
        {
            Content = itemsHost,
            // 右侧多留出滚动条宽度（WinUI 滚动条是覆盖在内容上的，不留间距会压住最右列项目）
            Padding = new Thickness(8, 8, 20, 8),
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            // 横向必须禁用滚动：否则内容会以"无限宽"测量，等宽面板拿不到视口宽度，
            // 列表模式的按钮就没法铺满整行（BUG：悬停高亮只有内容那么宽）
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            // 内容水平撑满，列表模式的按钮才能铺满整行
            HorizontalContentAlignment = HorizontalAlignment.Stretch
        };
        grid.Children.Add(scrollViewer);

        // 整个 Tab 内容区悬停时记录拖放目标子分类
        grid.DragEnter += (_, _) => _dropHoverSub = sub;
        grid.DragLeave += (_, _) => { if (_dropHoverSub == sub) _dropHoverSub = null; };

        return grid;
    }

    /// <summary>卡片风格面板</summary>
    private FrameworkElement BuildCardPanel(LauncherCategory category)
    {
        var scrollViewer = new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            // 同 Tab 风格：横向禁用滚动，卡片内容才能撑满视口宽度（否则收缩到内容宽）
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            // WinUI 的纵向滚动条覆盖在内容右侧：右侧留 20px（滚动条约 12px + 8px 间隙），
            // 卡片铺满时不会被滚动条遮住右边框/圆角。
            Padding = new Thickness(4, 8, 20, 8)
        };

        var stack = new StackPanel { Spacing = 12 };
        scrollViewer.Content = stack;

        foreach (var sub in category.SubCategories)
        {
            // 用样式资源创建卡片（ThemeResource 会跟随深浅色，见 App.xaml）
            var card = new Border { Style = (Style)Application.Current.Resources["SettingsCardBorderStyle"] };
            card.Padding = new Thickness(12);
            // 必须开启 AllowDrop，DragEnter 才会在卡片上触发（否则拖放目标识别不到）
            card.AllowDrop = true;

            var cardStack = new StackPanel { Spacing = 8 };
            cardStack.Children.Add(BuildSubCategoryHeader(sub));
            cardStack.Children.Add(BuildItemsHost(sub));
            card.Child = cardStack;
            stack.Children.Add(card);

            // 卡片整体（含头部）作为该子分类的悬停/拖放区域：精准识别拖到了哪张卡片
            card.DragEnter += (_, _) => _dropHoverSub = sub;
            card.DragLeave += (_, _) => { if (_dropHoverSub == sub) _dropHoverSub = null; };
            // 跨子分类拖动目标：把项目拖到另一张卡片上即可移动过去
            _panelTargets.Add((sub, card));
        }

        return scrollViewer;
    }

    /// <summary>子分类头部（图标 + 名称，大小跟随设置）</summary>
    private Grid BuildSubCategoryHeader(LauncherSubCategory sub)
    {
        var settings = SettingsService.Instance.Settings;
        var header = new Grid { VerticalAlignment = VerticalAlignment.Center };
        var panel = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };

        if (settings.SubCategoryIconSize > 0)
        {
            var iconHost = new ContentControl
            {
                Width = settings.SubCategoryIconSize,
                Height = settings.SubCategoryIconSize,
                Content = CreateIconElement(sub.Icon, settings.SubCategoryIconSize)
            };
            panel.Children.Add(iconHost);
        }

        if (settings.SubCategoryTextSize > 0)
        {
            panel.Children.Add(new TextBlock
            {
                Text = sub.Name,
                FontSize = settings.SubCategoryTextSize,
                FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                VerticalAlignment = VerticalAlignment.Center
            });
        }

        header.Children.Add(panel);
        return header;
    }

    /// <summary>
    /// 创建项目容器面板。
    /// 平铺模式：格子宽度固定（由图标大小/文字大小/横向间距设置算出）——
    /// 一行几列只取决于"窗口宽度 ÷ 格子宽度"，与项目数量、文字长短无关，
    /// 所有子分类列数一致、列位置对齐（需求）。
    /// 列表模式：固定 1 列，每行铺满面板宽度（悬停高亮满行）。
    /// </summary>
    private static UniformWrapPanel CreateItemsPanel(AppSettings settings)
    {
        if (settings.ItemLayout == ItemLayoutMode.List)
        {
            return new UniformWrapPanel { FixedColumns = 1 };
        }
        return new UniformWrapPanel { CellWidth = settings.ComputeItemCellWidth() };
    }

    /// <summary>构建某个子分类的项目容器（平铺/列表 + 拖动排序）。
    /// 注意：文件拖放统一在 PanelHost 上处理（整块面板区域都可作为拖放目标）。</summary>
    private Panel BuildItemsHost(LauncherSubCategory sub)
    {
        var settings = SettingsService.Instance.Settings;
        var itemsPanel = CreateItemsPanel(settings);

        foreach (var item in sub.Items)
        {
            itemsPanel.Children.Add(BuildItemButton(sub, item, itemsPanel));
        }

        _itemsPanelBySub[sub.Id] = itemsPanel;

        // 项目拖动改用原生拖放（按钮上按住拖动即可，系统自带"图标跟随鼠标"动画）。
        // 面板作为内部拖放的落点：DragOver 实时重排，Drop 把顺序写回数据。
        // 注意：外部文件拖放的 DragOver/Drop 不在这里处理（保持未处理状态，
        // 事件会冒泡给 PanelHost 统一处理，与原来的行为一致）
        itemsPanel.AllowDrop = true;
        itemsPanel.DragOver += ItemPanel_DragOver;
        itemsPanel.Drop += ItemPanel_Drop;

        // 卡片/Tab 内容区悬停时记录拖放目标子分类（整个 PanelHost 都是拖放目标）
        itemsPanel.DragEnter += (_, _) => _dropHoverSub = sub;
        itemsPanel.DragLeave += (_, _) => { if (_dropHoverSub == sub) _dropHoverSub = null; };

        return itemsPanel;
    }

    /// <summary>按钮上按下左键：记录拖拽发起的候选（按钮 + 起点），此时还不知道是点击还是拖动</summary>
    private void ItemButton_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (SettingsService.Instance.Settings.LockIcons) return;
        if (sender is not Button button || button.Tag is not LauncherItem) return;
        if (!e.GetCurrentPoint(button).Properties.IsLeftButtonPressed) return;

        _pressedItemButton = button;
        _itemDragStartPoint = e.GetCurrentPoint(button).Position;
    }

    /// <summary>按钮上移动：超过拖动阈值就调用 StartDragAsync 主动发起原生拖拽。
    /// 这是 Button 上唯一可靠的拖拽发起方式（系统自动检测在 Button 上不生效）。
    /// StartDragAsync 一返回即发起完成，后续 DragOver/Drop 走原生拖放流程。</summary>
    private async void ItemButton_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_isStartingItemDrag ||
            sender is not Button button ||
            !ReferenceEquals(button, _pressedItemButton)) return;

        var point = e.GetCurrentPoint(button);
        if (!point.Properties.IsLeftButtonPressed)
        {
            _pressedItemButton = null;
            return;
        }

        var dx = point.Position.X - _itemDragStartPoint.X;
        var dy = point.Position.Y - _itemDragStartPoint.Y;
        if (dx * dx + dy * dy < 25) return; // 未超过阈值（DeskBox 同款 5px）

        _isStartingItemDrag = true;
        e.Handled = true;
        try
        {
            await button.StartDragAsync(point);
            // 拖拽会话结束（await 到落下/取消才返回），短时间屏蔽 Click 防误启动
            _suppressClickUntil = DateTime.Now + TimeSpan.FromMilliseconds(400);
        }
        catch
        {
            // 拖拽发起失败（极少见）不影响本次点击行为
        }
        finally
        {
            _isStartingItemDrag = false;
            _pressedItemButton = null;
        }
    }

    /// <summary>按钮上松开：未发起拖拽的按下到此结束（正常点击会触发 Click）</summary>
    private void ItemButton_PointerReleased(object sender, PointerRoutedEventArgs e)
    {
        if (ReferenceEquals(sender, _pressedItemButton)) _pressedItemButton = null;
    }

    /// <summary>指针捕获丢失：发起拖拽时系统接管指针，或按下后指针被抢走，清除候选状态</summary>
    private void ItemButton_PointerCaptureLost(object sender, PointerRoutedEventArgs e)
    {
        if (!_isStartingItemDrag) _pressedItemButton = null;
    }

    /// <summary>原生拖拽开始（拖动越过阈值后 StartDragAsync 触发）：
    /// 记录拖动会话、标记拖拽数据，并把源按钮变淡表示"正在被拖走"。
    /// 系统会自动生成按钮内容的快照跟随鼠标（"鼠标拽着图标"的动画）。</summary>
    private void ItemButton_DragStarting(UIElement sender, DragStartingEventArgs args)
    {
        // 锁定图标开关：运行时判断，取消拖拽（点击启动不受影响）
        if (SettingsService.Instance.Settings.LockIcons)
        {
            args.Cancel = true;
            return;
        }
        if (sender is not Button button || button.Tag is not LauncherItem item) return;

        _dragItem = item;
        _dragItemSub = FindOwnerSub(item);
        _dragButton = button;
        button.Opacity = DragSourceOpacity;

        // 标记 + 文本：DragOver/Drop 通过标记识别"这是自己项目的拖动"，
        // 与外部文件/网址拖放区分开；SetText 让拖拽数据不为空。
        // 注意：WinUI 3 的 DragStartingEventArgs 没有 AllowedOperation 属性（UWP 才有），
        // 要通过 Data.RequestedOperation 设置允许的操作（参考 DeskBox 的写法）
        args.Data.Properties[ItemDragMarkerProperty] = ItemDragMarkerValue;
        args.Data.SetText(item.Name);
        args.Data.RequestedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
    }

    /// <summary>原生拖拽结束（松手/取消/拖到窗口外都会触发）：
    /// 恢复源按钮透明度并清理拖动会话。顺序调整的落库在 Drop 处理里完成。</summary>
    private void ItemButton_DropCompleted(UIElement sender, DropCompletedEventArgs args)
    {
        if (sender is Button button) button.Opacity = 1.0;
        ResetItemDrag();
    }

    /// <summary>根据项目反查它当前所在的子分类</summary>
    private LauncherSubCategory? FindOwnerSub(LauncherItem item)
    {
        if (CategoryListView.SelectedItem is not LauncherCategory category) return null;
        foreach (var sub in category.SubCategories)
        {
            if (sub.Items.Contains(item)) return sub;
        }
        return null;
    }

    /// <summary>项目面板 DragOver：内部拖动 → 实时重排并接受移动；
    /// 外部文件拖放 → 保持未处理，事件冒泡给 PanelHost 统一处理。</summary>
    private void ItemPanel_DragOver(object sender, DragEventArgs e)
    {
        if (!IsInternalItemDrag(e)) return;
        e.Handled = true;
        e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
        // 只保留跟随鼠标的图标快照，隐藏系统默认的"移动"角标和文字（更干净）
        e.DragUIOverride.IsContentVisible = true;
        e.DragUIOverride.IsGlyphVisible = false;
        e.DragUIOverride.IsCaptionVisible = false;

        // 拖动按钮就在本面板时：按指针位置实时重排，其余项目给它让位
        if (sender is Panel panel && _dragButton != null && panel.Children.Contains(_dragButton))
        {
            MoveDraggedButtonByPosition(panel, e.GetPosition(panel));
        }
    }

    /// <summary>项目面板 Drop：内部拖动 → 同面板把顺序落库 / 跨面板移动项目；
    /// 外部文件拖放 → 保持未处理，事件冒泡给 PanelHost 统一处理。</summary>
    private void ItemPanel_Drop(object sender, DragEventArgs e)
    {
        if (!IsInternalItemDrag(e)) return;
        if (_dragItem == null || sender is not Panel panel) return;
        e.Handled = true;

        if (ReferenceEquals(_dragButton?.Parent, panel))
        {
            // 同面板放下：拖动过程中的实时重排已排好 UI 顺序，这里写回数据
            CommitPanelOrder(panel);
            LauncherDataService.Instance.Save();
        }
        else
        {
            // 跨子分类移动：从原子分类移除，追加到目标子分类末尾
            var targetSub = FindSubByPanel(panel);
            if (targetSub == null) return;
            _dragItemSub?.Items.Remove(_dragItem);
            targetSub.Items.Add(_dragItem);
            LauncherDataService.Instance.Save();
            RebuildPanel();
        }
        ResetItemDrag();
    }

    /// <summary>按"覆盖面积"判定重排：跟随鼠标的拖动图标覆盖某项目 ≥70% 面积时，
    /// 视为"要放到这个位置"——被拖按钮精确落到被覆盖项目原来的格子上：
    /// 往前拖时目标及其后项目往后让位；往后拖时沿途项目往前补位。
    /// 其他项目配合 RepositionThemeTransition 平滑滑动。
    /// 覆盖不足阈值时完全不动（带迟滞，解决"最近中心"算法一碰就换位的抖动问题）。</summary>
    private void MoveDraggedButtonByPosition(Panel itemsPanel, Windows.Foundation.Point position)
    {
        if (_dragButton == null || !itemsPanel.Children.Contains(_dragButton)) return;
        var ghostWidth = _dragButton.ActualWidth;
        var ghostHeight = _dragButton.ActualHeight;
        if (ghostWidth <= 0 || ghostHeight <= 0) return;

        // 跟随鼠标的拖动快照近似为：以指针为中心、与被拖按钮同尺寸的矩形
        var ghost = new Windows.Foundation.Rect(
            position.X - ghostWidth / 2, position.Y - ghostHeight / 2,
            ghostWidth, ghostHeight);

        // 找覆盖比例最高、且达到阈值的目标项目
        Button? target = null;
        double bestRatio = DragCoverThreshold;
        foreach (var child in itemsPanel.Children)
        {
            if (child is not Button b || b == _dragButton || b.Tag is not LauncherItem) continue;
            if (b.ActualWidth <= 0 || b.ActualHeight <= 0) continue;
            var bounds = b.TransformToVisual(itemsPanel).TransformBounds(
                new Windows.Foundation.Rect(0, 0, b.ActualWidth, b.ActualHeight));

            // 计算幽灵与该项目的重叠区域（相交矩形）
            var overlapW = Math.Min(bounds.X + bounds.Width, ghost.X + ghost.Width)
                         - Math.Max(bounds.X, ghost.X);
            var overlapH = Math.Min(bounds.Y + bounds.Height, ghost.Y + ghost.Height)
                         - Math.Max(bounds.Y, ghost.Y);
            if (overlapW <= 0 || overlapH <= 0) continue;

            var ratio = overlapW * overlapH / (b.ActualWidth * b.ActualHeight);
            if (ratio > bestRatio)
            {
                bestRatio = ratio;
                target = b;
            }
        }
        if (target == null) return; // 没有项目被覆盖到阈值：保持原位

        // 拼接移动：先移除自己，再插到 targetIndex——两种方向都精确落在
        // "被覆盖项目原来的格子"上（这正是"放到这个位置"的含义）：
        // - 往前拖（目标在自己前面）：目标还留在 targetIndex，插到它前面
        //   → 目标及其后项目依次往后让一位；
        // - 往后拖（目标在自己后面）：移除自己后目标已往前滑到 targetIndex-1，
        //   插到 targetIndex 正好在它后面 → 落在目标原格子上，目标往前补一位
        //   （此前用 targetIndex-1 插到目标之前，导致往后拖永远慢一格、
        //   拖到紧邻的下一格还会被"位置没变"守卫拦掉完全不响应）。
        var oldIndex = itemsPanel.Children.IndexOf(_dragButton);
        var targetIndex = itemsPanel.Children.IndexOf(target);
        if (targetIndex == oldIndex) return;

        itemsPanel.Children.Remove(_dragButton);
        itemsPanel.Children.Insert(targetIndex, _dragButton);
    }

    /// <summary>重置项目拖动会话状态</summary>
    private void ResetItemDrag()
    {
        _dragItem = null;
        _dragItemSub = null;
        _dragButton = null;
    }

    /// <summary>构建一个项目按钮（图标+文字，按设置的尺寸和文字位置）</summary>
    private Button BuildItemButton(LauncherSubCategory sub, LauncherItem item, Panel itemsPanel)
    {
        var settings = SettingsService.Instance.Settings;
        var isListMode = settings.ItemLayout == ItemLayoutMode.List;

        var button = new Button
        {
            Tag = item,
            Padding = new Thickness(6),
            // Toolkit WrapPanel 没有间距属性，用项目外边距实现横向/纵向间距（总间距平分到两侧）
            Margin = new Thickness(
                settings.ItemHorizontalSpacing / 2, settings.ItemVerticalSpacing / 2,
                settings.ItemHorizontalSpacing / 2, settings.ItemVerticalSpacing / 2),
            Background = null,
            BorderThickness = new Thickness(1),
            BorderBrush = null,
            CornerRadius = new CornerRadius(6),
            // 按钮铺满所在格子（平铺：等宽格子；列表：整行），
            // 格子内图标+文字的对齐由 HorizontalContentAlignment 控制（"图标和文字位置"设置，平铺/列表通用）
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            HorizontalContentAlignment = settings.ItemContentAlignment switch
            {
                ItemHorizontalAlignment.Center => HorizontalAlignment.Center,
                ItemHorizontalAlignment.Right => HorizontalAlignment.Right,
                _ => HorizontalAlignment.Left
            },
            VerticalContentAlignment = VerticalAlignment.Center
        };
        // 悬停提示：名称 + 完整路径 + 备注 + 命令行参数（需求）
        ToolTipService.SetToolTip(button, BuildItemTooltip(item));

        // 内容块的对齐（居左/居中/居右，跟随"图标和文字位置"设置）
        var contentAlignment = settings.ItemContentAlignment switch
        {
            ItemHorizontalAlignment.Center => HorizontalAlignment.Center,
            ItemHorizontalAlignment.Right => HorizontalAlignment.Right,
            _ => HorizontalAlignment.Left
        };

        var content = new StackPanel
        {
            Orientation = settings.ItemTextPosition == ItemTextPosition.Below
                ? Orientation.Vertical
                : Orientation.Horizontal,
            Spacing = 4,
            // 内容块收缩到实际大小，由按钮的 HorizontalContentAlignment 定位到格子的左/中/右
            HorizontalAlignment = HorizontalAlignment.Left
        };

        var iconHost = BuildItemIconHost(item, settings.ItemIconSize);
        // 文字在下布局时，图标在块内的对齐必须显式跟随设置：
        // 列表模式 + 居左时图标贴行首，每行图标列对齐，不受文字长短影响（需求-BUG2）。
        // 注意：WinUI 里固定宽度的子元素用默认对齐会被居中放置，必须显式设置
        iconHost.HorizontalAlignment = contentAlignment;

        var text = BuildItemText(item, settings, isListMode, contentAlignment);

        // 文字位置：下/左/右（需求-启动器16）
        if (settings.ItemTextPosition == ItemTextPosition.Left)
        {
            if (text != null) content.Children.Add(text);
            content.Children.Add(iconHost);
        }
        else if (settings.ItemTextPosition == ItemTextPosition.Right)
        {
            content.Children.Add(iconHost);
            if (text != null) content.Children.Add(text);
        }
        else
        {
            content.Children.Add(iconHost);
            if (text != null) content.Children.Add(text);
        }

        // 内容在按钮里垂直居中（平铺格子有统一高度、列表整行也比内容高）
        content.VerticalAlignment = VerticalAlignment.Center;

        button.Content = content;

        // ===== 点击启动（需求-说明5）；拖动结束后短时间内不触发 =====
        if (settings.ItemActivateMode == ItemActivateMode.SingleClick)
        {
            button.Click += (_, _) => LaunchItem(item);
        }
        else
        {
            button.DoubleTapped += (_, _) => LaunchItem(item);
        }

        // ===== 右键菜单（需求-说明6）=====
        button.RightTapped += (s, e) => ShowItemContextMenu(button, item, sub);

        // ===== 拖动排序（需求-布局4，原生拖放动画）=====
        // 重排滑动动画：拖动让位时，其他项目平滑滑到新格子（DeskBox 文件格子同款过渡）
        button.Transitions = new Microsoft.UI.Xaml.Media.Animation.TransitionCollection
        {
            new Microsoft.UI.Xaml.Media.Animation.RepositionThemeTransition { IsStaggeringEnabled = false }
        };
        // CanDrag 开启后按住拖动即可原生拖拽……但 Button 会吞掉指针输入，
        // 系统不会自动发起拖拽，所以还要手动检测阈值后调 StartDragAsync（见下方指针事件）。
        // DragStarting 里做锁定图标判断和会话记录，DragOver/Drop 由所在面板处理
        //（见 ItemPanel_DragOver / ItemPanel_Drop），结束或取消时 DropCompleted 清理状态。
        button.CanDrag = true;
        button.DragStarting += ItemButton_DragStarting;
        button.DropCompleted += ItemButton_DropCompleted;
        // 指针事件用于发起拖拽：Button 类处理会把它们标记为 Handled，
        // 必须 AddHandler(handledEventsToo:true) 才能收到
        button.AddHandler(Microsoft.UI.Xaml.UIElement.PointerPressedEvent,
            new Microsoft.UI.Xaml.Input.PointerEventHandler(ItemButton_PointerPressed), true);
        button.AddHandler(Microsoft.UI.Xaml.UIElement.PointerMovedEvent,
            new Microsoft.UI.Xaml.Input.PointerEventHandler(ItemButton_PointerMoved), true);
        button.AddHandler(Microsoft.UI.Xaml.UIElement.PointerReleasedEvent,
            new Microsoft.UI.Xaml.Input.PointerEventHandler(ItemButton_PointerReleased), true);
        button.PointerCaptureLost += ItemButton_PointerCaptureLost;

        _ = LoadItemIconAsync(item, iconHost, settings.ItemIconSize);

        return button;
    }

    /// <summary>构建项目悬停提示：名称 + 完整路径 + 备注 + 命令行参数（需求）</summary>
    private static string BuildItemTooltip(LauncherItem item)
    {
        var loc = LocalizationService.Instance;
        var builder = new System.Text.StringBuilder(item.Name);
        builder.Append('\n').Append(loc.T("Main.Item.Tooltip.Path")).Append(": ").Append(item.Path);
        if (!string.IsNullOrWhiteSpace(item.Remark))
        {
            builder.Append('\n').Append(loc.T("Main.Item.Tooltip.Remark")).Append(": ").Append(item.Remark);
        }
        if (!string.IsNullOrWhiteSpace(item.Arguments))
        {
            builder.Append('\n').Append(loc.T("Main.Item.Tooltip.Arguments")).Append(": ").Append(item.Arguments);
        }
        return builder.ToString();
    }

    /// <summary>
    /// 文字块（文字大小可为 0 = 不显示）。
    /// 不限制文字宽度：等宽格子由 UniformWrapPanel 统一决定（格子宽 = 该面板里最宽项目的自然宽度），
    /// 文字在格子内换行/超出才省略。
    /// 曾经写死 MaxWidth = 图标大小*1.8 是 BUG——一行里格子明明很宽，
    /// 长名字仍被压在几十像素内裁成"启…"（同一面板里 "启动redis" 却完整显示，需求-修复）。
    /// </summary>
    private FrameworkElement? BuildItemText(LauncherItem item, AppSettings settings, bool isListMode,
        HorizontalAlignment blockAlignment)
    {
        if (settings.ItemTextSize <= 0) return null;
        return new TextBlock
        {
            Text = item.Name,
            FontSize = settings.ItemTextSize,
            TextWrapping = TextWrapping.Wrap,
            TextAlignment = isListMode ? TextAlignment.Left : TextAlignment.Center,
            MaxLines = Math.Max(1, settings.ItemTextMaxLines),
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = blockAlignment
        };
    }

    /// <summary>图标容器（图标大小可为 0 = 不显示）</summary>
    private static Grid BuildItemIconHost(LauncherItem item, double iconSize)
    {
        if (iconSize <= 0) return new Grid { Width = 0, Height = 0 };
        var host = new Grid { Width = iconSize, Height = iconSize };
        // 异步加载真实图标，加载前先显示占位
        return host;
    }

    /// <summary>加载项目图标（文件图标提取，失败显示占位图标）</summary>
    private static async Task LoadItemIconAsync(LauncherItem item,
        Grid iconHost, double iconSize)
    {
        if (iconSize <= 0) return;

        // 启动时检测到路径失效的项目：显示"项目无法找到"图标（需求-优化1）
        if (item.IsMissing)
        {
            var missingIcon = await IconService.LoadEmbeddedAsync("DaenLauncher.Assets.Icons.项目无法找到.png");
            if (missingIcon != null)
            {
                iconHost.Children.Add(new Image { Source = missingIcon, Stretch = Stretch.Uniform });
                return;
            }
        }

        var icon = await ItemIconService.GetIconAsync(item);
        if (icon != null)
        {
            iconHost.Children.Add(new Image { Source = icon, Stretch = Stretch.Uniform });
        }
        else
        {
            // 占位图标：Url/协议/Uwp 用链接图标，其他用文档图标
            var glyph = item.Type switch
            {
                LauncherItemType.Url or LauncherItemType.Protocol or LauncherItemType.Uwp => "\uE71B",
                LauncherItemType.Folder => "\uE8B7",
                _ => "\uE7C3"
            };
            iconHost.Children.Add(new FontIcon
            {
                Glyph = glyph,
                FontSize = Math.Min(iconSize, 24),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            });
        }
    }

    /// <summary>把面板里按钮的当前顺序写回子分类数据（拖动排序落库）。
    /// 数量不一致时不动数据，避免面板与数据不同步时丢项目。</summary>
    private void CommitPanelOrder(Panel itemsPanel)
    {
        if (_dragItemSub == null) return;
        var ordered = itemsPanel.Children.OfType<Button>()
            .Where(b => b.Tag is LauncherItem)
            .Select(b => (LauncherItem)b.Tag)
            .ToList();
        if (ordered.Count != _dragItemSub.Items.Count) return;
        _dragItemSub.Items.Clear();
        _dragItemSub.Items.AddRange(ordered);
    }

    /// <summary>根据项目容器反查它所属的子分类</summary>
    private LauncherSubCategory? FindSubByPanel(Panel panel)
    {
        if (CategoryListView.SelectedItem is not LauncherCategory category) return null;
        foreach (var sub in category.SubCategories)
        {
            if (_itemsPanelBySub.TryGetValue(sub.Id, out var p) && ReferenceEquals(p, panel)) return sub;
        }
        return null;
    }

    /// <summary>判断当前拖放是否为本应用内部的"项目排序拖动"
    /// （DragStarting 时打上的标记，用于和外部文件/网址拖放区分）</summary>
    private static bool IsInternalItemDrag(DragEventArgs e)
    {
        return e.DataView.Properties.TryGetValue(ItemDragMarkerProperty, out var value) &&
               value as string == ItemDragMarkerValue;
    }

    /// <summary>启动项目（需求：项目启动后按设置隐藏/显示软件）；拖拽结束后的松手不触发。
    /// 需求：启动时按住 Ctrl 不松手，即使设置了"启动后隐藏"，启动器窗口也保持打开（方便连续启动多个项目）</summary>
    private void LaunchItem(LauncherItem item)
    {
        if (DateTime.Now < _suppressClickUntil) return;

        // Ctrl 状态要在启动项目之前读取：启动可能耗时，等启动完再读，用户可能已经松开 Ctrl 了
        var keepWindowOpen = IsControlDown();

        var success = LauncherRunner.Start(item);
        if (success)
        {
            if (SettingsService.Instance.Settings.AfterLaunch == AfterLaunchBehavior.Hide && !keepWindowOpen)
            {
                HideWindow();
            }
        }
        else
        {
            _ = ShowMessageDialog(
                string.Format(LocalizationService.Tr("Main.LaunchFailed"), item.Name),
                LocalizationService.Tr("Dialog.Error"));
        }
    }

    /// <summary>项目右键菜单（需求-说明6）</summary>
    private void ShowItemContextMenu(Button button, LauncherItem item, LauncherSubCategory sub)
    {
        var menu = new MenuFlyout();
        var loc = LocalizationService.Instance;

        // 以管理员身份运行
        var adminItem = new MenuFlyoutItem { Text = loc.T("Main.Item.RunAsAdmin") };
        adminItem.Click += (_, _) => LauncherRunner.Start(item, asAdmin: true);
        menu.Items.Add(adminItem);

        // 打开所在位置
        var locationItem = new MenuFlyoutItem { Text = loc.T("Main.Item.OpenLocation") };
        locationItem.Click += (_, _) => LauncherRunner.OpenContainingFolder(item);
        menu.Items.Add(locationItem);

        // 创建桌面快捷方式（需求）
        var shortcutItem = new MenuFlyoutItem { Text = loc.T("Main.Item.CreateShortcut") };
        shortcutItem.Click += (_, _) => CreateDesktopShortcut(item);
        menu.Items.Add(shortcutItem);

        menu.Items.Add(new MenuFlyoutSeparator());

        // 复制完整路径
        var copyItem = new MenuFlyoutItem { Text = loc.T("Main.Item.CopyPath") };
        copyItem.Click += (_, _) => LauncherRunner.CopyFullPath(item);
        menu.Items.Add(copyItem);

        // 刷新图标：清缓存重新提取，支持所有类型（需求）
        var refreshIconItem = new MenuFlyoutItem { Text = loc.T("Main.Item.RefreshIcon") };
        refreshIconItem.Click += (_, _) => _ = RefreshItemIconAsync(item);
        menu.Items.Add(refreshIconItem);

        // 删除项目
        var deleteItem = new MenuFlyoutItem { Text = loc.T("Main.Item.Delete") };
        deleteItem.Click += (_, _) =>
        {
            sub.Items.Remove(item);
            ItemIconService.DeleteCache(item);
            LauncherDataService.Instance.Save();
            RebuildPanel();
        };
        menu.Items.Add(deleteItem);

        // 编辑项目
        var editItem = new MenuFlyoutItem { Text = loc.T("Main.Item.Edit") };
        editItem.Click += (_, _) => _ = ShowItemEditDialog(item);
        menu.Items.Add(editItem);

        menu.ShowAt(button, new Windows.Foundation.Point(0, button.ActualHeight));
    }

    /// <summary>在桌面创建项目快捷方式（需求）。成功时静默（桌面即反馈），失败弹提示。</summary>
    private void CreateDesktopShortcut(LauncherItem item)
    {
        var success = DesktopShortcutService.CreateOnDesktop(item);
        if (!success)
        {
            _ = ShowMessageDialog(
                string.Format(LocalizationService.Tr("Main.Item.CreateShortcutFailed"), item.Name),
                LocalizationService.Tr("Dialog.Error"));
        }
    }

    /// <summary>刷新项目图标：清掉缓存重新提取（网址类型会重新联网抓 favicon），
    /// 成功后重建面板让新图标立即显示，失败弹提示（需求）。</summary>
    private async Task RefreshItemIconAsync(LauncherItem item)
    {
        var success = await ItemIconService.RefreshIconAsync(item);
        if (success)
        {
            RebuildPanel();
        }
        else
        {
            await ShowMessageDialog(
                string.Format(LocalizationService.Tr("Main.Item.RefreshIconFailed"), item.Name),
                LocalizationService.Tr("Dialog.Error"));
        }
    }

    #endregion

    #region 添加项目（面板空白处右键菜单，需求）

    /// <summary>项目面板右键：右键到某个项目上时由项目自己的菜单处理（这里跳过）；
    /// 空白处弹出"添加项目"菜单，支持可执行程序/快捷方式/文件夹/文件/网址/UWP 应用/协议。</summary>
    private void PanelHost_RightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        // 右键的原始元素向上查到项目按钮（文本/图标都是按钮的子元素）：项目菜单已弹出，不再重复
        if (FindAncestor<Button>(e.OriginalSource as DependencyObject)?.Tag is LauncherItem) return;

        // 目标子分类：指针所在的卡片/Tab 头 > 当前选中的 Tab > 第一个子分类
        // （必须在 await 之前确定——路由事件参数在异步之后不可用）
        var targetSub = FindSubAtPanelPointer(e.GetPosition(PanelHost))
                        ?? _currentTabSub
                        ?? (CategoryListView.SelectedItem as LauncherCategory)?.SubCategories.FirstOrDefault();
        if (targetSub == null) return;

        var loc = LocalizationService.Instance;
        var menu = new MenuFlyout();
        var addSub = new MenuFlyoutSubItem { Text = loc.T("Main.Item.Add") };

        // 快捷创建一个"添加项目"菜单项
        void AddEntry(string text, Func<Task> action)
        {
            var menuItem = new MenuFlyoutItem { Text = text };
            menuItem.Click += (_, _) => _ = action();
            addSub.Items.Add(menuItem);
        }

        AddEntry(loc.T("Main.Item.Add.Exe"), () => AddItemByFilePickerAsync(targetSub, ".exe", LauncherItemType.Exe));
        AddEntry(loc.T("Main.Item.Add.Lnk"), () => AddItemByFilePickerAsync(targetSub, ".lnk", LauncherItemType.Lnk));
        AddEntry(loc.T("Main.Item.Add.Folder"), () => AddItemByFolderPickerAsync(targetSub));
        AddEntry(loc.T("Main.Item.Add.File"), () => AddItemByFilePickerAsync(targetSub, "*", LauncherItemType.File));
        AddEntry(loc.T("Main.Item.Add.Url"), () => AddItemByTextDialogAsync(targetSub, LauncherItemType.Url));
        AddEntry(loc.T("Main.Item.Add.Uwp"), () => AddItemByUwpPickerAsync(targetSub));
        AddEntry(loc.T("Main.Item.Add.Protocol"), () => AddItemByTextDialogAsync(targetSub, LauncherItemType.Protocol));

        menu.Items.Add(addSub);
        menu.Items.Add(new MenuFlyoutSeparator());

        // 刷新项目（需求）：重新检测本子分类下所有项目是否还存在、是否正常，
        // 并重新提取图标——正常情况下可修复换了文件后残留的旧图标，
        // 失效的则换成"项目无法找到"图标（以前只有重启软件才会检测）
        var refreshItem = new MenuFlyoutItem { Text = loc.T("Main.Item.RefreshItems") };
        refreshItem.Click += (_, _) => _ = RefreshSubCategoryItemsAsync(targetSub);
        menu.Items.Add(refreshItem);

        menu.ShowAt(PanelHost, e.GetPosition(PanelHost));
    }

    /// <summary>
    /// 刷新某个子分类下的全部项目（需求：右键面板空白处"刷新项目"）。
    /// 做两件事：① 重新判定每个项目是否存在/正常（失效的标记为 IsMissing）；
    /// ② 清掉图标缓存并重建面板，让图标按最新状态重新提取
    /// （正常的取真实图标，失效的显示"项目无法找到"）。
    /// </summary>
    private async Task RefreshSubCategoryItemsAsync(LauncherSubCategory sub)
    {
        if (sub.Items.Count == 0)
        {
            await ShowMessageDialog(
                LocalizationService.Tr("Main.Item.RefreshItems.Empty"),
                LocalizationService.Tr("Main.Item.RefreshItems"));
            return;
        }

        // ① 重新检测存在性（路径判定是纯 IO，放后台避免项目多时卡界面）
        var (total, missing) = await Task.Run(() => LauncherDataService.RecheckMissing(sub));

        // ② 清图标缓存：让下一步重建面板时按类型重新提取。
        //    失效项目不会去提取（加载图标逻辑看到 IsMissing 直接给"项目无法找到"），
        //    网址类还要清会话内的 favicon 失败记录，否则本次会话永远不会重新联网
        foreach (var item in sub.Items)
        {
            ItemIconService.DeleteCache(item);
            ItemIconService.ClearFailedFavicon(item.Path);
        }

        // 重建面板让新图标立即生效
        RefreshPanelOnly();

        // 有失效项目才提示，全部正常时静默（避免每次刷新都弹窗）
        if (missing > 0)
        {
            await ShowMessageDialog(
                string.Format(LocalizationService.Tr("Main.Item.RefreshItems.FoundMissing"), total, missing),
                LocalizationService.Tr("Main.Item.RefreshItems"));
        }
    }

    /// <summary>用指针位置实时命中面板上的子分类（卡片/Tab 头），没命中返回 null</summary>
    private LauncherSubCategory? FindSubAtPanelPointer(Windows.Foundation.Point pointer)
    {
        foreach (var (candidate, element) in _panelTargets)
        {
            var bounds = element.TransformToVisual(PanelHost).TransformBounds(
                new Windows.Foundation.Rect(0, 0, element.ActualWidth, element.ActualHeight));
            if (bounds.Contains(pointer)) return candidate;
        }
        return null;
    }

    /// <summary>通过文件选择器添加项目（可执行程序/快捷方式/文件）。
    /// 快捷方式会解析出真实目标（exe/文件/网址/协议/UWP），与拖拽 .lnk 进来的行为一致。</summary>
    private async Task AddItemByFilePickerAsync(LauncherSubCategory targetSub, string extension,
        LauncherItemType fallbackType)
    {
        try
        {
            // WinUI 的文件选择器在解包应用里需要绑定窗口句柄才能弹出
            var picker = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker, _hWnd);
            picker.FileTypeFilter.Add(extension);

            var file = await picker.PickSingleFileAsync();
            if (file == null) return;

            // 快捷方式一律解析出真实目标——不管用户走的是"快捷方式"还是"文件"菜单项，
            // 否则"文件"菜单选中的 .lnk 会原样存下 .lnk 路径（需求-BUG 同源问题）
            var pickedExtension = System.IO.Path.GetExtension(file.Path).ToLowerInvariant();
            if (fallbackType == LauncherItemType.Lnk ||
                pickedExtension is ".lnk" or ".url")
            {
                var resolved = DropResolver.ResolveShortcutFile(file.Path);
                AddLauncherItem(targetSub, resolved ?? new LauncherItem
                {
                    Name = System.IO.Path.GetFileNameWithoutExtension(file.Name),
                    Path = file.Path,
                    Type = LauncherItemType.Lnk
                });
                return;
            }

            // .exe 也走"可执行程序"类型（即使从"文件"菜单选中）
            var type = pickedExtension == ".exe" ? LauncherItemType.Exe : fallbackType;
            AddLauncherItem(targetSub, new LauncherItem
            {
                Name = System.IO.Path.GetFileNameWithoutExtension(file.Name),
                Path = file.Path,
                Type = type
            });
        }
        catch (Exception ex)
        {
            await ShowMessageDialog(ex.Message, LocalizationService.Tr("Dialog.Error"));
        }
    }

    /// <summary>通过文件夹选择器添加项目（文件夹）</summary>
    private async Task AddItemByFolderPickerAsync(LauncherSubCategory targetSub)
    {
        try
        {
            var picker = new Windows.Storage.Pickers.FolderPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker, _hWnd);
            picker.FileTypeFilter.Add("*"); // FolderPicker 必须设置过滤器（即使是全部文件）

            var folder = await picker.PickSingleFolderAsync();
            if (folder == null) return;

            AddLauncherItem(targetSub, new LauncherItem
            {
                Name = folder.Name,
                Path = folder.Path,
                Type = LauncherItemType.Folder
            });
        }
        catch (Exception ex)
        {
            await ShowMessageDialog(ex.Message, LocalizationService.Tr("Dialog.Error"));
        }
    }

    /// <summary>通过输入弹窗添加项目（网址/协议共用）</summary>
    private async Task AddItemByTextDialogAsync(LauncherSubCategory targetSub, LauncherItemType type)
    {
        var newItem = await Dialogs.TextItemDialog.ShowAsync(Content.XamlRoot, type);
        if (newItem == null) return;
        AddLauncherItem(targetSub, newItem);
    }

    /// <summary>通过应用选择弹窗添加 UWP 应用（列出系统安装的微软商店应用）</summary>
    private async Task AddItemByUwpPickerAsync(LauncherSubCategory targetSub)
    {
        var newItem = await Dialogs.UwpAppPickerDialog.ShowAsync(Content.XamlRoot);
        if (newItem == null) return;
        AddLauncherItem(targetSub, newItem);
    }

    /// <summary>把新项目加入子分类并保存、刷新面板</summary>
    private void AddLauncherItem(LauncherSubCategory targetSub, LauncherItem newItem)
    {
        targetSub.Items.Add(newItem);
        LauncherDataService.Instance.Save();
        RebuildPanel();
    }

    #endregion

    #region 对话框（在 Dialogs.cs 中实现，这里只是桥接）

    /// <summary>新建/编辑分类弹窗</summary>
    private async Task ShowCategoryEditDialog(LauncherCategory? category)
    {
        var result = await Dialogs.CategoryEditDialog.ShowAsync(Content.XamlRoot, category);
        if (result == null) return;

        if (category == null)
        {
            // 新建：自动带上一个默认子分类（避免新分类是空的）
            var newCategory = new LauncherCategory
            {
                Name = result.Value.Name,
                Icon = result.Value.Icon,
                SubCategories =
                {
                    new LauncherSubCategory { Name = LocalizationService.Tr("Main.DefaultSubCategory") }
                }
            };
            LauncherDataService.Instance.Data.Categories.Add(newCategory);
            _categories.Add(newCategory);
            CategoryListView.SelectedItem = newCategory;
        }
        else
        {
            // 编辑
            category.Name = result.Value.Name;
            category.Icon = result.Value.Icon;
            RefreshCategoryList();
        }
        LauncherDataService.Instance.Save();
        RebuildPanel();
    }

    /// <summary>刷新分类列表渲染（编辑名称/图标后调用）</summary>
    private void RefreshCategoryList()
    {
        var selected = CategoryListView.SelectedItem;
        CategoryListView.ItemsSource = null;
        CategoryListView.ItemsSource = _categories;
        CategoryListView.SelectedItem = selected;
    }

    /// <summary>新建/编辑子分类弹窗</summary>
    private async Task ShowSubCategoryEditDialog(LauncherCategory category, LauncherSubCategory? sub)
    {
        var result = await Dialogs.SubCategoryEditDialog.ShowAsync(Content.XamlRoot, sub);
        if (result == null) return;

        if (sub == null)
        {
            var newSub = new LauncherSubCategory { Name = result.Value.Name, Icon = result.Value.Icon };
            category.SubCategories.Add(newSub);
        }
        else
        {
            sub.Name = result.Value.Name;
            sub.Icon = result.Value.Icon;
        }
        LauncherDataService.Instance.Save();
        RebuildPanel();
    }

    /// <summary>管理子分类弹窗</summary>
    private async Task ShowManageSubCategoriesDialog(LauncherCategory category)
    {
        await Dialogs.ManageSubCategoriesDialog.ShowAsync(Content.XamlRoot, category, this);
    }

    /// <summary>编辑项目弹窗</summary>
    private async Task ShowItemEditDialog(LauncherItem item)
    {
        var changed = await Dialogs.ItemEditDialog.ShowAsync(Content.XamlRoot, item);
        if (!changed) return;
        LauncherDataService.Instance.Save();
        // 路径可能刚被改好/改坏，立即重新评估失效状态（正常显示与"项目无法找到"图标切换）
        item.IsMissing = LauncherDataService.IsItemMissing(item);
        ItemIconService.DeleteCache(item);
        RebuildPanel();
    }

    /// <summary>通用提示弹窗</summary>
    public async Task ShowMessageDialog(string message, string title)
    {
        var dialog = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            Title = title,
            Content = message,
            CloseButtonText = LocalizationService.Tr("Dialog.Ok"),
            DefaultButton = ContentDialogButton.Close
        };
        await dialog.ShowAsync();
    }

    #endregion
}
