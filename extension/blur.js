// Blurs what is behind the panels of our windows. GNOME can't do that for a program, only for itself.
import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import GObject from 'gi://GObject';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const RADIUS = 48;
const BENT_RADIUS = 20;  // clear enough to see that it is bent

// The edge shows what is further in, and nothing is too bright or too dark for what is written on it.
const BENT = `
    float right = OUTSIDE(point + vec2(1.0, 0.0));
    float left = OUTSIDE(point - vec2(1.0, 0.0));
    float below = OUTSIDE(point + vec2(0.0, 1.0));
    float above = OUTSIDE(point - vec2(0.0, 1.0));
    float edge = clamp(1.0 + far / SHIFT, 0.0, 1.0);
    vec2 shift = normalize(vec2(right - left, below - above) + 0.00001) * edge * edge * edge * SHIFT;
    vec2 whole = place / max(cogl_tex_coord_in[0].xy, 0.00001);
    vec3 seen = vec3(texture2D(cogl_sampler0, (place - shift * 0.92) / whole).r, texture2D(cogl_sampler0, (place - shift) / whole).g,
        texture2D(cogl_sampler0, (place - shift * 1.08) / whole).b);
    float gray = dot(seen, vec3(0.2126, 0.7152, 0.0722));
    seen = mix(vec3(gray), seen, 1.35);
    seen = LIGHT ? mix(seen, vec3(1.0), clamp((0.74 - gray) / 0.74, 0.0, 1.0) * 0.8)
        : seen * min(1.0, 0.36 / max(max(gray, 0.62 * max(seen.r, max(seen.g, seen.b))), 0.001));
    cogl_color_out = vec4(clamp(seen, 0.0, 1.0), 1.0);`;

/** Cuts off the corners, and makes glass with a thick edge of it. The same as `GlassPane` in ui/ui.cpp. */
const Corners = GObject.registerClass(class VstackCorners extends Clutter.OffscreenEffect {
    _init(width, height, radius, bend) {
        super._init();
        this._size = [width, height, radius];
        this._bend = bend;
    }

    vfunc_paint_target(...target) {
        const pipeline = this.get_pipeline();
        // There is a new one whenever the size changes.
        if (pipeline && pipeline !== this._pipeline) {
            this._pipeline = pipeline;
            // On a sharp screen the texture has more pixels than the panel is wide.
            const scale = this.get_actor().get_resource_scale();
            const [width, height, radius] = this._size.map(value => (value * scale).toFixed(1));
            const texture = this.get_texture();
            pipeline.add_snippet(Cogl.Snippet.new(Cogl.SnippetHook.FRAGMENT, '', `
                vec2 size = vec2(${width}, ${height});
                // GNOME draws a bit around it, one pixel of that after the end.
                vec2 margin = vec2(${texture.get_width() - 1}.0, ${texture.get_height() - 1}.0) - size;
                vec2 place = cogl_tex_coord_in[0].xy * vec2(${texture.get_width()}.0, ${texture.get_height()}.0);
                vec2 point = place - margin - size / 2.0;
                float far = OUTSIDE(point);
                BEND
                cogl_color_out *= clamp(0.5 - far, 0.0, 1.0);`.replace('BEND', this._bend ? BENT : '')
                .replaceAll('LIGHT', this._bend < 0).replaceAll('SHIFT', Math.abs(this._bend * scale).toFixed(1))
                .replaceAll(/OUTSIDE\((.*?)\);/g, (_, at) => `length(max(abs(${at}) - size / 2.0 + ${radius}, 0.0)) +
                    min(max(abs(${at}).x - size.x / 2.0, abs(${at}).y - size.y / 2.0) + ${radius}, 0.0) - ${radius};`)));
        }
        super.vfunc_paint_target(...target);
    }
});

/** One panel. It is a part of the window, below what that shows. */
class Panel {
    constructor(actor, [x, y, width, height, radius, bend], blur) {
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
        this._root.add_effect(new Corners(width, height, radius, bend));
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
     * @param {number[][]} areas each with x, y, width, height, radius and how far its edge bends, in the window
     */
    constructor(window, areas) {
        this._actor = window.get_compositor_private();
        const {scale_factor: scale} = St.ThemeContext.get_for_stage(global.stage);
        const [frame, buffer] = [window.get_frame_rect(), window.get_buffer_rect()];
        this._panels = areas.map(area => {
            const [x, y, width, height, radius, bend] = area.map(value => value * scale);
            return new Panel(this._actor, [x + frame.x - buffer.x, y + frame.y - buffer.y, width, height, radius, bend],
                (bend ? BENT_RADIUS : RADIUS) * scale);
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
