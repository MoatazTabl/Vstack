#include "ui.h"

#include <KWindowEffects>
#include <LayerShellQt/Window>

using Layer = LayerShellQt::Window;

void prepareSystem() {
    qputenv("QT_QPA_PLATFORM", "wayland");
    qputenv("QT_QPA_PLATFORMTHEME", "generic"); // that of KDE only costs memory: nothing here follows it
}

void startSystem() {
    canBlur(); // KDE needs a moment to answer, so ask before it matters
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

bool canBlur() { return KWindowEffects::isEffectAvailable(KWindowEffects::BlurBehind); }

void blurBehind(QWindow *window, const QRegion &region) {
    // An empty region would blur the whole window.
    KWindowEffects::enableBlurBehind(window, !region.isEmpty(), region);
}
