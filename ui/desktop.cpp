// The parts of ui.h that are the same on Windows and macOS, and what `crates/desktop` asks for.
#include "desktop.h"

#include <QAction>
#include <QApplication>
#include <QBuffer>
#include <QClipboard>
#include <QCursor>
#include <QDateTime>
#include <QDesktopServices>
#include <QElapsedTimer>
#include <QFileDialog>
#include <QFileIconProvider>
#include <QFileInfo>
#include <QIcon>
#include <QImageReader>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLockFile>
#include <QMenu>
#include <QPainter>
#include <QPointer>
#include <QStyleHints>
#include <QSystemTrayIcon>
#include <QTimer>
#include <QUrl>

QGuiApplication *startSystem(int &argc, char **argv) {
    QCoreApplication::setApplicationName(QStringLiteral("Vstack"));
    // Not only a QGuiApplication, because the icon in the tray and its menu need this.
    auto *app = new QApplication(argc, argv);
    Q_INIT_RESOURCE(desktop);
    app->setWindowIcon(QIcon(QStringLiteral(":/logo.svg")));
    return app;
}

std::optional<QPoint> mousePlace() { return QCursor::pos(); }

bool canCover() { return true; }
const bool coversOthers = false;
// Windows sends clicks through a window where that is see-through, unless the graphics card draws it.
const bool drawsItself = false;

void coverScreen(QWindow *window, bool keys) {
    window->setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint | Qt::NoDropShadowWindowHint);
    takeKeys(window, keys);
}

void takeKeys(QWindow *window, bool keys) {
    window->setFlag(Qt::WindowDoesNotAcceptFocus, !keys);
    window->setProperty("keys", keys);
}

void moveToScreen(QWindow *window, QScreen *screen) {
    if (!screen)
        screen = QGuiApplication::screenAt(QCursor::pos());
    if (!screen)
        screen = QGuiApplication::primaryScreen();
    window->setScreen(screen);
    window->setGeometry(screen->geometry());
    adjustWindow(window, true);
    if (window->property("keys").toBool())
        // Once it is shown.
        QTimer::singleShot(0, window, [window] {
            if (window->isVisible())
                comeToFront(window);
        });
}

void placeOnScreen(QWindow *window, QScreen *screen, QPoint place) {
    const bool clicks = !window->flags().testFlag(Qt::WindowTransparentForInput);
    window->setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint | Qt::NoDropShadowWindowHint |
                     Qt::WindowDoesNotAcceptFocus);
    window->setFlag(Qt::WindowTransparentForInput, !clicks);
    window->setScreen(screen);
    window->setPosition(screen->geometry().topLeft() + place);
    adjustWindow(window, true);
}

bool pickFiles(QWindow *window, bool folder, std::function<void(QStringList)> answer) {
    auto *dialog = new QFileDialog(nullptr, folder ? QCoreApplication::translate("", "Choose where to save files")
                                                   : QCoreApplication::translate("", "Choose files to send"));
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog->setFileMode(folder ? QFileDialog::Directory : QFileDialog::ExistingFiles);
    dialog->setOption(QFileDialog::ShowDirsOnly, folder);
    dialog->winId(); // or there is no window yet
    dialog->windowHandle()->setTransientParent(window);
    // The card in the corner may be gone by then, and would take this with it.
    QObject::connect(dialog, &QFileDialog::filesSelected, qApp, std::move(answer));
    dialog->open();
    return true;
}

// We have the focus, so any window may come to the front.
void askToken(QWindow *, std::function<void(QString)> answer) { answer({}); }

bool canBlur() { return true; }
#ifdef Q_OS_WIN
// The popup draws the blurred picture itself. A full-screen blur would cover the desktop.
void blurBehind(QWindow *, const QList<Panel> &) {}
#endif
void lookBehind([[maybe_unused]] QScreen *screen, [[maybe_unused]] std::function<void(QImage)> answer) {
#ifdef Q_OS_WIN
    // Nothing of the popup is drawn yet. macOS would ask the user whether we may record the screen.
    answer(blurred(screen->grabWindow(0).toImage()));
#endif
}

/// Records one shortcut, and then deletes itself.
class Recording : public QObject {
public:
    Recording(QWindow *window, std::function<void(int)> answer) : QObject(window), m_answer(std::move(answer)) {
        pauseShortcut(true);
        connect(window, &QWindow::activeChanged, this, [this, window] {
            if (!window->isActive())
                finish(0);
        });
        window->installEventFilter(this);
    }
    void finish(int key) {
        if (!m_answer)
            return;
        const auto answer = std::exchange(m_answer, nullptr);
        pauseShortcut(false);
        deleteLater();
        answer(key);
    }

protected:
    bool eventFilter(QObject *, QEvent *event) override {
        if (!m_answer || (event->type() != QEvent::KeyPress && event->type() != QEvent::ShortcutOverride))
            return false;
        event->accept();
        const auto &key = *static_cast<QKeyEvent *>(event);
        const auto modifiers =
            key.modifiers() & (Qt::MetaModifier | Qt::ControlModifier | Qt::AltModifier | Qt::ShiftModifier);
        const bool isModifier = key.key() >= Qt::Key_Shift && key.key() <= Qt::Key_ScrollLock;
        if (event->type() == QEvent::KeyPress && !isModifier && key.key() != Qt::Key_unknown && !key.isAutoRepeat())
            finish(key.key() == Qt::Key_Escape && !modifiers ? 0 : int(modifiers) | plainKey(key));
        return true;
    }

private:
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

namespace {

/// Provided by Rust. Called on the thread of the interface.
struct Calls {
    /// Something else was copied. The app with its `id`, `name` and `file`, whether it is `secret`, and the browser
    /// `extension` that it comes from, as JSON.
    void (*copied)(const char *json);
    void (*shortcut)();
    /// 0 is a short pause, then until the user resumes, resume, clear, settings, install the update,
    /// open the window with all modules.
    void (*picked)(int what);
    /// The offer with this number was pasted, or something else is on the clipboard.
    void (*pasted)(quint64 number);
    void (*replaced)(quint64 number);
} s_calls;

/// Programs that watch the clipboard read a new copy at once. Nobody pastes this fast.
constexpr int TooFast = 100;
/// Some apps read a copy more than once to paste it.
constexpr int Rest = 150;

/// Something that we offer. Tells when it is read, if it has a number.
class Offered : public QMimeData {
public:
    explicit Offered(quint64 number) : m_number(number) { m_clock.start(); }
    ~Offered() override {
        if (m_number && !QCoreApplication::closingDown())
            s_calls.replaced(m_number);
    }

protected:
    QVariant retrieveData(const QString &mime, QMetaType type) const override {
        if (m_number && !m_told && m_clock.elapsed() > TooFast) {
            m_told = true;
            QTimer::singleShot(Rest, qApp, [number = m_number] { s_calls.pasted(number); });
        }
        return QMimeData::retrieveData(mime, type);
    }

private:
    quint64 m_number;
    mutable bool m_told = false;
    QElapsedTimer m_clock;
};

QByteArray json(const QJsonObject &object) { return QJsonDocument(object).toJson(QJsonDocument::Compact); }

QJsonObject describe(const Program &program) {
    return {{QStringLiteral("id"), program.id}, {QStringLiteral("name"), program.name}, {QStringLiteral("file"), program.file}};
}

QSystemTrayIcon *s_tray;
QAction *s_pause, *s_keep, *s_resume, *s_update;
/// What the menu only has while the clipboard is on.
QAction *s_open, *s_clear, *s_line;
bool s_watching;

/// Hands a result to Rust, which copies it.
using Sink = void (*)(void *to, const char *bytes, qsizetype size);

} // namespace

// See `crates/desktop/src/qt.rs`. Most of it only on the thread of the interface.
static QMenu *s_menu = nullptr;
static bool s_isPaused = false;
void languageChanged() {
    if (!s_menu)
        return;
    s_menu->setLayoutDirection(QLocale().textDirection());
    for (QAction *action : s_menu->findChildren<QAction *>())
        if (const QByteArray text = action->data().toByteArray(); !text.isEmpty())
            action->setText(QCoreApplication::translate("", text.constData()));
    s_tray->setToolTip(QStringLiteral("Toolbelt")
                       + (s_isPaused ? QStringLiteral(": ") + QCoreApplication::translate("", "Paused, not saving copies") : QString()));
}

extern "C" {

/// Whether no other Vstack runs with this file.
bool desktop_is_first(const char *file) {
    static QLockFile *lock;
    lock = new QLockFile(QString::fromUtf8(file));
    lock->setStaleLockTime(0);
    return lock->tryLock(0);
}

void desktop_notify(const char *text);
void desktop_show_pause(bool paused, bool untilResumed);

static QString tr(const char *text) { return QCoreApplication::translate("", text); }
/// Its text in the language of the user.
static QAction *named(QAction *action, const char *text) {
    action->setData(QByteArray(text));
    action->setText(tr(text));
    return action;
}

void desktop_start(const Calls *calls) {
    s_calls = *calls;
    prepareSystem([] { s_calls.picked(6); });

    auto *menu = s_menu = new QMenu;
    menu->setLayoutDirection(QLocale().textDirection());
    const auto add = [menu](const char *text, int what) {
        QAction *action = named(menu->addAction(QString()), text);
        QObject::connect(action, &QAction::triggered, menu, [what] { s_calls.picked(what); });
        return action;
    };
    add("Open Toolbelt", 6);
    add("Open shelf", 7);
    s_open = named(menu->addAction(QString()), "Clipboard history (Vstack)");
    QObject::connect(s_open, &QAction::triggered, menu, [] { s_calls.shortcut(); });
    s_line = menu->addSeparator();
    // The same words as in crates/kde/src/tray.rs.
    s_pause = add("Pause for 10 minutes", 0);
    s_keep = add("Pause until I resume", 1);
    s_resume = add("Resume", 2);
    menu->addSeparator();
    auto *clear = menu->addMenu(QString());
    s_clear = named(clear->menuAction(), "Clear all");
    QObject::connect(named(clear->addAction(QString()), "Delete everything that isn't pinned"), &QAction::triggered, menu,
                     [] { s_calls.picked(3); });
    add("Settings…", 4);
    auto *login = named(menu->addAction(QString()), "Open at login");
    login->setCheckable(true);
    QObject::connect(login, &QAction::triggered, menu, [login](bool open) {
        if (!openAtLogin(open))
            desktop_notify(tr("That could not be changed.").toUtf8().constData());
        login->setChecked(opensAtLogin());
    });
    QObject::connect(menu, &QMenu::aboutToShow, login, [login] { login->setChecked(opensAtLogin()); });
    menu->addSeparator();
    s_update = menu->addAction(QString());
    QObject::connect(s_update, &QAction::triggered, menu, [] { s_calls.picked(5); });
    s_update->setVisible(false);
    QObject::connect(named(menu->addAction(QString()), "Quit"), &QAction::triggered, qApp, &QCoreApplication::quit);
    s_tray = new QSystemTrayIcon(QIcon(QStringLiteral(":/tray.svg")));
    attachMenu(s_tray, menu, [] { s_calls.picked(6); });
    QObject::connect(qApp, &QCoreApplication::aboutToQuit, s_tray, &QSystemTrayIcon::hide);
    s_tray->show();
}

static void noticeCopy() {
    if (QGuiApplication::clipboard()->ownsClipboard())
        return;
    if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
        qInfo("vstack: clipboard changed at %lld", QDateTime::currentMSecsSinceEpoch());
    QJsonObject copy = describe(frontProgram());
    const auto extension = copyingExtension();
    // It may be a password manager, so without an answer nothing is saved.
    copy.insert(QStringLiteral("secret"), isSecretCopy() || !extension);
    copy.insert(QStringLiteral("extension"), extension.value_or(QString()));
    s_calls.copied(json(copy).constData());
}

/// Notice copies, and have entries for the clipboard in the menu. `desktop_show_pause` comes after this.
void desktop_watch(bool watch) {
    s_watching = watch;
    watchClipboard(watch ? noticeCopy : std::function<void()>());
    for (QAction *action : {s_open, s_line, s_clear})
        action->setVisible(watch);
    desktop_show_pause(false, false);
}

void desktop_show_pause(bool paused, bool untilResumed) {
    paused = paused && s_watching;
    s_pause->setVisible(s_watching && !paused);
    s_keep->setVisible(s_watching && !untilResumed);
    s_resume->setVisible(paused);
    s_isPaused = paused;
    named(s_keep, paused ? "Keep paused" : "Pause until I resume");
    s_tray->setIcon(QIcon(paused ? QStringLiteral(":/tray-paused.svg") : QStringLiteral(":/tray.svg")));
    s_tray->setToolTip(paused ? QStringLiteral("Toolbelt: ") + tr("Paused, not saving copies") : QStringLiteral("Toolbelt"));
}

/// Offer in the menu to install an update, or not with an empty text. From any thread.
void desktop_show_update(const char *text) {
    QMetaObject::invokeMethod(qApp, [text = QString::fromUtf8(text)] {
        s_update->setText(text);
        s_update->setVisible(!text.isEmpty());
    }, Qt::QueuedConnection);
}

/// From any thread.
void desktop_quit() { QMetaObject::invokeMethod(qApp, &QCoreApplication::quit, Qt::QueuedConnection); }

bool desktop_has_tray() { return QSystemTrayIcon::isSystemTrayAvailable(); }

/// From any thread.
void desktop_notify(const char *text) {
    QMetaObject::invokeMethod(qApp, [text = QString::fromUtf8(text)] {
        if (s_tray)
            s_tray->showMessage(QStringLiteral("Toolbelt"), text, QSystemTrayIcon::NoIcon);
    }, Qt::QueuedConnection);
}

/// From any thread.
void desktop_open(const char *address) {
    QMetaObject::invokeMethod(qApp, [url = QUrl(QString::fromUtf8(address))] { QDesktopServices::openUrl(url); },
                              Qt::QueuedConnection);
}

void desktop_show_files(const char *paths) {
    const QJsonArray list = QJsonDocument::fromJson(paths).array();
    QMetaObject::invokeMethod(qApp, [list] {
        QStringList files;
        for (const auto &path : list)
            files << path.toString();
        if (!showFiles(files))
            desktop_notify(tr("The file manager could not show these files.").toUtf8().constData());
    }, Qt::QueuedConnection);
}

bool desktop_is_light() { return QGuiApplication::styleHints()->colorScheme() == Qt::ColorScheme::Light; }
bool desktop_is_calm() { return isCalm(); }
bool desktop_is_covered() { return isCovered(); }

void desktop_mouse(double *x, double *y) {
    const QPoint place = QCursor::pos();
    *x = place.x();
    *y = place.y();
}

static void sendPrograms(const QList<Program> &list, void *to, Sink sink) {
    QJsonArray programs;
    for (const Program &program : list)
        programs << describe(program);
    const QByteArray text = QJsonDocument(programs).toJson(QJsonDocument::Compact);
    sink(to, text.constData(), text.size());
}

void desktop_programs(void *to, Sink sink) { sendPrograms(openPrograms(), to, sink); }
void desktop_installed(void *to, Sink sink) { sendPrograms(installedPrograms(), to, sink); }

/// The types of what is on the clipboard, one per line.
void desktop_types(void *to, Sink sink) {
    const QMimeData *data = QGuiApplication::clipboard()->mimeData();
    if (!data)
        return;
    QStringList types;
#ifdef Q_OS_WIN
    types = nativeImageTypes();
#endif
    for (const QString &mime : data->formats())
        if (mime.startsWith(u"image/") && !types.contains(mime))
            types << mime;
    if (data->hasUrls())
        types << QStringLiteral("text/uri-list");
    if (data->hasText() && !data->text().isEmpty())
        types << QStringLiteral("text/plain;charset=utf-8");
    if (data->hasHtml())
        types << QStringLiteral("text/html");
    for (const char *rtf : {"text/rtf", "application/rtf", "application/x-qt-windows-mime;value=\"Rich Text Format\""})
        if (data->hasFormat(QLatin1String(rtf))) {
            types << QStringLiteral("text/rtf");
            break;
        }
    const QByteArray text = types.join(u'\n').toUtf8();
    sink(to, text.constData(), text.size());
}

void desktop_read(const char *type, qsizetype limit, void *to, Sink sink) {
    const QMimeData *data = QGuiApplication::clipboard()->mimeData();
    if (!data)
        return;
    const QByteArrayView wanted(type);
    QByteArray bytes;
    if (wanted.startsWith("image/")) {
        const QString mime = QString::fromUtf8(type);
#ifdef Q_OS_WIN
        bytes = nativeImage(mime, limit);
#endif
        if (bytes.isEmpty() && data->formats().contains(mime))
            bytes = data->data(mime);
    } else if (wanted == "text/uri-list") {
        for (const QUrl &url : data->urls())
            bytes += url.toEncoded() + "\r\n";
    } else if (wanted == "text/plain;charset=utf-8") {
        bytes = data->text().toUtf8();
    } else if (wanted == "text/html") {
        bytes = data->html().toUtf8();
    } else {
        for (const char *rtf : {"text/rtf", "application/rtf", "application/x-qt-windows-mime;value=\"Rich Text Format\""})
            if (bytes.isEmpty())
                bytes = data->data(QLatin1String(rtf));
    }
    sink(to, bytes.constData(), qMin(bytes.size(), limit));
}

/// What is on the clipboard as an image, or nothing. Belongs to who asks. The other two work on every thread.
QImage *desktop_image() {
    const QMimeData *data = QGuiApplication::clipboard()->mimeData();
    const QImage image = data && data->hasImage() ? qvariant_cast<QImage>(data->imageData()) : QImage();
    return image.isNull() ? nullptr : new QImage(image);
}
void desktop_encode(const QImage *image, void *to, Sink sink) {
    QByteArray bytes;
    QBuffer buffer(&bytes);
    buffer.open(QIODevice::WriteOnly);
    image->save(&buffer, "PNG");
    sink(to, bytes.constData(), bytes.size());
}
void desktop_free_image(QImage *image) { delete image; }

/// What will be offered next. See `desktop_offer`.
static Offered *s_next;

void desktop_prepare(quint64 number) {
    delete s_next;
    s_next = new Offered(number);
}

void desktop_add(const char *type, const char *bytes, qsizetype size) {
    const QByteArrayView name(type);
    const QByteArray data(bytes, size);
    if (name.startsWith("image/")) {
        // Every app can read this one, whatever the format was.
        QBuffer buffer;
        buffer.setData(data);
        buffer.open(QIODevice::ReadOnly);
        QImageReader reader(&buffer);
        reader.setDecideFormatFromContent(true);
        if (const QImage image = reader.read(); !image.isNull())
            s_next->setImageData(image);
        s_next->setData(QString::fromUtf8(type), data);
    } else if (name == "text/uri-list") {
        QList<QUrl> urls;
        for (const QByteArray &line : data.split('\n'))
            if (const QByteArray url = line.trimmed(); !url.isEmpty() && !url.startsWith('#'))
                urls << QUrl::fromEncoded(url);
        s_next->setUrls(urls);
    } else if (name == "text/plain;charset=utf-8") {
        s_next->setText(QString::fromUtf8(data));
    } else if (name == "text/html") {
        s_next->setHtml(QString::fromUtf8(data));
    } else if (name == "text/rtf") {
        s_next->setData(QStringLiteral("text/rtf"), data);
#ifdef Q_OS_WIN
        s_next->setData(QStringLiteral("application/x-qt-windows-mime;value=\"Rich Text Format\""), data);
#endif
    }
}

void desktop_offer(bool secret) {
    if (secret)
        markSecret(s_next);
    QGuiApplication::clipboard()->setMimeData(std::exchange(s_next, nullptr));
}

void desktop_remember() { rememberWindow(); }
void desktop_restore() { restoreWindow(); }
int desktop_window() { return int(rememberedWindow()); }
void desktop_paste() { pressPaste(); }
bool desktop_may_paste() { return mayPaste(); }

int desktop_shortcut(int keys, bool force) {
    return int(setShortcut(keys, force, [] { s_calls.shortcut(); }));
}

void desktop_start_traffic() { startTraffic(); }
void desktop_read_traffic(void *to, Sink sink) {
    const QByteArray text = json(readTraffic());
    sink(to, text.constData(), text.size());
}
void desktop_stop_traffic() { stopTraffic(); }

void desktop_release_shortcut() { releaseShortcut(); }

void desktop_shelf_shortcut(int keys) {
    watchShelfKey(keys, [] { s_calls.picked(7); }); // see `picked` in desktop.rs
}

/// Call this on the thread of the interface after so many milliseconds.
void desktop_later(int milliseconds, void (*call)()) { QTimer::singleShot(milliseconds, Qt::PreciseTimer, qApp, call); }
}

/// The icon of a program or of a file, from the system.
QIcon systemIcon(const QString &name) {
    static QFileIconProvider provider;
    return QFileInfo::exists(name) ? provider.icon(QFileInfo(name)) : QIcon();
}
