// Blurs what is behind the panels of our windows. GNOME can't do that for a program, only for itself.
import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import GObject from 'gi://GObject';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const RADIUS = 48;

/** Cuts off the corners. */
const Corners = GObject.registerClass(class VstackCorners extends Clutter.OffscreenEffect {
    _init(width, height, radius) {
        super._init();
        this._size = [width, height, radius];
    }

    vfunc_paint_target(...target) {
        const pipeline = this.get_pipeline();
        // There is a new one whenever the size changes.
        if (pipeline && pipeline !== this._pipeline) {
            this._pipeline = pipeline;
            const [width, height, radius] = this._size.map(value => value.toFixed(1));
            const texture = this.get_texture();
            pipeline.add_snippet(Cogl.Snippet.new(Cogl.SnippetHook.FRAGMENT, '', `
                vec2 size = vec2(${width}, ${height});
                // GNOME draws a bit around it, one pixel of that after the end.
                vec2 margin = vec2(${texture.get_width() - 1}.0, ${texture.get_height() - 1}.0) - size;
                vec2 place = cogl_tex_coord_in[0].xy * vec2(${texture.get_width()}.0, ${texture.get_height()}.0);
                vec2 beyond = abs(place - margin - size / 2.0) - size / 2.0 + ${radius};
                cogl_color_out *= clamp(0.5 + ${radius} - length(max(beyond, 0.0)), 0.0, 1.0);`));
        }
        super.vfunc_paint_target(...target);
    }
});

/** One panel. It is a part of the window, below what that shows. */
class Panel {
    constructor(actor, [x, y, width, height, radius], blur) {
        this._place = [x, y];
        this._actor = actor;
        this._blur = blur;
        // Copies of all that is below, a bit larger than the panel, so the edge has something to blend with.
        this._below = new Clutter.Actor();
        const blurred = new Clutter.Actor({x: -blur, y: -blur, width: width + 2 * blur, height: height + 2 * blur, clip_to_allocation: true});
        blurred.add_child(this._below);
        blurred.add_effect(new Shell.BlurEffect({mode: Shell.BlurMode.ACTOR, radius: blur, brightness: 1}));
        this._root = new Clutter.Actor({x, y, width, height, clip_to_allocation: true});
        this._root.add_child(blurred);
        this._root.add_effect(new Corners(width, height, radius));
        actor.insert_child_at_index(this._root, 0);
        this.copy();
        this.move();
    }

    /** Other windows came, went or changed places. */
    copy() {
        this._below.destroy_all_children();
        const add = source => {
            const clone = new Clutter.Clone({source});
            clone.add_constraint(new Clutter.BindConstraint({source, coordinate: Clutter.BindCoordinate.ALL}));
            this._below.add_child(clone);
        };
        add(Main.layoutManager._backgroundGroup);
        for (const actor of global.get_window_actors()) {
            if (actor === this._actor)
                break;
            if (actor.visible)
                add(actor);
        }
    }

    move() {
        this._below.set_position(this._blur - this._actor.x - this._place[0], this._blur - this._actor.y - this._place[1]);
    }

    destroy() {
        this._root.destroy();
    }
}

/** All panels of one window. */
export class Blur {
    /**
     * @param {Meta.Window} window one that can be seen
     * @param {number[][]} areas each with x, y, width, height and radius, in the window
     */
    constructor(window, areas) {
        this._actor = window.get_compositor_private();
        const {scale_factor: scale} = St.ThemeContext.get_for_stage(global.stage);
        const [frame, buffer] = [window.get_frame_rect(), window.get_buffer_rect()];
        this._panels = areas.map(area => {
            const [x, y, width, height, radius] = area.map(value => value * scale);
            return new Panel(this._actor, [x + frame.x - buffer.x, y + frame.y - buffer.y, width, height, radius], RADIUS * scale);
        });
        this._actor.connectObject('notify::x', () => this._move(), 'notify::y', () => this._move(),
            'destroy', () => this.destroy(), this);
        global.display.connectObject('restacked', () => this._panels.forEach(panel => panel.copy()), this);
    }

    _move() {
        this._panels.forEach(panel => panel.move());
    }

    destroy() {
        global.display.disconnectObject(this);
        this._actor?.disconnectObject(this);
        this._panels.forEach(panel => panel.destroy());
        this._panels = [];
        this._actor = null;
    }
}
