import QtCore
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts

// Asks for files the way any other application does, to test the dialog.
ApplicationWindow {
    width: 640; height: 420; visible: true
    title: "Thử chọn tệp"

    function show(label, value) { output.text = label + ":\n" + value }

    FileDialog {
        id: one
        nameFilters: ["Tất cả tệp (*)", "Ảnh (*.png *.jpg)"]
        onAccepted: show("Một tệp", selectedFile)
        onRejected: show("Kết quả", "Đã hủy")
    }
    FileDialog {
        id: many
        fileMode: FileDialog.OpenFiles
        onAccepted: show("Nhiều tệp", selectedFiles.join("\n"))
        onRejected: show("Kết quả", "Đã hủy")
    }
    FileDialog {
        id: save
        fileMode: FileDialog.SaveFile
        onAccepted: show("Lưu vào", selectedFile)
        onRejected: show("Kết quả", "Đã hủy")
    }
    FolderDialog {
        id: folder
        onAccepted: show("Thư mục", selectedFolder)
        onRejected: show("Kết quả", "Đã hủy")
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 20
        RowLayout {
            Button { text: "Chọn tệp"; onClicked: one.open() }
            Button { text: "Chọn nhiều tệp"; onClicked: many.open() }
            Button { text: "Chọn thư mục"; onClicked: folder.open() }
            Button { text: "Lưu tệp"; onClicked: save.open() }
        }
        TextArea {
            id: output
            Layout.fillWidth: true
            Layout.fillHeight: true
            readOnly: true
            wrapMode: TextEdit.WrapAnywhere
            text: "Bấm một nút ở trên."
        }
    }
}
