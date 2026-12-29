#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>

#include "settingsbackend.h"

int main(int argc, char *argv[])
{
    QGuiApplication app(argc, argv);
    QCoreApplication::setOrganizationName(QStringLiteral("JiuXiao"));
    QCoreApplication::setApplicationName(QStringLiteral("{{slug}}"));
    QQuickStyle::setStyle(QStringLiteral("Basic"));

    SettingsBackend backend;
    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty(QStringLiteral("settings"), &backend);
    engine.loadFromModule(QStringLiteral("JiuXiaoApp"), QStringLiteral("Main"));
    if (engine.rootObjects().isEmpty())
        return 1;
    return app.exec();
}

