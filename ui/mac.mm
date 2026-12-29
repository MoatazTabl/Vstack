// What only macOS can do. The rest of desktop.h is in desktop.cpp.
#include "desktop.h"

#include <QMenu>
#include <QSystemTrayIcon>
#include <QCoreApplication>
#include <QHash>
#include <QJsonArray>
#include <QTimer>
#include <QUtiMimeConverter>

#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <QuartzCore/QuartzCore.h>
#import <ServiceManagement/ServiceManagement.h>
#include <dlfcn.h>
#include <libproc.h>
#include <net/if.h>
#include <net/if_dl.h>
#include <net/route.h>
#include <sys/sysctl.h>

const char *const systemName = "macOS";

bool showFiles(const QStringList &paths) {
    NSMutableArray<NSURL *> *urls = [NSMutableArray array];
    for (const QString &path : paths)
        [urls addObject:[NSURL fileURLWithPath:path.toNSString()]];
    [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:urls];
    return true;
}

// Qt calls the command key Control, and the control key Meta.
const char *modifierName(Qt::KeyboardModifier modifier) {
    switch (modifier) {
    case Qt::MetaModifier:
        return "⌃";
    case Qt::ControlModifier:
        return "⌘";
    case Qt::AltModifier:
        return "⌥";
    default:
        return "⇧";
    }
}

/// What each key gives in the US layout.
static const QHash<int, int> &usKeys() {
    static const QHash<int, int> keys{
        {kVK_ANSI_A, 'A'},          {kVK_ANSI_B, 'B'},           {kVK_ANSI_C, 'C'},         {kVK_ANSI_D, 'D'},
        {kVK_ANSI_E, 'E'},          {kVK_ANSI_F, 'F'},           {kVK_ANSI_G, 'G'},         {kVK_ANSI_H, 'H'},
        {kVK_ANSI_I, 'I'},          {kVK_ANSI_J, 'J'},           {kVK_ANSI_K, 'K'},         {kVK_ANSI_L, 'L'},
        {kVK_ANSI_M, 'M'},          {kVK_ANSI_N, 'N'},           {kVK_ANSI_O, 'O'},         {kVK_ANSI_P, 'P'},
        {kVK_ANSI_Q, 'Q'},          {kVK_ANSI_R, 'R'},           {kVK_ANSI_S, 'S'},         {kVK_ANSI_T, 'T'},
        {kVK_ANSI_U, 'U'},          {kVK_ANSI_V, 'V'},           {kVK_ANSI_W, 'W'},         {kVK_ANSI_X, 'X'},
        {kVK_ANSI_Y, 'Y'},          {kVK_ANSI_Z, 'Z'},           {kVK_ANSI_0, '0'},         {kVK_ANSI_1, '1'},
        {kVK_ANSI_2, '2'},          {kVK_ANSI_3, '3'},           {kVK_ANSI_4, '4'},         {kVK_ANSI_5, '5'},
        {kVK_ANSI_6, '6'},          {kVK_ANSI_7, '7'},           {kVK_ANSI_8, '8'},         {kVK_ANSI_9, '9'},
        {kVK_ANSI_Comma, ','},      {kVK_ANSI_Period, '.'},      {kVK_ANSI_Slash, '/'},     {kVK_ANSI_Semicolon, ';'},
        {kVK_ANSI_Quote, '\''},     {kVK_ANSI_LeftBracket, '['}, {kVK_ANSI_Backslash, '\\'}, {kVK_ANSI_RightBracket, ']'},
        {kVK_ANSI_Minus, '-'},      {kVK_ANSI_Equal, '='},       {kVK_ANSI_Grave, '`'},     {kVK_Space, ' '},
        {kVK_F1, Qt::Key_F1},       {kVK_F2, Qt::Key_F2},        {kVK_F3, Qt::Key_F3},      {kVK_F4, Qt::Key_F4},
        {kVK_F5, Qt::Key_F5},       {kVK_F6, Qt::Key_F6},        {kVK_F7, Qt::Key_F7},      {kVK_F8, Qt::Key_F8},
        {kVK_F9, Qt::Key_F9},       {kVK_F10, Qt::Key_F10},      {kVK_F11, Qt::Key_F11},    {kVK_F12, Qt::Key_F12},
        {kVK_LeftArrow, Qt::Key_Left}, {kVK_RightArrow, Qt::Key_Right}, {kVK_UpArrow, Qt::Key_Up}, {kVK_DownArrow, Qt::Key_Down}};
    return keys;
}

int plainKey(const QKeyEvent &event) { return usKeys().value(int(event.nativeVirtualKey()), event.key()); }

int keyPlace(const QKeyEvent &event) {
    // Only those that Popup.qml asks for. The others just have to differ.
    static const QHash<int, int> places{{kVK_ANSI_E, 26}, {kVK_ANSI_O, 32}, {kVK_ANSI_P, 33},    {kVK_ANSI_Q, 24},
                                        {kVK_ANSI_S, 39}, {kVK_ANSI_Z, 52}, {kVK_ANSI_Comma, 59}};
    const int key = int(event.nativeVirtualKey());
    return places.value(key, 1000 + key);
}

// Clipboard

// Keep the native formats on both sides of the pasteboard, alongside Qt's TIFF bitmap.
class ImageFormats : public QUtiMimeConverter {
    const QHash<QString, QString> types{
        {QStringLiteral("image/png"), QStringLiteral("public.png")},
        {QStringLiteral("image/jpeg"), QStringLiteral("public.jpeg")},
        {QStringLiteral("image/gif"), QStringLiteral("com.compuserve.gif")},
        {QStringLiteral("image/webp"), QStringLiteral("org.webmproject.webp")},
        {QStringLiteral("image/svg+xml"), QStringLiteral("public.svg-image")},
        {QStringLiteral("image/bmp"), QStringLiteral("com.microsoft.bmp")}};

    QString utiForMime(const QString &mime) const override { return types.value(mime); }
    QString mimeForUti(const QString &uti) const override { return types.key(uti); }
    QVariant convertToMime(const QString &, const QList<QByteArray> &data, const QString &) const override {
        return data.value(0);
    }
    QList<QByteArray> convertFromMime(const QString &, const QVariant &data, const QString &) const override {
        return {data.toByteArray()};
    }
};

bool isSecretCopy() {
    // See nspasteboard.org.
    NSArray<NSPasteboardType> *types = NSPasteboard.generalPasteboard.types;
    for (NSString *mark in @[ @"org.nspasteboard.ConcealedType", @"org.nspasteboard.TransientType",
                              @"org.nspasteboard.AutoGeneratedType", @"com.agilebits.onepassword" ])
        if ([types containsObject:mark])
            return true;
    return false;
}

std::optional<QString> copyingExtension() {
    NSPasteboard *pasteboard = NSPasteboard.generalPasteboard;
    if (![pasteboard.types containsObject:@"org.chromium.source-url"])
        return QString();
    const QString address = QString::fromNSString([pasteboard stringForType:@"org.chromium.source-url"] ?: @"");
    if (address.isEmpty())
        return std::nullopt;
    const QLatin1String start("chrome-extension://");
    // Everything after its id is cut off.
    return address.startsWith(start) ? address.first(qMin(address.size(), start.size() + 32)) : QString();
}

void markSecret(QMimeData *) {
    // Qt can't write this name, so add it once the rest is there.
    QTimer::singleShot(0, qApp, [] {
        NSPasteboard *pasteboard = NSPasteboard.generalPasteboard;
        [pasteboard addTypes:@[ @"org.nspasteboard.ConcealedType" ] owner:nil];
        [pasteboard setString:@"" forType:@"org.nspasteboard.ConcealedType"];
    });
}

// No icon in the Dock, and no menu bar.
void prepareSystem(std::function<void()> opened) {
    static ImageFormats images;
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    static std::function<void()> s_opened;
    s_opened = std::move(opened);
    // AppKit sets its own handler while it starts, so ours has to come after that.
    [NSNotificationCenter.defaultCenter
        addObserverForName:NSApplicationDidFinishLaunchingNotification
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification *) {
                    AEInstallEventHandler(kCoreEventClass, kAEReopenApplication,
                                          NewAEEventHandlerUPP([](const AppleEvent *, AppleEvent *, SRefCon) -> OSErr {
                                              s_opened();
                                              return noErr;
                                          }), nullptr, false);
                    // Opened by the user, not at login and not from a terminal.
                    NSAppleEventDescriptor *event = NSAppleEventManager.sharedAppleEventManager.currentAppleEvent;
                    const bool isOpened = event.eventID == kAEOpenApplication && getppid() == 1;
                    const OSType how = [event paramDescriptorForKeyword:keyAEPropData].enumCodeValue;
                    if (isOpened && how != keyAELaunchedAsLogInItem && how != keyAELaunchedAsServiceItem)
                        s_opened();
                }];
}

// Qt would open the menu with every click.
void attachMenu(QSystemTrayIcon *tray, QMenu *menu, std::function<void()> clicked) {
    NSMenu *native = menu->toNSMenu();
    const auto activated = [tray, native, clicked = std::move(clicked)](QSystemTrayIcon::ActivationReason reason) {
        const bool withControl = NSApp.currentEvent.modifierFlags & NSEventModifierFlagControl;
        if (reason == QSystemTrayIcon::Trigger && !withControl)
            return clicked();
        if (reason != QSystemTrayIcon::Trigger && reason != QSystemTrayIcon::Context)
            return;
        const QRect icon = tray->geometry();
        const CGFloat height = NSScreen.screens.firstObject.frame.size.height; // Cocoa counts from below
        [native popUpMenuPositioningItem:nil atLocation:NSMakePoint(icon.left(), height - icon.bottom() - 6) inView:nil];
    };
    QObject::connect(tray, &QSystemTrayIcon::activated, menu, activated);
}

void watchClipboard(std::function<void()> changed) {
    static QTimer *timer;
    delete std::exchange(timer, nullptr);
    if (!changed)
        return;
    // macOS tells nobody about a copy, it only counts them.
    timer = new QTimer(qApp);
    timer->setInterval(250);
    QObject::connect(timer, &QTimer::timeout, qApp,
                     [changed = std::move(changed), count = NSPasteboard.generalPasteboard.changeCount]() mutable {
                         const NSInteger now = NSPasteboard.generalPasteboard.changeCount;
                         if (std::exchange(count, now) != now)
                             changed();
                     });
    timer->start();
}

// Programs and windows

static Program describe(NSRunningApplication *app) {
    if (!app || app.processIdentifier == NSProcessInfo.processInfo.processIdentifier)
        return {};
    const QString file = QString::fromNSString(app.bundleURL.path ?: @"");
    const QString id = QString::fromNSString(app.bundleIdentifier ?: @"");
    return {id.isEmpty() ? file : id, QString::fromNSString(app.localizedName ?: @""), file};
}

Program frontProgram() { return describe(NSWorkspace.sharedWorkspace.frontmostApplication); }

QList<Program> installedPrograms() {
    QList<Program> programs;
    @autoreleasepool {
        NSFileManager *files = NSFileManager.defaultManager;
        for (NSString *folder in @[ [NSHomeDirectory() stringByAppendingPathComponent:@"Applications"],
                                    @"/Applications", @"/System/Applications" ]) {
            NSURL *root = [NSURL fileURLWithPath:folder isDirectory:YES];
            NSDirectoryEnumerator *entries = [files enumeratorAtURL:root includingPropertiesForKeys:nil
                options:NSDirectoryEnumerationSkipsHiddenFiles | NSDirectoryEnumerationSkipsPackageDescendants
                errorHandler:nil];
            for (NSURL *url in entries) {
                if (![url.pathExtension.lowercaseString isEqualToString:@"app"])
                    continue;
                NSBundle *bundle = [NSBundle bundleWithURL:url];
                if (!bundle.executableURL || [url isEqual:NSBundle.mainBundle.bundleURL])
                    continue;
                NSString *name = [bundle objectForInfoDictionaryKey:@"CFBundleDisplayName"]
                    ?: [bundle objectForInfoDictionaryKey:@"CFBundleName"] ?: url.lastPathComponent.stringByDeletingPathExtension;
                const QString file = QString::fromNSString(url.path);
                const QString id = QString::fromNSString(bundle.bundleIdentifier ?: @"");
                programs << Program{id.isEmpty() ? file : id, QString::fromNSString(name), file};
            }
        }
    }
    return programs;
}

QList<Program> openPrograms() {
    QList<Program> programs;
    // Threads that aren't from macOS have none of their own.
    @autoreleasepool {
        for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications)
            if (app.activationPolicy == NSApplicationActivationPolicyRegular)
                if (const Program program = describe(app); !program.id.isEmpty())
                    programs << program;
    }
    return programs;
}

static NSRunningApplication *s_app;

void rememberWindow() {
    NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
    s_app = app.processIdentifier == NSProcessInfo.processInfo.processIdentifier ? nil : app;
}

void restoreWindow() { [s_app activateWithOptions:0]; }

Window rememberedWindow() {
    if (!s_app)
        return Window::Unknown;
    if (s_app.terminated)
        return Window::Closed;
    return s_app.active ? Window::Focused : Window::Unfocused;
}

void comeToFront(QWindow *window) {
    [NSApp activateIgnoringOtherApps:YES];
    window->requestActivate();
}

void blurBehind(QWindow *window, const QList<Panel> &panels) {
    NSView *content = (__bridge NSView *)reinterpret_cast<void *>(window->winId());
    NSView *parent = content.superview;
    // Only blur the panels. The rest of the popup covers the screen and must stay transparent.
    for (NSView *view in parent.subviews)
        if ([view.identifier isEqualToString:@"Vstack.blur"])
            [view removeFromSuperview];
    for (const Panel &panel : panels) {
        const QRect &area = panel.area;
        const CGFloat y = content.isFlipped ? area.y() : content.bounds.size.height - area.y() - area.height();
        const NSRect frame = NSMakeRect(area.x(), y, area.width(), area.height());
        NSVisualEffectView *effect = [[NSVisualEffectView alloc] initWithFrame:[content convertRect:frame toView:parent]];
        effect.identifier = @"Vstack.blur";
        effect.blendingMode = NSVisualEffectBlendingModeBehindWindow;
        effect.material = NSVisualEffectMaterialPopover;
        effect.state = NSVisualEffectStateActive;
        effect.wantsLayer = YES;
        effect.layer.cornerRadius = panel.radius;
        effect.layer.masksToBounds = YES;
        [parent addSubview:effect positioned:NSWindowBelow relativeTo:content];
    }
}

void adjustWindow(QWindow *window, bool isOverlay) {
    NSWindow *handle = ((__bridge NSView *)reinterpret_cast<void *>(window->winId())).window;
    handle.hidesOnDeactivate = NO;
    handle.animationBehavior = NSWindowAnimationBehaviorNone;
    if (!isOverlay)
        return;
    handle.hasShadow = NO;
    handle.level = NSPopUpMenuWindowLevel; // also above the menu bar and the Dock
    handle.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorStationary;
}

bool isCovered() {
    // Those of the program in front, also if that isn't us.
    return NSApp.currentSystemPresentationOptions & NSApplicationPresentationFullScreen;
}

bool isCalm() { return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion; }

bool opensAtLogin() { return SMAppService.mainAppService.status == SMAppServiceStatusEnabled; }
bool openAtLogin(bool open) {
    SMAppService *app = SMAppService.mainAppService;
    return open ? [app registerAndReturnError:nil] : [app unregisterAndReturnError:nil];
}

// Network. What `nettop` uses: the program itself needs a whole core to do the same.

using Statistics = void *;
static struct {
    Statistics (*create)(CFAllocatorRef, dispatch_queue_t, void (^)(Statistics source, void *));
    void (*addTcp)(Statistics), (*addUdp)(Statistics), (*destroy)(Statistics);
    void (*onDescription)(Statistics, void (^)(CFDictionaryRef)), (*onCounts)(Statistics, void (^)(CFDictionaryRef));
    void (*onRemoved)(Statistics, void (^)(void));
    void (*describeAll)(Statistics, void (^)(void)), (*countAll)(Statistics, void (^)(void));
} s_statistics;

/// One connection, or what a process receives without one.
struct Source {
    pid_t process = 0;
    QString name;
    bool isLocal = false;
    quint64 down = 0, up = 0;
};
struct AppTraffic {
    QString name, file;
    quint64 down = 0, up = 0;
};
/// All of these only on the queue.
static dispatch_queue_t s_queue;
static Statistics s_manager;
static QHash<Statistics, Source> s_sources;
/// What connections had that are closed by now.
static QHash<QString, AppTraffic> s_closed;
static QHash<pid_t, AppTraffic> s_processes;

static bool loadStatistics() {
    static const bool isLoaded = [] {
        void *library = dlopen("/System/Library/PrivateFrameworks/NetworkStatistics.framework/NetworkStatistics", RTLD_LAZY);
        if (!library)
            return false;
        auto &all = s_statistics;
        bool isComplete = true;
        const auto find = [&](auto &function, const char *name) {
            function = reinterpret_cast<std::decay_t<decltype(function)>>(dlsym(library, name));
            isComplete &= function != nullptr;
        };
        find(all.create, "NStatManagerCreate");
        find(all.destroy, "NStatManagerDestroy");
        find(all.addTcp, "NStatManagerAddAllTCP");
        find(all.addUdp, "NStatManagerAddAllUDP");
        find(all.onDescription, "NStatSourceSetDescriptionBlock");
        find(all.onCounts, "NStatSourceSetCountsBlock");
        find(all.onRemoved, "NStatSourceSetRemovedBlock");
        find(all.describeAll, "NStatManagerQueryAllSourcesDescriptions");
        find(all.countAll, "NStatManagerQueryAllSources");
        return isComplete;
    }();
    return isLoaded;
}

/// The app that a process belongs to, also if it is a helper inside of that.
static AppTraffic &appOf(const Source &source) {
    const auto known = s_processes.find(source.process);
    if (known != s_processes.end())
        return *known;
    AppTraffic app{source.name, {}};
    char path[PROC_PIDPATHINFO_MAXSIZE];
    if (proc_pidpath(source.process, path, sizeof path) > 0) {
        app.file = QString::fromUtf8(path);
        if (const qsizetype end = app.file.indexOf(QLatin1String(".app/")); end > 0) {
            app.file.truncate(end + 4);
            app.name = app.file.sliced(app.file.lastIndexOf(u'/') + 1).chopped(4);
        } else {
            app.name = app.file.sliced(app.file.lastIndexOf(u'/') + 1);
        }
    }
    return *s_processes.insert(source.process, app);
}

static void addTo(QHash<QString, AppTraffic> &apps, const Source &source) {
    if (source.isLocal || !source.process)
        return;
    const AppTraffic &app = appOf(source);
    AppTraffic &sum = apps[app.file.isEmpty() ? app.name : app.file];
    sum.name = app.name;
    sum.file = app.file;
    sum.down += source.down;
    sum.up += source.up;
}

void startTraffic() {
    if (!loadStatistics())
        return;
    if (!s_queue)
        s_queue = dispatch_queue_create("vstack.traffic", DISPATCH_QUEUE_SERIAL);
    dispatch_sync(s_queue, ^{
        const auto &all = s_statistics;
        s_manager = all.create(kCFAllocatorDefault, s_queue, ^(Statistics source, void *) {
            s_sources.insert(source, {});
            s_statistics.onDescription(source, ^(CFDictionaryRef about) {
                NSDictionary *values = (__bridge NSDictionary *)about;
                Source &known = s_sources[source];
                known.process = [values[@"processID"] intValue];
                known.name = QString::fromNSString(values[@"processName"] ?: @"");
                known.isLocal = [values[@"ifLoopback"] boolValue];
            });
            s_statistics.onCounts(source, ^(CFDictionaryRef counts) {
                NSDictionary *values = (__bridge NSDictionary *)counts;
                Source &known = s_sources[source];
                known.down = [values[@"rxBytes"] unsignedLongLongValue];
                known.up = [values[@"txBytes"] unsignedLongLongValue];
            });
            s_statistics.onRemoved(source, ^{ addTo(s_closed, s_sources.take(source)); });
        });
        if (s_manager) {
            all.addTcp(s_manager);
            all.addUdp(s_manager);
        }
    });
}

/// Every network that is a device. What a VPN carries goes through one of them too.
static void countDevices(quint64 &down, quint64 &up, QJsonArray &networks) {
    int what[] = {CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST2, 0};
    size_t size = 0;
    if (sysctl(what, 6, nullptr, &size, nullptr, 0))
        return;
    size += 4096; // there may be more by now
    QByteArray list(qsizetype(size), '\0');
    if (sysctl(what, 6, list.data(), &size, nullptr, 0))
        return;
    for (const char *at = list.constData(), *end = at + size; at < end;) {
        const auto *header = reinterpret_cast<const if_msghdr *>(at);
        if (!header->ifm_msglen)
            return;
        char name[IF_NAMESIZE];
        if (header->ifm_type == RTM_IFINFO2 && if_indextoname(header->ifm_index, name) && !strncmp(name, "en", 2)) {
            const auto &data = reinterpret_cast<const if_msghdr2 *>(at)->ifm_data;
            down += data.ifi_ibytes;
            up += data.ifi_obytes;
            if (data.ifi_ibytes + data.ifi_obytes)
                networks << QJsonArray{QString::fromUtf8(name), qint64(data.ifi_ibytes), qint64(data.ifi_obytes)};
        }
        at += header->ifm_msglen;
    }
}

QJsonObject readTraffic() {
    @autoreleasepool {
        __block bool isKnown = false;
        __block QHash<QString, AppTraffic> apps;
        if (s_queue) {
            // The answers come on the queue, so wait here, but not forever.
            const auto wait = [](void (*query)(Statistics, void (^)(void))) {
                const dispatch_semaphore_t done = dispatch_semaphore_create(0);
                __block bool isAsked = false;
                dispatch_sync(s_queue, ^{
                    isAsked = s_manager != nullptr;
                    if (isAsked)
                        query(s_manager, ^{ dispatch_semaphore_signal(done); });
                });
                return isAsked && !dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 2));
            };
            const bool isDone = wait(s_statistics.describeAll) && wait(s_statistics.countAll);
            dispatch_sync(s_queue, ^{
                isKnown = isDone;
                apps = s_closed;
                for (const Source &source : std::as_const(s_sources))
                    addTo(apps, source);
            });
        }
        quint64 down = 0, up = 0;
        QJsonArray networks;
        countDevices(down, up, networks);
        QJsonObject traffic{{QStringLiteral("down"), qint64(down)}, {QStringLiteral("up"), qint64(up)}, {QStringLiteral("networks"), networks}};
        if (!isKnown)
            return traffic;
        QJsonArray list;
        for (auto app = apps.cbegin(); app != apps.cend(); ++app)
            list << QJsonObject{{QStringLiteral("id"), app.key()},          {QStringLiteral("name"), app->name},
                                {QStringLiteral("file"), app->file},        {QStringLiteral("down"), qint64(app->down)},
                                {QStringLiteral("up"), qint64(app->up)}};
        traffic.insert(QStringLiteral("apps"), list);
        return traffic;
    }
}

void stopTraffic() {
    if (!s_queue)
        return;
    dispatch_sync(s_queue, ^{
        if (s_manager)
            s_statistics.destroy(std::exchange(s_manager, nullptr));
        s_sources.clear();
        s_closed.clear();
        s_processes.clear();
    });
}

// Keys

bool mayPaste() {
    NSDictionary *ask = @{(__bridge NSString *)kAXTrustedCheckOptionPrompt : @YES};
    return AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)ask);
}

void pressPaste() {
    const CGEventSourceRef source = CGEventSourceCreate(kCGEventSourceStateCombinedSessionState);
    for (const bool isDown : {true, false}) {
        const CGEventRef event = CGEventCreateKeyboardEvent(source, kVK_ANSI_V, isDown);
        CGEventSetFlags(event, kCGEventFlagMaskCommand);
        CGEventPost(kCGSessionEventTap, event);
        CFRelease(event);
    }
    CFRelease(source);
}

static std::function<void()> s_pressed, s_shelf;
static EventHotKeyRef s_hotKey;
static bool s_isPaused;

static OSStatus hotKeyPressed(EventHandlerCallRef, EventRef event, void *) {
    EventHotKeyID about{};
    GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, nullptr, sizeof(about), nullptr, &about);
    const auto &pressed = about.signature == 'vshf' ? s_shelf : s_pressed;
    if (pressed && !s_isPaused)
        pressed();
    return noErr;
}

static bool listenForHotKeys() {
    static const bool isReady = [] {
        const EventTypeSpec type{kEventClassKeyboard, kEventHotKeyPressed};
        return InstallApplicationEventHandler(NewEventHandlerUPP(hotKeyPressed), 1, &type, nullptr, nullptr) == noErr;
    }();
    return isReady;
}

static UInt32 nativeModifiers(Qt::KeyboardModifiers held) {
    return (held & Qt::ControlModifier ? cmdKey : 0) | (held & Qt::MetaModifier ? controlKey : 0) |
           (held & Qt::AltModifier ? optionKey : 0) | (held & Qt::ShiftModifier ? shiftKey : 0);
}

Shortcut setShortcut(int keys, bool, std::function<void()> pressed) {
    const auto combination = QKeyCombination::fromCombined(keys);
    const int key = usKeys().key(combination.key(), -1);
    if (!listenForHotKeys() || key < 0)
        return Shortcut::Failed;
    const UInt32 modifiers = nativeModifiers(combination.keyboardModifiers());
    static UInt32 number = 0;
    EventHotKeyRef hotKey = nullptr;
    const OSStatus status = RegisterEventHotKey(UInt32(key), modifiers, EventHotKeyID{'vstk', ++number},
                                                GetApplicationEventTarget(), 0, &hotKey);
    if (status != noErr)
        return status == eventHotKeyExistsErr ? Shortcut::Taken : Shortcut::Failed;
    // The old one stays until the new one works.
    if (s_hotKey)
        UnregisterEventHotKey(s_hotKey);
    s_hotKey = hotKey;
    s_pressed = std::move(pressed);
    return Shortcut::Set;
}

void releaseShortcut() {
    if (s_hotKey)
        UnregisterEventHotKey(std::exchange(s_hotKey, nullptr));
    s_pressed = nullptr;
}

void pauseShortcut(bool pause) { s_isPaused = pause; }

void watchShelfKey(int keys, std::function<void()> pressed) {
    static EventHotKeyRef hotKey;
    if (hotKey)
        UnregisterEventHotKey(std::exchange(hotKey, nullptr));
    s_shelf = std::move(pressed);
    const auto combination = QKeyCombination::fromCombined(keys);
    const int key = usKeys().key(combination.key(), -1);
    if (keys && key >= 0 && listenForHotKeys() &&
        RegisterEventHotKey(UInt32(key), nativeModifiers(combination.keyboardModifiers()), EventHotKeyID{'vshf', 1},
                            GetApplicationEventTarget(), 0, &hotKey) != noErr)
        qWarning("vstack: the shelf's shortcut is taken by another program");
}

