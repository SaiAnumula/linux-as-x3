in vec3 p;
in vec3 n;
flat in float id;
out vec4 color;
uniform vec3 accent;
uniform vec3 led;
uniform float time;
uniform float pulse;
uniform float power;
uniform vec2 size;
uniform float panel;
float band(float d,float width){
    float aa=max(fwidth(d)*0.65,0.025);
    return 1.-smoothstep(width-aa,width+aa,abs(d));
}
vec3 waves(){
    vec2 uv=p.xy;
    vec2 center=uv+vec2(panel,36.)/size;
    vec3 light=vec3(.019,.019,.027)+accent*.115*exp(-3.*dot(center,center));
    float x=uv.x, t=time*.29;
    for(int i=0;i<3;i++){
        float k=float(i);
        float y=uv.y+.28-.21*sin(3.6*x+t+k*.65)-.115*sin(6.*x-t*.7+k*.4);
        float f=y/(.14+.09*cos(x*4.+k+t));
        float c=max(0.,cos(f*44.));
        float c2=c*c, c4=c2*c2;
        float lines=(c4*c4)*(1.-smoothstep(.7,2.7,fwidth(f*44.)));
        light+=accent*exp(-f*f)*(.044+.075*lines+.085*exp(-abs(f)*8.));
    }
    return light;
}
float box(vec2 q, vec2 halfSize, float radius){
    vec2 d=abs(q)-halfSize+radius;
    return length(max(d,0.))+min(max(d.x,d.y),0.)-radius;
}
float fill(float d){
    float aa=max(fwidth(d)*.6,.025);
    return 1.-smoothstep(-aa,aa,d);
}
uniform sampler2D atlas;
uniform float ground;
in vec3 eye;
in vec3 m;
in float occlusion;
flat in float desk;
flat in vec2 throw;
const float PI=3.14159265;
// Pre-normalized studio softbox directions in camera space.
const vec3 L_KEY=vec3(-0.429085,0.706202,0.563174);
const vec3 L_FILL1=vec3(0.100201,-0.320642,0.941886);
const vec3 L_FILL2=vec3(0.860624,0.286875,0.420749);
const vec3 L_TOP=vec3(0.173045,0.769089,-0.615271);
const vec3 L_BACK=vec3(0.549286,0.349546,-0.759014);
// Breaks up 8-bit banding in the long gradients across the shell.
float dither(){
    return (fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(.06711056,.00583715))))-.5)/255.;
}

vec3 softbox(vec3 N, vec3 V, vec3 L, vec3 diff, vec3 f0, float a2, float k, float nv_vis){
    float nl=max(dot(N,L),0.);
    if(nl<=0.)return vec3(0.);
    vec3 H=normalize(V+L);
    float nh=max(dot(N,H),0.), vh=max(dot(V,H),0.);
    float d=nh*nh*(a2-1.)+1.;
    float D=a2/(PI*d*d);
    float visibility=.25/(nv_vis*(nl*(1.-k)+k));
    float omv=clamp(1.-vh,0.,1.), omv2=omv*omv;
    vec3 F=f0+(1.-f0)*(omv2*omv2*omv);
    return nl*((1.-F)*diff+F*D*visibility);
}
vec3 film(vec3 c){
    vec3 t=clamp(c*(2.51*c+.03)/(c*(2.43*c+.59)+.14),0.,1.);
    return mix(12.92*t,1.055*pow(t,vec3(1./2.4))-.055,step(vec3(.0031308),t));
}
void groove(float d,inout vec3 N,inout float ao){
    vec2 grad=vec2(dFdx(d),dFdy(d));
    float side=sign(d);
    // A shallow V with rolled edges: dark core, bevel shading and a soft occlusion halo.
    N=normalize(N+vec3(grad/max(length(grad),.001),0.)*side*.3*band(abs(d)-.26,.18));
    ao*=(1.-.93*band(d,.14))*(1.-.12*exp(-abs(d)*2.))*(1.+.07*band(abs(d)-.32,.12));
}
void main(){
    if(id==0.){color=vec4(waves()+dither(),1.);return;}
    if(id==14.){
        // A soft planform: a dark contact line under the base, broad
        // occlusion around it, and the key light's throw shadow.
        vec2 q=p.xz-vec2(0.,-.5);
        float d=box(q,vec2(27.,56.5),23.);
        float s=box(q-throw,vec2(25.5,55.),23.);
        float shadow=.62*(1.-smoothstep(-5.,3.,d))+.3*exp(-max(d,0.)*.1)
            +.42*(1.-smoothstep(-14.,22.,s));
        color=vec4(0.,0.,0.,desk*min(shadow,.86));
        return;
    }
    vec3 V=normalize(eye);
    vec3 N=normalize(n);
    if(dot(N,V)<0.)N=-N;
    float x=abs(p.x),y=p.y,z=p.z;
    float rough=.53, metal=0., ao=occlusion;
    vec3 base=vec3(.012,.013,.017), glow=vec3(0.);
    if(id==1.||id==7.||id==8.){
        base=vec3(.82,.825,.87);
        if(id==1.){
            float slot=box(vec2(x,z-37.68),vec2(5.,10.),2.6);
            if(slot<0.)discard;
            float peninsula=box(vec2(x,z-25.64),vec2(4.75,13.8),3.1);
            float split=max(x,-min(slot,peninsula));
            float seam=min(split,min(max(abs(slot),27.9-z),max(abs(peninsula),z-28.)));
            float edge=box(vec2(x,z-34.9),vec2(27.1+.057*(z-6.)-.013*max(0.,z-36.)*max(0.,z-36.),28.7-.0016*x*x),5.);
            edge=min(edge,46.55-z+max(0.,27.3-x)*4.);
            float gap=min(max(seam,6.2-z),max(abs(edge),z-47.3));
            groove(gap,N,ao);
            ao*=1.-.28*exp(-max(0.,slot)*1.85);
            float slit=box(vec2(x,z-16.),vec2(.52,1.6),.5);
            glow+=led*.16*exp(-abs(slit)*2.);
        }
        if(id==8.){
            float port=box(vec2(x,y+13.18),vec2(6.78,4.05),3.25);
            if(z>49.&&port<0.)discard;
            if(z>49.)ao*=1.-.68*exp(-abs(port)*1.5);
            if(p.x>20.){
                vec2 uv=vec2((39.1-z)*7.5+10.,( -9.05-y)*7.85+20.);
                vec4 ink=texture(atlas,uv/vec2(666.,1280.));
                if(uv.x>0.&&uv.x<170.&&uv.y>10.&&uv.y<65.)base=mix(base,vec3(.1,.1,.104),ink.a);
                float key=box(vec2(abs(z-6.4)-9.42,y-4.56+.0076*(z-.4)*(z-.4)),vec2(8.6,2.84),2.5);
                ao*=1.-.52*exp(-abs(key)*2.4);
                // Each side button shades the wall just beneath it.
                float lip=y-4.56+.0076*(z-.4)*(z-.4);
                float drop=box(vec2(abs(z-6.4)-9.42,lip+1.),vec2(8.6,2.84),2.5);
                ao*=1.-.26*exp(-max(drop,0.)*.9)*smoothstep(1.,-2.,lip);
            }
        }
        if(id==7.)rough=.39;
    }else if(id==2.||id==13.){
        base=vec3(.045,.045,.05);
        rough=.68;
        float sensor=box(p.xz,vec2(4.34,7.31),1.45);
        float toggle=box(vec2(x,z-21.7),vec2(5.45,3.54),3.47);
        float key=box(vec2(x-15.78,z),vec2(4.85,2.8),2.77);
        float hole=min(sensor,min(key,toggle));
        if(hole<0.)discard;
        ao*=1.-.64*exp(-hole*2.);
        vec2 uv=vec2(333.+p.x*10.92,633.5-z*10.69);
        vec4 ink=texture(atlas,uv/vec2(666.,1280.));
        if(uv.y>260.&&uv.y<1018.) {
            base=base*(1.-ink.a)+ink.rgb*.9;
            ao*=1.-.55*(ink.a-ink.r);
        }
        float notch=length(vec2(x,(z+16.5)*2.))-3.85;
        if(z> -16.)ao*=1.-.88*fill(notch);
        float ring=box(p.xz,vec2(7.36,10.43),4.45);
        groove(ring,N,ao);
    }else if(id==3.){
        base=vec3(.87,.88,.92);rough=.36;
    }else if(id==4.){
        base=vec3(.006,.006,.009);rough=.49;
    }else if(id==5.){
        ao*=.24;rough=.78;
    }else if(id==6.){
        base=vec3(.5,.52,.55);metal=.9;rough=.4;
        // The receptacle sits deep in the chin, mostly out of the softboxes.
        if(z>45.){base=vec3(.32,.33,.35);rough=.5;ao*=.3;}
        glow=accent*power*.12;
    }else if(id==9.){
        base=vec3(.008,.008,.011);rough=.71;
    }else if(id==10.){
        glow=led*(1.65+pulse);
    }else if(id==11.){
        base=vec3(.057,.057,.065);rough=.52;
    }else if(id==12.){
        rough=.22;metal=.32;
        glow=led*(.34+pulse)*exp(-length(p.xz-vec2(0.,3.66))*.72);
    }
    // Parts near the desk lose the light it blocks, most where they face it.
    ao*=1.-desk*.5*exp(-max(p.y-ground,0.)*.24)*clamp(.6-.6*normalize(m).y,0.,1.);
    float nv=max(dot(N,V),.001);
    float omnv=clamp(1.-nv,0.,1.), omnv2=omnv*omnv;
    float rim=omnv2*omnv2;
    float a=rough*rough, a2=a*a;
    float k=(rough+1.)*(rough+1.)*.125;
    float nv_vis=nv*(1.-k)+k;
    vec3 f0=mix(vec3(.04),base,metal);
    vec3 diff=(1.-metal)*base/PI;
    // Sky above, a darker bounce from the desk below.
    vec3 lit=base*mix(vec3(.05,.05,.065),vec3(.22,.225,.25),.5+.5*N.y);
    lit+=softbox(N,V,L_KEY,diff,f0,a2,k,nv_vis)*vec3(3.3,3.22,3.1);
    lit+=softbox(N,V,L_FILL1,diff,f0,a2,k,nv_vis)*vec3(.3,.32,.38);
    lit+=softbox(N,V,L_FILL2,diff,f0,a2,k,nv_vis)*vec3(.62,.66,.78);
    lit+=softbox(N,V,L_TOP,diff,f0,a2,k,nv_vis)*vec3(.8,.84,.92);
    // A back light that grazes the silhouette.
    lit+=softbox(N,V,L_BACK,diff,f0,a2,k,nv_vis)*vec3(1.3,1.38,1.55);
    lit+=vec3(.2,.22,.3)*rim*(.4+.6*rough)*smoothstep(-.4,.4,N.y);
    color=vec4(film(ao*lit+glow)+dither(),1.);
}
