#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>

extern "C" const char *harmony_greeting();

class RustBridge final : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString greeting READ greeting CONSTANT)

public:
    explicit RustBridge(QObject *parent = nullptr) : QObject(parent) {}

    QString greeting() const
    {
        return QString::fromUtf8(harmony_greeting());
    }
};

int main(int argc, char *argv[])
{
    QGuiApplication app(argc, argv);
    QCoreApplication::setOrganizationName(QStringLiteral("{{name}}"));
    QCoreApplication::setApplicationName(QStringLiteral("{{slug}}"));
    QQuickStyle::setStyle(QStringLiteral("Basic"));

    RustBridge bridge;
    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty(QStringLiteral("rust"), &bridge);
    engine.loadFromModule(QStringLiteral("HarmonyApp"), QStringLiteral("Main"));
    if (engine.rootObjects().isEmpty())
        return 1;
    return app.exec();
}

#include "main.moc"

