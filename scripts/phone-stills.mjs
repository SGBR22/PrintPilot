#!/usr/bin/env node
/**
 * Фоны тем телефона. Сам телефон ничего не рисует: материалы один раз считает
 * шейдер здесь, а в приложение попадают готовые картинки.
 *
 *   node scripts/phone-stills.mjs     # и открыть http://127.0.0.1:47901/
 *
 * Кнопка на странице пересчитывает все темы и пишет их в
 * frontend/src/mobile/stills: <тема>-<light|dark>.webp и такие же `-s` поменьше
 * для выбора темы.
 */
import { writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const out = join(resolve(dirname(fileURLToPath(import.meta.url)), '..'), 'frontend/src/mobile/stills');
const PORT = 47901;

const HEAD = String.raw`#version 300 es
precision highp float;precision highp int;
out vec4 o;uniform float dark;uniform vec2 R,J;
float h11(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h21(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
vec2 h22(vec2 p){vec3 q=fract(vec3(p.xyx)*vec3(.1031,.1030,.0973));q+=dot(q,q.yzx+33.33);return fract((q.xx+q.yz)*q.zy);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*f*(f*(f*6.-15.)+10.);return mix(mix(h21(i),h21(i+vec2(1,0)),f.x),mix(h21(i+vec2(0,1)),h21(i+1.),f.x),f.y);}
float fbm(vec2 p){float a=.5,s=0.;for(int i=0;i<6;i++){s+=a*vn(p);p=mat2(1.6,1.2,-1.2,1.6)*p+3.7;a*=.5;}return s;}
vec3 aces(vec3 c){return clamp(c*(2.51*c+.03)/(c*(2.43*c+.59)+.14),0.,1.);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
const float W=720./1560.;
float spec(vec3 n,vec3 l,float p){return pow(max(0.,dot(normalize(l+vec3(0,0,1)),n)),p);}
#define NORMAL(F,s,e,k) normalize(vec3(F(s-vec2(e,0))-F(s+vec2(e,0)),F(s-vec2(0,e))-F(s+vec2(0,e)),k))
`;

/** У каждого материала `vec3 scene(vec2 s)`; s.y от 0 вверху до 1 внизу. */
const SCENES = {
  layers: String.raw`
vec3 scene(vec2 s){float bend=(s.x-W*.5)*(s.x-W*.5)*.26+vn(vec2(s.x*2.2,3.))*.04;
float y=(s.y+bend)*26.,k=floor(y),f=fract(y)*2.-1.;f=clamp(f+(vn(vec2(s.x*9.,k*7.))-.5)*.16,-1.,1.);
float up=sqrt(max(0.,1.-f*f));vec3 n=normalize(vec3((vn(vec2(s.x*5.+k,k*3.))-.5)*.22,f,up+.12));
vec2 lp=vec2(W*.86,.2);vec3 l=normalize(vec3(lp-s,.34));
float d=max(0.,dot(n,l)),fall=exp(-dot(s-lp,s-lp)*2.);
float sp=pow(max(0.,dot(reflect(-l,n),vec3(0,0,1))),22.)*(.55+.45*vn(vec2(s.x*60.,k*11.)));
vec3 base=mix(vec3(.80,.72,.62),vec3(.30,.115,.05),dark)*(.94+.12*h11(k));
float occ=mix(1.,smoothstep(0.,.55,up),mix(.35,.85,dark));
return base*occ*(mix(.80,.10,dark)+d*fall*mix(.42,1.9,dark))+sp*fall*mix(vec3(.30,.26,.2),vec3(.95,.55,.28),dark);}`,
  resin: String.raw`
float H(vec2 p){vec2 a=vec2(vn(p*1.5+1.8),vn(p*1.5+3.4));return vn(p*1.7+a*2.3+1.2)+.32*vn(p*3.6-a*1.6);}
vec3 scene(vec2 s){float h=H(s);vec3 n=NORMAL(H,s,.006,.018);
vec3 l=normalize(vec3(-.45,-.7,.62)),l2=normalize(vec3(.7,.25,.5));
float fr=pow(max(0.,1.-n.z),2.2),sp=spec(n,l,120.),s2=spec(n,l2,18.);
vec3 deep=mix(vec3(.70,.84,.82),vec3(.006,.05,.055),dark),lit=mix(vec3(.90,.97,.95),vec3(.02,.34,.31),dark);
vec3 c=mix(deep,lit,smoothstep(.35,1.05,h)*mix(1.,.55,dark));
return c+fr*mix(vec3(-.10,-.05,-.05),vec3(.05,.30,.30),dark)+sp*mix(vec3(.35),vec3(.85,1.,.95),dark)+s2*mix(.05,.12,dark)*vec3(.6,1.,.9);}`,
  titan: String.raw`
vec3 heat(float t){vec3 a=vec3(.55,.56,.58),b=vec3(.80,.64,.32),c=vec3(.66,.33,.20),d=vec3(.12,.30,.62),e=vec3(.25,.60,.68);
return t<.25?mix(a,b,t*4.):t<.5?mix(b,c,t*4.-1.):t<.75?mix(c,d,t*4.-2.):mix(d,e,t*4.-3.);}
vec3 scene(vec2 s){float br=vn(vec2(s.x*4.,s.y*620.))*.55+vn(vec2(s.x*11.+9.,s.y*1500.))*.45;
float x=(s.x-W*.3)/W+(vn(s*2.+3.)-.5)*.5+(br-.5)*.10;
float an=exp(-x*x*7.)+.30*exp(-(x-.75)*(x-.75)*18.);
float r=length((s-vec2(W*.86,.16))*vec2(1.15,1.))+(vn(s*3.)-.5)*.10;
float t=clamp(1.12-r/.62,0.,1.);
vec3 m=mix(heat(t),vec3(dot(heat(t),vec3(.33))),mix(.45,.08,dark));
float lum=mix(.70,.10+.30*smoothstep(0.,.5,t),dark)+an*mix(.34,.30,dark)+(br-.5)*mix(.10,.09,dark);
vec3 c=m/.56*lum;if(dark<.5)c=mix(c,vec3(.90,.91,.92),.42);return c;}`,
  eclipse: String.raw`
vec3 scene(vec2 s){vec2 q=s-vec2(W*.72,.17);float r=length(q),a=atan(q.y,q.x),R0=.135;
float st=fbm(vec2(a*2.6+3.,r*3.))*.6+fbm(vec2(a*9.,r*2.+4.))*.4;
float ray=pow(st,2.2)*2.6*exp(-(r-R0)*5.2)+.55*exp(-(r-R0)*13.);
float disk=smoothstep(R0-.0012,R0+.0012,r);
vec3 cor=mix(vec3(1.,.93,.84),vec3(.62,.74,1.),smoothstep(0.,.35,r-R0));
vec3 c=cor*ray*disk*.75+vec3(1.,.55,.42)*exp(-abs(r-R0)*520.)*.8;
vec2 b=q-R0*vec2(cos(-2.35),sin(-2.35));float bd=length(b);
c+=vec3(1.,.96,.9)*(exp(-bd*150.)*3.+exp(-bd*22.)*.35);
vec2 g=s*70.,gi=floor(g);float star=step(.985,h21(gi))*exp(-length(fract(g)-h22(gi+3.))*16.)*disk;
vec3 n=aces(c+star*.55*(1.-exp(-r*4.)));
// День: фарфоровый диск на светлом небе, тень и тонкий золотой край.
float sh=exp(-max(0.,length(q-vec2(-.02,.03))-R0)*9.);
vec3 sky=mix(vec3(.93,.935,.945),vec3(.985,.98,.97),s.y)-sh*vec3(.16,.15,.13)*disk;
float dome=sqrt(max(0.,1.-r*r/(R0*R0)));vec3 dn=normalize(vec3(q/R0,dome+.05));
vec3 porc=vec3(.97,.965,.955)*(.78+.24*max(0.,dot(dn,normalize(vec3(-.6,-.7,.6)))));
vec3 day=mix(porc,sky,disk)+vec3(-.12,-.22,-.42)*exp(-abs(r-R0)*420.);
return mix(day,n,dark);}`,
  dunes: String.raw`
vec3 scene(vec2 s){vec3 c=mix(mix(vec3(.95,.86,.76),vec3(.985,.93,.86),smoothstep(0.,.3,s.y)),mix(vec3(.018,.026,.055),vec3(.085,.11,.19),smoothstep(0.,.32,s.y)),dark);
c+=mix(vec3(.05,.03,0.),vec3(.20,.24,.34),dark)*exp(-length(s-vec2(.08,.1))*mix(5.,9.,dark));
for(int i=0;i<5;i++){float k=float(i),z=k/4.;float px=W*(i==0?.70:i==1?.18:i==2?.92:i==3?.38:.80),py=.15+.02*k+.105*k*(.62+.21*k);
float x=s.x-px,sl=mix(.26,.62,z);float ridge=py+sqrt(x*x+.0004)*sl*(x<0.?.62:1.)+.018*sin(x*(13.-k)+k*2.)*smoothstep(0.,.12,abs(x))+.004*vn(vec2(x*30.,k));
float in_=smoothstep(-.0008,.0008,s.y-ridge);if(in_<=0.)continue;
float dy=s.y-py,spine=px+dy*(.42-.16*k*.5)+.045*sin(dy*(15.-2.*k)+k)*smoothstep(0.,.1,dy);
float side=s.x-spine,lit=1.-smoothstep(-.0015,.0025+.02*dy,side);
float sc=mix(150.,62.,z);vec2 q=vec2(s.x+dy*.4,s.y*1.5-s.x*.35);float ph=q.y*sc+vn(q*vec2(9.,16.)+k*7.)*5.+vn(q*34.)*1.1;
float rp=sin(ph+.6*sin(ph))*(.25+.75*vn(q*7.+k))*smoothstep(0.,.05,-side)*mix(.35,1.,z);
float face=.80-.55*smoothstep(0.,.5,-side)*.7+.18*(vn(s*4.+k*3.)-.5);
vec3 L=mix(vec3(.97,.80,.60),vec3(.36,.43,.60),dark),D=mix(vec3(.66,.49,.40),vec3(.028,.038,.07),dark);
vec3 lc=mix(D,L,clamp(face+rp*mix(.10,.13,dark),0.,1.2))*mix(1.,.80,dark);
vec3 sc2=D*(1.+.35*smoothstep(.0,.25,side)+.06*sin(ph*.6));
vec3 d=mix(sc2,lc,lit);d+=mix(vec3(.05,.035,.01),vec3(.12,.14,.2),dark)*exp(-abs(side)*150.)*lit;
d=mix(mix(vec3(.96,.88,.79),vec3(.075,.10,.17),dark),d,mix(.45,1.,smoothstep(0.,.75,z)));c=mix(c,d,in_);}
return c+(h21(floor(s*1560.))-.5)*mix(.03,.018,dark);}`,
  malachite: String.raw`
float V(vec2 p){vec2 q=p*2.1+vec2(1.7,.3);q+=.55*vec2(fbm(q*1.1+2.),fbm(q*1.1+7.));float d=9.;
for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){vec2 g=floor(q)+vec2(x,y),c=g+.15+.7*h22(g);float r=.55+.9*h21(g+9.);d=min(d,length((q-c)*vec2(1.,.86))/r);}
return d+.05*fbm(p*9.);}
vec3 scene(vec2 s){float v=V(s),b=v*15.;float k=floor(b),f=fract(b);
float tone=mix(h11(k),h11(k+1.),smoothstep(.55,1.,f));tone=mix(tone,.5+.5*sin(v*95.+3.*h11(k)),.22);
float fib=vn(vec2(atan(s.y-.4,s.x-.2)*60.,v*8.))*.12;tone=clamp(tone+fib-.06,0.,1.);
vec3 a=mix(vec3(.55,.78,.66),vec3(.004,.075,.05),dark),m=mix(vec3(.72,.88,.78),vec3(.01,.22,.145),dark),z=mix(vec3(.90,.965,.92),vec3(.10,.47,.32),dark);
vec3 c=tone<.55?mix(a,m,tone/.55):mix(m,z,(tone-.55)/.45);
float line=smoothstep(.07,.0,abs(f-.5)-.02)*step(.72,h11(k+5.));c=mix(c,a*.75,line*.55);
float gl=exp(-pow((s.x*.8+s.y-.42)*3.4,2.))*.5+exp(-pow((s.x*.8+s.y-1.02)*7.,2.))*.25;
return c*(mix(.94,.62,dark)+gl*mix(.10,.75,dark))+gl*mix(.03,.035,dark);}`,
  marble: String.raw`
float vein(vec2 p,float w){vec2 q=p+.55*vec2(fbm(p*1.4+1.3),fbm(p*1.4+8.1));q+=.12*vec2(fbm(q*5.),fbm(q*5.+4.));float r=abs(vn(q*1.5)-.5)*2.;return exp(-r*w);}
vec3 scene(vec2 s){vec2 p=rot(.75)*s*vec2(1.5,2.6)+3.;
float a=vein(p,34.)*smoothstep(.3,.7,vn(p*1.1+6.)),b=vein(p*1.9+5.,55.)*.55,c0=vein(p*.8+11.,9.),cl=fbm(p*1.3+fbm(p*2.));
float g=vein(p*.9+21.,70.)*smoothstep(.42,.62,vn(p*1.3+2.));
vec3 li=vec3(.955,.95,.94)-c0*vec3(.13,.125,.115)*cl*1.7-a*vec3(.40,.39,.37)-b*vec3(.20,.195,.185);
vec3 dk=vec3(.018,.019,.022)+cl*cl*vec3(.035,.036,.04)+a*vec3(.62,.61,.59)+b*vec3(.22,.22,.215)+c0*.02;
vec3 c=mix(li,dk,dark);float sp=.7+.6*vn(s*90.);
c=mix(c,mix(vec3(.74,.57,.30),vec3(.86,.64,.32),dark)*sp,clamp(g*1.25,0.,1.));
float sh=exp(-pow((s.x*.7+s.y-.36)*3.,2.));return c+sh*mix(.03,.045,dark);}`,
  velvet: String.raw`
float H(vec2 p){p=rot(-.38)*p;float x=p.x*27.+3.4*vn(vec2(p.x*3.,p.y*1.5))+2.2*sin(p.y*3.1+p.x*3.)+.6*sin(p.y*9.);
float k=floor(x/6.283+.25),f=pow(sin(x)*.5+.5,1.25);return f*.034*(.55+.8*vn(vec2(k*3.7,p.y*2.2)))+.0035*vn(p*vec2(16.,5.));}
vec3 scene(vec2 s){vec3 n=NORMAL(H,s,.0022,.0040);float pile=vn(s*vec2(520.,300.))*.6+vn(s*900.)*.4;
vec3 l=normalize(vec3(.62,-.5,.42));float ndv=clamp(n.z,0.,1.),rim=pow(1.-ndv,1.7),d=max(0.,dot(n,l));
float nap=.86+.28*vn(s*vec2(5.,3.)+2.);
vec3 deep=mix(vec3(.74,.55,.55),vec3(.10,.008,.026),dark),sh=mix(vec3(1.,.86,.84),vec3(.78,.09,.17),dark);
vec3 c=deep*(mix(.86,.65,dark)+d*mix(.36,1.7,dark))*nap+sh*rim*(.25+.95*d)*mix(.34,.62,dark);
return c*(.93+.14*pile)*mix(1.,1.5,dark);}`,
  lava: String.raw`
vec3 vor(vec2 p){vec2 n=floor(p),f=fract(p),mg,mr;float md=8.;for(int j=-1;j<=1;j++)for(int i=-1;i<=1;i++){vec2 g=vec2(i,j),o2=h22(n+g)*.86+.07,r=g+o2-f;float d=dot(r,r);if(d<md){md=d;mr=r;mg=g;}}
md=8.;for(int j=-2;j<=2;j++)for(int i=-2;i<=2;i++){vec2 g=mg+vec2(i,j),o2=h22(n+g)*.86+.07,r=g+o2-f;if(dot(mr-r,mr-r)>1e-5)md=min(md,dot(.5*(mr+r),normalize(r-mr)));}return vec3(md,n+mg);}
vec2 wp(vec2 s){return s*5.2+.42*vec2(fbm(s*7.),fbm(s*7.+5.))+.9*vec2(vn(s*2.),vn(s*2.+4.));}
float H(vec2 s){vec3 v=vor(wp(s));return smoothstep(0.,.13,v.x)*.020+.017*fbm(s*22.+v.yz)+.004*vn(s*170.);}
vec3 scene(vec2 s){vec3 v=vor(wp(s));vec3 n=NORMAL(H,s,.0016,.0042);vec3 l=normalize(vec3(-.5,-.7,.5));float d=max(0.,dot(n,l));
float zone=smoothstep(.30,.72,vn(s*2.3+vec2(1.3,4.))*.75+.32*exp(-pow((s.y-.24)*3.,2.))+.12);
float w=.030+.045*vn(s*9.),e=1.-smoothstep(0.,w,v.x),core=1.-smoothstep(0.,w*.45,v.x);
float gl=exp(-v.x*9.)*zone;vec3 rock=mix(vec3(.80,.785,.77),vec3(.055,.050,.052),dark)*(.8+.5*fbm(s*40.));
vec3 c=rock*(mix(.62,.35,dark)+d*mix(.62,1.5,dark))*(.72+.28*smoothstep(0.,.1,v.x));
c+=vec3(1.,.20,.03)*gl*mix(.10,.36,dark);
vec3 hot=mix(vec3(.9,.10,.01),vec3(1.,.72,.25),core*(.45+.55*vn(s*26.)));c=mix(c,hot,e*zone*mix(.92,1.,dark));
return mix(c,c*mix(.86,.35,dark),e*(1.-zone));}`,
  vinyl: String.raw`
vec3 scene(vec2 s){vec2 c0=vec2(W*1.02,.23),q=s-c0;float r=length(q),a=atan(q.y,q.x);
float tr=vn(vec2(r*26.,3.)),gap=smoothstep(.012,.0,abs(fract(r*7.4+.2)-.5)-.0);
float g=sin(r*2300.)*.5+.5,g2=vn(vec2(r*760.,a*3.));float an=0.;
for(int i=0;i<4;i++){float b=a-(2.05+float(i)*1.5708+.10*sin(r*9.));b=atan(sin(b),cos(b));an+=exp(-b*b*(i%2==0?26.:60.))*(i%2==0?1.:.45);}
float body=smoothstep(.155,.1565,r),edge=1.-smoothstep(.80,.803,r);
vec3 k=mix(vec3(.80,.795,.785),vec3(.017,.017,.019),dark);
vec3 c=k*(1.+(g2-.5)*mix(.10,.9,dark))+an*mix(vec3(.17,.17,.165),vec3(.27,.255,.235),dark)*(.45+.4*g2+.25*g)*(.7+.5*tr);
c=mix(c,k*mix(.90,.55,dark),gap*.75);
c=mix(k*mix(1.12,.6,dark),c,edge);
vec3 lab=mix(vec3(.80,.27,.12),vec3(.74,.23,.09),dark)*(.92+.10*vn(s*260.))*(.9+.25*exp(-pow((1.-cos(a-2.6))*2.2,2.)));
lab=mix(lab,vec3(.93,.88,.78)*.92,smoothstep(.0011,.0003,abs(r-.118))+smoothstep(.0011,.0003,abs(r-.062)));
c=mix(lab,c,body);float hole=smoothstep(.0095,.0105,r);return mix(vec3(.02),c,hole);}`,
};

const MAIN = String.raw`
void main(){vec2 p=vec2(gl_FragCoord.x,R.y-gl_FragCoord.y)+J;vec3 c=scene(p/R.y);o=vec4(clamp(c,0.,1.),1);}`;

const PAGE = `<!doctype html><meta charset="utf-8"><title>Фоны тем</title>
<style>body{margin:0;background:#777;font:12px sans-serif}#g{display:grid;grid-template-columns:repeat(10,1fr);gap:4px;padding:4px}img{width:100%;display:block}</style>
<div id="g"></div><button id="b">Пересчитать и сохранить</button>
<script>
const HEAD=${JSON.stringify(HEAD)},MAIN=${JSON.stringify(MAIN)},SCENES=${JSON.stringify(SCENES)};
const W=720,H=1560,N=4;
const cv=document.createElement('canvas');cv.width=W;cv.height=H;
const gl=cv.getContext('webgl2',{alpha:false,preserveDrawingBuffer:true});
function program(frag){const p=gl.createProgram();for(const [t,s] of [[gl.VERTEX_SHADER,'#version 300 es\\nvoid main(){gl_Position=vec4(vec2(gl_VertexID==1?3:-1,gl_VertexID==2?3:-1),0,1);}'],[gl.FRAGMENT_SHADER,HEAD+frag+MAIN]]){const x=gl.createShader(t);gl.shaderSource(x,s);gl.compileShader(x);if(!gl.getShaderParameter(x,gl.COMPILE_STATUS))throw Error(gl.getShaderInfoLog(x));gl.attachShader(p,x);}gl.linkProgram(p);return p;}
// Сглаживание: N×N сдвигов в пределах точки, среднее накапливается в числах, а не в 8 битах.
async function still(name,dark){const p=program(SCENES[name]);gl.useProgram(p);gl.viewport(0,0,W,H);
gl.uniform1f(gl.getUniformLocation(p,'dark'),dark);gl.uniform2f(gl.getUniformLocation(p,'R'),W,H);const J=gl.getUniformLocation(p,'J');
const sum=new Float32Array(W*H*4),buf=new Uint8Array(W*H*4);
for(let i=0;i<N*N;i++){gl.uniform2f(J,(i%N+.5)/N-.5,(Math.floor(i/N)+.5)/N-.5);gl.drawArrays(gl.TRIANGLES,0,3);gl.readPixels(0,0,W,H,gl.RGBA,gl.UNSIGNED_BYTE,buf);for(let k=0;k<sum.length;k++)sum[k]+=buf[k];}
const c=new OffscreenCanvas(W,H),x=c.getContext('2d'),d=x.createImageData(W,H);
// Лёгкое зерно прячет ступени на плавных переходах.
for(let y=0;y<H;y++)for(let i=0;i<W;i++){const a=(y*W+i)*4,b=((H-1-y)*W+i)*4,n=(Math.random()+Math.random()-1)*1.6;for(let k=0;k<3;k++)d.data[a+k]=sum[b+k]/(N*N)+n;d.data[a+3]=255;}
x.putImageData(d,0,0);const s=new OffscreenCanvas(240,520);s.getContext('2d').drawImage(c,0,0,240,520);return[c,s];}
async function all(save,only){g.replaceChildren();const sizes={};for(const dark of [1,0])for(const name of Object.keys(SCENES)){if(only&&!only.includes(name))continue;const id=name+'-'+(dark?'dark':'light');const [c,s]=await still(name,dark);
const big=await c.convertToBlob({type:'image/webp',quality:.8}),small=await s.convertToBlob({type:'image/webp',quality:.8});const im=new Image();im.src=URL.createObjectURL(big);im.title=id;g.append(im);sizes[id]=[big.size,small.size];
if(save)for(const [n,b] of [[id,big],[id+'-s',small]])await fetch('/save/'+n,{method:'POST',body:b});}return sizes;}
b.onclick=()=>all(true).then(x=>console.log(x));
</script>`;

createServer((request, response) => {
  const save = /^\/save\/([a-z]+-(?:light|dark)(?:-s)?)$/.exec(request.url ?? '');
  if (request.method === 'POST' && save) {
    const parts = [];
    request.on('data', (part) => parts.push(part));
    request.on('end', () => {
      writeFileSync(join(out, `${save[1]}.webp`), Buffer.concat(parts));
      response.end();
    });
    return;
  }
  response.setHeader('content-type', 'text/html; charset=utf-8');
  response.end(PAGE);
}).listen(PORT, '127.0.0.1', () => console.log(`http://127.0.0.1:${PORT}/`));
