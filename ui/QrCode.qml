import QtQuick

// A QR code in the style of the clips, with the logo in the middle. Dark on light in both themes, because
// some phones can't read it the other way round.
Canvas {
    id: root

    // See `code` in qr.rs.
    property var pattern: null
    property color back
    readonly property color ink: "#1d2b64" // of the logo

    transform: Flip {
        item: root
    }

    // Whether a square is dark. The corners and the logo are drawn on their own.
    function isDark(x: int, y: int): bool {
        const {size, squares, logo} = pattern;
        if (x < 0 || y < 0 || x >= size || y >= size || squares[y * size + x] !== "1")
            return false;
        const near = value => value < 7, far = value => value >= size - 7;
        if ((near(x) && near(y)) || (far(x) && near(y)) || (near(x) && far(y)))
            return false;
        const inLogo = value => Math.abs(value - (size - 1) / 2) < logo / 2;
        return !(inLogo(x) && inLogo(y));
    }
    function block(context: var, x: real, y: real, side: real, radius: real, color: color): void {
        context.fillStyle = color;
        context.beginPath();
        context.roundedRect(x, y, side, side, radius, radius);
        context.fill();
    }

    Accessible.name: qsTr("QR code")
    Accessible.role: Accessible.Graphic

    onBackChanged: requestPaint()
    onPaint: {
        const context = getContext("2d");
        context.reset();
        if (!pattern)
            return;
        block(context, 0, 0, width, 18, back);
        // Whole pixels of the screen, so the edges are sharp. Four squares around it have to stay free.
        const size = pattern.size, scaling = Screen.devicePixelRatio;
        const side = Math.max(1, Math.floor(width * scaling / (size + 8))) / scaling;
        const start = Math.round((width - side * size) / 2 * scaling) / scaling;
        const at = place => start + side * place;

        // Squares that touch grow together. The others are round.
        context.fillStyle = ink;
        for (let y = 0; y < size; y++) {
            for (let x = 0; x < size; x++) {
                if (!isDark(x, y))
                    continue;
                const [left, right, above, below] = [isDark(x - 1, y), isDark(x + 1, y), isDark(x, y - 1), isDark(x, y + 1)];
                const [x0, y0, x1, y1] = [at(x), at(y), at(x + 1), at(y + 1)];
                const round = side * 0.46;
                context.beginPath();
                context.moveTo(x0 + round, y0);
                right || above ? context.lineTo(x1, y0) : context.arcTo(x1, y0, x1, y1, round);
                right || below ? context.lineTo(x1, y1) : context.arcTo(x1, y1, x0, y1, round);
                left || below ? context.lineTo(x0, y1) : context.arcTo(x0, y1, x0, y0, round);
                left || above ? context.lineTo(x0, y0) : context.arcTo(x0, y0, x1, y0, round);
                context.closePath();
                context.fill();
            }
        }
        for (const [x, y] of [[0, 0], [size - 7, 0], [0, size - 7]]) {
            block(context, at(x), at(y), side * 7, side * 2.1, ink);
            block(context, at(x + 1), at(y + 1), side * 5, side * 1.3, back);
            block(context, at(x + 2), at(y + 2), side * 3, side * 0.9, ink);
        }

        if (!pattern.logo)
            return;
        // assets/icons/vstack.svg, with a little space around it.
        const logo = side * (pattern.logo - 0.6), corner = (width - logo) / 2;
        const middle = at(size / 2) - width / 2;
        context.translate(corner + middle, corner + middle);
        context.scale(logo / 120, logo / 120);
        block(context, 0, 0, 120, 28, ink);
        context.lineWidth = 13;
        context.lineCap = context.lineJoin = "round";
        for (const [y, color] of [[26, "#4a5ca8"], [48, "#93a5ee"], [70, "#ffc247"]]) {
            context.strokeStyle = color;
            context.beginPath();
            context.moveTo(32, y);
            context.lineTo(60, y + 24);
            context.lineTo(88, y);
            context.stroke();
        }
    }
    onPatternChanged: requestPaint()
}
