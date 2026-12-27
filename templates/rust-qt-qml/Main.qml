import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    width: 860
    height: 580
    visible: true
    title: "{{name}}"
    color: "#f3f6fb"

    ColumnLayout {
        anchors.centerIn: parent
        spacing: 14

        Label {
            text: "{{name}}"
            font.pixelSize: 30
            font.weight: Font.DemiBold
            Layout.alignment: Qt.AlignHCenter
        }
        Label {
            text: rust.greeting
            color: "#3b82f6"
            font.pixelSize: 17
            Layout.alignment: Qt.AlignHCenter
        }
        Label {
            text: "QML calls a Qt object; the Qt object calls a Rust static library."
            color: "#657082"
            Layout.alignment: Qt.AlignHCenter
        }
    }
}

