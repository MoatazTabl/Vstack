// Shows Popup.qml and passes messages between it and the Rust side. No decisions are made here.
#include "ui.h"

#include <QAbstractListModel>
#include <QDateTime>
#include <QElapsedTimer>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QFile>
#include <QFileInfo>
#include <QIcon>
#include <QImageReader>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeDatabase>
#include <QPainterPath>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickView>
#include <QRasterWindow>
#include <QResource>
#include <QPainter>
#include <QTimer>
#include <cmath>

extern "C" {
// Provided by Rust.
char *vstack_call(const char *request);
void vstack_free(char *text);
void vstack_wake();
int vstack_picture(const char *id);
}

/// The clips of the list. Only what changed is touched, so the rest can move to its new place.
class Rows : public QAbstractListModel {
    Q_OBJECT
    Q_PROPERTY(int count READ count NOTIFY changed)
    /// Grows with every change.
    Q_PROPERTY(int revision MEMBER m_revision NOTIFY changed)

public:
    int count() const { return m_rows.size(); }
    int rowCount(const QModelIndex &parent = {}) const override { return parent.isValid() ? 0 : count(); }
    QVariant data(const QModelIndex &index, int) const override { return m_rows.value(index.row()); }
    QHash<int, QByteArray> roleNames() const override { return {{Qt::UserRole, "copy"}}; }
    Q_INVOKABLE QVariantMap get(int index) const { return m_rows.value(index); }
    Q_INVOKABLE int indexOf(const QString &id) const {
        for (int i = 0; i < count(); ++i)
            if (idOf(m_rows[i]) == id)
                return i;
        return -1;
    }

    void update(const QVariantList &list) {
        QList<QVariantMap> rows;
        QSet<QString> ids;
        for (const QVariant &row : list) {
            rows << row.toMap();
            ids << idOf(rows.last());
        }
        for (int last = count() - 1; last >= 0; --last) {
            int first = last;
            while (first >= 0 && !ids.contains(idOf(m_rows[first])))
                --first;
            if (first < last) {
                beginRemoveRows({}, first + 1, last);
                m_rows.remove(first + 1, last - first);
                endRemoveRows();
                last = first;
            }
        }
        for (int i = 0; i < rows.size(); ++i) {
            const int old = i < count() && idOf(m_rows[i]) == idOf(rows[i]) ? i : indexOf(idOf(rows[i]));
            if (old < 0) {
                beginInsertRows({}, i, i);
                m_rows.insert(i, rows[i]);
                endInsertRows();
                continue;
            }
            if (old != i) {
                beginMoveRows({}, old, old, {}, i);
                m_rows.move(old, i);
                endMoveRows();
            }
            if (m_rows[i] != rows[i]) {
                m_rows[i] = rows[i];
                emit dataChanged(index(i), index(i));
            }
        }
        ++m_revision;
        emit changed();
    }

signals:
    void changed();

private:
    static QString idOf(const QVariantMap &row) { return row.value(QStringLiteral("id")).toString(); }
    QList<QVariantMap> m_rows;
    int m_revision = 0;
};

/// Notices the mouse on the screens where the popup isn't.
class OtherScreen : public QRasterWindow {
    Q_OBJECT

signals:
    void entered(QPointF point);
    void left();
    void clicked();

protected:
    void paintEvent(QPaintEvent *) override {
        QPainter painter(this);
        painter.setCompositionMode(QPainter::CompositionMode_Source);
        painter.fillRect(QRect({}, size()), Qt::transparent);
    }
    bool event(QEvent *event) override {
        if (event->type() == QEvent::Enter)
            emit entered(static_cast<QEnterEvent *>(event)->position());
        else if (event->type() == QEvent::MouseMove)
            emit entered(static_cast<QMouseEvent *>(event)->position());
        else if (event->type() == QEvent::Leave)
            emit left();
        else if (event->type() == QEvent::MouseButtonPress)
            emit clicked();
        return QRasterWindow::event(event);
    }
};

class Ui : public QObject {
    Q_OBJECT
    Q_PROPERTY(Rows *rows READ rows CONSTANT)
    Q_PROPERTY(bool blurs READ blurs NOTIFY blursChanged)

public:
    explicit Ui(QQuickView *view) : m_view(view) {
        view->installEventFilter(this);
        connect(view, &QWindow::activeChanged, this, [this] {
            // Something else took the keyboard.
            if (m_shown && !m_moving && m_view->isActive())
                m_active = true;
            else if (m_shown && !m_moving && m_active)
                emit interrupted();
        });
        connect(view, &QWindow::visibleChanged, this, [this](bool visible) {
            if (m_shown && !m_moving && !visible)
                emit interrupted(); // the screen was unplugged
        });
    }

    Rows *rows() { return &m_rows; }
    bool blurs() const { return m_blurs; }

    /// Ask the Rust side something, or tell it.
    Q_INVOKABLE QVariant call(const QVariantMap &request) {
        const QByteArray json = QJsonDocument(QJsonObject::fromVariantMap(request)).toJson(QJsonDocument::Compact);
        char *reply = vstack_call(json.constData());
        const QVariant value = QJsonDocument::fromJson(reply).toVariant();
        vstack_free(reply);
        return value;
    }

    /// Draw once, without keys or clicks. The first time takes long, and nobody should wait for it.
    Q_INVOKABLE void warmUp() {
        takeKeys(m_view, false);
        m_view->setFlag(Qt::WindowTransparentForInput, true);
        moveToScreen(m_view, nullptr);
        connect(m_view, &QQuickWindow::frameSwapped, this, &Ui::coolDown,
                Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection));
        m_warming = true;
        m_view->show();
    }
    Q_INVOKABLE void coolDown() {
        if (!m_warming)
            return;
        m_warming = false;
        m_view->hide();
        m_view->setFlag(Qt::WindowTransparentForInput, false);
        takeKeys(m_view, true);
        emit warm();
    }

    Q_INVOKABLE void show() {
        m_clock.start();
        m_blurs = canBlur();
        emit blursChanged();
        m_held.clear();
        m_active = false;
        m_shown = true;
        const auto screens = QGuiApplication::screens();
        if (screens.size() > 1) {
            // The mouse can be on any of them. The popup comes once one tells where it is.
            for (QScreen *screen : screens)
                watch(screen);
        } else {
            moveToScreen(m_view, nullptr);
            m_view->show();
        }
    }

    Q_INVOKABLE void hide() {
        m_shown = false;
        m_view->hide();
        qDeleteAll(m_others);
        m_others.clear();
    }

    /// Show the popup on the screen with this name, or on the one that is in use.
    Q_INVOKABLE void showOn(const QString &name) {
        QScreen *screen = nullptr;
        for (QScreen *candidate : QGuiApplication::screens())
            if (candidate->name() == name)
                screen = candidate;
        m_moving = true;
        m_active = false;
        m_view->hide();
        moveToScreen(m_view, screen);
        // It would only hear its size from KDE after this.
        m_view->resize((screen ? screen : m_view->screen())->size());
        m_view->show();
        m_moving = false;
    }
    Q_INVOKABLE bool isVisible() const { return m_view->isVisible(); }

    /// Blur what is behind these panels: x, y, width, height and radius of each.
    Q_INVOKABLE void blur(const QVariantList &panels) {
        QRegion region;
        for (const QVariant &panel : panels) {
            const QVariantList values = panel.toList();
            const auto number = [&](int index) { return qRound(values.value(index).toReal()); };
            const int x = number(0), y = number(1), w = number(2), h = number(3), r = number(4);
            // Regions only have straight edges, so the corners are made of thin strips.
            region += QRect(x, y + r, w, h - 2 * r);
            for (int row = 0; row < r; ++row) {
                const qreal up = r - row - 0.5;
                const int inset = std::ceil(r - std::sqrt(r * r - up * up));
                region += QRect(x + inset, y + row, w - 2 * inset, 1);
                region += QRect(x + inset, y + h - 1 - row, w - 2 * inset, 1);
            }
        }
        if (region != m_region) {
            m_region = region;
            blurBehind(m_view, region);
        }
    }

    /// Show beside the mouse that something was copied. `place` is on the whole desktop.
    Q_INVOKABLE void showDrop(QPointF place) {
        QScreen *screen = QGuiApplication::screenAt(place.toPoint());
        if (!screen)
            return;
        if (!m_drop) {
            m_drop = new QQuickView(m_view->engine(), nullptr);
            m_drop->setColor(Qt::transparent);
            m_drop->setFlag(Qt::WindowTransparentForInput, true);
            m_drop->setSource(QUrl(QStringLiteral("qrc:/Drop.qml")));
        }
        m_drop->hide();
        // Below and right of the pointer, or on the other side at the edge of the screen.
        const QSize size = m_drop->size(), space = screen->size();
        QPoint at = place.toPoint() - screen->geometry().topLeft() + QPoint(6, 2);
        if (at.x() + size.width() > space.width())
            at.rx() -= size.width() + 12;
        if (at.y() + size.height() > space.height())
            at.ry() -= size.height() + 4;
        placeOnScreen(m_drop, screen, at);
        m_drop->show();
        QMetaObject::invokeMethod(m_drop->rootObject(), "play");
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack-kde: drop at %d,%d of %s", at.x(), at.y(), qPrintable(screen->name()));
    }
    Q_INVOKABLE void hideDrop() { m_drop->hide(); }

    /// Show what the next paste gives, or `{done: count}` for a moment, or nothing if it is null.
    Q_INVOKABLE void showNext(const QVariant &next) {
        const QVariantMap shown = next.toMap();
        if (shown.isEmpty()) {
            if (nextVisible())
                QMetaObject::invokeMethod(m_next->rootObject(), "hide");
            return;
        }
        if (!m_next) {
            m_next = new QQuickView(m_view->engine(), nullptr);
            m_next->setColor(Qt::transparent);
            m_next->setSource(QUrl(QStringLiteral("qrc:/Next.qml")));
        }
        // The window is larger than the pill, for the drop. Clicks beside the pill go to what is below.
        const bool done = shown.contains(QStringLiteral("done"));
        m_next->setMask(done ? QRect(0, 0, 1, 1) : QRect(20, 8, 300, 50));
        QMetaObject::invokeMethod(m_next->rootObject(), "show", Q_ARG(QVariant, shown));
        if (nextVisible())
            return;
        QScreen *screen = m_view->screen(); // where it was started
        placeOnScreen(m_next, screen, QPoint((screen->size().width() - m_next->width()) / 2, 8));
        m_next->show();
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack-kde: pill shown");
    }
    Q_INVOKABLE bool nextVisible() const { return m_next && m_next->isVisible(); }
    Q_INVOKABLE void hideNext() {
        m_next->hide();
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack-kde: pill hidden");
    }

    /// Whether no key is down. Keys that are would reach the app that is pasted into.
    Q_INVOKABLE bool keysUp() const {
        return m_held.isEmpty() && QGuiApplication::queryKeyboardModifiers() == Qt::NoModifier;
    }
    Q_INVOKABLE bool shiftDown() const { return QGuiApplication::queryKeyboardModifiers() & Qt::ShiftModifier; }
    /// How often a held key repeated since the last time.
    Q_INVOKABLE int takeRepeats() { return std::exchange(m_repeats, 0); }

    /// The next picture is the first one with the popup. Tells when, for tests.
    Q_INVOKABLE void placed() {
        if (!qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            return;
        connect(m_view, &QQuickWindow::beforeSynchronizing, this, [] {
            qInfo("vstack-kde: popup placed at %lld", QDateTime::currentMSecsSinceEpoch());
        }, Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection));
        connect(m_view, &QQuickWindow::frameSwapped, this, [this] {
            qInfo("vstack-kde: popup drawn after %.1f ms", m_clock.nsecsElapsed() / 1e6);
        }, Qt::SingleShotConnection);
    }

    void deliver(const QVariantMap &message) {
        if (const auto rows = message.constFind(QStringLiteral("rows")); rows != message.constEnd()) {
            emit rowsComing();
            m_rows.update(rows->toList());
        }
        emit received(message);
    }

    bool eventFilter(QObject *object, QEvent *event) override {
        if (event->type() == QEvent::KeyPress || event->type() == QEvent::KeyRelease) {
            const auto *key = static_cast<QKeyEvent *>(event);
            if (key->isAutoRepeat())
                ++m_repeats;
            else if (event->type() == QEvent::KeyPress)
                m_held << key->nativeScanCode();
            else
                m_held.remove(key->nativeScanCode());
        }
        return QObject::eventFilter(object, event);
    }

signals:
    void warm();
    void blursChanged();
    /// The list is about to change.
    void rowsComing();
    void received(const QVariantMap &message);
    void interrupted();
    /// The user clicked on another screen.
    void dismissed();
    /// The user clicked on what the next paste gives.
    void nextClicked();
    /// The mouse is at this point of another screen, or not any more if there is no name.
    void elsewhere(const QString &screen, QPointF point);

private:
    void watch(QScreen *screen) {
        auto *other = new OtherScreen;
        QSurfaceFormat format;
        format.setAlphaBufferSize(8);
        other->setFormat(format);
        coverScreen(other, false);
        moveToScreen(other, screen);
        const QString name = screen->name();
        connect(other, &OtherScreen::entered, this, [this, name](QPointF point) { emit elsewhere(name, point); });
        connect(other, &OtherScreen::left, this, [this] { emit elsewhere({}, {}); });
        connect(other, &OtherScreen::clicked, this, &Ui::dismissed, Qt::QueuedConnection);
        m_others << other;
        other->show();
    }

    QQuickView *m_view, *m_drop = nullptr, *m_next = nullptr;
    Rows m_rows;
    QList<OtherScreen *> m_others;
    QRegion m_region;
    QSet<quint32> m_held;
    QElapsedTimer m_clock;
    int m_repeats = 0;
    bool m_blurs = false, m_shown = false, m_moving = false, m_active = false, m_warming = false;
};

/// The soft shadow of a panel, with a hole where the panel is: that is see-through. The picture is
/// for a panel of 400 by 400, and is stretched in the middle.
class Shadow : public QQuickImageProvider {
public:
    Shadow() : QQuickImageProvider(Image) {}
    QImage requestImage(const QString &, QSize *size, const QSize &) override {
        const int left = 60, top = 34, bottom = 92, panel = 400;
        QImage image(panel + 2 * left, panel + top + bottom, QImage::Format_ARGB32_Premultiplied);
        const auto covered = [](qreal at) { return 1 / (1 + std::exp(-1.7 * at / 30)); }; // almost a bell curve's
        const auto along = [&](qreal at) { return covered(at) - covered(at - panel); };
        for (int y = 0; y < image.height(); ++y)
            for (int x = 0; x < image.width(); ++x) {
                const qreal alpha = 0.5 * along(x + 0.5 - left) * along(y + 0.5 - top - 28);
                // It has to end inside the picture, or its edge would show.
                image.setPixelColor(x, y, QColor(5, 9, 14, qMax(0, int((alpha - 0.012) * 255))));
            }
        QPainter painter(&image);
        painter.setRenderHint(QPainter::Antialiasing);
        painter.setCompositionMode(QPainter::CompositionMode_DestinationOut);
        painter.setPen(Qt::NoPen);
        painter.setBrush(Qt::black);
        painter.drawRoundedRect(QRectF(left + 0.5, top + 0.5, panel - 1, panel - 1), 23.5, 23.5);
        painter.end();
        if (size)
            *size = image.size();
        return image;
    }
};

/// Copied images, and files that are images. The name is "thumb/", "fit/" or "full/", and then "clip/" with
/// the id of the clip, or "file/" with a path. Qt asks on a thread of its own.
class Pictures : public QQuickImageProvider {
public:
    Pictures() : QQuickImageProvider(Image, ForceAsynchronousImageLoading) {}
    QImage requestImage(const QString &id, QSize *size, const QSize &wanted) override {
        const QString name = QUrl::fromPercentEncoding(id.toUtf8());
        const QString how = name.section(u'/', 0, 0), where = name.section(u'/', 1, 1), what = name.section(u'/', 2);
        QFile file;
        if (where == u"clip") {
            const int opened = vstack_picture(what.toUtf8().constData());
            if (opened < 0 || !file.open(opened, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle))
                return {};
        } else {
            file.setFileName(what);
            if (!QFileInfo(what).isFile() || !file.open(QIODevice::ReadOnly))
                return {};
        }
        QImageReader reader(&file);
        reader.setDecideFormatFromContent(true);
        reader.setAutoTransform(true);
        QSize full = reader.size();
        const bool turned = reader.transformation() & QImageIOHandler::TransformationRotate90;
        if (turned)
            full.transpose(); // the way it is shown
        const bool isThumb = how == u"thumb";
        QSize target = full;
        if (isThumb && wanted.isValid())
            target = full.scaled(wanted, Qt::KeepAspectRatioByExpanding);
        else if (const QSize most = how == u"full" || !wanted.isValid() ? QSize(4096, 4096) : wanted;
                 full.width() > most.width() || full.height() > most.height())
            target = full.scaled(most, Qt::KeepAspectRatio);
        if (full.isValid() && target != full)
            reader.setScaledSize((turned ? target.transposed() : target).expandedTo(QSize(1, 1)));
        QImage image = reader.read();
        if (isThumb && !image.isNull())
            image = rounded(image, wanted.isValid() ? wanted : image.size());
        if (size)
            *size = image.size();
        return image;
    }

private:
    /// The middle of it, with round corners.
    static QImage rounded(const QImage &image, const QSize &size) {
        QImage thumb(size, QImage::Format_ARGB32_Premultiplied);
        thumb.fill(Qt::transparent);
        QPainter painter(&thumb);
        painter.setRenderHint(QPainter::Antialiasing);
        QPainterPath path;
        const qreal radius = size.width() * 9 / 28.0;
        path.addRoundedRect(QRectF({}, size), radius, radius);
        QBrush brush(image);
        brush.setTransform(QTransform::fromTranslate((size.width() - image.width()) / 2, (size.height() - image.height()) / 2));
        painter.fillPath(path, brush);
        return thumb;
    }
};

/// The icons of apps, by name or by path, and of files by "mime:" and their name.
class AppIcons : public QQuickImageProvider {
public:
    AppIcons() : QQuickImageProvider(Pixmap) {}
    QPixmap requestPixmap(const QString &id, QSize *size, const QSize &wanted) override {
        const QString name = QUrl::fromPercentEncoding(id.toUtf8());
        QIcon icon = name.startsWith(u'/') ? QIcon(name) : QIcon::fromTheme(name);
        if (name.startsWith(u"mime:")) {
            const QMimeType type = QMimeDatabase().mimeTypeForFile(name.sliced(5), QMimeDatabase::MatchExtension);
            icon = QIcon::fromTheme(type.iconName(), QIcon::fromTheme(type.genericIconName()));
        }
        QPixmap picture = icon.pixmap(wanted.isValid() ? wanted : QSize(32, 32), 1.0);
        if (picture.isNull()) { // nothing, or Qt would complain
            picture = QPixmap(1, 1);
            picture.fill(Qt::transparent);
        }
        if (size)
            *size = picture.size();
        return picture;
    }
};

static Ui *s_ui;

extern "C" {

/// Load the interface. `resources` are the files in ui.qrc, and must stay in memory.
bool ui_init(const uchar *resources) {
    static int argc = 1;
    static char name[] = "vstack-kde", *argv[] = {name, nullptr};
    prepareSystem();
    qputenv("QT_ASSUME_STDERR_HAS_CONSOLE", "1"); // or it writes to the journal by itself
    QGuiApplication::setDesktopFileName(QStringLiteral("io.github.MoatazTabl.Vstack"));
    auto *app = new QGuiApplication(argc, argv);
    startSystem();
    QGuiApplication::setQuitOnLastWindowClosed(false);
    if (!QResource::registerResource(resources))
        return false;
    for (const char *font : {"InterVariable", "JetBrainsMono-Medium", "NotoSansArabic-Regular", "NotoSansArabic-Medium"})
        QFontDatabase::addApplicationFont(QStringLiteral(":/fonts/%1.ttf").arg(QLatin1String(font)));
    QFontDatabase::addApplicationFallbackFontFamily(QChar::Script_Arabic, QStringLiteral("Noto Sans Arabic"));

    auto *view = new QQuickView;
    s_ui = new Ui(view);
    qmlRegisterSingletonInstance("Vstack", 1, 0, "Ui", s_ui);
    view->engine()->addImageProvider(QStringLiteral("vstack"), new Shadow);
    view->engine()->addImageProvider(QStringLiteral("app"), new AppIcons);
    view->engine()->addImageProvider(QStringLiteral("picture"), new Pictures);
    view->setColor(Qt::transparent);
    view->setResizeMode(QQuickView::SizeRootObjectToView);
    view->setPersistentGraphics(true);
    view->setPersistentSceneGraph(true);
    coverScreen(view, true);
    view->setSource(QUrl(QStringLiteral("qrc:/Popup.qml")));
    QObject::connect(app, &QCoreApplication::aboutToQuit, view, [view] { delete view; });
    for (const QQmlError &error : view->errors())
        qWarning("vstack-kde: %s", qPrintable(error.toString()));
    return view->status() == QQuickView::Ready;
}

int ui_run() { return QCoreApplication::exec(); }

/// Pass a message on to Popup.qml. Only from the thread of `ui_run`.
void ui_send(const char *json) { s_ui->deliver(QJsonDocument::fromJson(json).toVariant().toMap()); }

/// Call `vstack_wake` soon, on the thread of `ui_run`. From any thread.
void ui_wake() { QMetaObject::invokeMethod(s_ui, vstack_wake, Qt::QueuedConnection); }
}

#include "ui.moc"
