#version 300 es
precision highp float;
uniform sampler2D u_main;
uniform sampler2D u_bloom;
out vec4 o_color;

void main() {
    vec2 size = vec2(textureSize(u_main, 0));
    vec2 uv = gl_FragCoord.xy / size;
    vec4 mainColor = texture(u_main, uv);
    vec3 bloomColor = texture(u_bloom, uv).rgb;
    o_color = vec4(mainColor.rgb + bloomColor, mainColor.a);
}
