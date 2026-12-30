// What only Windows can do. The rest of desktop.h is in desktop.cpp.
#include "desktop.h"

#include <QMenu>
#include <QSystemTrayIcon>
#include <QAbstractNativeEventFilter>
#include <QClipboard>
#include <QCoreApplication>
#include <QDateTime>
#include <QDir>
#include <QDirIterator>
#include <QFileInfo>
#include <QFontDatabase>
#include <QJsonArray>
#include <QMap>
#include <QSettings>
#include <QThread>
#include <QTimer>

#include <winsock2.h>
#include <ws2ipdef.h>
#include <windows.h>
// After windows.h.
#include <dwmapi.h>
#include <iphlpapi.h>
#include <netioapi.h>
#include <shellapi.h>
#include <shlobj.h>

const char *const systemName = "Windows";

bool showFiles(const QStringList &paths) {
    QMap<QString, QStringList> folders;
    for (const QString &path : paths)
        folders[QFileInfo(path).absolutePath()] << path;
    bool shown = false;
    for (auto it = folders.cbegin(); it != folders.cend(); ++it) {
        auto *folder = ILCreateFromPathW(QDir::toNativeSeparators(it.key()).toStdWString().c_str());
        if (!folder)
            continue;
        QList<PIDLIST_ABSOLUTE> items;
        QList<PCUITEMID_CHILD> children;
        for (const QString &path : it.value()) {
            if (auto *item = ILCreateFromPathW(QDir::toNativeSeparators(path).toStdWString().c_str())) {
                items << item;
                children << ILFindLastID(item);
            }
        }
        if (!children.isEmpty() && SUCCEEDED(SHOpenFolderAndSelectItems(folder, UINT(children.size()), (PCUITEMID_CHILD_ARRAY)children.data(), 0)))
            shown = true;
        for (auto *item : items)
            ILFree(item);
        ILFree(folder);
    }
    return shown;
}

const char *modifierName(Qt::KeyboardModifier modifier) {
    switch (modifier) {
    case Qt::MetaModifier:
        return "Win";
    case Qt::ControlModifier:
        return "Ctrl";
    case Qt::AltModifier:
        return "Alt";
    default:
        return "Shift";
    }
}

// The numbers of X11 are those of the first PC keyboards, plus 8.
int keyPlace(const QKeyEvent &event) { return int(event.nativeScanCode()) + 8; }

int plainKey(const QKeyEvent &event) {
    const quint32 key = event.nativeVirtualKey();
    const bool isPlain = (key >= 'A' && key <= 'Z') || (key >= '0' && key <= '9');
    return isPlain ? int(key) : event.key();
}

// Clipboard

static bool has(const wchar_t *format) { return IsClipboardFormatAvailable(RegisterClipboardFormatW(format)); }

// Qt exposes the registered PNG format as a decoded image, alongside DIB and DIBV5.
static const struct {
    const wchar_t *format;
    const char *mime;
} imageFormats[] = {{L"PNG", "image/png"}, {L"JPEG", "image/jpeg"}, {L"GIF", "image/gif"}, {L"WebP", "image/webp"}};

QStringList nativeImageTypes() {
    QStringList types;
    for (const auto &[format, mime] : imageFormats)
        if (has(format))
            types << QString::fromLatin1(mime);
    return types;
}

QByteArray nativeImage(const QString &mime, qsizetype limit) {
    QByteArray bytes;
    for (const auto &[format, name] : imageFormats) {
        if (mime != QLatin1String(name) || !has(format) || !OpenClipboard(nullptr))
            continue;
        if (const HANDLE data = GetClipboardData(RegisterClipboardFormatW(format))) {
            if (const auto *raw = static_cast<const char *>(GlobalLock(data))) {
                bytes = QByteArray(raw, qsizetype(qMin(GlobalSize(data), SIZE_T(limit))));
                GlobalUnlock(data);
            }
        }
        CloseClipboard();
        break;
    }
    return bytes;
}

bool isSecretCopy() {
    if (has(L"ExcludeClipboardContentFromMonitorProcessing") || has(L"Clipboard Viewer Ignore"))
        return true;
    // This one says yes or no.
    const wchar_t *history = L"CanIncludeInClipboardHistory";
    if (!has(history) || !OpenClipboard(nullptr))
        return false;
    bool isAllowed = true;
    if (const HANDLE data = GetClipboardData(RegisterClipboardFormatW(history))) {
        if (const auto *value = static_cast<const DWORD *>(GlobalLock(data))) {
            isAllowed = GlobalSize(data) < sizeof(DWORD) || *value != 0;
            GlobalUnlock(data);
        }
    }
    CloseClipboard();
    return !isAllowed;
}

/// What an extension of a browser made from Chromium can be called. Everything after its id is cut off.
static QString extensionIn(const QByteArray &address) {
    constexpr QByteArrayView start("chrome-extension://");
    return address.startsWith(start) ? QString::fromLatin1(address.first(qMin(address.size(), start.size() + 32))) : QString();
}

std::optional<QString> copyingExtension() {
    const wchar_t *page = L"Chromium internal source URL";
    if (!has(page))
        return QString();
    QByteArray address;
    if (OpenClipboard(nullptr)) {
        if (const HANDLE data = GetClipboardData(RegisterClipboardFormatW(page)))
            if (const auto *text = static_cast<const char *>(GlobalLock(data))) {
                address = QByteArray(text, qsizetype(qstrnlen(text, GlobalSize(data))));
                GlobalUnlock(data);
            }
        CloseClipboard();
    }
    return address.isEmpty() ? std::nullopt : std::optional(extensionIn(address));
}

void markSecret(QMimeData *data) {
    data->setData(QStringLiteral("application/x-qt-windows-mime;value=\"ExcludeClipboardContentFromMonitorProcessing\""),
                  QByteArray(1, '\0'));
}

void prepareSystem(std::function<void()>) {
    // The first letter that our fonts don't have, such as an Arabic one, makes Qt read every font of the system. That
    // can take seconds, and nothing else goes on. So read them now, one by one, while nobody waits for it.
    QThread *reader = QThread::create([] {
        for (const QString &family : QFontDatabase::families()) {
            if (QThread::currentThread()->isInterruptionRequested())
                return;
            QFontDatabase::styles(family);
            QThread::msleep(1); // the interface may need them too
        }
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack: fonts read at %lld", QDateTime::currentMSecsSinceEpoch());
    });
    reader->setParent(qApp);
    QObject::connect(qApp, &QCoreApplication::aboutToQuit, reader, [reader] {
        reader->requestInterruption();
        reader->wait();
    });
    reader->start(QThread::LowPriority);
}

void attachMenu(QSystemTrayIcon *tray, QMenu *menu, std::function<void()> clicked) {
    tray->setContextMenu(menu);
    QObject::connect(tray, &QSystemTrayIcon::activated, tray,
                     [clicked = std::move(clicked)](QSystemTrayIcon::ActivationReason reason) {
                         if (reason == QSystemTrayIcon::Trigger)
                             clicked();
                     });
}

void watchClipboard(std::function<void()> changed) {
    static QMetaObject::Connection watching;
    QObject::disconnect(std::exchange(watching, {}));
    if (changed)
        watching = QObject::connect(QGuiApplication::clipboard(), &QClipboard::dataChanged, qApp, std::move(changed));
}

// Programs and windows

static QString programId(const QString &file) { return QFileInfo(file).fileName().toLower(); }

QList<Program> installedPrograms() {
    QList<Program> programs;
    const QString self = programId(QCoreApplication::applicationFilePath());
    for (int location : {CSIDL_PROGRAMS, CSIDL_COMMON_PROGRAMS}) {
        wchar_t folder[MAX_PATH];
        if (FAILED(SHGetFolderPathW(nullptr, location, nullptr, SHGFP_TYPE_CURRENT, folder)))
            continue;
        QDirIterator links(QString::fromWCharArray(folder), {QStringLiteral("*.lnk")}, QDir::Files, QDirIterator::Subdirectories);
        while (links.hasNext()) {
            const QFileInfo link(links.next());
            const QString file = link.symLinkTarget();
            if (file.startsWith(u"//") || !file.endsWith(u".exe", Qt::CaseInsensitive) || !QFileInfo(file).isFile())
                continue;
            const QString id = programId(file);
            if (id != self)
                programs << Program{id, link.completeBaseName(), file};
        }
    }
    return programs;
}

static Program programOf(HWND window) {
    DWORD id = 0;
    GetWindowThreadProcessId(window, &id);
    if (!id || id == GetCurrentProcessId())
        return {};
    const HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, id);
    if (!process)
        return {};
    wchar_t path[1024];
    DWORD size = 1024;
    const bool isKnown = QueryFullProcessImageNameW(process, 0, path, &size);
    CloseHandle(process);
    if (!isKnown)
        return {};
    const QString file = QString::fromWCharArray(path, int(size)).replace(u'\\', u'/');
    Program program{programId(file), QFileInfo(file).completeBaseName(), file};
    // The name that its makers gave it, in the first language that it has.
    DWORD unused = 0;
    QByteArray info(int(GetFileVersionInfoSizeW(path, &unused)), '\0');
    if (info.isEmpty() || !GetFileVersionInfoW(path, 0, DWORD(info.size()), info.data()))
        return program;
    void *value = nullptr;
    UINT length = 0;
    if (!VerQueryValueW(info.data(), L"\\VarFileInfo\\Translation", &value, &length) || length < 4)
        return program;
    const auto *language = static_cast<const WORD *>(value);
    const QString key = QStringLiteral("\\StringFileInfo\\%1%2\\FileDescription")
                            .arg(language[0], 4, 16, QLatin1Char('0'))
                            .arg(language[1], 4, 16, QLatin1Char('0'));
    if (VerQueryValueW(info.data(), reinterpret_cast<const wchar_t *>(key.utf16()), &value, &length) && length > 1)
        if (const QString name = QString::fromWCharArray(static_cast<const wchar_t *>(value)).trimmed(); !name.isEmpty())
            program.name = name;
    return program;
}

Program frontProgram() {
    // The one that filled the clipboard, if it says so.
    if (const HWND owner = GetClipboardOwner())
        if (const Program program = programOf(owner); !program.id.isEmpty())
            return program;
    return programOf(GetForegroundWindow());
}

QList<Program> openPrograms() {
    QList<Program> programs;
    EnumWindows([](HWND window, LPARAM to) -> BOOL {
        const bool isTool = GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TOOLWINDOW;
        if (!IsWindowVisible(window) || isTool || !GetWindowTextLengthW(window))
            return TRUE;
        auto *all = reinterpret_cast<QList<Program> *>(to);
        const Program program = programOf(window);
        const auto isSame = [&](const Program &other) { return other.id == program.id; };
        if (!program.id.isEmpty() && std::none_of(all->begin(), all->end(), isSame))
            *all << program;
        return TRUE;
    }, reinterpret_cast<LPARAM>(&programs));
    return programs;
}

static HWND s_window;

void rememberWindow() {
    const HWND window = GetForegroundWindow();
    DWORD id = 0;
    GetWindowThreadProcessId(window, &id);
    s_window = id == GetCurrentProcessId() ? nullptr : window;
}

/// Windows only lets the program in front decide about that, so act as a part of it for a moment.
static void toFront(HWND window) {
    const HWND front = GetForegroundWindow();
    if (front == window)
        return;
    const DWORD own = GetCurrentThreadId(), other = front ? GetWindowThreadProcessId(front, nullptr) : 0;
    const bool isAttached = other && other != own && AttachThreadInput(own, other, TRUE);
    SetForegroundWindow(window);
    if (isAttached)
        AttachThreadInput(own, other, FALSE);
}

void restoreWindow() {
    if (s_window && IsWindow(s_window))
        toFront(s_window);
}

Window rememberedWindow() {
    if (!s_window)
        return Window::Unknown;
    if (!IsWindow(s_window))
        return Window::Closed;
    return GetForegroundWindow() == s_window ? Window::Focused : Window::Unfocused;
}

void comeToFront(QWindow *window) {
    toFront(reinterpret_cast<HWND>(window->winId()));
    window->requestActivate();
}

void adjustWindow(QWindow *window, bool isOverlay) {
    if (!isOverlay)
        return;
    const auto handle = reinterpret_cast<HWND>(window->winId());
    const DWORD noRounding = 1; // DWMWCP_DONOTROUND
    DwmSetWindowAttribute(handle, 33 /* DWMWA_WINDOW_CORNER_PREFERENCE */, &noRounding, sizeof noRounding);
    const BOOL noAnimation = TRUE;
    DwmSetWindowAttribute(handle, DWMWA_TRANSITIONS_FORCEDISABLED, &noAnimation, sizeof noAnimation);
}

bool isCovered() {
    QUERY_USER_NOTIFICATION_STATE state;
    return SUCCEEDED(SHQueryUserNotificationState(&state)) &&
           (state == QUNS_BUSY || state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE);
}

bool isCalm() {
    BOOL moves = TRUE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &moves, 0);
    return !moves;
}

static QSettings started() {
    return QSettings(QStringLiteral("HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                     QSettings::NativeFormat);
}
static QString command() {
    return u'"' + QCoreApplication::applicationFilePath().replace(u'/', u'\\') + u'"';
}

bool opensAtLogin() { return started().value(QStringLiteral("Vstack")) == command(); }
bool openAtLogin(bool open) {
    QSettings programs = started();
    if (open)
        programs.setValue(QStringLiteral("Vstack"), command());
    else
        programs.remove(QStringLiteral("Vstack"));
    programs.sync();
    return programs.status() == QSettings::NoError;
}

// Network

void startTraffic() {}
void stopTraffic() {}
QJsonObject readTraffic() {
    MIB_IF_TABLE2 *table = nullptr;
    if (GetIfTable2(&table) != NO_ERROR)
        return {};
    quint64 down = 0, up = 0;
    QJsonArray networks;
    for (ULONG i = 0; i < table->NumEntries; ++i) {
        const MIB_IF_ROW2 &row = table->Table[i];
        // Every filter on a network has a row with the same numbers.
        if (!row.InterfaceAndOperStatusFlags.HardwareInterface || row.InterfaceAndOperStatusFlags.FilterInterface)
            continue;
        down += row.InOctets;
        up += row.OutOctets;
        if (row.InOctets + row.OutOctets)
            networks << QJsonArray{QString::fromWCharArray(row.Alias), qint64(row.InOctets), qint64(row.OutOctets)};
    }
    FreeMibTable(table);
    // Which app that was only an administrator may know.
    return {{QStringLiteral("down"), qint64(down)}, {QStringLiteral("up"), qint64(up)}, {QStringLiteral("networks"), networks}};
}

// Keys

static void press(std::initializer_list<std::pair<WORD, bool>> keys) {
    QList<INPUT> inputs;
    for (const auto &[key, isDown] : keys) {
        INPUT input{};
        input.type = INPUT_KEYBOARD;
        input.ki.wVk = key;
        input.ki.wScan = WORD(MapVirtualKeyW(key, MAPVK_VK_TO_VSC));
        input.ki.dwFlags = isDown ? 0 : KEYEVENTF_KEYUP;
        inputs << input;
    }
    SendInput(UINT(inputs.size()), inputs.data(), sizeof(INPUT));
}

bool mayPaste() { return true; }
// By the virtual key, which is V in every layout that has Latin letters or belongs to one that does.
void pressPaste() { press({{VK_CONTROL, true}, {'V', true}, {'V', false}, {VK_CONTROL, false}}); }

static std::function<void()> s_pressed, s_shelf;
static constexpr int ShelfKey = 0x5348; // the popup's shortcut counts up from 1
static UINT s_modifiers, s_key;
static bool s_isRegistered, s_isPaused, s_isDown;
/// Of the keys that are registered.
static int s_number = 1;
static HHOOK s_hook;

/// The virtual key for one of Qt's, or 0.
static UINT virtualKey(int key) {
    if ((key >= 'A' && key <= 'Z') || (key >= '0' && key <= '9') || key == ' ')
        return UINT(key);
    if (key >= Qt::Key_F1 && key <= Qt::Key_F24)
        return UINT(VK_F1 + key - Qt::Key_F1);
    static const QHash<int, UINT> others{
        {Qt::Key_Insert, VK_INSERT}, {Qt::Key_Delete, VK_DELETE}, {Qt::Key_Home, VK_HOME},   {Qt::Key_End, VK_END},
        {Qt::Key_PageUp, VK_PRIOR},  {Qt::Key_PageDown, VK_NEXT}, {Qt::Key_Left, VK_LEFT},   {Qt::Key_Right, VK_RIGHT},
        {Qt::Key_Up, VK_UP},         {Qt::Key_Down, VK_DOWN},     {Qt::Key_Pause, VK_PAUSE}, {Qt::Key_Print, VK_SNAPSHOT}};
    if (const UINT known = others.value(key))
        return known;
    const SHORT typed = key < 0x10000 ? VkKeyScanW(wchar_t(key)) : SHORT(-1);
    return typed == -1 ? 0 : UINT(typed & 0xff);
}

class HotKeys : public QAbstractNativeEventFilter {
    bool nativeEventFilter(const QByteArray &, void *message, qintptr *) override {
        const auto *about = static_cast<MSG *>(message);
        if (about->message != WM_HOTKEY)
            return false;
        const auto &pressed = about->wParam == ShelfKey ? s_shelf : s_pressed;
        if (pressed && !s_isPaused)
            pressed();
        return true;
    }
};

static void listenForHotKeys() {
    static auto *filter = [] {
        auto *filter = new HotKeys;
        qApp->installNativeEventFilter(filter);
        return filter;
    }();
    Q_UNUSED(filter);
}

/// The modifiers and the key, as Windows has them.
static std::pair<UINT, UINT> native(int keys) {
    const auto combination = QKeyCombination::fromCombined(keys);
    const auto held = combination.keyboardModifiers();
    const UINT modifiers = (held & Qt::ControlModifier ? MOD_CONTROL : 0) | (held & Qt::AltModifier ? MOD_ALT : 0) |
                           (held & Qt::ShiftModifier ? MOD_SHIFT : 0) | (held & Qt::MetaModifier ? MOD_WIN : 0);
    return {modifiers, virtualKey(combination.key())};
}

void watchShelfKey(int keys, std::function<void()> pressed) {
    listenForHotKeys();
    UnregisterHotKey(nullptr, ShelfKey);
    s_shelf = std::move(pressed);
    const auto [modifiers, key] = native(keys);
    if (keys && key && !RegisterHotKey(nullptr, ShelfKey, modifiers | MOD_NOREPEAT, key))
        qWarning("vstack: the shelf's shortcut is taken by another program");
}


static UINT heldModifiers() {
    const auto isDown = [](int key) { return GetAsyncKeyState(key) < 0; };
    return (isDown(VK_CONTROL) ? MOD_CONTROL : 0) | (isDown(VK_MENU) ? MOD_ALT : 0) | (isDown(VK_SHIFT) ? MOD_SHIFT : 0) |
           (isDown(VK_LWIN) || isDown(VK_RWIN) ? MOD_WIN : 0);
}

/// Sees every key before Windows does. Only used for keys that belong to something else, such as Win+V.
static LRESULT CALLBACK look(int code, WPARAM what, LPARAM about) {
    const auto &key = *reinterpret_cast<const KBDLLHOOKSTRUCT *>(about);
    if (code != HC_ACTION || key.vkCode != s_key || (key.flags & LLKHF_INJECTED && !qEnvironmentVariableIsSet("VSTACK_DEBUG")))
        return CallNextHookEx(nullptr, code, what, about);
    const bool isPress = what == WM_KEYDOWN || what == WM_SYSKEYDOWN;
    if (isPress && !s_isPaused && heldModifiers() == s_modifiers) {
        if (!s_isDown) {
            s_isDown = true;
            // Or letting go of the Windows key would open the start menu. No keyboard has this key.
            press({{0xE8, true}, {0xE8, false}});
            QTimer::singleShot(0, qApp, [] { s_pressed(); });
        }
        return 1;
    }
    if (!isPress && std::exchange(s_isDown, false))
        return 1;
    return CallNextHookEx(nullptr, code, what, about);
}

void releaseShortcut() {
    if (std::exchange(s_isRegistered, false))
        UnregisterHotKey(nullptr, s_number);
    if (s_hook)
        UnhookWindowsHookEx(std::exchange(s_hook, nullptr));
    s_isDown = false;
}

Shortcut setShortcut(int keys, bool force, std::function<void()> pressed) {
    listenForHotKeys();
    const auto [modifiers, key] = native(keys);
    if (!key)
        return Shortcut::Failed;
    // The old one stays until the new one works.
    const bool isFree = RegisterHotKey(nullptr, s_number + 1, modifiers | MOD_NOREPEAT, key);
    if (!isFree && !force)
        return GetLastError() == ERROR_HOTKEY_ALREADY_REGISTERED ? Shortcut::Taken : Shortcut::Failed;
    releaseShortcut();
    s_isRegistered = isFree;
    s_number += 1;
    s_key = key;
    s_modifiers = modifiers;
    s_pressed = std::move(pressed);
    if (!isFree)
        s_hook = SetWindowsHookExW(WH_KEYBOARD_LL, look, GetModuleHandleW(nullptr), 0);
    return isFree || s_hook ? Shortcut::Set : Shortcut::Failed;
}

void pauseShortcut(bool pause) { s_isPaused = pause; }
