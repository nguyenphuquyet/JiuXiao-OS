#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickStyle>

int main(int argc, char *argv[])
{
    QGuiApplication app(argc, argv);
    QCoreApplication::setOrganizationName(QStringLiteral("{{name}}"));
    QCoreApplication::setApplicationName(QStringLiteral("{{slug}}"));

    // Use the cross-platform Basic style as the starting point. A JiuXiao
    // style package is not shipped yet; do not pretend it is.
    QQuickStyle::setStyle(QStringLiteral("Basic"));

    QQmlApplicationEngine engine;
    engine.loadFromModule(QStringLiteral("JiuXiaoApp"), QStringLiteral("Main"));
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }
    return app.exec();
}

