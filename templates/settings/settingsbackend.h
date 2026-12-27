#pragma once

#include <QObject>
#include <QSettings>

class SettingsBackend final : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool darkMode READ darkMode WRITE setDarkMode NOTIFY changed)
    Q_PROPERTY(bool notifications READ notifications WRITE setNotifications NOTIFY changed)
    Q_PROPERTY(bool reduceMotion READ reduceMotion WRITE setReduceMotion NOTIFY changed)
    Q_PROPERTY(int textScale READ textScale WRITE setTextScale NOTIFY changed)

public:
    explicit SettingsBackend(QObject *parent = nullptr);

    bool darkMode() const;
    void setDarkMode(bool value);
    bool notifications() const;
    void setNotifications(bool value);
    bool reduceMotion() const;
    void setReduceMotion(bool value);
    int textScale() const;
    void setTextScale(int value);

signals:
    void changed();

private:
    QSettings m_settings;
};

