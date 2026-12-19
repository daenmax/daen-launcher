# Daen Launcher

[简体中文](README.md) | English

Daen's Windows quick launcher — a lightweight, fast, and highly customizable Windows desktop launcher built with WinUI 3, featuring a native Fluent design, light/dark theme support, and cloud sync.

## Features
See the preview images at the bottom

### 🚀 Quick Launcher

- **Category management**: Items are organized in two levels — "Category → Subcategory". Categories and subcategories both support custom emoji icons (custom input, uploaded images, or "None")
- **Multiple item types**: exe programs, shortcuts (.lnk), files, folders, URLs, custom protocols, UWP apps. Drag and drop directly from the desktop / File Explorer to add items, or right-click on an empty area of the panel and choose "Add Item" to add manually (selecting UWP apps lists installed Microsoft Store apps with search and icon previews)
- **Smart icons**: Automatically extracts and caches item icons — system icons for exe/files, high-resolution app icons for UWP/Store apps, default handler icons for protocols (e.g. steam:// → Steam), site favicons fetched online for URLs, and dedicated game icons for Steam game shortcuts (.url). Right-click "Refresh Icon" to re-fetch at any time
- **Native drag and drop**: Hold and drag an item icon to reorder (with native system drag animation and smooth shifting), and drag across subcategories
- **Flexible layout**: Tile / list views; icon size, text size, horizontal/vertical spacing, item cell width (characters per cell), content alignment, icon position, and overall alignment are all adjustable
  - Tile mode uses a **strict equal-width grid**: each cell width is calculated from the settings above, and how many columns fit in a row **depends only on window width** (not on item count or text length), so every subcategory has the same column count and alignment; a subcategory with only a few items is not stretched to fill the row either
  - Want to see more text in a cell → increase "Item cell width (characters per cell)" and the column count decreases accordingly; want more columns per row → decrease it
- **Subcategory style**: Tab or card display style; tabs support two visual styles: "Classic tab" and "Highlight"
- **Item context menu**: Run as administrator, open file location, create desktop shortcut (including UWP apps and protocol addresses), copy full path, refresh icon, edit, delete
- **Hover tooltip**: Hover over an item to see its name, full path, note, and command-line arguments
- **Missing-item detection**: Automatically detects items whose paths are gone at startup and shows a "Item not found" icon; right-click on an empty area of the panel and choose "Refresh Items" to **manually re-check at any time** (no need to restart after uninstalling/moving a program)
- **Quick search (Ctrl+F)**: Press Ctrl+F in the main window to open a search box that instantly filters items across **all categories**, showing real icons and their category; supports partial name matching, full pinyin, and **pinyin initials** (e.g. type `jsb` to find "记事本" / Notepad). ↑↓ to select, Enter to launch, Esc to close
- **Search / duplicate detection**: Item type is detected automatically when adding

### ⌨️ How to Show (Global)

- Single click of a mouse **side button** (forward / back) or **middle button** to show / hide
- Press **Ctrl** or **Alt** twice in a row to show / hide
- Custom global hotkey (default Alt+1)
- System tray icon: double-click to show the main window; right-click menu to open the main window, settings, or exit
- Show position: follow mouse, screen center, or last position; supports auto-start on login and silent startup

### 📋 Auxiliary Features

The feature bar at the bottom-left of the main window lets you check the features to display (up to 3) and reorder them; the rest are collected in the "⋯" more menu.

#### ✅ To-do
- Multi-tab view: All / Today / Important / Completed, with quick "Today" filtering for overdue tasks
- 8 color markers + important star (important tasks can use a custom light background color)
- Due date (with quick buttons for Today / Tomorrow / This Saturday / Next Monday), notes
- Both quick inline add (type and press Enter) and full add dialog
- **Cloud sync**: Sync across devices via [webnote.cc](https://webnote.cc) notes (automatically created if the note does not exist)
- Hotkey Alt+2; supports always on top, lock size, and remembering the display position

#### 📝 Notes
- Note list on the left (supports pinning and colored backgrounds) and a plain-text editor panel on the right; every field is edited directly
- Each note syncs independently as a webnote note, supporting multi-note cloud sync; completely separate from local data and switchable at any time
- Manual save button to avoid frequent cloud requests
- Hotkey Alt+3

#### 📎 Clipboard
- Monitors and records copied text, images, and files/folders in the background, with thumbnail previews
- Click any record to copy it again; the "Archive" section keeps items permanently without a count limit
- Configurable maximum record count, automatically trims the oldest records; disabled by default for privacy
- Hotkey Alt+4

#### 🧰 Tools
- Three-column layout: feature categories on the left + sub-tools on the right; input is preserved when switching tools
- **Encryption**: SM4 / AES, supporting CBC / ECB / CFB / OFB / CTR / GCM modes, 7 padding schemes, and UTF-8 / Hex / Base64 encoding combinations, plus multi-line batch processing and Tab-separated field processing
- **Text processing**: String MD5, URL encode/decode, Base64, newline conversion ('AA','BB','CC'), line deduplication, string replace, case conversion, text reverse, camelCase/snake_case conversion, text sort, trim leading/trailing spaces, remove blank lines
- **Formatting**: JSON (comment-tolerant, escape/unescape), XML (compress while keeping the declaration, escape/unescape), SQL formatting and minification
- **Other**: Sum lines (supports currency symbols/units), curl command generator (supports HTTP/SOCKS5 proxy), batch extract file names (drag files/folders), password generator, UUID generator, timestamp converter, color picker (SV color wheel + screen picker, outputs HEX/RGB/HSL/HSV/HWB/LAB/LCH/CMYK), **connected Wi-Fi password viewer** (lists all saved Wi-Fi networks, right-click to view the plaintext password and a QR code for connection), **Beijing time sync** (NTP/SNTP from 6 servers + HTTP time APIs from 3 sources, compares with local time and syncs in one click), **QR code generator** (turns any content into a QR code with selectable error correction level, supports saving as PNG)
- Hotkey Alt+5; supports always on top, lock size, and remembering the display position

#### 🖼️ Bing Daily Wallpaper
- Full rounded-image window: automatically shows today's Bing wallpaper + date (e.g. 2026年10月06日) + image description; click "Set Wallpaper" to apply it to the desktop in one click
- **System notification after changing**: large image + date + image description at a glance
- Wallpaper size 1080P / 4K; display mode Stretch / Fit / Fill / Tile / Center / Span; data source Official / biturl; download domain Global (www) / China (cn) / Worldwide (global)
- **Daily auto-change**: automatically fetches and sets today's wallpaper after auto-start on login, skipping if already changed today (change history stored in `data\wallpaper\record.json`)
- Optionally save each wallpaper as `日期_尺寸.jpg` (date_size) to a local folder (the cache folder is cleaned automatically, keeping only the current wallpaper)
- Hotkey Alt+6; supports always on top, lock size, and remembering the display position

### ⚙️ Settings

- **General**: Custom app title, auto-start on login, silent startup, language (built-in Simplified Chinese / English, supports custom language packs), auxiliary feature bar configuration, **network proxy** (none / system / HTTP / SOCKS5 with connectivity test — all networked features such as cloud sync, Bing wallpaper, and URL icons follow it)
- **Appearance**: Dark / Light / Follow system; Mica and other system window backdrops
- **Data**: One-click export / import (zip package, auto backup before import; supports six data types: app config, launcher, to-do, notes, clipboard, Bing wallpaper), open config folder, delete selected data
- **Launcher**: Layout, size, spacing, alignment, icon position, show triggers, launch behavior, and all other details
- All windows (main / to-do / notes / clipboard / tools / Bing wallpaper / settings) follow the theme, backdrop, and custom title consistently

## Download & Use

1. Go to [Releases](https://github.com/daenmax/daen-launcher/releases) and download `DaenLauncher.exe`
2. Put it in any folder you like and double-click to run — **single file, no installation, no runtime required**
3. After first launch, adjust show triggers and hotkeys in the tray / settings as needed

> Data is stored in the `data\` folder next to the exe (if the folder is not writable it falls back to `%LocalAppData%\DaenLauncher\data`). Portable and green — just copy the exe and the data folder to migrate.

## Build from Source

**Requirements**: Windows 10 1809+ / Windows 11, .NET SDK 10.0.401, Visual Studio 2026 (or any build environment with the .NET 10 SDK)

```bat
:: Double-click build.bat in the project root
:: Builds a self-contained single-file exe (with all resources) to build\DaenLauncher.exe
```

Or use the command line:

```bash
dotnet publish DaenLauncher/DaenLauncher.csproj -c Release -r win-x64
```

`clean.bat` cleans bin / obj / build and other build outputs in one click.

## Tech Stack

| Item | Description |
| --- | --- |
| UI framework | WinUI 3 (Windows App SDK 2.5.1) |
| Language / runtime | C# (.NET 10) |
| System tray | H.NotifyIcon.WinUI |
| Packaging | Unpackaged + SelfContained + PublishSingleFile (about 130 MB single file) |
| Data storage | JSON files (atomic writes + .bak backup + cache recovery) |
| Internationalization | Embedded zh-CN / en-US language packs, supports custom language files |
| Single instance | Named mutex + activation event |

## More Tutorials
- [Other tutorials (Chinese)](./其他教程.md)

## Feedback & Community

- GitHub Issues: [github.com/daenmax/daen-launcher/issues](https://github.com/daenmax/daen-launcher/issues)
- QQ group: [1127631953](https://qm.qq.com/cgi-bin/qm/qr?k=1127631953)

## License

This project is open source under the [MIT License](LICENSE).


## Preview
![1](预览/1.png)
![1.5](预览/1.5.png)
![2](预览/2.png)
![3](预览/3.png)
![4](预览/4.png)
![5](预览/5.png)
![6](预览/6.png)
![7](预览/7.png)
![8](预览/8.png)
![9](预览/9.png)
![10](预览/10.png)
![11](预览/11.png)
![12](预览/12.png)
![13](预览/13.png)
![14](预览/14.png)
![15](预览/15.png)
![16](预览/16.png)
![17](预览/17.png)
![18](预览/18.png)
