/**
 * Подпись каждой спокойной палитры: свой материал ведёт себя по-своему.
 * `t0` — рендер темы 16:10, `t1` — вторая картинка или живой экран.
 * Координаты `p` — в картинке, сверху вниз; `q` — в окне.
 */
import type { Palette } from '$lib/api/types';

const COMMON = `
const vec2 A=vec2(1.6,1);
vec2 pic(vec2 q){float a=R.x/R.y/1.6;return .5+(q-.5)*(a>1.?vec2(1,1./a):vec2(a,1))*.97;}
vec2 Q(){return vec2(gl_FragCoord.x,R.y-gl_FragCoord.y)/R;}
float lum(vec3 c){return dot(c,vec3(.3,.59,.11));}
float press(vec2 q,float r){float s=0.;for(int i=0;i<12;i++){float a=float(i)*2.4;s+=texture(wipe,q+vec2(cos(a)*R.y/R.x,sin(a))*r*sqrt(float(i)/12.)).r;}return s/12.;}
float seg(vec2 p,vec2 a,vec2 b){vec2 d=b-a;return length(p-a-d*clamp(dot(p-a,d)/dot(d,d),0.,1.));}
`;

/** Шёлк: складки медленно перетекают, рука проминает ткань. */
const ATLAS = `${COMMON}
float H(vec2 q){vec2 p=q*A;vec2 w=vec2(vn(p*2.1+T*.09),vn(p*2.1-T*.07+7.));
vec2 d=(q-M)*vec2(R.x/R.y,1);float r2=dot(d,d);
return sin(p.x*3.4+p.y*4.6+w.x*5.+T*.32)*.5+w.y*.9-exp(-r2*38.)*.85+exp(-r2*9.)*.22;}
void main(){vec2 q=Q(),p=pic(q);float e=.014,h=H(q);
vec2 g=vec2(H(q+vec2(e,0))-h,H(q+vec2(0,e))-h)/e;
vec3 c=texture(t0,p+g*.0042).rgb;
float l=dot(g,normalize(vec2(-.5,-.85)));
l=l/(1.+abs(l)*.16);c*=1.+l*mix(.026,.085,dark);
c+=pow(max(0.,l*.17),3.)*mix(vec3(.12,.11,.10),vec3(.75,.36,.2),dark);
o=vec4(c,1);}`;

/** Глифы: светодиодное кольцо показывает ход печати, точки набухают под рукой. */
const NOTHING = `${COMMON}
void main(){vec2 q=Q(),p=pic(q);vec3 c=texture(t0,p).rgb;
vec2 d=(p-vec2(.4575,.563))/vec2(.2075,.3015);float r=length(d),a=fract(atan(d.x,-d.y)/6.2832);
float band=smoothstep(.2,.12,abs(r-1.));
float run=fract(T*.11),tail=fract(run-a);
float idle=pow(1.-tail,5.);
float lit=prog<0.?idle:step(a,prog)*(.82+.18*sin(T*2.));
float arc=smoothstep(.62,.9,lum(c))*band;
c=mix(c,mix(vec3(.80),vec3(.055),dark),arc*(1.-(.16+.84*lit)));
float k=floor(a*72.),on=prog<0.?pow(1.-fract(run-(k+.5)/72.),7.):step((k+.5)/72.,prog);
float head=prog<0.?0.:step(abs(k-floor(prog*72.)),.5)*(.55+.45*sin(T*4.));
vec2 z=vec2((fract(a*72.)-.5)*2.*3.1416/72.*.2075*1.6*1.2,(r-1.19)*.3015);
float dot_=smoothstep(.0044,.0030,length(z));
vec3 led=mix(mix(vec3(.70),vec3(.17),dark),mix(vec3(.12),vec3(1),dark),on);led=mix(led,vec3(.93,.11,.12),max(head,prog<0.?smoothstep(.97,1.,on):0.));
c=mix(c,led,dot_);
float px=26./R.y*max(1.,R.y/1100.);vec2 s=q*vec2(R.x/R.y,1),gc=(floor(s/px)+.5)*px;
float m=length(gc-M*vec2(R.x/R.y,1)),w=exp(-m*m*26.)*(.7+.3*sin(m*46.-T*5.));
c=mix(c,mix(vec3(.12),vec3(.95),dark),smoothstep(.36*w*px,.36*w*px-1.6/R.y,length(s-gc))*step(.06,w)*.62);
o=vec4(c,1);}`;

/** Жидкое стекло: всплывают пузыри, за рукой идёт капля-линза, щелчок пускает волну. */
const GLASS = `${COMMON}
vec2 s;vec3 rim;
vec2 lens(vec2 at,float r,float k){vec2 d=s-at;float l=length(d)/r;if(l>1.)return vec2(0);
float e=smoothstep(1.,.93,l),z=sqrt(1.-l*l);vec3 n=vec3(d/r,z);
rim+=e*(pow(1.-z,3.)*.38+pow(max(0.,dot(n,normalize(vec3(-.5,-.62,.6)))),60.)*1.3+pow(max(0.,dot(n,normalize(vec3(.55,.6,.45)))),26.)*.3)*vec3(.9,.97,1.);
return -d*(k*l*l+.18)*e;}
void main(){vec2 q=Q(),as=vec2(R.x/R.y,1);s=q*as;rim=vec3(0);vec2 off=vec2(0);
off+=(vec2(vn(s*2.3+T*.13),vn(s*2.3-T*.11+9.))-.5)*.05;
for(int i=0;i<9;i++){float f=float(i),z=h11(f+3.),t=T*(.018+.03*h11(f+8.))+h11(f*1.7);float n=floor(t),y=1.15-fract(t)*1.3;
vec2 at=vec2(h11(f+n*3.1)*as.x+sin(T*.5+f*2.)*.018,y);off+=lens(at,.014+.05*z*z,1.3);}
off+=lens(M*as,.105,.85);
float t=T-hit.z,d=length(s-hit.xy*as),w=d-t*.42,v=exp(-w*w*160.)*exp(-t*1.3);
off+=normalize(s-hit.xy*as+1e-4)*sin(w*52.)*v*.035;
vec2 f=off/as;vec3 c;
c.r=texture(t0,pic(q+f*.95)).r;c.g=texture(t0,pic(q+f)).g;c.b=texture(t0,pic(q+f*1.06)).b;
c+=rim*mix(.75,.6,dark)+max(0.,sin(w*52.))*v*.16;
o=vec4(c,1);}`;

/** Чертёж дорисовывает сам себя, перо светится, рука ведёт выносные линии. */
const BLUEPRINT = `${COMMON}
float px;vec2 pen;float ink;
void line(float d,float on,float w){ink=max(ink,smoothstep(px*(w+.9),px*w,d)*on);}
void arc(vec2 p,vec2 c,float r,float k,float w){vec2 d=p-c;float a=fract(atan(d.x,-d.y)/6.2832);line(abs(length(d)-r),step(a,k),w);
if(k>0.&&k<1.)pen=c+r*vec2(sin(k*6.2832),-cos(k*6.2832));}
void ray(vec2 p,vec2 a,vec2 b,float k,float w){if(k<=0.)return;vec2 e=mix(a,b,k);line(seg(p,a,e),1.,w);if(k<1.)pen=e;}
float st(float t,float a,float b){return clamp((t-a)/(b-a),0.,1.);}
void main(){vec2 q=Q(),p=pic(q)*A;vec3 c=texture(t0,p/A).rgb;px=1.25/R.y;ink=0.;pen=vec2(-9);
float t=mod(T,46.),fade=1.-smoothstep(42.,45.5,t);
vec2 u=p;u.x+=(u.y-.66)*.12;
vec2 g=vec2(1.26,.665);vec2 d=u-g;float a=fract(atan(d.x,-d.y)/6.2832),r=length(d);
float tooth=smoothstep(-.32,.32,sin(a*6.2832*18.)),k=st(t,1.,11.);
line(abs(r-(.101+.017*tooth))*.72,step(a,k),1.1);
if(k>0.&&k<1.)pen=g+(.101+.017*smoothstep(-.32,.32,sin(k*6.2832*18.)))*vec2(sin(k*6.2832),-cos(k*6.2832));
arc(u,g,.078,st(t,11.,14.),.7);arc(u,g,.032,st(t,14.,16.),1.1);arc(u,g,.021,st(t,16.,17.5),.7);
for(int i=0;i<6;i++){float f=float(i),b=f*1.0472;arc(u,g+.055*vec2(sin(b),-cos(b)),.0115,st(t,17.5+f*.8,18.3+f*.8),.8);}
ray(u,g-vec2(.14,0),g+vec2(.14,0),st(t,22.4,23.6),.35);ray(u,g-vec2(0,.14),g+vec2(0,.14),st(t,23.6,24.8),.35);
vec2 v=vec2(.86,.665);
ray(u,v+vec2(-.022,-.118),v+vec2(.022,-.118),st(t,25.,26.),1.1);ray(u,v+vec2(.022,-.118),v+vec2(.022,.118),st(t,26.,28.),1.1);
ray(u,v+vec2(.022,.118),v+vec2(-.022,.118),st(t,28.,29.),1.1);ray(u,v+vec2(-.022,.118),v+vec2(-.022,-.118),st(t,29.,31.),1.1);
ray(u,v+vec2(-.022,-.032),v+vec2(.022,-.032),st(t,31.,31.7),.6);ray(u,v+vec2(.022,.032),v+vec2(-.022,.032),st(t,31.7,32.4),.6);
ray(u,v+vec2(.022,-.118),g+vec2(0,-.118),st(t,32.6,34.2),.25);ray(u,g+vec2(0,.118),v+vec2(.022,.118),st(t,34.2,35.8),.25);
vec3 L=mix(vec3(.10,.27,.60),vec3(.86,.93,1.),dark);
c=mix(c,L,ink*fade*mix(.78,.88,dark));
float gl=exp(-pow(length(u-pen)*42.,2.))+.35*exp(-length(u-pen)*26.);c+=gl*mix(vec3(-.35,-.18,.1),vec3(.55,.75,1.),dark)*fade;
vec2 m=pic(M)*A,e=abs(p-m);float gap=step(.02,max(e.x,e.y));ink=0.;
line(e.x,gap,.2);line(e.y,gap,.2);line(abs(length(p-m)-.02),1.,.5);
vec2 tk=abs(fract((p-m)/.025)-.5)*.025;tk=.0125-tk;
line(tk.x,step(e.y,.0045),.2);line(tk.y,step(e.x,.0045),.2);
c=mix(c,L,ink*.34);o=vec4(c,1);}`;

/** Люминофор: живой экран с данными принтеров, строки проступают лучом. */
const TERMINAL = `${COMMON}
const vec2 q0=vec2(.115,.075),q1=vec2(.732,.097),q2=vec2(.717,.722),q3=vec2(.150,.852);
vec2 un(vec2 p){vec2 d1=q1-q2,d2=q3-q2,s=q0-q1+q2-q3;float D=d1.x*d2.y-d2.x*d1.y,g=(s.x*d2.y-d2.x*s.y)/D,h=(d1.x*s.y-s.x*d1.y)/D;
mat3 m=mat3(vec3(q1-q0+g*q1,g),vec3(q3-q0+h*q3,h),vec3(q0,1));vec3 r=inverse(m)*vec3(p,1);return r.xy/r.z;}
void main(){vec2 q=Q(),p=pic(q);vec3 c=texture(t0,p).rgb;vec2 u=un(p);
u+=(vec2(vn(vec2(floor(u.y*300.),T*18.)),.5)-.5)*.0009;
vec2 m=un(pic(M)),dm=(u-m)*vec2(1.45,1);float mg=exp(-dot(dm,dm)*34.);
u.x+=sin(u.y*90.+T*9.)*mg*.004;
float in_=step(0.,u.x)*step(u.x,1.)*step(0.,u.y)*step(u.y,1.);
float x=texture(t1,u).r*in_,b=(textureLod(t1,u,2.5).r*.55+textureLod(t1,u,4.5).r*.9)*in_;
float beam=fract(T*.13),age=fract(beam-u.y),ph=.74+.55*exp(-age*7.);
float scan=.86+.14*sin(u.y*1150.);
if(dark>.5){c+=(vec3(1.,.60,.16)*x*scan*.96+vec3(1.,.42,.06)*b*.5)*ph+vec3(1.,.5,.1)*(mg*.06+exp(-age*26.)*.03)*in_;}
else c*=1.-(vec3(.42,.58,.78)*x*.9*min(1.,ph)+mg*.05*in_);
o=vec4(c,1);}`;

/** Бетон: объёмные лучи из проёма, рука отбрасывает тень, свет зависит от часа. */
const CONCRETE = `${COMMON}
void main(){vec2 q=Q(),p=pic(q);vec2 w=p;
float wet=smoothstep(.62,.8,p.y)*dark;w.x+=(vn(vec2(p.x*30.,p.y*110.-T*1.1))-.5)*.006*wet;
vec3 c=texture(t0,w).rgb;vec2 L=mix(vec2(.53,.435),vec2(.555,.44),dark);
vec2 m=pic(M),st=(L-p)/34.,at=p+st*h21(gl_FragCoord.xy+fract(T)*61.);float s=0.,k=1.;
for(int i=0;i<34;i++){vec2 e=(at-m)*A;float hand=smoothstep(.030,.058,length(e*vec2(1.15,.85)));
float v=lum(textureLod(t0,at,3.).rgb);vec2 z=abs(at-L)/vec2(.075,.18);
s+=max(0.,v-mix(.42,.30,dark))*smoothstep(1.4,.6,max(z.x,z.y))*k*hand;k*=.985;at+=st;}
s*=.75+.5*vn(p*vec2(5.,3.)+vec2(T*.12,-T*.05));
float day=sin((hour-6.)/12.*3.1416),low=exp(-day*day*9.)*step(-.35,day),night=smoothstep(-.1,-.5,day);
vec3 sun=mix(mix(vec3(1.,.90,.74),vec3(1.,.52,.22),low),vec3(.42,.60,1.),night);
c*=mix(vec3(1),mix(vec3(1.),vec3(.66,.84,1.28),dark),night*.85);
s=s/(1.+s*.22);c+=sun*s*mix(.055,.095,dark)*(1.-.75*smoothstep(.55,1.,lum(c)));
float du=0.;for(int i=0;i<3;i++){float f=float(i);vec2 g=p*A*(9.+f*6.)+vec2(T*.10,T*.05-f*4.)+f*7.;vec2 n=floor(g),h=h22(n);du+=smoothstep(.055,.0,length(fract(g)-.2-h*.6))*step(.72,h21(n+3.));}
c+=sun*du*min(s*.12,.3);o=vec4(c,1);}`;

/** Карбон: плетение переливается под светом руки, по трассе проносятся импульсы. */
const CARBON = `${COMMON}
float neon(vec3 c){return smoothstep(.10,.34,min(c.r,c.g)-c.b);}
void main(){vec2 q=Q(),p=pic(q);vec3 c=texture(t0,p).rgb,f=textureLod(t0,p,4.6).rgb;
float n=neon(c),hi=clamp(lum(c)-lum(f),-.12,.12)*(1.-n)*(1.-smoothstep(.02,.12,neon(f)));
vec2 m=pic(M);float ph=dot((p-m)*A,vec2(4.2,-6.5));
float sh=cos(ph)*exp(-dot((p-m)*A,(p-m)*A)*1.5);
c+=hi*sh*mix(1.0,3.4,dark)+max(0.,sh)*mix(.02,.035,dark);
float sp=mix(.30,.62,busy),x=p.x*.55-T*sp;
float x1=fract(x),x2=fract(x+.43);
float pu=pow(x1,14.)*smoothstep(1.,.965,x1)*1.5+.8*pow(x2,22.)*smoothstep(1.,.965,x2);
vec3 G=mix(vec3(.55,.72,.12),vec3(.82,1.,.42),dark);
float gn=0.;for(int i=0;i<8;i++){float a=float(i)*.785;gn+=neon(textureLod(t0,p+vec2(cos(a)/1.6,sin(a))*.022,2.).rgb);}gn/=8.;
c=mix(c*(1.-n*.34*dark),c,1.-n)+n*pu*mix(vec3(.18,.22,.02),vec3(.55,.6,.42),dark)*1.5;
c+=G*gn*pu*mix(.10,.50,dark)*(1.-n);
float sw=exp(-pow((p.x-p.y*.35-fract(T*sp*.23)*2.4+.6)*7.,2.));c+=max(0.,hi)*sw*mix(1.2,3.,dark)+sw*.022;
o=vec4(c,1);}`;

/** Глина: ваза печатается слой за слоем, вровень с настоящей печатью. */
const CLAY = `${COMMON}
void main(){vec2 q=Q(),p=pic(q);vec3 c=texture(t0,p).rgb,b=texture(t1,p).rgb;
float t=mod(T,96.),k=prog<0.?min(t/58.,1.)*(1.-smoothstep(92.,96.,t)):prog;
float full=smoothstep(.995,1.,k),top=.135,bot=.757,N=104.,y=mix(bot,top,floor(k*N)/N);
float dx=(p.x-.5155)/.1,cut=y+.007*(1.-dx*dx);
float zone=step(.40,p.x)*step(p.x,.636);
float gone=smoothstep(cut+.0014,cut-.0006,p.y)*(1.-full)*step(p.y,bot+.012);
if(p.y<.15)zone=step(.325,p.x)*step(p.x,.715);
vec3 base=c;c=mix(c,b,gone*zone);
float body=smoothstep(.05,.13,length(base-b))*zone;
float hot=exp(-max(0.,p.y-cut)*150.)*step(cut-.001,p.y)*body*(1.-full)*step(.002,k);
c+=hot*vec3(.75,.27,.06)*mix(.55,.85,dark);
float half_=.066,nx=.5155+sin(T*2.1)*half_;vec2 d=(p-vec2(nx,cut))*A;
float on=(1.-full)*step(.002,k)*step(d.y,0.);float h=-d.y;
float cone=smoothstep(.0012,0.,abs(d.x)-(.0035+h*.62))*step(h,.026),hex=smoothstep(.0012,0.,abs(d.x)-.0215)*step(.026,h)*step(h,.043),blk=smoothstep(.0012,0.,abs(d.x)-.034)*step(.043,h)*step(h,.092),neck=smoothstep(.0012,0.,abs(d.x)-.009)*step(.092,h)*step(h,.125),fil=smoothstep(.0012,0.,abs(d.x)-.0032)*step(.125,h);
float w=h<.026?.0035+h*.62:h<.043?.0215:h<.092?.034:.009;float sh=sqrt(max(0.,1.-pow(d.x/w,2.))),sp=pow(max(0.,1.-abs(d.x/w+.38)),5.);
vec3 br=vec3(.72,.46,.16)*(.18+.62*sh)+sp*vec3(.6,.45,.25),al=vec3(.50,.49,.47)*(.35+.5*sh)+sp*.22;al*=.82+.18*step(.35,fract(h*190.));
float li=mix(1.,.62,dark);
c=mix(c,br*li,max(cone,hex)*on);c=mix(c,al*li,max(blk,neck)*on);c=mix(c,vec3(.86,.80,.70)*li*(.4+.6*sqrt(max(0.,1.-pow(d.x/.0032,2.)))),fil*on);
float g=exp(-dot(d,d)*900.)*(1.-full)*step(.002,k);c+=g*vec3(1.,.45,.14)*.34;
vec2 e=vec2(.0016,.0016),m=(pic(M)-p)*A;float gx=lum(texture(t0,p+vec2(e.x,0)).rgb)-lum(texture(t0,p-vec2(e.x,0)).rgb),gy=lum(texture(t0,p+vec2(0,e.y)).rgb)-lum(texture(t0,p-vec2(0,e.y)).rgb);
float f=exp(-dot(m,m)*9.);c*=1.+f*(mix(.05,.42,dark)+clamp(dot(vec2(gx,gy),normalize(m+1e-4))*mix(2.,5.,dark),-.35,.35)*(1.-gone*zone));
o=vec4(c,1);}`;

/** Тушь: рука ведёт мокрой кистью, след расплывается; между хребтами ползёт туман. */
const SUMI = `${COMMON}
void main(){vec2 q=Q(),p=pic(q);vec3 paper=mix(vec3(.945,.930,.885),vec3(.115,.112,.112),dark);
vec3 c=texture(t0,p).rgb;vec2 s=q*vec2(R.x/R.y,1);
float a1=fbm(vec2(p.x*3.-T*.035,p.y*7.)),a2=fbm(vec2(p.x*2.2+T*.028+5.,p.y*6.+3.));
float f1=smoothstep(.40,.74,a1)*smoothstep(.36,.50,p.y)*smoothstep(.74,.58,p.y),f2=smoothstep(.38,.72,a2)*smoothstep(.60,.74,p.y);
c=mix(c,mix(paper,vec3(.30),dark*.45),clamp(f1*.72+f2*.62,0.,.85));
vec2 w=(vec2(fbm(s*7.),fbm(s*7.+19.))-.5)*.085+(vec2(fbm(s*30.),fbm(s*30.+7.))-.5)*.022;
float i=press(q+w,.020),old=smoothstep(.62,.2,i);
float ink=smoothstep(.17,.42,i),edge=smoothstep(.15,.22,i)*smoothstep(.34,.24,i);
float gr=.72+.5*fbm(s*vec2(60.,46.));
float v=clamp(ink*(.60+.3*(1.-old))*gr+edge*.34,0.,.92);
c=mix(c,mix(vec3(.085,.085,.095),vec3(.80,.785,.75),dark),v*mix(1.,.62,dark));
o=vec4(c,1);}`;

export interface Signature {
  frag: string;
  scale: number;
  /** След руки: толщина и скорость высыхания. */
  wipe?: { width: number; fade: number };
  /** Вторая картинка — подложка без главного предмета. */
  plate?: boolean;
  /** Второй слой — экран, который рисует `terminal.ts`. */
  screen?: boolean;
}

export const SIGNATURES: Partial<Record<Palette, Signature>> = {
  atlas: { frag: ATLAS, scale: 0.8 },
  nothing: { frag: NOTHING, scale: 1 },
  glass: { frag: GLASS, scale: 0.9 },
  blueprint: { frag: BLUEPRINT, scale: 1 },
  terminal: { frag: TERMINAL, scale: 1, screen: true },
  concrete: { frag: CONCRETE, scale: 0.8 },
  carbon: { frag: CARBON, scale: 1 },
  clay: { frag: CLAY, scale: 1, plate: true },
  sumi: { frag: SUMI, scale: 0.85, wipe: { width: 7, fade: 0.012 } },
};
