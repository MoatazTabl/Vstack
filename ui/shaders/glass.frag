#version 440
// Thick glass with round edges: it bends what is behind it there, and has a rim that catches the light.
// After a change: dev/shaders.sh
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float radius;
    float bezel;      // how wide the round edge is
    float bend;       // how far it bends, in pixels
    float hasBehind;  // 1 if there is a picture of what is behind it
    float isLight;
    float shine;      // how bright the rim is
    vec2 size;
    vec2 place;       // where it is on the screen
    vec2 whole;       // the size of the screen
    vec4 tint;        // Qt has multiplied it by its own opacity
};
layout(binding = 1) uniform sampler2D behind;

float outside(vec2 point) {
    vec2 beyond = abs(point) - size / 2.0 + radius;
    return length(max(beyond, 0.0)) + min(max(beyond.x, beyond.y), 0.0) - radius;
}

void main() {
    vec2 point = qt_TexCoord0 * size - size / 2.0;
    float far = outside(point);
    float cover = clamp(0.5 - far, 0.0, 1.0);
    vec2 out_ = normalize(vec2(outside(point + vec2(1.0, 0.0)) - outside(point - vec2(1.0, 0.0)),
        outside(point + vec2(0.0, 1.0)) - outside(point - vec2(0.0, 1.0))) + 1e-5);
    float edge = clamp(1.0 + far / bezel, 0.0, 1.0);
    float slope = edge * edge * edge;

    vec3 paint = tint.rgb / max(tint.a, 0.001);
    vec4 color = vec4(paint, tint.a);
    if (hasBehind > 0.0) {
        vec2 from = place + size / 2.0 + point;
        vec2 shift = out_ * slope * bend;
        // Colours bend a little differently.
        vec3 seen = vec3(texture(behind, (from - shift * 0.92) / whole).r, texture(behind, (from - shift) / whole).g,
            texture(behind, (from - shift * 1.08) / whole).b);
        float gray = dot(seen, vec3(0.2126, 0.7152, 0.0722));
        seen = mix(vec3(gray), seen, 1.35);
        // What is written on it can always be read: it is never too bright, or never too dark.
        seen = isLight > 0.5 ? mix(seen, vec3(1.0), clamp((0.74 - gray) / 0.74, 0.0, 1.0) * 0.8)
            : seen * min(1.0, 0.36 / max(max(gray, 0.62 * max(seen.r, max(seen.g, seen.b))), 0.001));
        color = vec4(mix(clamp(seen, 0.0, 1.0), paint, tint.a), mix(tint.a, 1.0, hasBehind));
    }

    // The light comes from the top left, and leaves at the bottom right.
    float facing = dot(out_, normalize(vec2(-0.55, -0.83)));
    float thin = smoothstep(-2.2, -0.6, far);
    float rim = thin * (0.16 + 0.84 * pow(abs(facing), 2.5)) + slope * 0.16 * pow(abs(facing), 1.5);
    float light = clamp(rim * shine, 0.0, 1.0);
    vec4 result = vec4(color.rgb * color.a, color.a);
    result = result * (1.0 - light) + vec4(light);
    // A dark line below the rim makes it look thick.
    float shade = smoothstep(0.55, 1.0, edge) * (1.0 - thin) * 0.1 * shine * max(0.0, -facing);
    result.rgb *= 1.0 - shade;
    fragColor = result * cover * qt_Opacity;
}
