// Windows and macOS. What Qt can do on both is in desktop.cpp, and the rest in windows.cpp and mac.mm.
#pragma once
#include "ui.h"

#include <QImage>
#include <QJsonObject>
#include <QMimeData>
#include <QStringList>

class QMenu;
class QSystemTrayIcon;

/// Whether what is on the clipboard was marked as a password, or as something that history programs should skip.
bool isSecretCopy();
/// Encoded images that Qt would otherwise expose only as a bitmap.
#ifdef Q_OS_WIN
QStringList nativeImageTypes();
QByteArray nativeImage(const QString &mime, qsizetype limit);
#endif
/// The address of the browser extension that this was copied from, or an empty text. Not of a page: that is nobody's
/// business. Nothing at all if the browser says where it comes from, but that can't be read.
std::optional<QString> copyingExtension();
/// The same mark, for what we offer.
void markSecret(QMimeData *data);
/// Once, before anything is shown. `opened` is called when the user opens the program, also if it runs already.
void prepareSystem(std::function<void()> opened);
/// Call `clicked` after a click on the icon, and open the menu with the other mouse button.
void attachMenu(QSystemTrayIcon *tray, QMenu *menu, std::function<void()> clicked);
/// Call this after each new copy, or nothing any more without it.
void watchClipboard(std::function<void()> changed);
/// Select these paths in Explorer or Finder.
bool showFiles(const QStringList &paths);

struct Program {
    /// What tells it apart from others, and a file to get its icon from.
    QString id, name, file;
};
/// The app that the user works with.
Program frontProgram();
/// Every app that has a window.
QList<Program> openPrograms();
/// Apps that can be excluded before they start.
QList<Program> installedPrograms();
/// Remember the window that has the focus.
void rememberWindow();
/// Give the focus back to it.
void restoreWindow();
enum class Window { Unknown, Closed, Unfocused, Focused };
/// The one that is remembered.
Window rememberedWindow();
/// Press the keys that paste.
void pressPaste();
/// Whether the system lets us do that. Asks the user if it doesn't.
bool mayPaste();

enum class Shortcut { Set, Taken, Failed };
/// Call `pressed` whenever these keys are pressed, the way Qt writes them. Takes them away from others with `force`.
Shortcut setShortcut(int keys, bool force, std::function<void()> pressed);
/// Other programs can have these keys again.
void releaseShortcut();
/// The same for the shortcut of the shelf, which is taken only if it is free. 0 for none.
void watchShelfKey(int keys, std::function<void()> pressed);
/// While the user picks another one.
void pauseShortcut(bool pause);
/// The letter or digit of a key in the US layout, or what Qt says if it is another key.
int plainKey(const QKeyEvent &event);

/// Whether we start when the user logs in.
bool opensAtLogin();
/// Returns whether that worked.
bool openAtLogin(bool open);

/// Count what goes over the network, until `stopTraffic`. On any thread, but only once at a time.
void startTraffic();
/// All bytes `down` and `up` so far, and the same in `apps` for each app with its `id`, `name` and `file`, if the
/// system tells that.
QJsonObject readTraffic();
void stopTraffic();

/// Whether the user turned animations off.
bool isCovered(); // whether a game, a video or a presentation fills the screen
bool isCalm();
/// Give a window what Qt can't.
void adjustWindow(QWindow *window, bool isOverlay);
