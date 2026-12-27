import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: window
    width: 980
    height: 660
    visible: true
    title: "{{name}}"
    color: settings.darkMode ? "#171a21" : "#f4f7fb"
    property color textColor: settings.darkMode ? "#f2f5fa" : "#1c2430"
    property color mutedColor: settings.darkMode ? "#a8b1c0" : "#657082"
    property color panelColor: settings.darkMode ? "#202532" : "#ffffff"
    property int section: 0

    header: ToolBar {
        height: 52
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 18
            anchors.rightMargin: 18
            Label {
                text: "{{name}}"
                font.pixelSize: 17
                font.weight: Font.DemiBold
                Layout.fillWidth: true
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.preferredWidth: 220
            Layout.fillHeight: true
            color: settings.darkMode ? "#1c2130" : "#e9eef6"

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 14
                spacing: 4
                Label {
                    text: "Settings"
                    color: window.mutedColor
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                    Layout.bottomMargin: 8
                }
                Repeater {
                    model: ["Appearance", "Notifications", "Motion"]
                    delegate: Button {
                        required property string modelData
                        required property int index
                        text: modelData
                        flat: true
                        highlighted: window.section === index
                        Layout.fillWidth: true
                        onClicked: window.section = index
                    }
                }
                Item { Layout.fillHeight: true }
                Label {
                    text: "Application-local QSettings"
                    color: window.mutedColor
                    font.pixelSize: 11
                    wrapMode: Text.WordWrap
                }
            }
        }

        StackLayout {
            currentIndex: window.section
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: 26

            ColumnLayout {
                spacing: 18
                Label {
                    text: "Appearance"
                    color: window.textColor
                    font.pixelSize: 24
                    font.weight: Font.DemiBold
                }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 150
                    color: window.panelColor
                    radius: 16
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 18
                        RowLayout {
                            Layout.fillWidth: true
                            Label {
                                text: "Dark mode"
                                color: window.textColor
                                Layout.fillWidth: true
                            }
                            Switch {
                                checked: settings.darkMode
                                onToggled: settings.darkMode = checked
                            }
                        }
                        Label {
                            text: "Text size " + settings.textScale + "%"
                            color: window.mutedColor
                        }
                        Slider {
                            Layout.fillWidth: true
                            from: 80
                            to: 150
                            stepSize: 5
                            value: settings.textScale
                            onMoved: settings.textScale = Math.round(value)
                        }
                    }
                }
                Item { Layout.fillHeight: true }
            }

            ColumnLayout {
                spacing: 18
                Label {
                    text: "Notifications"
                    color: window.textColor
                    font.pixelSize: 24
                    font.weight: Font.DemiBold
                }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 86
                    color: window.panelColor
                    radius: 16
                    RowLayout {
                        anchors.fill: parent
                        anchors.margins: 18
                        Label {
                            text: "Allow application notifications"
                            color: window.textColor
                            Layout.fillWidth: true
                        }
                        Switch {
                            checked: settings.notifications
                            onToggled: settings.notifications = checked
                        }
                    }
                }
                Item { Layout.fillHeight: true }
            }

            ColumnLayout {
                spacing: 18
                Label {
                    text: "Motion"
                    color: window.textColor
                    font.pixelSize: 24
                    font.weight: Font.DemiBold
                }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 86
                    color: window.panelColor
                    radius: 16
                    RowLayout {
                        anchors.fill: parent
                        anchors.margins: 18
                        Label {
                            text: "Reduce motion"
                            color: window.textColor
                            Layout.fillWidth: true
                        }
                        Switch {
                            checked: settings.reduceMotion
                            onToggled: settings.reduceMotion = checked
                        }
                    }
                }
                Item { Layout.fillHeight: true }
            }
        }
    }
}

