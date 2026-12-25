// What the window needs from each system. Everything else in this folder is the same everywhere.
#pragma once
#include <QRegion>
#include <QScreen>
#include <QWindow>
#include <functional>

/// Before Qt starts.
void prepareSystem();
/// Once Qt runs.
void startSystem();
/// Make a window cover a whole screen, above everything else. Only one of them gets the keys.
void coverScreen(QWindow *window, bool keys);
/// The next time it is shown.
void takeKeys(QWindow *window, bool keys);
/// Cover this screen. Without one, the screen that is in use.
void moveToScreen(QWindow *window, QScreen *screen);
/// Put a small window at this place of a screen, above everything else. It never gets the keys.
void placeOnScreen(QWindow *window, QScreen *screen, QPoint place);
/// Ask for a token that lets another program come to the front, while this window has the keys.
void askToken(QWindow *window, std::function<void(QString)> answer);
/// Tell which keys are pressed next in this window, the way Qt writes them, or 0 if the user gave up. Until then
/// the global shortcuts of the system do nothing, so they can be pressed too.
void recordKeys(QWindow *window, std::function<void(int)> answer);
void stopRecording();
bool canBlur();
/// Blur what is behind this part of the window.
void blurBehind(QWindow *window, const QRegion &region);
