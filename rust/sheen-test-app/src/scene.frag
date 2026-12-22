#version 300 es
// A dark window with a bright bar that sweeps across it once every two seconds.
// While a finger is down the whole window turns bright, which is easy to see on a
// 240 fps video (NFR-08), and a dark ring marks each finger.
precision highp float;

uniform vec2 size;
uniform float seconds;
uniform vec2 fingers[10];
uniform int finger_count;
out vec4 color;

void main() {
    vec2 at = gl_FragCoord.xy / size;
    float bar = smoothstep(0.08, 0.0, abs(at.x - fract(seconds / 2.0)));
    vec3 dark = vec3(0.02, 0.03 + 0.10 * at.y, 0.12) + bar * vec3(0.1, 0.8, 0.5);
    vec3 bright = vec3(1.0) - bar * vec3(0.4, 0.1, 0.2);
    vec3 shown = finger_count > 0 ? bright : dark;

    for (int i = 0; i < finger_count; i++) {
        float off_ring = abs(distance(gl_FragCoord.xy, fingers[i]) - 0.12 * size.x);
        shown = mix(vec3(0.8, 0.0, 0.2), shown, smoothstep(0.01, 0.02, off_ring / size.x));
    }

    color = vec4(shown, 1.0);
}
