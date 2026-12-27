import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: window
    width: 1120
    height: 720
    visible: true
    title: "{{name}}"
    color: "#f4f7fb"

    header: ToolBar {
        height: 52
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 16
            spacing: 8

            ToolButton {
                text: "↑"
                ToolTip.text: "Parent folder"
                ToolTip.visible: hovered
                onClicked: files.up()
            }
            ToolButton {
                text: "⟳"
                ToolTip.text: "Reload"
                ToolTip.visible: hovered
                onClicked: files.reload()
            }
            Label {
                Layout.fillWidth: true
                text: files.currentPath
                elide: Text.ElideMiddle
                font.pixelSize: 15
                font.weight: Font.DemiBold
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.preferredWidth: 220
            Layout.fillHeight: true
            color: "#e9eef6"

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 14
                spacing: 6
                Label {
                    text: "Places"
                    color: "#5a6473"
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                    Layout.bottomMargin: 6
                }
                Button {
                    text: "Home"
                    flat: true
                    Layout.fillWidth: true
                    onClicked: files.home()
                }
                Button {
                    text: "Filesystem"
                    flat: true
                    Layout.fillWidth: true
                    onClicked: files.root()
                }
                Item { Layout.fillHeight: true }
                Label {
                    text: "Qt/QDir scaffold"
                    color: "#7a8493"
                    font.pixelSize: 11
                }
            }
        }

        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: files.entries
            boundsBehavior: Flickable.StopAtBounds

            delegate: Rectangle {
                required property var modelData
                required property int index
                width: list.width
                height: 50
                color: index % 2 === 0 ? "#ffffff" : "#f8fafd"

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 18
                    anchors.rightMargin: 22
                    spacing: 12
                    Label {
                        text: modelData.isDir ? "▸" : "▢"
                        color: "#3b82f6"
                        font.pixelSize: 18
                    }
                    Label {
                        text: modelData.name
                        Layout.fillWidth: true
                        elide: Text.ElideRight
                        font.pixelSize: 14
                    }
                    Label {
                        text: modelData.size
                        color: "#7a8493"
                        font.pixelSize: 12
                    }
                    Label {
                        text: modelData.modified
                        color: "#7a8493"
                        font.pixelSize: 12
                    }
                }

                MouseArea {
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: files.open(index)
                }
            }
        }
    }

    footer: Rectangle {
        height: 36
        color: "#eef2f8"
        Label {
            anchors.verticalCenter: parent.verticalCenter
            anchors.left: parent.left
            anchors.leftMargin: 16
            text: files.message
            color: "#5a6473"
            font.pixelSize: 12
        }
    }
}

