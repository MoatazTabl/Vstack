// Shows Popup.qml and passes messages between it and the Rust side. No decisions are made here.
#include "ui.h"

#include <QAbstractListModel>
#include <QBuffer>
#include <QDateTime>
#include <QDir>
#include <QProcess>
#include <QStringDecoder>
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
#include <QLocale>
#include <QPainterPath>
#include <QPointer>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickPaintedItem>
#include <QQuickView>
#include <QRasterWindow>
#include <QRegularExpression>
#include <QResource>
#include <QPainter>
#include <QTimer>
#include <QTranslator>
#include <algorithm>
#include <cmath>
#ifdef __GLIBC__
#include <malloc.h>
#endif

extern "C" {
// Provided by Rust.
char *vstack_call(const char *request);
void vstack_free(char *text);
void vstack_wake();
int vstack_picture(const char *id);
size_t vstack_thumbnail(const char *id, uint8_t *to, size_t room);
void vstack_keep_thumbnail(const char *id, const uint8_t *picture, size_t size);
}

/// A name in a folder that nothing has yet: "name.zip", then "name 2.zip".
static QString unused(const QString &folder, const QString &base, const QString &end) {
    QString path = folder + u'/' + base + end;
    for (int number = 2; QFileInfo::exists(path); ++number)
        path = folder + u'/' + base + u' ' + QString::number(number) + end;
    return path;
}

/// What the name of an image ends with, by its first bytes. Empty for anything else.
static QString imageEnd(const QByteArray &bytes) {
    if (bytes.startsWith("\x89PNG"))
        return QStringLiteral(".png");
    if (bytes.startsWith("\xff\xd8\xff"))
        return QStringLiteral(".jpg");
    if (bytes.startsWith("GIF8"))
        return QStringLiteral(".gif");
    if (bytes.startsWith("RIFF") && bytes.mid(8, 4) == "WEBP")
        return QStringLiteral(".webp");
    if (bytes.mid(4, 8) == "ftypavif")
        return QStringLiteral(".avif");
    if (bytes.startsWith("BM"))
        return QStringLiteral(".bmp");
    return {};
}

/// The app around the modules. Vstack is the one for the clipboard.
static const char *const appName = "Toolbelt";

/// The texts in Arabic, and in English those with a number. `crates/logic/src/words.rs` reads the same files.
class Words : public QTranslator {
public:
    void read(bool arabic) {
        m_isArabic = arabic;
        QFile file(arabic ? QStringLiteral(":/ar.json") : QStringLiteral(":/en.json"));
        if (file.open(QIODevice::ReadOnly))
            m_words = QJsonDocument::fromJson(file.readAll()).object().toVariantHash();
    }
    bool isEmpty() const override { return false; }
    QString translate(const char *, const char *text, const char *, int number) const override {
        const auto found = m_words.constFind(QString::fromUtf8(text));
        if (found == m_words.constEnd())
            return {};
        const bool isSame = found->typeId() == QMetaType::QString;
        const QString word = isSame ? found->toString() : found->toList().value(form(number)).toString();
        return m_isArabic ? fromRight(word) : word;
    }

private:
    /// Keep the order of values and names in Latin letters.
    static QString fromRight(QString text) {
        static const QRegularExpression value(QStringLiteral("(%[1-9])"));
        text.replace(value, QStringLiteral("\u2068\\1\u2069"));
        return text.at(0).unicode() < 128 && text.at(0).isLetter() ? QChar(0x200f) + text : text;
    }

    int form(int number) const {
        const int end = number % 100;
        if (number == 1 || !m_isArabic)
            return number == 1 ? 0 : 1;
        return number == 2 ? 1 : end >= 3 && end <= 10 ? 2 : end >= 11 ? 3 : 4;
    }

    QVariantHash m_words;
    bool m_isArabic = false;
};

/// The clips of the list. There may be thousands, so the views only get those around the visible ones.
/// Only what changed is touched, so the rest can move to its new place.
class Rows : public QAbstractListModel {
    Q_OBJECT
    /// Of all clips.
    Q_PROPERTY(int count READ count NOTIFY changed)
    /// With the headings of the days.
    Q_PROPERTY(int height MEMBER m_height NOTIFY changed)
    /// Grows with every change.
    Q_PROPERTY(int revision MEMBER m_revision NOTIFY changed)

public:
    int count() const { return m_all.size(); }
    int rowCount(const QModelIndex &parent = {}) const override { return parent.isValid() ? 0 : m_rows.size(); }
    QVariant data(const QModelIndex &index, int) const override { return m_rows.value(index.row()); }
    QHash<int, QByteArray> roleNames() const override { return {{Qt::UserRole, "copy"}}; }
    Q_INVOKABLE QVariantMap get(int index) const { return m_all.value(index); }
    Q_INVOKABLE int indexOf(const QString &id) const { return find(m_all, id); }

    /// The height of a clip with the gap below it, and of a heading.
    Q_INVOKABLE void setSizes(int pitch, int heading) {
        m_pitch = pitch;
        m_heading = heading;
    }
    Q_INVOKABLE int top(int index) const { return m_tops.value(index); }
    /// The first clip that starts at this height or below, or `count` if there is none.
    Q_INVOKABLE int firstFrom(int y) const { return std::lower_bound(m_tops.begin(), m_tops.end(), y) - m_tops.begin(); }
    /// The clip at this height, or -1 for a heading or below the last one.
    Q_INVOKABLE int at(int y) const {
        const int index = firstFrom(y + 1) - 1;
        return index >= 0 && y < m_tops[index] + m_pitch ? index : -1;
    }
    /// The first clip of the next day in the list, or of this one, or of the day before if it is that already.
    Q_INVOKABLE int otherDay(int index, bool next) const {
        const int step = next ? 1 : -1;
        for (index += step; index > 0 && index < count() - 1; index += step)
            if (!dayAt(index).isEmpty())
                break;
        return qBound(0, index, qMax(0, count() - 1));
    }
    /// The headings, for tests.
    QStringList days() const {
        QStringList days;
        for (int i = 0; i < count(); ++i)
            if (!dayAt(i).isEmpty())
                days << dayAt(i);
        return days;
    }

    /// The names of days are in another language now.
    void rename() {
        m_withDays = false;
        QVariantList none;
        const bool withDays = std::exchange(m_hadDays, false);
        update(none, count(), 0, withDays);
    }

    /// The visible clips start here.
    Q_INVOKABLE void look(int y) {
        const int first = firstFrom(y);
        if ((first < m_from + Near && m_from > 0) || first > m_from + Window - 2 * Near)
            update(qMax(0, first - Window / 2));
    }

    /// The new clips come after as many as `before`, and `after` of them stay at the end.
    void update(const QVariantList &list, int before, int after, bool withDays) {
        const QList<QVariantMap> rest = m_all.last(after);
        m_all.resize(before);
        for (const QVariant &row : list)
            m_all << row.toMap();
        m_all << rest;
        const QDate today = QDate::currentDate();
        const bool again = withDays != m_withDays || today != m_today;
        m_withDays = m_hadDays = withDays;
        m_today = today;
        place(again ? 0 : before);
        update(qBound(0, m_from, qMax(0, count() - Window)));
        ++m_revision;
        emit changed();
    }

signals:
    void changed();

private:
    static constexpr int Window = 160, Near = 30;

    static QString idOf(const QVariantMap &row) { return row.value(QStringLiteral("id")).toString(); }
    static int find(const QList<QVariantMap> &rows, const QString &id) {
        for (int i = 0; i < rows.size(); ++i)
            if (idOf(rows[i]) == id)
                return i;
        return -1;
    }
    QString dayAt(int index) const { return m_all[index].value(QStringLiteral("day")).toString(); }

    /// Nothing for today, and if the time isn't known.
    static QString dayOf(qint64 seconds, QDate today) {
        const QDate date = QDateTime::fromSecsSinceEpoch(seconds).date();
        const qint64 ago = date.daysTo(today);
        if (seconds <= 0 || ago <= 0)
            return {};
        if (ago == 1)
            return QCoreApplication::translate("", "Yesterday");
        const char *format = ago < 7 ? "dddd" : date.year() == today.year() ? "dddd, d MMMM" : "d MMMM yyyy";
        return QLocale().toString(date, QLatin1String(format));
    }

    /// Tell each clip from this one on where it is, and which day starts there.
    void place(int from) {
        QString last;
        for (int i = from - 1; i >= 0 && last.isEmpty(); --i)
            last = dayAt(i);
        m_tops.resize(from);
        int y = from ? m_tops.last() + m_pitch : 0;
        for (int i = from; i < count(); ++i) {
            const qint64 used = std::as_const(m_all)[i].value(QStringLiteral("used")).toLongLong();
            QString day = m_withDays ? dayOf(used, m_today) : QString();
            if (day == last)
                day.clear();
            else if (!day.isEmpty())
                last = day;
            if (!day.isEmpty())
                y += m_heading;
            set(i, QStringLiteral("day"), day);
            set(i, QStringLiteral("index"), i);
            set(i, QStringLiteral("top"), y);
            m_tops << y;
            y += m_pitch;
        }
        m_height = y;
    }
    void set(int index, const QString &name, const QVariant &value) {
        if (std::as_const(m_all)[index].value(name) != value)
            m_all[index].insert(name, value);
    }

    /// Give the views the clips from this one on.
    void update(int from) {
        m_from = from;
        const QList<QVariantMap> rows = m_all.mid(from, Window);
        QSet<QString> ids;
        for (const QVariantMap &row : rows)
            ids << idOf(row);
        for (int last = m_rows.size() - 1; last >= 0; --last) {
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
            const int old = i < m_rows.size() && idOf(m_rows[i]) == idOf(rows[i]) ? i : find(m_rows, idOf(rows[i]));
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
    }

    /// All of them, and those that the views have: from `m_from` on.
    QList<QVariantMap> m_all, m_rows;
    QList<int> m_tops;
    QDate m_today;
    bool m_withDays = false, m_hadDays = false;
    int m_from = 0, m_height = 0, m_pitch = 0, m_heading = 0, m_revision = 0;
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

/// Tell when something happened, for tests that ask for it. Rust does the same.
static void trace(const char *what) {
    if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
        qInfo("vstack: %s at %lld", what, QDateTime::currentMSecsSinceEpoch());
}

/// Small and blurred, which is all that glass needs. A box three times is almost a bell curve.
QImage blurred(const QImage &image) {
    QImage small = image.scaled(qMax(1, image.width() / 3), qMax(1, image.height() / 3), Qt::IgnoreAspectRatio, Qt::SmoothTransformation)
                       .convertToFormat(QImage::Format_RGB32);
    constexpr int radius = 2;
    const auto pass = [](const QRgb *from, QRgb *to, int count, int step) {
        int red = 0, green = 0, blue = 0;
        const auto add = [&](int at, int sign) {
            const QRgb color = from[qBound(0, at, count - 1) * step];
            red += sign * qRed(color), green += sign * qGreen(color), blue += sign * qBlue(color);
        };
        for (int at = -radius; at <= radius; ++at)
            add(at, 1);
        for (int at = 0; at < count; ++at) {
            constexpr int all = 2 * radius + 1;
            to[at * step] = qRgb(red / all, green / all, blue / all);
            add(at + radius + 1, 1);
            add(at - radius, -1);
        }
    };
    QImage other(small.size(), small.format());
    const int line = small.bytesPerLine() / 4;
    for (int round = 0; round < 3; ++round) {
        auto *here = reinterpret_cast<QRgb *>(small.bits()), *there = reinterpret_cast<QRgb *>(other.bits());
        for (int y = 0; y < small.height(); ++y)
            pass(here + y * line, there + y * line, small.width(), 1);
        for (int x = 0; x < small.width(); ++x)
            pass(there + x, here + x, small.height(), line);
    }
    return small;
}

/// Thick glass with round edges: it bends what is behind it there, and has a rim that catches the light. It is only
/// drawn again when something about it changes.
class GlassPane : public QQuickPaintedItem {
    Q_OBJECT
    Q_PROPERTY(QColor tint MEMBER m_tint NOTIFY changed)
    Q_PROPERTY(qreal radius MEMBER m_radius NOTIFY changed)
    /// How wide the round edge is, and how far that bends, in pixels.
    Q_PROPERTY(qreal bezel MEMBER m_bezel NOTIFY changed)
    Q_PROPERTY(qreal bend MEMBER m_bend NOTIFY changed)
    /// How bright the rim is.
    Q_PROPERTY(qreal shine MEMBER m_shine NOTIFY changed)
    Q_PROPERTY(bool light MEMBER m_isLight NOTIFY changed)
    /// Whether to show the picture of what is behind it, and where it is on the screen.
    Q_PROPERTY(bool hasBehind MEMBER m_hasBehind NOTIFY hasBehindChanged)
    Q_PROPERTY(QPointF place MEMBER m_place NOTIFY changed)

public:
    explicit GlassPane(QQuickItem *parent = nullptr) : QQuickPaintedItem(parent) {
        connect(this, &GlassPane::changed, this, [this] { update(); });
        connect(this, &GlassPane::hasBehindChanged, this, [this] { update(); });
    }
    /// What is behind the popup on a screen of this size, only as long as that is open.
    static void lookThrough(const QImage &picture, QSizeF screen) {
        s_behind = picture;
        s_screen = screen;
    }

    void paint(QPainter *painter) override {
        const qreal scale = painter->deviceTransform().m11();
        const QSize size = (QSizeF(width(), height()) * scale).toSize();
        if (size.isEmpty() || scale <= 0)
            return;
        QImage image(size, QImage::Format_ARGB32_Premultiplied);
        const bool sees = m_hasBehind && !s_behind.isNull() && !s_screen.isEmpty();
        const QRgb plain = qPremultiply(m_tint.rgba());
        for (int y = 0; y < size.height(); ++y) {
            auto *line = reinterpret_cast<QRgb *>(image.scanLine(y));
            for (int x = 0; x < size.width(); ++x) {
                const float px = (x + 0.5f) / scale - width() / 2, py = (y + 0.5f) / scale - height() / 2;
                const float far = outside(px, py);
                line[x] = far >= 0.5f ? 0 : far <= -m_bezel && !sees ? plain : at(px, py, far, sees);
            }
        }
        painter->drawImage(QRectF(0, 0, width(), height()), image);
    }

signals:
    void changed();
    /// On its own, because the tint can depend on it.
    void hasBehindChanged();

private:
    struct Color {
        float r, g, b;
    };
    static float within(float value) { return qBound(0.0f, value, 1.0f); }
    static float step(float from, float to, float value) {
        const float part = within((value - from) / (to - from));
        return part * part * (3 - 2 * part);
    }

    /// How far this point, counted from the middle, is outside. Negative inside.
    float outside(float x, float y) const {
        const float dx = std::abs(x) - width() / 2 + m_radius, dy = std::abs(y) - height() / 2 + m_radius;
        const float ax = qMax(dx, 0.0f), ay = qMax(dy, 0.0f);
        return std::sqrt(ax * ax + ay * ay) + qMin(qMax(dx, dy), 0.0f) - m_radius;
    }

    /// What is behind this place of the screen.
    static Color behind(float x, float y) {
        const float px = qBound(0.0f, float(x / s_screen.width() * s_behind.width() - 0.5), float(s_behind.width() - 1));
        const float py = qBound(0.0f, float(y / s_screen.height() * s_behind.height() - 0.5), float(s_behind.height() - 1));
        const int left = px, top = py, right = qMin(left + 1, s_behind.width() - 1), low = qMin(top + 1, s_behind.height() - 1);
        const auto *above = reinterpret_cast<const QRgb *>(s_behind.constScanLine(top));
        const auto *below = reinterpret_cast<const QRgb *>(s_behind.constScanLine(low));
        const float fx = px - left, fy = py - top;
        const auto mix = [&](int (*part)(QRgb)) {
            return ((part(above[left]) * (1 - fx) + part(above[right]) * fx) * (1 - fy) +
                    (part(below[left]) * (1 - fx) + part(below[right]) * fx) * fy) / 255;
        };
        return {mix(qRed), mix(qGreen), mix(qBlue)};
    }

    /// The colour of a point that is `far` outside.
    QRgb at(float x, float y, float far, bool sees) const {
        float outX = outside(x + 1, y) - outside(x - 1, y) + 1e-5f, outY = outside(x, y + 1) - outside(x, y - 1) + 1e-5f;
        const float length = std::sqrt(outX * outX + outY * outY);
        outX /= length, outY /= length;
        const float edge = within(1 + far / m_bezel), slope = edge * edge * edge;
        Color color{m_tint.redF(), m_tint.greenF(), m_tint.blueF()};
        float alpha = m_tint.alphaF();
        if (sees) {
            const float fromX = m_place.x() + width() / 2 + x, fromY = m_place.y() + height() / 2 + y;
            const float shiftX = outX * slope * m_bend, shiftY = outY * slope * m_bend;
            Color seen = behind(fromX - shiftX, fromY - shiftY);
            if (shiftX != 0 || shiftY != 0) { // colours bend a little differently
                seen.r = behind(fromX - shiftX * 0.92f, fromY - shiftY * 0.92f).r;
                seen.b = behind(fromX - shiftX * 1.08f, fromY - shiftY * 1.08f).b;
            }
            const float gray = seen.r * 0.2126f + seen.g * 0.7152f + seen.b * 0.0722f;
            // What is written on it can always be read: it is never too bright, or never too dark.
            const float white = m_isLight ? within((0.74f - gray) / 0.74f) * 0.8f : 0;
            const auto stronger = [&](float part) { return gray + (part - gray) * 1.35f; };
            const float most = qMax(stronger(seen.r), qMax(stronger(seen.g), stronger(seen.b)));
            const float dim = m_isLight ? 1 : qMin(1.0f, 0.36f / qMax(qMax(gray, 0.62f * most), 0.001f));
            const auto mix = [&](float part, float tint) {
                part = stronger(part) * dim;
                part = within(part + (1 - part) * white);
                return part + (tint - part) * alpha;
            };
            color = {mix(seen.r, color.r), mix(seen.g, color.g), mix(seen.b, color.b)};
            alpha = 1;
        }
        // The light comes from the top left, and leaves at the bottom right.
        const float facing = outX * -0.5524f + outY * -0.8336f, thin = step(-2.2f, -0.6f, far);
        const float rim = thin * (0.16f + 0.84f * std::pow(std::abs(facing), 2.5f)) + slope * 0.16f * std::pow(std::abs(facing), 1.5f);
        const float shining = within(rim * m_shine);
        // A dark line below the rim makes it look thick.
        const float shade = 1 - step(0.55f, 1, edge) * (1 - thin) * 0.1f * m_shine * qMax(0.0f, -facing);
        const float cover = within(0.5f - far) * 255;
        const auto part = [&](float value) { return int((value * alpha * (1 - shining) + shining) * shade * cover + 0.5f); };
        return qRgba(part(color.r), part(color.g), part(color.b), int((alpha * (1 - shining) + shining) * cover + 0.5f));
    }

    static inline QImage s_behind;
    static inline QSizeF s_screen;
    QColor m_tint;
    QPointF m_place;
    qreal m_radius = 0, m_bezel = 1, m_bend = 0, m_shine = 0;
    bool m_isLight = false, m_hasBehind = false;
};

class Ui : public QObject {
    Q_OBJECT
    Q_PROPERTY(Rows *rows READ rows CONSTANT)
    /// Whether there is a picture of what is behind the popup, for `GlassPane`.
    Q_PROPERTY(bool behind MEMBER m_behind NOTIFY behindChanged)
    Q_PROPERTY(bool blurs READ blurs NOTIFY blursChanged)
    /// The names of the system and of its Meta key, for texts.
    Q_PROPERTY(QString system READ system CONSTANT)
    Q_PROPERTY(QString meta READ meta CONSTANT)
    Q_PROPERTY(QString control READ control CONSTANT)
    /// What the shelf shows.
    Q_PROPERTY(QVariantMap shelf MEMBER m_shownShelf NOTIFY shelfChanged)
    /// What is sent to other devices or comes from them, and which ones are there. See share.rs.
    Q_PROPERTY(QVariantMap share MEMBER m_share NOTIFY shareChanged)
    /// What someone wants to send to us.
    Q_PROPERTY(QVariantMap card MEMBER m_card NOTIFY cardChanged)
    /// What the settings window shows.
    Q_PROPERTY(QVariantMap settings MEMBER m_shownSettings NOTIFY settingsChanged)
    Q_PROPERTY(QVariantMap welcome MEMBER m_shownWelcome NOTIFY welcomeChanged)
    /// The global shortcut. See `Shortcut` in shortcut.rs.
    Q_PROPERTY(QVariantMap shortcut MEMBER m_shortcut NOTIFY shortcutChanged)
    Q_PROPERTY(QString appName READ name CONSTANT)
    /// What the network module measured last. See traffic.rs.
    Q_PROPERTY(QVariantMap traffic MEMBER m_traffic NOTIFY trafficChanged)
    /// What was used in some days, and the last speed test. See usage.rs and speed.rs.
    Q_PROPERTY(QVariantMap usage MEMBER m_usage NOTIFY usageChanged)
    Q_PROPERTY(QVariantMap speedTest MEMBER m_speedTest NOTIFY speedTestChanged)
    /// What the system module saw last, and why something could not be done to a program. See view.rs and act.rs.
    Q_PROPERTY(QVariantMap monitor MEMBER m_monitor NOTIFY monitorChanged)
    Q_PROPERTY(QVariantMap devices MEMBER m_devices NOTIFY devicesChanged)
    Q_PROPERTY(QVariantMap driveTest MEMBER m_driveTest NOTIFY driveTestChanged)
    Q_PROPERTY(QVariantMap autostart MEMBER m_autostart NOTIFY autostartChanged)
    Q_PROPERTY(QString trouble MEMBER m_trouble NOTIFY troubleChanged)
    /// In seconds, 0 if it lasts until the user resumes, below 0 if copies are saved.
    Q_PROPERTY(int paused MEMBER m_paused NOTIFY pausedChanged)
    /// The apps that can be excluded.
    Q_PROPERTY(QVariantList apps MEMBER m_apps NOTIFY appsChanged)
    /// Whether the next keys become the shortcut.
    Q_PROPERTY(bool recording MEMBER m_recording NOTIFY recordingChanged)

public:
    explicit Ui(QQuickView *view) : m_view(view) {
        QLocale::setDefault(QLocale::c());
        m_words.read(false);
        QCoreApplication::installTranslator(&m_words);
        view->installEventFilter(this);
        m_rest.setSingleShot(true);
        m_rest.setInterval(1000);
        connect(&m_rest, &QTimer::timeout, this, &Ui::shrink);
        m_tidy.setSingleShot(true);
        m_tidy.setInterval(2000);
        connect(&m_tidy, &QTimer::timeout, this, [this] {
            m_view->engine()->collectGarbage();
            giveBack();
        });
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
        // The strips at the edges come and go with the screens, and with whatever puts them above everything.
        m_edgeTimer.setInterval(2000);
        connect(&m_edgeTimer, &QTimer::timeout, this, [this] { placeEdges(canCover()); });
        const auto moveEdges = [this] {
            if (!m_edges.isEmpty()) {
                placeEdges(false);
                placeEdges(true);
            }
        };
        connect(qApp, &QGuiApplication::screenAdded, this, moveEdges);
        connect(qApp, &QGuiApplication::screenRemoved, this, moveEdges);
    }

    Rows *rows() { return &m_rows; }
    bool blurs() const { return m_blurs; }
    QString name() const { return QString::fromUtf8(appName); }
    QString system() const { return QString::fromUtf8(systemName); }
    QString meta() const { return modifierName(Qt::MetaModifier); }
    /// The key for shortcuts in apps.
    QString control() const { return modifierName(Qt::ControlModifier); }

    /// Ask the Rust side something, or tell it.
    Q_INVOKABLE QVariant call(const QVariantMap &request) {
        const QByteArray json = QJsonDocument(QJsonObject::fromVariantMap(request)).toJson(QJsonDocument::Compact);
        char *reply = vstack_call(json.constData());
        const QVariant value = QJsonDocument::fromJson(reply).toVariant();
        vstack_free(reply);
        return value;
    }

    /// Have all texts in Arabic, or in English.
    Q_INVOKABLE void speak(bool arabic) {
        if (arabic == m_isArabic)
            return;
        m_isArabic = arabic;
        // With the digits that sizes and versions have too.
        QLocale::setDefault(arabic ? QLocale(QStringLiteral("ar_AE")) : QLocale::c());
        m_words.read(arabic);
        m_view->engine()->retranslate();
        m_rows.rename();
        for (const auto &[window, title] : {std::pair{m_settings, "Vstack settings"}, {m_welcome, "Welcome to Vstack"}})
            if (window)
                window->setTitle(QCoreApplication::translate("", title));
        languageChanged();
    }

    /// The name of each screen.
    Q_INVOKABLE QString localPath(const QUrl &url) const {
        if (!url.isLocalFile() || (!url.host().isEmpty() && url.host() != QStringLiteral("localhost")))
            return {};
        QUrl local = url;
        local.setHost({});
        return local.toLocalFile();
    }

    Q_INVOKABLE QStringList screens() const {
        QStringList names;
        for (const QScreen *screen : QGuiApplication::screens())
            names << screen->name();
        return names;
    }

    Q_INVOKABLE QVariantList displays() const {
        QVariantList rows;
        for (const QScreen *screen : QGuiApplication::screens()) {
            const QSize pixels = screen->geometry().size() * screen->devicePixelRatio();
            rows << QVariantMap{
                {QStringLiteral("kind"), QStringLiteral("display")},
                {QStringLiteral("name"), screen->model().isEmpty() ? screen->name() : screen->model()},
                {QStringLiteral("connection"), screen->name()},
                {QStringLiteral("current"), screen->refreshRate() > 0 ? QStringLiteral("%1 Hz").arg(screen->refreshRate(), 0, 'g', 4) : QString()},
                {QStringLiteral("details"), QStringLiteral("%1 × %2").arg(pixels.width()).arg(pixels.height())},
            };
        }
        return rows;
    }

    /// Draw once, without keys or clicks. The first time takes long, and nobody should wait for it.
    Q_INVOKABLE void warmUp() {
        if (!canCover()) {
            QMetaObject::invokeMethod(this, &Ui::warm, Qt::QueuedConnection);
            return;
        }
        takeKeys(m_view, false);
        m_view->setFlag(Qt::WindowTransparentForInput, true);
        moveToScreen(m_view, nullptr);
        connect(m_view, &QQuickWindow::frameSwapped, this, &Ui::coolDown,
                Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection));
        m_warming = true;
        trace("warm-up began");
        m_view->show();
        trace("warm-up shown");
    }
    Q_INVOKABLE void coolDown() {
        endShrinking();
        if (!m_warming)
            return;
        m_warming = false;
        trace("warm-up ended");
        m_view->hide();
        m_view->setFlag(Qt::WindowTransparentForInput, false);
        takeKeys(m_view, true);
        m_rest.start();
        emit warm();
    }

    /// `name` is the screen that the user wants it on, or empty for the one with the mouse.
    Q_INVOKABLE void show(const QString &name) {
        m_clock.start();
        m_blurs = canBlur();
        emit blursChanged();
        m_held.clear();
        m_active = false;
        m_shown = true;
        m_rest.stop();
        if (!mousePlace())
            connect(m_view, &QQuickWindow::frameSwapped, this, &Ui::waiting,
                    Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection));
        const auto screens = QGuiApplication::screens();
        if (mousePlace()) {
            // `showOn` comes next.
        } else if (!name.isEmpty() && screens.size() > 1) {
            showOn(name);
            // They only tell that the mouse isn't on that one.
            if (!coversOthers)
                watchOthers();
        } else if (screens.size() > 1) {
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
        m_rest.start();
        forgetPicture();
        forgetOthers();
    }

    void forgetPicture() {
        ++m_asked;
        if (std::exchange(m_behind, false)) {
            GlassPane::lookThrough({}, {});
            emit behindChanged();
        }
    }

    /// Show the popup on the screen with this name, or on the one that is in use.
    Q_INVOKABLE void showOn(const QString &name, bool glass = false) {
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
#ifdef Q_OS_WIN
        // Capture before the overlay is visible, including when it moves to a different screen.
        forgetPicture();
        if (glass)
            lookBehind();
#else
        Q_UNUSED(glass);
#endif
        m_view->show();
        m_moving = false;
        if (coversOthers)
            watchOthers();
    }
    Q_INVOKABLE bool isVisible() const { return m_view->isVisible(); }

    /// Get the picture for `behind`. It is gone when the popup closes.
    Q_INVOKABLE void lookBehind() {
        const int asked = ++m_asked;
        const QSizeF size = m_view->screen()->size();
        ::lookBehind(m_view->screen(), [this, asked, size](const QImage &image) {
            if (asked != m_asked || image.isNull())
                return;
            GlassPane::lookThrough(image, size);
            m_behind = false; // so all of them are drawn again
            emit behindChanged();
            m_behind = true;
            emit behindChanged();
        });
    }
    /// Blur what is behind these panels: x, y, width, height and radius of each.
    Q_INVOKABLE void blur(const QVariantList &panels) {
        QList<Panel> areas;
        for (const QVariant &panel : panels) {
            const QVariantList values = panel.toList();
            const auto number = [&](int index) { return qRound(values.value(index).toReal()); };
            areas << Panel{QRect(number(0), number(1), number(2), number(3)), number(4), number(5)};
        }
        if (areas != m_blurred) {
            m_blurred = areas;
            blurBehind(m_view, areas);
        }
    }

    /// Show beside the mouse that something was copied. `place` is on the whole desktop.
    Q_INVOKABLE void showDrop(QPointF place) {
        place = mousePlace().value_or(place.toPoint());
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
            qInfo("vstack: drop at %d,%d of %s", at.x(), at.y(), qPrintable(screen->name()));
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
        // The list under the pill lets clicks through too. Where a mask also cuts off what is drawn, it has to be in it.
        QRegion mask(done ? QRect(0, 0, 1, 1) : QRect(20, 8, 300, 50));
        if (!done && !QGuiApplication::platformName().startsWith(QLatin1String("wayland")))
            mask += QRect(20, 64, 300, 236);
        m_next->setMask(mask);
        QMetaObject::invokeMethod(m_next->rootObject(), "show", Q_ARG(QVariant, shown));
        if (nextVisible())
            return;
        QScreen *screen = m_view->screen(); // where it was started
        placeOnScreen(m_next, screen, QPoint((screen->size().width() - m_next->width()) / 2, 8));
        m_next->show();
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack: pill shown");
    }
    /// Show the shelf, or change what an open one has. Null puts it away.
    Q_INVOKABLE void showShelf(const QVariant &shelf) {
        const QVariantMap shown = shelf.toMap();
        m_shownShelf = shown; // also tells the popup whether there is one
        emit shelfChanged();
        if (shown.value(QStringLiteral("edge")).toBool()) {
            m_edgeTimer.start();
            placeEdges(canCover());
        } else {
            m_edgeTimer.stop();
            placeEdges(false);
        }
        if (shown.isEmpty())
            return hideShelf();
        if (shown.value(QStringLiteral("done")).toBool())
            return hideShelf(); // what was dragged out was the last of it
        if (!shown.value(QStringLiteral("open")).toBool())
            return;
        // Where the user is: the window of ours that was clicked, or else the screen with the mouse.
        const QWindow *clicked = QGuiApplication::focusWindow();
        const auto place = mousePlace();
        QScreen *screen = clicked && clicked != m_shelf ? clicked->screen()
            : place ? QGuiApplication::screenAt(*place) : nullptr;
        openShelf(screen ? screen : QGuiApplication::primaryScreen());
    }
    Q_INVOKABLE void openShelfOn(const QString &name) {
        for (QScreen *screen : QGuiApplication::screens())
            if (screen->name() == name && !m_shownShelf.isEmpty())
                openShelf(screen);
    }
    Q_INVOKABLE void hideShelf() {
        if (!m_shelf || !m_shelf->isVisible())
            return;
        m_shelf->hide();
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack: shelf hidden");
    }
    /// What a look at a file shows: its size, when it changed, and how it starts if it is text.
    Q_INVOKABLE QVariantMap peek(const QString &path) const {
        const QFileInfo about(path);
        QString text;
        QFile file(path);
        if (about.isFile() && file.open(QIODevice::ReadOnly)) {
            const QByteArray start = file.read(20000);
            QStringDecoder utf8(QStringDecoder::Utf8);
            const QString read = utf8.decode(start);
            if (!start.contains('\0') && !utf8.hasError())
                text = read;
        }
        return {{QStringLiteral("size"), about.isFile() ? QLocale().formattedDataSize(about.size()) : QString()},
                {QStringLiteral("changed"), QLocale().toString(about.lastModified(), QLocale::ShortFormat)},
                {QStringLiteral("text"), text}};
    }
    /// A smaller or different copy of an image, in the shelf's folder. The original stays. Empty if that fails.
    Q_INVOKABLE QString convertImage(const QString &path, const QString &folder, QString format, int divide) const {
        QImageReader reader(path);
        reader.setAutoTransform(true); // how the camera was held
        if (format.isEmpty())
            format = reader.format() == "jpeg" ? QStringLiteral("jpg") : QStringLiteral("png");
        QImage image = reader.read();
        if (image.isNull() || folder.isEmpty())
            return {};
        if (divide > 1)
            image = image.scaled(image.size() / divide, Qt::KeepAspectRatio, Qt::SmoothTransformation);
        const bool isJpeg = format == u"jpg";
        if (isJpeg && image.hasAlphaChannel()) { // or what is clear turns black
            QImage white(image.size(), QImage::Format_RGB32);
            white.fill(Qt::white);
            QPainter(&white).drawImage(0, 0, image);
            image = white;
        }
        const QString base = QFileInfo(path).completeBaseName() + (divide > 1 ? QStringLiteral(" (small)") : QString());
        const QString out = unused(folder, base, u'.' + format);
        return image.save(out, isJpeg ? "JPEG" : "PNG", isJpeg ? 92 : -1) ? out : QString();
    }
    /// Pack these into one zip in the shelf's folder, with a program of the system. `shelfMade` or `shelfFailed` tells.
    Q_INVOKABLE void zip(const QStringList &paths, const QString &folder) {
        QMap<QString, QStringList> folders;
        QStringList names;
        QString only;
        for (const QString &path : paths) {
            const QFileInfo about(path);
            QString name = about.fileName();
            if (!about.exists() || name.isEmpty())
                continue;
            if (names.contains(name, Qt::CaseInsensitive))
                return emit shelfFailed(QStringLiteral("same"));
            names << name;
            only = about.completeBaseName();
            if (name.startsWith(u'-') || name.startsWith(u'@')) // or it would be taken for an order
                name.prepend(QStringLiteral("./"));
            folders[about.absolutePath()] << name;
        }
        if (folders.isEmpty() || folder.isEmpty())
            return emit shelfFailed(QStringLiteral("zip"));
        const QString out = unused(folder, names.size() == 1 && !only.isEmpty() ? only : QStringLiteral("Shelf"),
                                   QStringLiteral(".zip"));
        QList<std::pair<QString, QStringList>> runs;
#ifdef Q_OS_LINUX
        const QString program = QStringLiteral("zip");
        for (auto it = folders.constBegin(); it != folders.constEnd(); ++it)
            runs.append({it.key(), QStringList{QStringLiteral("-q"), QStringLiteral("-r"), out} + it.value()});
#else
        // Their tar writes zip too. On Windows another one may come first in the path.
        const QString program = QSysInfo::productType() == u"windows"
            ? qEnvironmentVariable("SystemRoot") + QStringLiteral("/System32/tar.exe") : QStringLiteral("/usr/bin/tar");
        QStringList arguments{QStringLiteral("-a"), QStringLiteral("-cf"), out};
        for (auto it = folders.constBegin(); it != folders.constEnd(); ++it)
            arguments += QStringList{QStringLiteral("-C"), it.key()} + it.value();
        runs.append({folder, arguments});
#endif
        pack(program, runs, out);
    }
    /// Write an image that was dropped as bytes. Empty if it isn't one, or can't be written.
    Q_INVOKABLE QString keepImage(const QByteArray &bytes, const QString &name, const QString &folder) const {
        const QString end = imageEnd(bytes);
        if (end.isEmpty() || folder.isEmpty())
            return {};
        static const QRegularExpression unfit(QStringLiteral("[\\\\/:*?\"<>|\\x00-\\x1f]"));
        QString base = QFileInfo(name).completeBaseName();
        base = base.replace(unfit, QStringLiteral("_")).left(80);
        while (base.startsWith(u'.') || base.startsWith(u'-'))
            base.remove(0, 1);
        const QString path = unused(folder, base.isEmpty() ? QStringLiteral("Image") : base, end);
        QFile file(path);
        if (!file.open(QIODevice::WriteOnly) || file.write(bytes) != bytes.size()) {
            file.remove();
            return {};
        }
        return path;
    }

    Q_INVOKABLE bool nextVisible() const { return m_next && m_next->isVisible(); }
    Q_INVOKABLE void hideNext() {
        m_next->hide();
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack: pill hidden");
    }

    /// Read fonts that only one design has.
    Q_INVOKABLE void loadFonts(const QStringList &names) {
        for (const QString &name : names)
            if (!std::exchange(m_fonts[name], true))
                QFontDatabase::addApplicationFont(QStringLiteral(":/fonts/%1.ttf").arg(name));
    }
    /// Whether windows are see-through. The popup does that by itself, because its panels change.
    Q_INVOKABLE void blurWindows(bool seeThrough) {
        m_seeThrough = seeThrough;
        for (QQuickView *window : {m_settings.data(), m_home.data(), m_welcome.data(), m_send.data()})
            if (window)
                blurWindow(window);
    }

    /// Open the settings if there is a token, which lets them come to the front. Otherwise only update them.
    Q_INVOKABLE void showSettings(const QVariantMap &settings) {
        if (m_blurs != canBlur()) {
            m_blurs = !m_blurs;
            emit blursChanged();
        }
        m_shownSettings = settings;
        emit settingsChanged();
        const QVariant token = settings.value(QStringLiteral("token"));
        if (token.typeId() == QMetaType::QString)
            showWindow(m_settings, "Settings", QCoreApplication::translate("", "Vstack settings"), token.toString());
    }
    /// Open the window with all modules.
    Q_INVOKABLE void showHome(const QString &token) { showWindow(m_home, "Home", name(), token); }
    Q_INVOKABLE void resizeHome() {
        if (m_home)
            blurWindow(m_home);
    }
    /// Open the window that sends something to a device.
    Q_INVOKABLE void showSend(const QString &token) {
        showWindow(m_send, "Send", QCoreApplication::translate("", "Send to a device"), token);
    }
    /// Show what someone wants to send to us, and how that goes, in a corner of the screen. Null puts it away.
    Q_INVOKABLE void showIncoming(const QVariant &card) {
        const QVariantMap shown = card.toMap();
        if (shown.isEmpty()) {
            if (m_incoming) {
                m_incoming->hide();
                m_incoming->deleteLater(); // it may be the one that called us
                m_incoming = nullptr;
                m_tidy.start();
            }
            return;
        }
        m_card = shown;
        emit cardChanged();
        if (m_incoming && m_incoming->isVisible())
            return;
        if (!m_incoming) {
            m_incoming = new QQuickView(m_view->engine(), nullptr);
            m_incoming->setColor(Qt::transparent);
            m_incoming->setTitle(QStringLiteral("Vstack"));
            m_incoming->setSource(QUrl(QStringLiteral("qrc:/Incoming.qml")));
            for (const QQmlError &error : m_incoming->errors())
                qWarning("vstack: %s", qPrintable(error.toString()));
            maskIncoming();
        }
        const auto place = mousePlace();
        QScreen *screen = place ? QGuiApplication::screenAt(*place) : nullptr;
        if (!screen)
            screen = QGuiApplication::primaryScreen();
        placeOnScreen(m_incoming, screen, QPoint(screen->size().width() - m_incoming->width(),
                                                   screen->availableGeometry().top() - screen->geometry().top()));
        m_incoming->show();
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack: Incoming shown");
    }
    /// Clicks beside the card go to what is below.
    Q_INVOKABLE void maskIncoming() {
        if (m_incoming && m_incoming->rootObject())
            m_incoming->setMask(m_incoming->rootObject()->property("area").toRectF().toRect());
    }
    /// Let the user choose files for a device. Returns false where something else has to ask.
    Q_INVOKABLE bool pickFiles(QWindow *window, const QString &device) {
        return ::pickFiles(window, false, [this, device](const QStringList &paths) {
            if (!paths.isEmpty())
                emit filesPicked(device, paths);
        });
    }
    /// Let the user choose the folder for what comes, or for one transfer if this isn't 0.
    Q_INVOKABLE void pickFolder(QWindow *window, qint64 id) {
        const bool asks = ::pickFiles(window, true, [this, id](const QStringList &paths) {
            if (!paths.isEmpty())
                call({{"do", "sharefolder"}, {"id", id}, {"path", paths.first()}});
        });
        if (!asks)
            call({{"do", "sharepickfolder"}, {"id", id}});
    }
    /// Show how Vstack works.
    Q_INVOKABLE void showWelcome(const QVariantMap &welcome) {
        m_shownWelcome = welcome;
        emit welcomeChanged();
        if (showWindow(m_welcome, "Welcome", QCoreApplication::translate("", "Welcome to Vstack"), {}))
            connect(m_welcome, &QQuickWindow::closing, this, &Ui::welcomed);
    }

    /// Ask for a new shortcut in this window. `recorded` tells which keys were pressed.
    Q_INVOKABLE void record(QWindow *window) {
        if (!window)
            return;
        const auto answer = [this](int key) {
            m_recording = false;
            emit recordingChanged();
            if (key)
                emit recorded(key);
        };
        recordKeys(window, answer);
        m_recording = true;
        emit recordingChanged();
    }
    Q_INVOKABLE void stopRecording() { ::stopRecording(); }
    /// What is on the keys of a shortcut, such as Meta and V.
    Q_INVOKABLE QStringList keyNames(int shortcut) const {
        const auto keys = QKeyCombination::fromCombined(shortcut);
        QStringList names;
        for (const auto modifier : {Qt::MetaModifier, Qt::ControlModifier, Qt::AltModifier, Qt::ShiftModifier})
            if (keys.keyboardModifiers() & modifier)
                names << modifierName(modifier);
        if (keys.key())
            names << QKeySequence(keys.key()).toString();
        return names;
    }

    QString modifierName(Qt::KeyboardModifier modifier) const { return QString::fromUtf8(::modifierName(modifier)); }
    /// The place on the keyboard of the key that was pressed or released last.
    Q_INVOKABLE int keyPlace() const { return m_place; }
    /// Where the mouse is: the name of the screen and the place on it. Null if only a window of ours can tell.
    Q_INVOKABLE QVariant mouse() const {
        const auto place = mousePlace();
        const QScreen *screen = place ? QGuiApplication::screenAt(*place) : nullptr;
        if (!screen)
            return QVariant::fromValue(nullptr);
        const QPoint at = *place - screen->geometry().topLeft();
        return QVariantMap{{QStringLiteral("screen"), screen->name()}, {QStringLiteral("x"), at.x()}, {QStringLiteral("y"), at.y()}};
    }

    /// Whether no key is down. Keys that are would reach the app that is pasted into.
    Q_INVOKABLE bool keysUp() const {
        return m_held.isEmpty() && QGuiApplication::queryKeyboardModifiers() == Qt::NoModifier;
    }
    Q_INVOKABLE bool shiftDown() const { return QGuiApplication::queryKeyboardModifiers() & Qt::ShiftModifier; }
    /// How often a held key repeated since the last time.
    Q_INVOKABLE int takeRepeats() { return std::exchange(m_repeats, 0); }

    /// Emits `token` once, even if KDE doesn't answer.
    Q_INVOKABLE void askForToken() {
        const int number = ++m_tokens;
        const auto answer = [this, number](const QString &token) {
            if (number == m_tokens) {
                ++m_tokens;
                emit this->token(token);
            }
        };
        askToken(m_view, answer);
        QTimer::singleShot(300, this, [answer] { answer({}); });
    }

    /// The popup is in its place, so draw it now. Qt would wait until the system has shown the last picture, which has
    /// nothing on it.
    Q_INVOKABLE void placed() {
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            measure();
        if (drawsItself) {
            QExposeEvent now(QRegion(QRect(QPoint(), m_view->size())));
            QCoreApplication::sendEvent(m_view, &now);
        }
    }
    /// Tell when the next picture is drawn, for tests.
    void measure() {
        qInfo("vstack: days: %s", qPrintable(m_rows.days().join(u'|')));
        connect(m_view, &QQuickWindow::beforeSynchronizing, this, [] {
            qInfo("vstack: popup placed at %lld", QDateTime::currentMSecsSinceEpoch());
        }, Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection));
        connect(m_view, &QQuickWindow::frameSwapped, this, [this] {
            qInfo("vstack: popup drawn after %.1f ms", m_clock.nsecsElapsed() / 1e6);
        }, Qt::SingleShotConnection);
        if (const qint64 pressed = std::exchange(m_pressed, 0)) {
            // On the thread that draws, or it would also measure what this one does after that.
            connect(m_view, &QQuickWindow::frameSwapped, this, [pressed] {
                const auto now = std::chrono::system_clock::now().time_since_epoch();
                const qint64 drawn = std::chrono::duration_cast<std::chrono::microseconds>(now).count();
                qInfo("vstack: first frame %.1f ms after the shortcut", (drawn - pressed) / 1e3);
            }, Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection));
        }
    }

    void deliver(const QVariantMap &message) {
        m_pressed = message.value(QStringLiteral("pressed"), m_pressed).toLongLong();
        if (const auto rows = message.constFind(QStringLiteral("rows")); rows != message.constEnd()) {
            emit rowsComing();
            m_rows.update(rows->toList(), message.value(QStringLiteral("before")).toInt(),
                          message.value(QStringLiteral("after")).toInt(), message.value(QStringLiteral("days")).toBool());
        }
        emit received(message);
    }

    bool eventFilter(QObject *object, QEvent *event) override {
        if (event->type() == QEvent::KeyPress || event->type() == QEvent::KeyRelease) {
            const auto *key = static_cast<QKeyEvent *>(event);
            m_place = ::keyPlace(*key);
            if (key->isAutoRepeat())
                ++m_repeats;
            else if (event->type() == QEvent::KeyPress)
                m_held << m_place;
            else
                m_held.remove(m_place);
        }
        return QObject::eventFilter(object, event);
    }

signals:
    /// A file that the shelf asked for is there, or couldn't be made.
    void shelfMade(const QString &path);
    void shelfFailed(const QString &what);
    void warm();
    /// The window is there, but not yet the place of the mouse.
    void waiting();
    void blursChanged();
    void behindChanged();
    void settingsChanged();
    void shelfChanged();
    void shareChanged();
    void cardChanged();
    void filesPicked(const QString &device, const QStringList &paths);
    void welcomeChanged();
    void shortcutChanged();
    void appsChanged();
    void trafficChanged();
    void usageChanged();
    void speedTestChanged();
    void monitorChanged();
    void devicesChanged();
    /// A scan ended, also one that found nothing new, which doesn't change `devices`.
    void devicesScanned();
    void driveTestChanged();
    void autostartChanged();
    void troubleChanged();
    void pausedChanged();
    void recordingChanged();
    void recorded(int key);
    /// The user closed what the first start shows.
    void welcomed();
    /// The list is about to change.
    void rowsComing();
    void received(const QVariantMap &message);
    void interrupted();
    /// What another program needs to come to the front. Empty if there is none.
    void token(const QString &token);
    /// The user clicked on another screen.
    void dismissed();
    /// The user clicked on what the next paste gives.
    void nextClicked();
    /// The mouse is at this point of another screen, or not any more if there is no name.
    void elsewhere(const QString &screen, QPointF point);

private:

    /// Show the shelf at the right side of this screen. An open one moves there.
    void openShelf(QScreen *screen) {
        if (!m_shelf) {
            m_shelf = new QQuickView(m_view->engine(), nullptr);
            m_shelf->setColor(Qt::transparent);
            m_shelf->setSource(QUrl(QStringLiteral("qrc:/Shelf.qml")));
            for (const QQmlError &error : m_shelf->errors())
                qWarning("vstack: %s", qPrintable(error.toString()));
        }
        if (m_shelf->isVisible()) {
            if (m_shelf->screen() == screen)
                return;
            m_shelf->hide(); // it is placed only when it appears
        }
        const QSize space = screen->size();
        placeOnScreen(m_shelf, screen, QPoint(space.width() - m_shelf->width() - 12, (space.height() - m_shelf->height()) / 2));
        m_shelf->show();
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack: shelf shown on %s", qPrintable(screen->name()));
    }

    /// A thin strip at the right edge of every screen, where something that is dragged there opens the shelf.
    void placeEdges(bool wanted) {
        if (!wanted) {
            qDeleteAll(m_edges);
            m_edges.clear();
            return;
        }
        if (!m_edges.isEmpty())
            return;
        for (QScreen *screen : QGuiApplication::screens()) {
            const QSize space = screen->size();
            auto *edge = new QQuickView(m_view->engine(), nullptr);
            edge->setColor(Qt::transparent);
            edge->setInitialProperties({{QStringLiteral("screenName"), screen->name()},
                                        {QStringLiteral("height"), space.height() * 3 / 5}});
            edge->setSource(QUrl(QStringLiteral("qrc:/Edge.qml")));
            for (const QQmlError &error : edge->errors())
                qWarning("vstack: %s", qPrintable(error.toString()));
            placeOnScreen(edge, screen, QPoint(space.width() - edge->width(), space.height() / 5));
            edge->show();
            m_edges << edge;
        }
    }

    /// Run these one after another, and tell about the file that they make.
    void pack(const QString &program, QList<std::pair<QString, QStringList>> runs, const QString &out) {
        if (runs.isEmpty())
            return emit shelfMade(out);
        const auto [folder, arguments] = runs.takeFirst();
        auto *process = new QProcess(this);
        process->setWorkingDirectory(folder);
        const auto fail = [this, process, out] {
            process->deleteLater();
            QFile::remove(out);
            emit shelfFailed(QStringLiteral("zip"));
        };
        connect(process, &QProcess::finished, this, [this, process, fail, program, runs, out](int code, QProcess::ExitStatus how) {
            if (how != QProcess::NormalExit || code != 0)
                return fail();
            process->deleteLater();
            pack(program, runs, out);
        });
        connect(process, &QProcess::errorOccurred, this, [fail](QProcess::ProcessError error) {
            if (error == QProcess::FailedToStart) // anything else also finishes
                fail();
        });
        process->start(program, arguments);
    }

    /// Open a window that is a panel, or bring it to the front. Returns whether it is new. Its file needs
    /// `area`, where the panel is in the window, and `radius`.
    bool showWindow(QPointer<QQuickView> &window, const char *file, const QString &title, const QString &token) {
        const bool isNew = !window;
        if (isNew) {
            window = new QQuickView(m_view->engine(), nullptr);
            window->setColor(Qt::transparent);
            window->setFlag(Qt::FramelessWindowHint, true);
            const bool home = &window == &m_home;
            if (home) {
                window->setFlag(Qt::WindowMaximizeButtonHint, true);
                window->setResizeMode(QQuickView::SizeRootObjectToView);
            }
            window->setTitle(title);
            window->setSource(QUrl(QStringLiteral("qrc:/%1.qml").arg(QLatin1String(file))));
            for (const QQmlError &error : window->errors())
                qWarning("vstack: %s", qPrintable(error.toString()));
            if (home) {
                window->setMinimumSize(QSize(900, 600));
            } else {
                window->setMinimumSize(window->size());
                window->setMaximumSize(window->size());
            }
            blurWindow(window);
            connect(window, &QQuickWindow::closing, window, &QObject::deleteLater);
            connect(window, &QObject::destroyed, &m_tidy, qOverload<>(&QTimer::start));
        }
        // KDE and others on Wayland want it there.
        if (!token.isEmpty())
            qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
        window->show();
        comeToFront(window);
        if (qEnvironmentVariableIsSet("VSTACK_DEBUG"))
            qInfo("vstack: %s shown", file);
        return isNew;
    }

    /// Give back what only the visible popup needs. Qt keeps pictures as large as the window, which is as large as
    /// the screen, until it draws the window in another size. So it is one pixel for a moment, which is see-through.
    void shrink() {
        if (m_shown || m_warming || m_shrinking)
            return;
        if (!drawsItself || !canCover() || QGuiApplication::screens().isEmpty())
            return giveBack();
        m_shrinking = true;
        m_view->setFlag(Qt::WindowTransparentForInput, true);
        m_view->resize(1, 1);
        placeOnScreen(m_view, m_view->screen(), {});
        connect(m_view, &QQuickWindow::frameSwapped, this, &Ui::endShrinking,
                Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection));
        m_view->show();
    }
    void endShrinking() {
        if (!std::exchange(m_shrinking, false))
            return;
        m_view->hide();
        m_view->setFlag(Qt::WindowTransparentForInput, false);
        coverScreen(m_view, true);
        m_view->resize(m_view->screen()->size());
        giveBack();
    }
    /// The memory that is free by now goes back to the system.
    static void giveBack() {
#ifdef __GLIBC__
        malloc_trim(0);
#endif
    }

    void blurWindow(QQuickView *window) {
        const auto *root = window->rootObject();
        QList<Panel> panels;
        // The window is larger than the panel, for the shadow. Clicks there go to what is below.
        if (root)
            window->setMask(root->property("area").toRectF().toRect());
        if (root && m_seeThrough)
            panels << Panel{root->property("area").toRectF().toRect(), root->property("radius").toInt(), root->property("bend").toInt()};
        blurBehind(window, panels);
    }

    void forgetOthers() {
        for (OtherScreen *other : std::exchange(m_others, {})) {
            other->hide();
            other->deleteLater(); // it may be the one that called us
        }
    }
    void watchOthers() {
        forgetOthers();
        for (QScreen *other : QGuiApplication::screens())
            if (other != m_view->screen())
                watch(other);
    }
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
    QPointer<QQuickView> m_settings, m_welcome, m_home, m_send, m_incoming;
    QPointer<QQuickView> m_shelf;
    QList<QQuickView *> m_edges;
    QTimer m_edgeTimer;
    QVariantMap m_shownShelf, m_share, m_card;
    QVariantMap m_shownSettings, m_shownWelcome, m_shortcut;
    QVariantMap m_traffic, m_usage, m_speedTest, m_monitor, m_devices, m_driveTest, m_autostart;
    QString m_trouble;
    int m_paused = -1;
    QVariantList m_apps;
    Rows m_rows;
    Words m_words;
    bool m_isArabic = false;
    QList<OtherScreen *> m_others;
    QList<Panel> m_blurred;
    int m_asked = 0;
    QHash<QString, bool> m_fonts;
    QSet<int> m_held;
    QElapsedTimer m_clock;
    /// Until the popup was closed for a moment, and won't be opened again at once.
    QTimer m_rest;
    /// Until the memory of a closed window is given back.
    QTimer m_tidy;
    /// When the shortcut was pressed, in microseconds since 1970, or 0.
    qint64 m_pressed = 0;
    int m_repeats = 0, m_tokens = 0, m_place = 0;
    bool m_recording = false, m_seeThrough = false, m_blurs = false, m_shown = false, m_moving = false, m_active = false, m_warming = false, m_shrinking = false, m_behind = false;
};

/// The soft shadow of a panel, with a hole where the panel is: that is see-through. The picture is
/// for a panel of 400 by 400, and is stretched in the middle.
class Shadow : public QQuickImageProvider {
public:
    Shadow() : QQuickImageProvider(Image) {}
    QImage requestImage(const QString &id, QSize *size, const QSize &) override {
        // The lines of an old screen: one of three rows.
        if (id.startsWith(u"lines")) {
            QImage lines(8, 3, QImage::Format_ARGB32_Premultiplied);
            lines.fill(Qt::transparent);
            for (int x = 0; x < lines.width(); ++x)
                lines.setPixelColor(x, 0, id.endsWith(u"dark") ? Qt::black : Qt::white);
            if (size)
                *size = lines.size();
            return lines;
        }
        if (id == u"dots" || id == u"grain") {
            const int side = id == u"dots" ? 2 : 96;
            QImage tile(side, side == 2 ? 1 : side, QImage::Format_ARGB32_Premultiplied);
            tile.fill(Qt::transparent);
            quint32 seed = 7;
            for (int y = 0; y < tile.height(); ++y)
                for (int x = 0; x < side; ++x) {
                    seed = seed * 1664525 + 1013904223;
                    const int gray = side == 2 ? 255 * (x == 0) : int(seed >> 27) < 16 ? 0 : 255;
                    tile.setPixelColor(x, y, QColor(gray, gray, gray, side == 2 ? 255 * (x == 0) : int(seed >> 24) % 22));
                }
            if (size)
                *size = tile.size();
            return tile;
        }
        const qreal radius = qMax(0.0, id.section(u'/', 1).toDouble() - 0.5);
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
        painter.drawRoundedRect(QRectF(left + 0.5, top + 0.5, panel - 1, panel - 1), radius, radius);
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
        const bool isThumb = how == u"thumb" && wanted.isValid();
        const bool isKept = isThumb && where == u"clip" && wanted.width() <= KEPT && wanted.height() <= KEPT;
        if (isKept)
            if (const QImage image = kept(what); !image.isNull())
                return finished(image, wanted, size);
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
        // Reading a small one is fast anyway.
        const bool keeps = isKept && qint64(full.width()) * full.height() > 500'000;
        QSize target = full;
        if (isThumb)
            target = full.scaled(keeps ? QSize(KEPT, KEPT) : wanted, Qt::KeepAspectRatioByExpanding);
        else if (const QSize most = how == u"full" || !wanted.isValid() ? QSize(4096, 4096) : wanted;
                 full.width() > most.width() || full.height() > most.height())
            target = full.scaled(most, Qt::KeepAspectRatio);
        if (full.isValid() && target != full)
            reader.setScaledSize((turned ? target.transposed() : target).expandedTo(QSize(1, 1)));
        QImage image = reader.read();
        if (keeps && !image.isNull()) {
            image = image.copy((image.width() - KEPT) / 2, (image.height() - KEPT) / 2, KEPT, KEPT);
            keep(what, image);
        }
        if (isThumb && !image.isNull())
            return finished(image, wanted, size);
        if (size)
            *size = image.size();
        return image;
    }

private:
    /// How wide and high the kept thumbnails are: enough for a screen at three times the size.
    static constexpr int KEPT = 96;

    static QImage kept(const QString &id) {
        QByteArray bytes(64 * 1024, Qt::Uninitialized);
        const size_t size = vstack_thumbnail(id.toUtf8().constData(), reinterpret_cast<uint8_t *>(bytes.data()), bytes.size());
        return QImage::fromData(QByteArrayView(bytes).first(size), "PNG");
    }

    static void keep(const QString &id, const QImage &image) {
        QByteArray bytes;
        QBuffer buffer(&bytes);
        if (buffer.open(QIODevice::WriteOnly) && image.save(&buffer, "PNG"))
            vstack_keep_thumbnail(id.toUtf8().constData(), reinterpret_cast<const uint8_t *>(bytes.constData()), bytes.size());
    }

    static QImage finished(const QImage &image, const QSize &wanted, QSize *size) {
        const QImage thumb =
            rounded(image.scaled(wanted, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation), wanted);
        if (size)
            *size = thumb.size();
        return thumb;
    }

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
        const bool program = id.startsWith(u"program/");
        const QString name = QUrl::fromPercentEncoding((program ? id.sliced(8) : id).toUtf8());
        QIcon icon = systemIcon(name);
        if (icon.isNull())
            icon = QIcon::fromTheme(name);
        if (name.startsWith(u"mime:")) {
            const QMimeType type = QMimeDatabase().mimeTypeForFile(name.sliced(5), QMimeDatabase::MatchExtension);
            icon = QIcon::fromTheme(type.iconName(), QIcon::fromTheme(type.genericIconName()));
        }
        const QSize target = wanted.isValid() ? wanted : QSize(32, 32);
        QPixmap picture = icon.pixmap(target, 1.0);
        if (program && picture.isNull()) {
            picture = QPixmap(target);
            picture.fill(Qt::transparent);
            QPainter painter(&picture);
            painter.setRenderHint(QPainter::Antialiasing);
            painter.scale(target.width() / 24.0, target.height() / 24.0);
            painter.setPen(Qt::NoPen);
            painter.setBrush(QColor(82, 101, 128));
            painter.drawRoundedRect(QRectF(2, 3, 20, 18), 4, 4);
            painter.setPen(QPen(Qt::white, 1.6, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
            painter.drawPolyline(QPolygonF{QPointF(7, 9), QPointF(10, 12), QPointF(7, 15)});
            painter.drawLine(QPointF(13, 15), QPointF(17, 15));
        }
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
    static char name[] = "vstack", *argv[] = {name, nullptr};
    auto *app = startSystem(argc, argv);
    QGuiApplication::setQuitOnLastWindowClosed(false);
    if (!QResource::registerResource(resources))
        return false;
    for (const char *font : {"InterVariable", "JetBrainsMono-Medium", "NotoSansArabic-Regular", "NotoSansArabic-Medium"})
        QFontDatabase::addApplicationFont(QStringLiteral(":/fonts/%1.ttf").arg(QLatin1String(font)));
    QFontDatabase::addApplicationFallbackFontFamily(QChar::Script_Arabic, QStringLiteral("Noto Sans Arabic"));

    if (drawsItself)
        QQuickWindow::setSceneGraphBackend(QStringLiteral("software"));
    auto *view = new QQuickView;
    s_ui = new Ui(view);
    qmlRegisterType<GlassPane>("Vstack", 1, 0, "GlassPane");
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
        qWarning("vstack: %s", qPrintable(error.toString()));
    return view->status() == QQuickView::Ready;
}

int ui_run() { return QCoreApplication::exec(); }

/// Pass a message on to Popup.qml. Only from the thread of `ui_run`.
void ui_send(const char *json) { s_ui->deliver(QJsonDocument::fromJson(json).toVariant().toMap()); }

bool ui_system_is_arabic() {
    const QStringList languages = QLocale::system().uiLanguages();
    return !languages.isEmpty() && QLocale(languages.first()).language() == QLocale::Arabic;
}
qint64 ui_today() { return QDate::currentDate().toJulianDay(); }
/// Call `vstack_wake` soon, on the thread of `ui_run`. From any thread.
void ui_wake() { QMetaObject::invokeMethod(s_ui, vstack_wake, Qt::QueuedConnection); }
}

#include "ui.moc"
