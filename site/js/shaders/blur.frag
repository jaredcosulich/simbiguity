#version 300 es
precision highp float;
uniform sampler2D u_image;
uniform vec2 u_dir;
out vec4 o_color;

void main() {
    vec2 size = vec2(textureSize(u_image, 0));
    vec2 offset = u_dir / size;
    vec2 uv = gl_FragCoord.xy / size;
    
    // Simple 9-tap gaussian blur
    vec3 col = texture(u_image, uv).rgb * 0.227027;
    col += texture(u_image, uv + offset * 1.0).rgb * 0.1945946;
    col += texture(u_image, uv - offset * 1.0).rgb * 0.1945946;
    col += texture(u_image, uv + offset * 2.0).rgb * 0.1216216;
    col += texture(u_image, uv - offset * 2.0).rgb * 0.1216216;
    col += texture(u_image, uv + offset * 3.0).rgb * 0.054054;
    col += texture(u_image, uv - offset * 3.0).rgb * 0.054054;
    col += texture(u_image, uv + offset * 4.0).rgb * 0.016216;
    col += texture(u_image, uv - offset * 4.0).rgb * 0.016216;
    
    o_color = vec4(col, 1.0);
}
