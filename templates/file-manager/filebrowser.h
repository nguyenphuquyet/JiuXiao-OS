#pragma once

#include <QObject>
#include <QString>
#include <QVariantList>

class FileBrowser final : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString currentPath READ currentPath NOTIFY changed)
    Q_PROPERTY(QVariantList entries READ entries NOTIFY changed)
    Q_PROPERTY(QString message READ message NOTIFY changed)

public:
    explicit FileBrowser(QObject *parent = nullptr);

    QString currentPath() const { return m_path; }
    QVariantList entries() const { return m_entries; }
    QString message() const { return m_message; }

    Q_INVOKABLE void open(int index);
    Q_INVOKABLE void up();
    Q_INVOKABLE void home();
    Q_INVOKABLE void root();
    Q_INVOKABLE void reload();

signals:
    void changed();

private:
    void setPath(const QString &path);

    QString m_path;
    QVariantList m_entries;
    QString m_message;
};

