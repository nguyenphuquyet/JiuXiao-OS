import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: window
    width: 820
    height: 560
    visible: true
    title: "{{name}}"
    color: "#f3f6fb"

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
            text: "Created with jiuxiao create"
            color: "#5b6472"
            Layout.alignment: Qt.AlignHCenter
        }
        Button {
            text: "Close"
            Layout.alignment: Qt.AlignHCenter
            onClicked: window.close()
        }
    }
}

