// GNOME, or any other desktop on Linux. Here the popup is an extension of GNOME Shell, so there are only normal
// windows: GNOME doesn't let programs place one beside the pointer, or above all others.
#include "ui.h"

#include <QProcess>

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

std::optional<QPoint> mousePlace() { return {}; }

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
    // There is no icon that could open it again, so it may end.
    QObject::connect(app, &QGuiApplication::lastWindowClosed, app, [] { vstack_free(vstack_call("{\"do\":\"closed\"}")); });
    return app;
}

void coverScreen(QWindow *, bool) {}
void takeKeys(QWindow *, bool) {}
void moveToScreen(QWindow *window, QScreen *screen) {
    if (screen)
        window->setScreen(screen);
}
void placeOnScreen(QWindow *, QScreen *, QPoint) {}
void askToken(QWindow *, std::function<void(QString)> answer) { answer({}); }
void recordKeys(QWindow *, std::function<void(int)> answer) { answer(0); }
void stopRecording() {}

QIcon systemIcon(const QString &path) { return path.startsWith(u'/') ? QIcon(path) : QIcon(); }

void comeToFront(QWindow *window) { window->requestActivate(); }

bool canBlur() { return false; }
void blurBehind(QWindow *, const QRegion &) {}
