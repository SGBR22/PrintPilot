/**
 * Живые фоны тем телефона. Всё считает шейдер, картинки не нужны: сцена
 * одинаково резкая на любом экране и не занимает память.
 * `prog` — ход печати от 0 до 1, -1 — ничего не печатается.
 */
import type { PhonePalette } from '$lib/api/types';

const COMMON = `
vec2 S(){return vec2(gl_FragCoord.x,R.y-gl_FragCoord.y)/R.y;}
float grain(){return (h21(gl_FragCoord.xy)-.5)*.018;}
`;

/** Слои: пластик крупным планом, по валикам медленно скользит тёплый свет. */
const LAYERS = `${COMMON}
void main(){vec2 s=S();float w=R.x/R.y;
float bend=(s.x-w*.5)*(s.x-w*.5)*.26+vn(vec2(s.x*2.2,3.))*.04;
float y=(s.y+bend)*26.,k=floor(y),f=fract(y)*2.-1.;
float wob=(vn(vec2(s.x*9.,k*7.))-.5)*.16;f=clamp(f+wob,-1.,1.);
float up=sqrt(max(0.,1.-f*f));vec3 n=normalize(vec3((vn(vec2(s.x*5.+k,k*3.))-.5)*.22,f,up+.12));
vec2 lp=vec2(w*(.5+.55*sin(T*.13)),.3+.16*cos(T*.1));vec3 l=normalize(vec3(lp-s,.34));
float d=max(0.,dot(n,l)),fall=exp(-dot(s-lp,s-lp)*2.1);
float sp=pow(max(0.,dot(reflect(-l,n),vec3(0,0,1))),22.)*(.55+.45*vn(vec2(s.x*60.,k*11.)));
vec3 base=mix(vec3(.80,.72,.62),vec3(.30,.115,.05),dark)*(.94+.12*h11(k));
float occ=mix(1.,smoothstep(0.,.55,up),mix(.35,.85,dark));
vec3 c=base*occ*(mix(.80,.10,dark)+d*fall*mix(.42,1.7,dark))+sp*fall*mix(vec3(.30,.26,.2),vec3(.95,.55,.28),dark);
if(prog>=0.){float line=1.-prog,e=(s.y+bend)-line;c*=mix(mix(.86,.45,dark),1.,smoothstep(-.004,.004,e));
float hx=(s.x-w*(.5+.46*sin(T*.9)))*7.,hot=exp(-abs(e)*70.)*(.5+.5*exp(-hx*hx));c+=hot*vec3(1.,.42,.10)*mix(.35,1.,dark);}
o=vec4(c+grain(),1);}`;

/** Смола: густая глянцевая поверхность, в глубине ходит свет засветки. */
const RESIN = `${COMMON}
float H(vec2 p){vec2 a=vec2(vn(p*1.5+T*.045),vn(p*1.5-T*.04+5.));return vn(p*1.7+a*2.3+T*.03)+.32*vn(p*3.6-a*1.6);}
void main(){vec2 s=S();float e=.012,h=H(s);
vec3 n=normalize(vec3(h-H(s+vec2(e,0)),h-H(s+vec2(0,e)),e*1.5));
vec3 l=normalize(vec3(-.45,-.7,.62)),l2=normalize(vec3(.7,.25,.5));
float fr=pow(max(0.,1.-n.z),2.2),sp=pow(max(0.,dot(reflect(-l,n),vec3(0,0,1))),46.),s2=pow(max(0.,dot(reflect(-l2,n),vec3(0,0,1))),14.);
float cure=prog<0.?.35+.15*sin(T*.4):.35+.65*exp(-abs(s.y-(1.-prog))*7.);
vec3 deep=mix(vec3(.70,.84,.82),vec3(.006,.05,.055),dark),lit=mix(vec3(.90,.97,.95),vec3(.02,.34,.31),dark);
vec3 c=mix(deep,lit,smoothstep(.35,1.05,h)*mix(1.,cure,dark));
c+=fr*mix(vec3(-.10,-.05,-.05),vec3(.05,.30,.30),dark)+sp*mix(vec3(.35),vec3(.85,1.,.95),dark)+s2*mix(.05,.16,dark)*vec3(.6,1.,.9);
o=vec4(c+grain(),1);}`;

/** Титан: шлифованный металл, цвета побежалости разгораются вместе с печатью. */
const TITAN = `${COMMON}
vec3 heat(float t){vec3 a=vec3(.55,.56,.58),b=vec3(.80,.64,.32),c=vec3(.66,.33,.20),d=vec3(.12,.30,.62),e=vec3(.25,.60,.68);
return t<.25?mix(a,b,t*4.):t<.5?mix(b,c,t*4.-1.):t<.75?mix(c,d,t*4.-2.):mix(d,e,t*4.-3.);}
void main(){vec2 s=S();float w=R.x/R.y;
float br=vn(vec2(s.x*4.,s.y*620.))*.55+vn(vec2(s.x*11.+9.,s.y*1500.))*.45;
float big=vn(s*2.+3.);
float x=(s.x-w*(.5+.42*sin(T*.11)))/w+(big-.5)*.5+(br-.5)*.10;
float an=exp(-x*x*7.)+.30*exp(-(x+.75)*(x+.75)*18.);
vec2 hc=vec2(w*.78,.94);float r=length((s-hc)*vec2(1.15,1.))+(vn(s*3.+T*.03)-.5)*.10;
float reach=prog<0.?.52+.03*sin(T*.3):.40+prog*.75;
float t=clamp(1.12-r/reach,0.,1.);
vec3 m=mix(heat(t),vec3(dot(heat(t),vec3(.33))),mix(.45,.08,dark));
float lum=mix(.70,.10+.30*smoothstep(0.,.5,t),dark)+an*mix(.34,.38,dark)+(br-.5)*mix(.10,.09,dark);
vec3 c=m/.56*lum;if(dark<.5)c=mix(c,vec3(.90,.91,.92),.42);
o=vec4(c+grain(),1);}`;

export const PHONE_SCENES: Record<PhonePalette, string> = { layers: LAYERS, resin: RESIN, titan: TITAN };
