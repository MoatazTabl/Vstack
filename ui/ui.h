// What the window needs from each system. Everything else in this folder is the same everywhere.
#pragma once
#include <QGuiApplication>
#include <QIcon>
#include <QKeyEvent>
#include <QImage>
#include <QRect>
#include <QScreen>
#include <QWindow>
#include <functional>
#include <optional>

/// Starts Qt.
QGuiApplication *startSystem(int &argc, char **argv);
/// The name of the system in texts.
extern const char *const systemName;
/// The name of Meta, Control, Alt or Shift on the keyboard.
const char *modifierName(Qt::KeyboardModifier modifier);
/// The place of a key on the keyboard, whatever the layout, in the numbers of X11.
int keyPlace(const QKeyEvent &event);
/// Where the mouse is on the whole desktop, if the system tells. Wayland doesn't.
std::optional<QPoint> mousePlace();
/// Whether windows can be put above everything else now. On GNOME only with the help of our extension.
bool canCover();
/// Whether the popup has to cover the other screens itself, to hear of clicks there.
extern const bool coversOthers;
/// Whether everything is drawn without the graphics card. Its driver needs more memory than all of Vstack.
extern const bool drawsItself;
/// Make a window cover a whole screen, above everything else. Only one of them gets the keys.
void coverScreen(QWindow *window, bool keys);
/// The next time it is shown.
void takeKeys(QWindow *window, bool keys);
/// Cover this screen. Without one, the screen that is in use.
void moveToScreen(QWindow *window, QScreen *screen);
/// Put a small window at this place of a screen, above everything else. It never gets the keys.
void placeOnScreen(QWindow *window, QScreen *screen, QPoint place);
/// Let the user choose files, or one folder, for this window. Returns false where something else has to ask.
bool pickFiles(QWindow *window, bool folder, std::function<void(QStringList)> answer);
/// Ask for a token that lets another program come to the front, while this window has the keys.
void askToken(QWindow *window, std::function<void(QString)> answer);
/// Tell which keys are pressed next in this window, the way Qt writes them, or 0 if the user gave up. Until then
/// the global shortcuts of the system do nothing, so they can be pressed too.
void recordKeys(QWindow *window, std::function<void(int)> answer);
void stopRecording();
/// An icon that isn't in a theme: a program or a file, by its path. Nothing if there is none.
QIcon systemIcon(const QString &path);
/// Bring a window that is shown to the front, and give it the keys.
void comeToFront(QWindow *window);
/// The texts are in another language now. Those of the interface change by themselves.
void languageChanged();
bool canBlur();
/// Blur what is behind this part of the window.
/// A part of a window with round corners.
struct Panel {
    QRect area;
    int radius;
    int bend = 0; ///< how far the edge bends what is behind it, in pixels, where the system lets us do that
    bool operator==(const Panel &) const = default;
};
void blurBehind(QWindow *window, const QList<Panel> &panels);
/// Get a picture of a screen without our windows. It may never answer, where that isn't possible.
void lookBehind(QScreen *screen, std::function<void(QImage)> answer);
/// The picture for that, small and blurred.
QImage blurred(const QImage &image);
