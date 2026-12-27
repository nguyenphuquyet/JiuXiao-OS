#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>

#include "filebrowser.h"

int main(int argc, char *argv[])
{
    QGuiApplication app(argc, argv);
    QCoreApplication::setOrganizationName(QStringLiteral("{{name}}"));
    QCoreApplication::setApplicationName(QStringLiteral("{{slug}}"));
    QQuickStyle::setStyle(QStringLiteral("Basic"));

    FileBrowser browser;
    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty(QStringLiteral("files"), &browser);
    engine.loadFromModule(QStringLiteral("HarmonyApp"), QStringLiteral("Main"));
    if (engine.rootObjects().isEmpty())
        return 1;
    return app.exec();
}

