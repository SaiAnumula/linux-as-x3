layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in float part;
layout(location=3) in float shade;
uniform vec2 size;
uniform vec4 pose;
uniform float panel;
out vec3 p;
out vec3 n;
out vec3 m;
out vec3 eye;
out float occlusion;
flat out float id;
// How squarely the desk faces the camera; the shadow and contact darkening
// fade out as the view dips below it to show the underside.
flat out float desk;
// Where the key light throws the shadow, in millimetres across the desk.
flat out vec2 throw;
const vec3 KEY=vec3(-0.429085,0.706202,0.563174);
void main(){
    p=position;
    id=part;
    n=normal;
    m=normal;
    occlusion=shade;
    desk=0.;
    throw=vec2(0.);
    if(part==0.0){
        gl_Position=vec4(position.xy,0.99,1.);
        return;
    }
    vec2 a=cos(pose.xy), b=sin(pose.xy);
    mat3 rot=mat3(1,0,0,0,a.y,b.y,0,-b.y,a.y)*mat3(a.x,0,-b.x,0,1,0,b.x,0,a.x);
    n=rot*normal;
    desk=smoothstep(.02,.32,b.y);
    // The lights hang with the camera; bring the key into model space.
    vec3 key=KEY*rot;
    throw=-key.xz/max(key.y,.35)*15.;
    vec3 q=rot*(position-vec3(0,0,pose.w));
    eye=vec3(0.,0.,800.)-q;
    float span=min(size.x-panel,size.y-120.);
    vec2 xy=q.xy*span*pose.z/145.*(800./(800.-q.z));
    gl_Position=vec4((2.*xy-vec2(panel,36.))/size,-q.z/160.,1.);
}
