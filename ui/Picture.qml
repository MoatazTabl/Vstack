import QtQuick

// An image that is never mirrored.
Image {
    id: picture

    transform: Flip {
        item: picture
    }
}
