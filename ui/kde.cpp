#include "ui.h"

#include <KWaylandExtras>
#include <KWindowEffects>
#include <LayerShellQt/Window>
#include <QIcon>
#include <QSettings>
#include <QStandardPaths>

using Layer = LayerShellQt::Window;

void prepareSystem() {
    qputenv("QT_QPA_PLATFORM", "wayland");
    qputenv("QT_QPA_PLATFORMTHEME", "generic"); // that of KDE only costs memory: nothing here follows it
}

void startSystem() {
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
}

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

bool canBlur() { return KWindowEffects::isEffectAvailable(KWindowEffects::BlurBehind); }

void blurBehind(QWindow *window, const QRegion &region) {
    // An empty region would blur the whole window.
    KWindowEffects::enableBlurBehind(window, !region.isEmpty(), region);
}
