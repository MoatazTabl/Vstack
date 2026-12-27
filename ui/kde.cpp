#include "ui.h"

#include <cmath>
#include <KKeySequenceRecorder>
#include <KWaylandExtras>
#include <KWindowEffects>
#include <LayerShellQt/Window>
#include <QIcon>
#include <QPointer>
#include <QSettings>
#include <QStandardPaths>

using Layer = LayerShellQt::Window;

const char *const systemName = "KDE";

const char *modifierName(Qt::KeyboardModifier modifier) {
    switch (modifier) {
    case Qt::MetaModifier:
        return "Meta";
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

QGuiApplication *startSystem(int &argc, char **argv) {
    qputenv("QT_QPA_PLATFORM", "wayland");
    qputenv("QT_QPA_PLATFORMTHEME", "generic"); // that of KDE only costs memory: nothing here follows it
    qputenv("QT_ASSUME_STDERR_HAS_CONSOLE", "1"); // or it writes to the journal by itself
    QGuiApplication::setDesktopFileName(QStringLiteral("io.github.MoatazTabl.Vstack"));
    auto *app = new QGuiApplication(argc, argv);
    canBlur(); // KDE needs a moment to answer, so ask before it matters
    // The second file has what the global theme wants, the first what the user picked instead.
    QString icons = QStringLiteral("breeze");
    const QString config = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
    for (const char *file : {"/kdeglobals", "/kdedefaults/kdeglobals"}) {
        const QSettings settings(config + QLatin1String(file), QSettings::IniFormat);
        if (const QString theme = settings.value(QStringLiteral("Icons/Theme")).toString(); !theme.isEmpty()) {
            icons = theme;
            break;
        }
    }
    QIcon::setThemeName(icons);
    QIcon::setFallbackThemeName(QStringLiteral("breeze")); // for what that theme leaves out
    return app;
}

bool canCover() { return true; }
const bool coversOthers = false;

void coverScreen(QWindow *window, bool keys) {
    auto *layer = Layer::get(window);
    layer->setAnchors({Layer::AnchorTop, Layer::AnchorBottom, Layer::AnchorLeft, Layer::AnchorRight});
    layer->setLayer(Layer::LayerOverlay);
    layer->setExclusiveZone(-1);
    layer->setScope(QStringLiteral("vstack"));
    takeKeys(window, keys);
}

void takeKeys(QWindow *window, bool keys) {
    auto *layer = Layer::get(window);
    layer->setKeyboardInteractivity(keys ? Layer::KeyboardInteractivityExclusive : Layer::KeyboardInteractivityNone);
    layer->setActivateOnShow(keys);
}

void moveToScreen(QWindow *window, QScreen *screen) {
    auto *layer = Layer::get(window);
    if (screen) {
        window->setScreen(screen);
        layer->setScreen(screen);
    } else {
        layer->setWantsToBeOnActiveScreen(true);
    }
}

void placeOnScreen(QWindow *window, QScreen *screen, QPoint place) {
    auto *layer = Layer::get(window);
    layer->setAnchors({Layer::AnchorTop, Layer::AnchorLeft});
    layer->setMargins({place.x(), place.y(), 0, 0});
    layer->setLayer(Layer::LayerOverlay);
    layer->setExclusiveZone(-1);
    layer->setScope(QStringLiteral("vstack"));
    takeKeys(window, false);
    moveToScreen(window, screen);
}

void askToken(QWindow *window, std::function<void(QString)> answer) {
    KWaylandExtras::xdgActivationToken(window, {}).then(window, std::move(answer));
}

/// Records one shortcut, and then deletes itself.
class Recording : public QObject {
public:
    Recording(QWindow *window, std::function<void(int)> answer)
        : QObject(window), m_recorder(window), m_answer(std::move(answer)) {
        m_recorder.setMultiKeyShortcutsAllowed(false);
        connect(&m_recorder, &KKeySequenceRecorder::gotKeySequence, this,
                [this](const QKeySequence &keys) { finish(keys.isEmpty() ? 0 : keys[0].toCombined()); });
        connect(window, &QWindow::activeChanged, this, [this, window] {
            if (!window->isActive())
                finish(0);
        });
        m_recorder.startRecording();
        window->installEventFilter(this); // after the recorder, so this one is asked first
    }
    void finish(int key) {
        if (!m_answer)
            return;
        const auto answer = std::exchange(m_answer, nullptr);
        m_recorder.cancelRecording();
        deleteLater();
        answer(key);
    }

protected:
    bool eventFilter(QObject *, QEvent *event) override {
        if (!m_answer || (event->type() != QEvent::KeyPress && event->type() != QEvent::ShortcutOverride))
            return false;
        const auto *key = static_cast<QKeyEvent *>(event);
        if (key->key() != Qt::Key_Escape || key->modifiers() != Qt::NoModifier)
            return false;
        event->accept();
        if (event->type() == QEvent::KeyPress)
            finish(0);
        return true;
    }

private:
    KKeySequenceRecorder m_recorder;
    std::function<void(int)> m_answer;
};
static QPointer<Recording> s_recording;

void recordKeys(QWindow *window, std::function<void(int)> answer) {
    stopRecording();
    s_recording = new Recording(window, std::move(answer));
}

void stopRecording() {
    if (s_recording)
        s_recording->finish(0);
}

QIcon systemIcon(const QString &path) { return path.startsWith(u'/') ? QIcon(path) : QIcon(); }

void languageChanged() {}

void comeToFront(QWindow *window) { window->requestActivate(); }

bool canBlur() { return KWindowEffects::isEffectAvailable(KWindowEffects::BlurBehind); }

/// Regions only have straight edges, so the corners are made of thin strips.
static QRegion rounded(const QRect &area, int r) {
    QRegion region = area.adjusted(0, r, 0, -r);
    for (int row = 0; row < r; ++row) {
        const qreal up = r - row - 0.5;
        const int inset = std::ceil(r - std::sqrt(r * r - up * up));
        region += QRect(area.x() + inset, area.y() + row, area.width() - 2 * inset, 1);
        region += QRect(area.x() + inset, area.bottom() - row, area.width() - 2 * inset, 1);
    }
    return region;
}

void blurBehind(QWindow *window, const QList<Panel> &panels) {
    QRegion region;
    for (const Panel &panel : panels)
        region += rounded(panel.area, panel.radius);
    // An empty region would blur the whole window.
    KWindowEffects::enableBlurBehind(window, !region.isEmpty(), region);
}
