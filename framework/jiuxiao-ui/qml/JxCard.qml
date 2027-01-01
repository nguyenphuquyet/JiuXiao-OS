import QtQuick

// Borderless content card; children are stacked vertically.
Rectangle {
    default property alias content: column.data
    implicitWidth: column.implicitWidth + 32
    implicitHeight: column.implicitHeight + 32
    radius: JiuXiaoTokens.radiusCard
    color: JiuXiaoTokens.cardFill
    Column {
        id: column
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 16 }
        spacing: 8
    }
}
