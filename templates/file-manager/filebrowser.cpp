#include "filebrowser.h"

#include <QDateTime>
#include <QDir>
#include <QFileInfo>
#include <QStandardPaths>

FileBrowser::FileBrowser(QObject *parent) : QObject(parent)
{
    const QString home = QStandardPaths::writableLocation(QStandardPaths::HomeLocation);
    setPath(home.isEmpty() ? QDir::rootPath() : home);
}

void FileBrowser::setPath(const QString &path)
{
    QDir dir(path);
    if (!dir.exists()) {
        m_message = QStringLiteral("Not a directory: %1").arg(path);
        emit changed();
        return;
    }
    m_path = dir.absolutePath();
    m_entries.clear();
    const QFileInfoList children = dir.entryInfoList(
        QDir::AllEntries | QDir::NoDotAndDotDot,
        QDir::DirsFirst | QDir::Name | QDir::IgnoreCase);
    for (const QFileInfo &info : children) {
        QVariantMap entry;
        entry.insert(QStringLiteral("name"), info.fileName());
        entry.insert(QStringLiteral("path"), info.absoluteFilePath());
        entry.insert(QStringLiteral("isDir"), info.isDir());
        entry.insert(QStringLiteral("size"), info.isDir() ? QString() : QStringLiteral("%1 KB").arg((info.size() + 1023) / 1024));
        entry.insert(QStringLiteral("modified"), info.lastModified().toString(QStringLiteral("yyyy-MM-dd HH:mm")));
        m_entries.append(entry);
    }
    m_message = QStringLiteral("%1 items").arg(m_entries.size());
    emit changed();
}

void FileBrowser::open(int index)
{
    if (index < 0 || index >= m_entries.size())
        return;
    const QVariantMap entry = m_entries.at(index).toMap();
    if (entry.value(QStringLiteral("isDir")).toBool()) {
        setPath(entry.value(QStringLiteral("path")).toString());
    } else {
        m_message = QStringLiteral("Selected file: %1").arg(entry.value(QStringLiteral("name")).toString());
        emit changed();
    }
}

void FileBrowser::up()
{
    QDir dir(m_path);
    if (dir.cdUp())
        setPath(dir.absolutePath());
}

void FileBrowser::home()
{
    const QString home = QStandardPaths::writableLocation(QStandardPaths::HomeLocation);
    setPath(home.isEmpty() ? QDir::rootPath() : home);
}

void FileBrowser::root()
{
    setPath(QDir::rootPath());
}

void FileBrowser::reload()
{
    setPath(m_path);
}

