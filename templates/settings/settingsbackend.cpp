#include "settingsbackend.h"

#include <algorithm>

SettingsBackend::SettingsBackend(QObject *parent)
    : QObject(parent), m_settings(QStringLiteral("JiuXiao"), QStringLiteral("{{slug}}"))
{
}

bool SettingsBackend::darkMode() const
{
    return m_settings.value(QStringLiteral("appearance/darkMode"), false).toBool();
}

void SettingsBackend::setDarkMode(bool value)
{
    m_settings.setValue(QStringLiteral("appearance/darkMode"), value);
    emit changed();
}

bool SettingsBackend::notifications() const
{
    return m_settings.value(QStringLiteral("notifications/enabled"), true).toBool();
}

void SettingsBackend::setNotifications(bool value)
{
    m_settings.setValue(QStringLiteral("notifications/enabled"), value);
    emit changed();
}

bool SettingsBackend::reduceMotion() const
{
    return m_settings.value(QStringLiteral("appearance/reduceMotion"), false).toBool();
}

void SettingsBackend::setReduceMotion(bool value)
{
    m_settings.setValue(QStringLiteral("appearance/reduceMotion"), value);
    emit changed();
}

int SettingsBackend::textScale() const
{
    return std::clamp(m_settings.value(QStringLiteral("appearance/textScale"), 100).toInt(), 80, 150);
}

void SettingsBackend::setTextScale(int value)
{
    m_settings.setValue(QStringLiteral("appearance/textScale"), std::clamp(value, 80, 150));
    emit changed();
}

