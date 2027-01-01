// GNOME, or any other desktop on Linux. GNOME doesn't let programs place a window beside the pointer or above all
// others, but our extension of GNOME Shell can. It finds what to do with a window in the title of that. Without the
// extension there are only normal windows. See extension/windows.js, and shell.rs for how we talk to it.
#include "ui.h"

#include <QMutex>
#include <QProcess>
#include <QTimer>

const char *const systemName = "GNOME";

const char *modifierName(Qt::KeyboardModifier modifier) {
    switch (modifier) {
    case Qt::MetaModifier:
        return "Super";
    case Qt::ControlModifier:
        return "Ctrl";
    case Qt::AltModifier:
        return "Alt";
    default:
        return "Shift";
    }
}

int keyPlace(const QKeyEvent &event) { return event.nativeScanCode(); }

// What the extension told. The functions are for Rust, which calls them from any thread.

static QMutex s_lock;
static void (*s_ask)(const char *) = nullptr;
static bool s_blurs = false;
static QString s_mouseScreen;
static QPointF s_mousePlace;
/// Only on the thread of Qt.
static std::function<void(QString)> s_token;
static std::function<void(int)> s_recorded;

extern "C" {
/// Ask the extension for a "token", or to "record" keys or "stop" that, from now on. Null if it is gone.
void vstack_gnome_connect(void (*ask)(const char *)) {
    const QMutexLocker lock(&s_lock);
    s_ask = ask;
}
/// Whether the extension can blur what is behind our windows.
void vstack_gnome_blurs(bool blurs) {
    const QMutexLocker lock(&s_lock);
    s_blurs = blurs;
}
/// Where the mouse is on the screen with this name.
void vstack_gnome_mouse(const char *screen, double x, double y) {
    const QMutexLocker lock(&s_lock);
    s_mouseScreen = QString::fromUtf8(screen);
    s_mousePlace = {x, y};
}
void vstack_gnome_token(const char *token) {
    QMetaObject::invokeMethod(qApp, [token = QString::fromUtf8(token)] {
        if (const auto answer = std::exchange(s_token, nullptr))
            answer(token);
    }, Qt::QueuedConnection);
}
void vstack_gnome_recorded(int key) {
    QMetaObject::invokeMethod(qApp, [key] {
        if (const auto answer = std::exchange(s_recorded, nullptr))
            answer(key);
    }, Qt::QueuedConnection);
}
}

/// Returns false without the extension.
static bool ask(const char *what) {
    const QMutexLocker lock(&s_lock);
    if (s_ask)
        s_ask(what);
    return s_ask;
}

std::optional<QPoint> mousePlace() {
    const QMutexLocker lock(&s_lock);
    if (!s_ask)
        return {};
    for (const QScreen *screen : QGuiApplication::screens())
        if (screen->name() == s_mouseScreen) {
            // At the edge it may be rounded to the next screen.
            const QPoint last(screen->size().width() - 1, screen->size().height() - 1);
            const QPoint place(qBound(0, int(s_mousePlace.x()), last.x()), qBound(0, int(s_mousePlace.y()), last.y()));
            return screen->geometry().topLeft() + place;
        }
    return {};
}

// See ui.rs.
extern "C" char *vstack_call(const char *request);
extern "C" void vstack_free(char *text);

/// One of GNOME's settings, or an empty text.
static QString setting(const QString &name) {
    QProcess program;
    program.start(QStringLiteral("gsettings"), {QStringLiteral("get"), QStringLiteral("org.gnome.desktop.interface"), name});
    if (!program.waitForFinished(1000))
        return {};
    return QString::fromUtf8(program.readAllStandardOutput()).trimmed().remove(u'\'');
}

QGuiApplication *startSystem(int &argc, char **argv) {
    if (qEnvironmentVariableIsSet("WAYLAND_DISPLAY"))
        qputenv("QT_QPA_PLATFORM", "wayland");
    qputenv("QT_QPA_PLATFORMTHEME", "generic"); // nothing here follows another one
    qputenv("QT_ASSUME_STDERR_HAS_CONSOLE", "1"); // or it writes to the journal by itself
    QGuiApplication::setDesktopFileName(QStringLiteral("io.github.MoatazTabl.Vstack"));
    auto *app = new QGuiApplication(argc, argv);
    const QString icons = setting(QStringLiteral("icon-theme"));
    QIcon::setThemeName(icons.isEmpty() ? QStringLiteral("Adwaita") : icons);
    QIcon::setFallbackThemeName(QStringLiteral("hicolor"));
    // Without the clipboard there is no icon that could open it again, so it may end.
    // Later, because it closes while QML is busy.
    QObject::connect(app, &QGuiApplication::lastWindowClosed, app, [] {
        vstack_free(vstack_call("{\"do\":\"closed\"}"));
    }, Qt::QueuedConnection);
    return app;
}

bool canCover() {
    const QMutexLocker lock(&s_lock);
    return s_ask;
}
const bool coversOthers = true;
const bool drawsItself = true;

/// Tell the extension where the window belongs: on which screen, where on that, and whether it gets the keys.
static void tellPlace(QWindow *window, const QScreen *screen, QPoint place) {
    window->setTitle(QStringLiteral("Vstack:%1:%2,%3,%4,%5:%6")
                         .arg(screen->name()).arg(place.x()).arg(place.y()).arg(window->width()).arg(window->height())
                         .arg(window->property("keys").toBool() ? QStringLiteral("keys") : QString()));
}

void coverScreen(QWindow *window, bool keys) {
    window->setFlag(Qt::FramelessWindowHint, true);
    takeKeys(window, keys);
}

void takeKeys(QWindow *window, bool keys) {
    window->setFlag(Qt::WindowDoesNotAcceptFocus, !keys); // or Qt itself would ask for them
    window->setProperty("keys", keys);
}

void moveToScreen(QWindow *window, QScreen *screen) {
    if (const auto place = mousePlace(); !screen && place)
        screen = QGuiApplication::screenAt(*place);
    if (!screen)
        screen = QGuiApplication::primaryScreen();
    if (!screen)
        return;
    window->setScreen(screen);
    window->resize(screen->size());
    tellPlace(window, screen, {});
}

void placeOnScreen(QWindow *window, QScreen *screen, QPoint place) {
    window->setFlag(Qt::FramelessWindowHint, true);
    takeKeys(window, false);
    window->setScreen(screen);
    tellPlace(window, screen, place);
}

void askToken(QWindow *, std::function<void(QString)> answer) {
    s_token = std::move(answer);
    if (!ask("token"))
        std::exchange(s_token, nullptr)({});
}

void recordKeys(QWindow *, std::function<void(int)> answer) {
    stopRecording();
    s_recorded = std::move(answer);
    if (!ask("record"))
        std::exchange(s_recorded, nullptr)(0);
}

void stopRecording() {
    if (s_recorded)
        ask("stop");
}

QIcon systemIcon(const QString &path) { return path.startsWith(u'/') ? QIcon(path) : QIcon(); }

void languageChanged() {}

// The desktop's portal does. See session.rs.
bool pickFiles(QWindow *, bool, std::function<void(QStringList)>) { return false; }

void comeToFront(QWindow *window) { window->requestActivate(); }

bool canBlur() {
    const QMutexLocker lock(&s_lock);
    return s_ask && s_blurs;
}

// The extension bends it, so nothing has to be copied.
void lookBehind(QScreen *, std::function<void(QImage)>) {}

void blurBehind(QWindow *window, const QList<Panel> &panels) {
    // The popup changes its title, so the extension knows it by an empty one.
    QString order = QStringLiteral("blur\n") + (window->title().startsWith(QStringLiteral("Vstack:")) ? QString() : window->title());
    for (const auto &[area, radius, bend] : panels)
        order += QStringLiteral("\n%1,%2,%3,%4,%5,%6").arg(area.x()).arg(area.y()).arg(area.width()).arg(area.height()).arg(radius).arg(bend);
    ask(order.toUtf8().constData());
}
